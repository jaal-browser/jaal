use std::{
    env, fs, io,
    path::Path,
    process::ExitCode,
    sync::mpsc,
    time::{Duration, Instant},
};

use jaal_cli::{
    CallError, Request, TaskEnd, call, callers::Origin, console, mcp, secrets, tools, wait_for_task,
};
use serde_json::{Value, json};

const HELP: &str = "+Use jaal from a local coding agent.

Usage:
  jaal status
  jaal tabs [ATTACH_TAB]
  jaal open URL
  jaal snapshot TAB
  jaal act TAB ACTIONS_JSON
  jaal read TAB
  jaal find TAB TEXT
  jaal screenshot TAB
  jaal sign_in TAB
  jaal request_takeover TAB
  jaal exec TASK [--json] [--timeout SECONDS] [--session ID] [--title TITLE]
  jaal repl [CODE | -] [--session ID] [--title TITLE] [--secret NAME=-]
  jaal session resume ID TEXT [--json] [--timeout SECONDS] [--title TITLE]
  jaal session list | inspect ID | stop ID | archive ID
  jaal session steer ID TEXT | queue ID TEXT
  jaal secret set NAME [--host HOST]    (the value comes from standard input)
  jaal secret list | clear [NAME]
  jaal guide
  jaal mcp [--memory | --fixed]
  jaal skills install --target claude-code|codex
  jaal --help
";

/// How much longer than `--timeout` the CLI waits for jaal's `running`.
const ANSWER_GRACE: Duration = Duration::from_secs(3);

#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Guide,
    Browser(Request),
    Exec {
        task: String,
        session: Option<String>,
        timeout: Option<Duration>,
        title: Option<String>,
        json: bool,
    },
    Repl {
        /// None reads it from standard input.
        code: Option<String>,
        session: Option<String>,
        title: Option<String>,
        /// A secret to read from standard input and keep first.
        secret: Option<String>,
    },
    SetSecret {
        name: String,
        host: Option<String>,
    },
    Mcp(mcp::Mode),
    Install(&'static str),
}

fn parse(args: &[&str]) -> Result<Command, String> {
    let request = match args {
        [] | ["--help" | "-h" | "help"] => return Ok(Command::Help),
        ["guide"] => return Ok(Command::Guide),
        ["mcp"] => return Ok(Command::Mcp(mcp::Mode::Default)),
        ["mcp", "--memory"] => return Ok(Command::Mcp(mcp::Mode::Memory)),
        ["mcp", "--fixed"] => return Ok(Command::Mcp(mcp::Mode::Fixed)),
        ["exec", rest @ ..] => return parse_exec(rest, None),
        ["session", "resume", session, rest @ ..] => return parse_exec(rest, Some(session)),
        ["skills", "install", "--target", "claude-code"] => return Ok(Command::Install(".claude")),
        ["skills", "install", "--target", "codex"] => return Ok(Command::Install(".codex")),
        ["repl", rest @ ..] => return parse_repl(rest),
        ["secret", rest @ ..] => return parse_secret(rest),
        ["status"] => Request::Status {},
        ["session", "list"] => Request::SessionList {},
        ["session", "steer", session, text] => Request::SessionSteer {
            session: (*session).into(),
            text: (*text).into(),
        },
        ["session", "stop", session] => Request::SessionStop {
            session: (*session).into(),
        },
        ["session", "inspect", session] => Request::SessionInspect {
            session: (*session).into(),
            run: None,
        },
        ["session", "archive", session] => Request::SessionArchive {
            session: (*session).into(),
        },
        ["session", "queue", session, text] => Request::SessionQueue {
            session: (*session).into(),
            text: (*text).into(),
        },
        ["tabs"] => tool("tabs", json!({})),
        ["tabs", attach] => tool("tabs", json!({"attach": attach})),
        ["open", url] => tool("open", json!({"url": url})),
        ["find", tab, text] => tool("find", json!({"tab": tab, "text": text})),
        ["act", tab, actions] => {
            let actions = serde_json::from_str::<Value>(actions)
                .map_err(|error| format!("Invalid actions JSON. {error}"))?;
            if !actions.is_array() {
                return Err("Actions must be a JSON array".into());
            }
            tool("act", json!({"tab": tab, "actions": actions}))
        }
        [
            name @ ("snapshot" | "read" | "screenshot" | "sign_in" | "request_takeover"),
            tab,
        ] => tool(name, json!({"tab": tab})),
        _ => return Err("Invalid command. Run jaal --help".into()),
    };
    Ok(Command::Browser(request))
}

/// A value given as an argument would stay in the shell's history, so no
/// message here repeats what was typed.
fn parse_secret(args: &[&str]) -> Result<Command, String> {
    let set = |name: &str, host: Option<&str>| {
        secrets::valid_name(name)?;
        Ok::<_, &str>(Command::SetSecret {
            name: name.to_owned(),
            host: host.map(secrets::valid_host).transpose()?,
        })
    };
    match args {
        ["set", "--host", host, name] | ["set", name, "--host", host] => set(name, Some(host)),
        ["set", name] => set(name, None),
        ["set", ..] => Err("Give secret set a name, and the value on standard input"),
        ["list"] => Ok(Command::Browser(Request::SecretList {})),
        ["clear"] => Ok(Command::Browser(Request::SecretClear { name: None })),
        ["clear", name] => secrets::valid_name(name).map(|()| {
            Command::Browser(Request::SecretClear {
                name: Some((*name).to_owned()),
            })
        }),
        _ => Err("Invalid secret command. Run jaal --help"),
    }
    .map_err(str::to_owned)
}

fn parse_repl(args: &[&str]) -> Result<Command, String> {
    let (mut code, mut session, mut title, mut secret) = (None, None, None, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = |message: &str| {
            args.next()
                .map(|value| (*value).to_owned())
                .ok_or(message.to_owned())
        };
        match *arg {
            "--session" if session.is_none() => {
                session = Some(value("--session needs a session ID")?);
            }
            "--title" if title.is_none() => title = Some(value("--title needs a title")?),
            "--secret" if secret.is_none() => {
                // Never echo it: a value given here would be the secret.
                let given = value("--secret needs NAME=-")?;
                let name = given.strip_suffix("=-");
                let name = name.filter(|name| secrets::valid_name(name).is_ok());
                secret = Some(
                    name.ok_or("Give --secret as NAME=- and its value on standard input")?
                        .to_owned(),
                );
            }
            "--" if code.is_none() => code = Some(value("Give repl its code after --")?),
            text if code.is_none() && !text.starts_with("--") => code = Some(text.to_owned()),
            _ => return Err("Invalid repl arguments. Quote the code, and run jaal --help".into()),
        }
    }
    let code = code.filter(|code| code != "-");
    if secret.is_some() && code.is_none() {
        return Err("Give the code as an argument when --secret reads standard input".into());
    }
    Ok(Command::Repl {
        code,
        session,
        title,
        secret,
    })
}

/// `exec`'s arguments, or `session resume`'s after its session ID.
fn parse_exec(args: &[&str], resume: Option<&str>) -> Result<Command, String> {
    let mut session = resume.map(str::to_owned);
    let (mut task, mut timeout, mut title, mut json) = (None, None, None, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match *arg {
            "--json" if !json => json = true,
            "--session" if session.is_none() => {
                session = Some(
                    args.next()
                        .ok_or("--session needs a session ID")?
                        .to_string(),
                );
            }
            "--title" if title.is_none() => {
                title = Some(args.next().ok_or("--title needs a title")?.to_string());
            }
            "--timeout" if timeout.is_none() => {
                let seconds = args
                    .next()
                    .and_then(|value| value.parse::<u64>().ok())
                    .filter(|seconds| *seconds > 0)
                    .ok_or("--timeout needs a whole number of seconds")?;
                timeout = Some(Duration::from_secs(seconds));
            }
            "--" if task.is_none() => task = args.next().map(|task| (*task).to_owned()),
            // A task may open with Markdown front matter, so only one word
            // is an option.
            flag if flag.starts_with("--") && !flag.contains(char::is_whitespace) => {
                return Err(format!("Unknown exec option {flag}"));
            }
            text if task.is_none() => task = Some(text.to_owned()),
            _ => return Err("Give exec one task. Quote it if it has spaces".into()),
        }
    }
    Ok(Command::Exec {
        task: task.ok_or("Give exec a task")?,
        session,
        timeout,
        title,
        json,
    })
}

/// Prints an `exec` result: the answer alone, or the whole reply with
/// `--json`.
fn print_task(reply: &Value, json: bool) -> TaskEnd {
    let end = TaskEnd::of(reply);
    let session = reply["session"].as_str().unwrap_or_default();
    match (json, end) {
        (true, _) => println!("{reply}"),
        (false, TaskEnd::Finished) => println!("{}", reply["text"].as_str().unwrap_or_default()),
        (false, TaskEnd::StillRunning) => {
            match reply["error"].as_str() {
                Some(error) => eprintln!("jaal: lost contact with the task: {error}"),
                None => eprintln!("jaal: still running"),
            }
            if session.is_empty() {
                eprintln!("It may have started. Check jaal session list before you send it again");
            } else {
                eprintln!("Follow it with jaal session inspect {session}");
            }
        }
        (false, TaskEnd::Failed) => {
            let status = reply["status"].as_str().unwrap_or("failed");
            let error = reply["error"].as_str().unwrap_or_default();
            eprintln!("jaal: task {status}. {error}");
        }
    }
    end
}

fn tool(name: &str, mut arguments: Value) -> Request {
    let schema = tools();
    let definition = schema
        .as_array()
        .and_then(|list| list.iter().find(|tool| tool["name"] == name));
    let description = definition
        .and_then(|tool| tool["description"].as_str())
        .unwrap_or(name);
    arguments["title"] = json!(description.chars().take(40).collect::<String>());
    Request::Tool {
        name: name.into(),
        arguments,
    }
}

fn install(home: &Path, target: &str) -> io::Result<()> {
    use io::Write as _;
    let dir = home.join(target).join("skills").join("jaal-browser");
    fs::create_dir_all(&dir)?;
    let path = dir.join("SKILL.md");
    let content = include_str!("skill.md");
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut file) => file.write_all(content.as_bytes())?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if fs::read_to_string(&path)? != content {
                return Err(io::Error::new(
                    error.kind(),
                    format!(
                        "{} already exists with other content. Delete it to install this version",
                        path.display()
                    ),
                ));
            }
        }
        Err(error) => return Err(error),
    }
    println!("{}", path.display());
    Ok(())
}

fn request_id() -> Result<Option<String>, String> {
    match env::var("JAAL_REQUEST_ID") {
        Ok(id) => Ok(Some(id)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn origin() -> Origin {
    Origin::from_env(|key| env::var(key).ok())
}

/// An MCP host that gives no conversation ID gets one per `jaal mcp`, and
/// whether jaal made it up.
fn mcp_origin(mut origin: Origin) -> (Origin, bool) {
    let generated = origin.conversation.is_none();
    origin.conversation.get_or_insert_with(|| {
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        format!("mcp-{}-{}", std::process::id(), started.as_nanos())
    });
    (origin, generated)
}

fn run_mcp(mode: mcp::Mode) -> Result<(), String> {
    let (origin, generated) = mcp_origin(origin());
    let mut last = None;
    let served = mcp::serve(
        io::stdin().lock(),
        io::stdout().lock(),
        origin,
        mode,
        |request, origin| {
            last = Some(origin.clone());
            call(request, None, origin)
        },
    );
    end_mcp(last.filter(|_| generated), |request, origin| {
        call(request, None, origin)
    });
    served.map_err(|error| error.to_string())
}

/// Stops the sessions of a conversation jaal named itself, once its host
/// has gone. Nothing can name it again, and each session would hold one of
/// the pairing's places until it idled out.
fn end_mcp(
    origin: Option<Origin>,
    mut call: impl FnMut(Request, &Origin) -> Result<Value, CallError>,
) {
    let Some(origin) = origin else { return };
    let Ok(Value::Array(sessions)) = call(Request::SessionList {}, &origin) else {
        return;
    };
    for session in sessions {
        if let Some(session) = session["id"].as_str().map(str::to_owned) {
            // One that already ended answers an error, which changes nothing.
            let _ = call(Request::SessionStop { session }, &origin);
        }
    }
}

/// A call that stops waiting after `limit`. jaal answers within `exec`'s own
/// timeout unless it waits for the user to approve the task.
fn call_within(
    request: Request,
    id: Option<String>,
    origin: &Origin,
    limit: Option<Duration>,
) -> Result<Value, CallError> {
    let Some(limit) = limit else {
        return call(request, id, origin);
    };
    let (send, receive) = mpsc::channel();
    let origin = origin.clone();
    std::thread::spawn(move || send.send(call(request, id, &origin)));
    receive.recv_timeout(limit).unwrap_or_else(|_| {
        Err(CallError::NoAnswer(
            "no answer yet. jaal may be asking the user to approve the task".into(),
        ))
    })
}

fn run_repl(
    code: Option<String>,
    session: Option<String>,
    title: Option<String>,
    secret: Option<String>,
) -> Result<(), String> {
    let mut origin = origin();
    origin.session_title = title.or(origin.session_title);
    let call = |request, id| call(request, id, &origin).map_err(|error| error.to_string());
    if let Some(name) = secret {
        let value = console::read_secret(&name)?;
        let host = None;
        call(Request::SecretSet { name, host, value }, None)?;
    }
    let code = match code {
        Some(code) => code,
        None => io::read_to_string(io::stdin().lock()).map_err(|error| error.to_string())?,
    };
    let request = Request::Repl {
        code,
        title: None,
        session,
    };
    let reply = call(request, request_id()?)?;
    let text = reply.as_str().map(str::to_owned);
    let text = text.unwrap_or_else(|| reply.to_string());
    if !text.is_empty() {
        println!("{text}");
    }
    Ok(())
}

fn run(command: Command) -> Result<u8, String> {
    match command {
        Command::Repl {
            code,
            session,
            title,
            secret,
        } => run_repl(code, session, title, secret)?,
        Command::Guide => print!("{}", include_str!("guide.md")),
        Command::Exec {
            task,
            session,
            timeout,
            title,
            json,
        } => {
            let mut id = request_id()?;
            let mut origin = origin();
            origin.session_title = title.or(origin.session_title);
            let limit = timeout.map(|timeout| timeout.saturating_add(ANSWER_GRACE));
            if limit.is_some() {
                // Pairing takes as long as the user does, and leaving early
                // would lose the credential. This call waits for it.
                call(Request::SessionList {}, None, &origin).map_err(|error| error.to_string())?;
            }
            let start = Instant::now();
            let result = wait_for_task(
                |request| call_within(request, id.take(), &origin, limit),
                task,
                session,
                timeout,
                |pause| {
                    std::thread::sleep(pause);
                    start.elapsed()
                },
            );
            let reply = match result {
                Err(error) if json => json!({
                    "session":null, "run":null, "status":"failed", "text":"", "error":error,
                }),
                result => result?,
            };
            return Ok(print_task(&reply, json).code());
        }
        Command::Help => {
            print!("{HELP}\nBrowser tools\n");
            if let Some(list) = tools().as_array() {
                for tool in list {
                    let name = tool["name"].as_str().unwrap_or_default();
                    let description = tool["description"].as_str().unwrap_or_default();
                    println!("  {name:<18} {description}");
                }
            }
        }
        Command::Browser(request) => {
            let value =
                call(request, request_id()?, &origin()).map_err(|error| error.to_string())?;
            println!("{value}");
        }
        Command::SetSecret { name, host } => {
            let value = console::read_secret(&name)?;
            let request = Request::SecretSet { name, host, value };
            let value =
                call(request, request_id()?, &origin()).map_err(|error| error.to_string())?;
            println!("{value}");
        }
        Command::Mcp(mode) => run_mcp(mode)?,
        Command::Install(target) => {
            let home = env::home_dir().ok_or("Could not find the home directory")?;
            let override_dir = (target == ".codex")
                .then(|| env::var_os("CODEX_HOME"))
                .flatten();
            let (home, target) = match override_dir.as_deref() {
                Some(path) => (Path::new(path), ""),
                None => (home.as_path(), target),
            };
            install(home, target).map_err(|error| error.to_string())?;
        }
    }
    Ok(0)
}

fn main() -> ExitCode {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let args = args
        .iter()
        .map(|arg| arg.to_str().ok_or("Arguments must be Unicode"))
        .collect::<Result<Vec<_>, _>>();
    match args
        .map_err(str::to_owned)
        .and_then(|args| parse(&args))
        .and_then(run)
    {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("jaal: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_mcp_conversation_jaal_named_ends_with_its_host() {
        let (named, generated) = mcp_origin(Origin::default());
        assert!(generated);
        let id = named.conversation.clone().unwrap();
        assert!(id.starts_with("mcp-"), "{id}");
        let given = Origin {
            conversation: Some("host-7".into()),
            ..Origin::default()
        };
        assert_eq!(mcp_origin(given.clone()), (given, false));

        let mut sent = Vec::new();
        end_mcp(Some(named.clone()), |request, origin| {
            assert_eq!(origin, &named);
            let answer = match request {
                Request::SessionList {} => Ok(json!([{"id":"t1"}, {"id":"t2"}])),
                Request::SessionStop { ref session } if session == "t1" => {
                    Err(CallError::Refused("Not running".into()))
                }
                _ => Ok(json!({"status":"stopped"})),
            };
            sent.push(request);
            answer
        });
        let stop = |session: &str| Request::SessionStop {
            session: session.into(),
        };
        assert_eq!(sent, [Request::SessionList {}, stop("t1"), stop("t2")]);

        end_mcp(None, |request, _| panic!("{request:?} was sent"));
    }

    #[test]
    fn parses_session_commands_and_rejects_extra_arguments() {
        assert_eq!(
            parse(&["session", "stop", "s1"]),
            Ok(Command::Browser(Request::SessionStop {
                session: "s1".into()
            }))
        );
        assert_eq!(
            parse(&["skills", "install", "--target", "codex"]),
            Ok(Command::Install(".codex"))
        );
        assert_eq!(
            parse(&["session", "queue", "s1", "then this"]),
            Ok(Command::Browser(Request::SessionQueue {
                session: "s1".into(),
                text: "then this".into(),
            }))
        );
        assert_eq!(
            parse(&["session", "inspect", "s1"]),
            Ok(Command::Browser(Request::SessionInspect {
                session: "s1".into(),
                run: None,
            }))
        );
        assert!(parse(&["session", "resume", "s1"]).is_err());
        assert!(parse(&["status", "extra"]).is_err());
        assert!(parse(&["act", "t1", "{}"]).is_err());
        assert!(parse(&["run", "code"]).is_err());
        assert_eq!(parse(&["mcp"]), Ok(Command::Mcp(mcp::Mode::Default)));
        assert_eq!(
            parse(&["mcp", "--fixed"]),
            Ok(Command::Mcp(mcp::Mode::Fixed))
        );
        assert!(parse(&["mcp", "--computer-use"]).is_err());
    }

    #[test]
    fn a_secrets_value_is_never_an_argument_or_repeated() {
        assert_eq!(
            parse(&["secret", "set", "API_KEY", "--host", "API.example.com"]),
            Ok(Command::SetSecret {
                name: "API_KEY".into(),
                host: Some("api.example.com".into()),
            })
        );
        assert_eq!(
            parse(&["secret", "clear"]),
            Ok(Command::Browser(Request::SecretClear { name: None }))
        );
        for args in [
            &["secret", "set", "KEY", "hunter-22"][..],
            &["secret", "set", "KEY=hunter-22"],
            &["secret", "set", "KEY", "--host", "hunter-22"],
            &["secret", "set", "KEY", "--host", "a.example", "hunter-22"],
            &["secret", "clear", "hunter-22"],
            &["secret", "hunter-22"],
        ] {
            let error = parse(args).unwrap_err();
            assert!(!error.contains("hunter"), "{args:?} {error}");
        }
    }

    #[test]
    fn repl_takes_code_from_an_argument_or_standard_input() {
        let repl = |code: Option<&str>, secret: Option<&str>| {
            Ok(Command::Repl {
                code: code.map(str::to_owned),
                session: None,
                title: None,
                secret: secret.map(str::to_owned),
            })
        };
        assert_eq!(parse(&["repl"]), repl(None, None));
        assert_eq!(parse(&["repl", "-"]), repl(None, None));
        assert_eq!(parse(&["repl", "--", "--x"]), repl(Some("--x"), None));
        assert_eq!(
            parse(&["repl", "--secret", "KEY=-", "fill()"]),
            repl(Some("fill()"), Some("KEY"))
        );
        for args in [
            &["repl", "--secret", "KEY=-"][..],
            &["repl", "--secret", "KEY=-", "-"],
            &["repl", "--secret", "KEY=hunter-22", "1"],
            &["repl", "--secret", "hunter-22", "1"],
            &["repl", "1", "hunter-22"],
            &["repl", "--session"],
            &["repl", "--profile", "hunter-22", "1"],
        ] {
            let error = parse(args).unwrap_err();
            assert!(!error.contains("hunter"), "{args:?} {error}");
        }
    }

    #[test]
    fn exec_takes_flags_in_any_order_and_one_task() {
        assert_eq!(
            parse(&[
                "exec",
                "--json",
                "Buy milk",
                "--timeout",
                "30",
                "--session",
                "s1",
                "--title",
                "Groceries"
            ]),
            Ok(Command::Exec {
                task: "Buy milk".into(),
                session: Some("s1".into()),
                timeout: Some(Duration::from_secs(30)),
                title: Some("Groceries".into()),
                json: true,
            })
        );
        assert_eq!(
            parse(&["exec", "Buy milk"]),
            Ok(Command::Exec {
                task: "Buy milk".into(),
                session: None,
                timeout: None,
                title: None,
                json: false,
            })
        );
        assert_eq!(
            parse(&["session", "resume", "s1", "And eggs", "--json"]),
            Ok(Command::Exec {
                task: "And eggs".into(),
                session: Some("s1".into()),
                timeout: None,
                title: None,
                json: true,
            })
        );
        for (args, text) in [
            (&["exec", "---\ntitle: x\n---"][..], "---\ntitle: x\n---"),
            (&["exec", "--json", "--", "--help"], "--help"),
        ] {
            assert!(
                matches!(parse(args), Ok(Command::Exec { task, .. }) if task == text),
                "{args:?}"
            );
        }
        for args in [
            &["exec"][..],
            &["exec", "--"],
            &["session", "resume", "s1", "a", "--session", "s2"],
            &["exec", "a", "b"],
            &["exec", "a", "--timeout", "0"],
            &["exec", "a", "--timeout", "soon"],
            &["exec", "a", "--timeout"],
            &["exec", "a", "--title"],
            &["exec", "a", "--json", "--json"],
            &["exec", "a", "--permission", "full-access"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }
}
