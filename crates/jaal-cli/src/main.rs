use std::{env, fs, io, path::Path, process::ExitCode};

use jaal_cli::{Request, call, call_as, call_with_id, serve_mcp, tools};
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
  jaal session list | steer ID TEXT | stop ID
  jaal exec TASK
  jaal mcp
  jaal skills install --target claude-code|codex
  jaal --help
";

#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Browser(Request),
    Mcp,
    Install(&'static str),
}

fn parse(args: &[&str]) -> Result<Command, String> {
    let request = match args {
        [] | ["--help" | "-h" | "help"] => return Ok(Command::Help),
        ["mcp"] => return Ok(Command::Mcp),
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
        ["exec", task] => Request::Exec {
            task: (*task).into(),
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
                    format!("{} already exists", path.display()),
                ));
            }
        }
        Err(error) => return Err(error),
    }
    println!("{}", path.display());
    Ok(())
}

fn run(command: Command) -> Result<(), String> {
    match command {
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
            let result = match env::var("JAAL_REQUEST_ID") {
                Ok(id) => call_with_id(request, id),
                Err(env::VarError::NotPresent) => call(request),
                Err(error) => return Err(error.to_string()),
            };
            println!("{}", result?);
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
    Ok(())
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
        Ok(()) => ExitCode::SUCCESS,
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
        assert!(parse(&["status", "extra"]).is_err());
        assert!(parse(&["act", "t1", "{}"]).is_err());
        assert!(parse(&["run", "code"]).is_err());
    }
}
