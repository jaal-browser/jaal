use std::{
    env, fs, io,
    path::Path,
    process::ExitCode,
    sync::mpsc,
    time::{Duration, Instant},
};

use jaal_cli::{
    CallError, Request, TaskEnd, call, call_as, call_with_id, serve_mcp, tools, wait_for_task,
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
  jaal exec TASK [--json] [--timeout SECONDS] [--session ID]
  jaal session resume ID TEXT [--json] [--timeout SECONDS]
  jaal session list | inspect ID | stop ID | archive ID
  jaal session steer ID TEXT | queue ID TEXT
  jaal guide
  jaal mcp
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
        json: bool,
    },
    Mcp,
    Install(&'static str),
}

fn parse(args: &[&str]) -> Result<Command, String> {
    let request = match args {
        [] | ["--help" | "-h" | "help"] => return Ok(Command::Help),
        ["guide"] => return Ok(Command::Guide),
        ["mcp"] => return Ok(Command::Mcp),
        ["exec", rest @ ..] => return parse_exec(rest, None),
        ["session", "resume", session, rest @ ..] => return parse_exec(rest, Some(session)),
        ["skills", "install", "--target", "claude-code"] => return Ok(Command::Install(".claude")),
        ["skills", "install", "--target", "codex"] => return Ok(Command::Install(".codex")),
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

/// `exec`'s arguments, or `session resume`'s after its session ID.
fn parse_exec(args: &[&str], resume: Option<&str>) -> Result<Command, String> {
    let mut session = resume.map(str::to_owned);
    let (mut task, mut timeout, mut json) = (None, None, false);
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

fn call_once(request: Request, id: Option<String>) -> Result<Value, CallError> {
    match id {
        Some(id) => call_with_id(request, id),
        None => call(request),
    }
}

/// A call that stops waiting after `limit`. jaal answers within `exec`'s own
/// timeout unless it waits for the user to approve the task.
fn call_within(
    request: Request,
    id: Option<String>,
    limit: Option<Duration>,
) -> Result<Value, CallError> {
    let Some(limit) = limit else {
        return call_once(request, id);
    };
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || send.send(call_once(request, id)));
    receive.recv_timeout(limit).unwrap_or_else(|_| {
        Err(CallError::NoAnswer(
            "no answer yet. jaal may be asking the user to approve the task".into(),
        ))
    })
}

fn run(command: Command) -> Result<u8, String> {
    match command {
        Command::Guide => print!("{}", include_str!("guide.md")),
        Command::Exec {
            task,
            session,
            timeout,
            json,
        } => {
            let mut id = request_id()?;
            let limit = timeout.map(|timeout| timeout.saturating_add(ANSWER_GRACE));
            if limit.is_some() {
                // Pairing takes as long as the user does, and leaving early
                // would lose the credential. This call waits for it.
                call(Request::SessionList {}).map_err(|error| error.to_string())?;
            }
            let start = Instant::now();
            let result = wait_for_task(
                |request| call_within(request, id.take(), limit),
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
            let value = call_once(request, request_id()?).map_err(|error| error.to_string())?;
            println!("{value}");
        }
        Command::Mcp => {
            serve_mcp(io::stdin().lock(), io::stdout().lock(), call_as)
                .map_err(|error| error.to_string())?;
        }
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
                "s1"
            ]),
            Ok(Command::Exec {
                task: "Buy milk".into(),
                session: Some("s1".into()),
                timeout: Some(Duration::from_secs(30)),
                json: true,
            })
        );
        assert_eq!(
            parse(&["exec", "Buy milk"]),
            Ok(Command::Exec {
                task: "Buy milk".into(),
                session: None,
                timeout: None,
                json: false,
            })
        );
        assert_eq!(
            parse(&["session", "resume", "s1", "And eggs", "--json"]),
            Ok(Command::Exec {
                task: "And eggs".into(),
                session: Some("s1".into()),
                timeout: None,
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
            &["exec", "a", "--json", "--json"],
            &["exec", "a", "--permission", "full-access"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }
}
