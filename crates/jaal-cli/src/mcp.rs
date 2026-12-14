//! `jaal mcp`: the same calls as the command line, for a host without a
//! shell.

use std::{
    io::{self, BufRead, Write},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::{
    CallError, REPLY_LIMIT, REQUEST_LIMIT, Request, TaskEnd,
    callers::{Origin, host_name},
    known_tool, read_line, tools, wait_for_task, write_frame,
};

/// Which tools a host gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// One tool for scripts, one for delegated tasks.
    Default,
    /// Memory and history, read-only.
    Memory,
    /// A tool per browser action, for models that write code badly.
    Fixed,
}

const AGENT_PROFILE: &str = "agent";
const DEFAULT: &[&str] = &["browser_profiles", "repl", "exec", "memory_search"];
const MEMORY: &[&str] = &[
    "memory_search",
    "memory_read",
    "history_search",
    "history_read",
];

impl Mode {
    fn tools(self) -> Value {
        let named = |names: &[&str]| names.iter().map(|name| definition(name)).collect();
        match self {
            Self::Default => named(DEFAULT),
            Self::Memory => named(MEMORY),
            Self::Fixed => fixed_tools(),
        }
    }

    fn has(self, name: &str) -> bool {
        match self {
            Self::Default => DEFAULT.contains(&name),
            Self::Memory => MEMORY.contains(&name),
            Self::Fixed => known_tool(name),
        }
    }
}

/// The fixed tools as MCP lists them: each also takes a `session_title`,
/// which jaal's own threads don't need.
fn fixed_tools() -> Value {
    let mut tools = tools().clone();
    for tool in tools.as_array_mut().into_iter().flatten() {
        tool["inputSchema"]["properties"]["session_title"] = text(SESSION_TITLE);
    }
    tools
}

const SESSION_TITLE: &str = "What this conversation is about, for the user.";

fn text(description: &str) -> Value {
    json!({"type":"string", "description":description})
}

fn definition(name: &str) -> Value {
    let profile = text("A profile from browser_profiles. The Agent profile if left out.");
    let queries = json!({
        "type":"array", "items":{"type":"string"}, "minItems":1, "maxItems":8,
        "description":"Words to look for, one search each.",
    });
    let most = json!({"type":"integer", "minimum":1, "maximum":50});
    let (description, properties, required) = match name {
        "browser_profiles" => (
            "List the browser profiles you may work in.",
            json!({}),
            json!([]),
        ),
        "repl" => (
            concat!(
                "Run JavaScript against jaal's browser tabs. This tool is `jaal repl` in the ",
                "guide below.\n\n",
                include_str!("guide.md")
            ),
            json!({
                "code":text("JavaScript. Top-level bindings stay for your next call."),
                "profile_id":profile,
                "title":text("This step in a few words, for the user."),
                "session_title":text(SESSION_TITLE),
            }),
            json!(["code"]),
        ),
        "exec" => (
            "Hand a whole task to jaal's own agent and wait for its answer. It returns \
             {session, run, status, text, error}.",
            json!({
                "prompt":text("The task, with everything the agent needs to know."),
                "session_id":text("An earlier exec session to continue."),
                "profile_id":profile,
                "title":text(SESSION_TITLE),
            }),
            json!(["prompt"]),
        ),
        "memory_search" => (
            "Search what jaal remembers for agents.",
            json!({"queries":queries, "max_results":most}),
            json!(["queries"]),
        ),
        "memory_read" => (
            "Read one memory that memory_search found.",
            json!({"id":text("Its ID.")}),
            json!(["id"]),
        ),
        "history_search" => (
            "Search the pages the user visited. Works once the user allows it in jaal.",
            json!({"queries":queries, "max_results":most}),
            json!(["queries"]),
        ),
        _ => (
            "Read one visited page that history_search found.",
            json!({"id":text("Its ID.")}),
            json!(["id"]),
        ),
    };
    json!({
        "name":name, "description":description,
        "inputSchema":{
            "type":"object", "properties":properties, "required":required,
            "additionalProperties":false,
        },
    })
}

type Arguments = serde_json::Map<String, Value>;

fn take_text(arguments: &mut Arguments, key: &str) -> Result<Option<String>, String> {
    match arguments.remove(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("{key} must be text")),
    }
}

fn need_text(arguments: &mut Arguments, key: &str) -> Result<String, String> {
    take_text(arguments, key)?.ok_or_else(|| format!("{key} is missing"))
}

fn take_queries(arguments: &mut Arguments) -> Result<Vec<String>, String> {
    // Nothing has results to cap yet.
    arguments.remove("max_results");
    let queries = arguments.remove("queries").unwrap_or_default();
    serde_json::from_value::<Vec<String>>(queries)
        .ok()
        .filter(|queries| (1..=8).contains(&queries.len()))
        .ok_or_else(|| "queries must be 1 to 8 strings".into())
}

/// A tool call on its way to jaal.
enum Work {
    Request(Request),
    Profiles,
    Task {
        prompt: String,
        session: Option<String>,
    },
}

/// Reads a call's arguments. Anything the tool doesn't list is refused, as
/// the pipe does.
fn work(name: &str, mut arguments: Arguments, origin: &mut Origin) -> Result<Work, String> {
    if let Some(profile) = take_text(&mut arguments, "profile_id")?
        && profile != AGENT_PROFILE
    {
        return Err("Only the Agent profile is open to you. Use profile_id \"agent\"".into());
    }
    let work = match name {
        "browser_profiles" => Work::Profiles,
        "repl" => Work::Request(Request::Repl {
            code: need_text(&mut arguments, "code")?,
            title: take_text(&mut arguments, "title")?,
            session: None,
        }),
        "exec" => {
            if let Some(title) = take_text(&mut arguments, "title")? {
                origin.session_title = Some(title);
            }
            Work::Task {
                prompt: need_text(&mut arguments, "prompt")?,
                session: take_text(&mut arguments, "session_id")?,
            }
        }
        "memory_search" => Work::Request(Request::MemorySearch {
            queries: take_queries(&mut arguments)?,
        }),
        "history_search" => Work::Request(Request::HistorySearch {
            queries: take_queries(&mut arguments)?,
        }),
        "memory_read" => Work::Request(Request::MemoryRead {
            id: need_text(&mut arguments, "id")?,
        }),
        "history_read" => Work::Request(Request::HistoryRead {
            id: need_text(&mut arguments, "id")?,
        }),
        _ => {
            return Ok(Work::Request(Request::Tool {
                name: name.to_owned(),
                arguments: arguments.into(),
            }));
        }
    };
    match arguments.keys().next() {
        Some(_) => Err(format!("{name} got an argument it doesn't take")),
        None => Ok(work),
    }
}

fn run_tool(
    name: &str,
    arguments: &Value,
    origin: &mut Origin,
    call: &mut impl FnMut(Request, &Origin) -> Result<Value, CallError>,
) -> Result<Value, String> {
    let mut arguments = match arguments {
        Value::Null => Arguments::new(),
        Value::Object(arguments) => arguments.clone(),
        _ => return Err("arguments must be an object".into()),
    };
    if let Some(title) = take_text(&mut arguments, "session_title")? {
        origin.session_title = Some(title);
    }
    match work(name, arguments, origin)? {
        Work::Request(request) => call(request, origin).map_err(|error| error.to_string()),
        Work::Profiles => {
            let status = call(Request::Status {}, origin).map_err(|error| error.to_string())?;
            Ok(json!([{
                "profile_id":AGENT_PROFILE, "name":status["profile"], "space":status["space"],
            }]))
        }
        Work::Task { prompt, session } => {
            let start = Instant::now();
            let pause = |pause: Duration| {
                std::thread::sleep(pause);
                start.elapsed()
            };
            let reply = wait_for_task(
                |request| call(request, origin),
                prompt,
                session,
                None,
                pause,
            )?;
            match TaskEnd::of(&reply) {
                TaskEnd::Failed => Err(reply.to_string()),
                _ => Ok(reply),
            }
        }
    }
}

/// What MCP shows the model: a picture, a script's own text, or JSON.
fn content(name: &str, result: Result<Value, String>) -> Value {
    let text = |text: String| json!([{"type":"text", "text":text}]);
    match result {
        Ok(Value::String(data)) if name == "screenshot" => {
            json!({"content":[{"type":"image", "mimeType":"image/png", "data":data}]})
        }
        Ok(Value::String(printed)) if name == "repl" => json!({"content":text(printed)}),
        Ok(result) => json!({"content":text(result.to_string())}),
        Err(message) => json!({"isError":true, "content":text(message)}),
    }
}

/// Serves MCP over stdio. `origin` names the host's conversation; the host
/// names itself when it connects.
pub fn serve(
    mut input: impl BufRead,
    mut output: impl Write,
    mut origin: Origin,
    mode: Mode,
    mut call: impl FnMut(Request, &Origin) -> Result<Value, CallError>,
) -> io::Result<()> {
    while let Some(line) = read_line(&mut input, REQUEST_LIMIT)? {
        let Ok(frame) = serde_json::from_slice::<Value>(&line) else {
            let error = rpc_error(Value::Null, -32700, "Parse error");
            write_frame(&mut output, &error, REPLY_LIMIT)?;
            continue;
        };
        let id = frame.get("id").cloned().unwrap_or(Value::Null);
        let params = &frame["params"];
        let reply = match frame["method"].as_str() {
            method if frame["jsonrpc"] != "2.0" || method.is_none() => {
                rpc_error(id, -32600, "Invalid request")
            }
            _ if frame.get("id").is_none() => continue,
            Some("initialize") => {
                if let Some(name) = params["clientInfo"]["name"].as_str() {
                    origin.agent = Some(host_name(name).to_owned());
                }
                rpc_result(
                    id,
                    json!({
                        "protocolVersion":"2025-03-26",
                        "serverInfo":{"name":"jaal", "version":env!("CARGO_PKG_VERSION")},
                        "capabilities":{"tools":{}},
                    }),
                )
            }
            Some("ping") => rpc_result(id, json!({})),
            Some("tools/list") => rpc_result(id, json!({"tools":mode.tools()})),
            Some("tools/call") => {
                let name = params["name"].as_str().unwrap_or_default();
                if mode.has(name) {
                    let result = run_tool(name, &params["arguments"], &mut origin, &mut call);
                    rpc_result(id, content(name, result))
                } else {
                    rpc_error(id, -32602, "Unknown browser tool")
                }
            }
            _ => rpc_error(id, -32601, "Unknown MCP method"),
        };
        write_frame(&mut output, &reply, REPLY_LIMIT)?;
    }
    Ok(())
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0", "id":id, "result":result})
}

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0", "id":id, "error":{"code":code, "message":message}})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read_frame;

    /// Calls `name` once and returns what jaal was asked and what the host
    /// got.
    fn ask(
        mode: Mode,
        name: &str,
        arguments: Value,
        answers: Vec<Value>,
    ) -> (Vec<(Request, Origin)>, Value) {
        let params = json!({"name":name, "arguments":arguments});
        let frame = json!({"jsonrpc":"2.0", "id":1, "method":"tools/call", "params":params});
        let (mut output, mut calls) = (Vec::new(), Vec::new());
        let mut answers = answers.into_iter();
        let input = format!("{frame}\n");
        let origin = Origin::default();
        serve(
            input.as_bytes(),
            &mut output,
            origin,
            mode,
            |request, origin| {
                calls.push((request, origin.clone()));
                Ok(answers.next().expect("one answer per call"))
            },
        )
        .unwrap();
        (
            calls,
            read_frame(&mut output.as_slice(), REPLY_LIMIT).unwrap(),
        )
    }

    fn names(mode: Mode) -> Vec<String> {
        let tools = mode.tools();
        let names = tools.as_array().unwrap().iter();
        names
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn each_mode_lists_its_tools_and_runs_no_others() {
        assert_eq!(names(Mode::Default), DEFAULT);
        assert_eq!(names(Mode::Memory), MEMORY);
        assert!(names(Mode::Fixed).contains(&"snapshot".to_owned()));
        for (mode, name) in [
            (Mode::Default, "act"),
            (Mode::Default, "history_search"),
            (Mode::Memory, "repl"),
            (Mode::Memory, "exec"),
            (Mode::Fixed, "repl"),
            (Mode::Fixed, "secret_set"),
        ] {
            let (calls, reply) = ask(mode, name, json!({}), vec![]);
            assert_eq!(reply["error"]["code"], -32602, "{mode:?} {name}");
            assert!(calls.is_empty());
        }
    }

    #[test]
    fn repl_carries_the_guide_and_prints_as_the_command_does() {
        let description = definition("repl")["description"].to_string();
        assert!(description.contains("listBrowserTabs()"));
        let arguments = json!({
            "code":"1 + 1", "title":"Add", "session_title":"Sums", "profile_id":"agent",
        });
        let (calls, reply) = ask(Mode::Default, "repl", arguments, vec![json!("2\n\"two\"")]);
        assert_eq!(
            calls[0].0,
            Request::Repl {
                code: "1 + 1".into(),
                title: Some("Add".into()),
                session: None,
            }
        );
        assert_eq!(calls[0].1.session_title.as_deref(), Some("Sums"));
        assert_eq!(reply["result"]["content"][0]["text"], "2\n\"two\"");
    }

    #[test]
    fn exec_waits_for_the_task_and_titles_the_conversation() {
        let done = json!({"session":"s1", "run":"r1", "status":"completed", "text":"Milk"});
        let arguments = json!({"prompt":"Buy milk", "session_id":"s1", "title":"Groceries"});
        let (calls, reply) = ask(Mode::Default, "exec", arguments, vec![done]);
        assert!(matches!(
            &calls[0].0,
            Request::Exec { task, session: Some(session), .. }
                if task == "Buy milk" && session == "s1"
        ));
        assert_eq!(calls[0].1.session_title.as_deref(), Some("Groceries"));
        assert_eq!(reply["result"]["isError"], Value::Null);

        let failed = json!({"session":"s1", "run":"r1", "status":"failed", "error":"No"});
        let (_, reply) = ask(Mode::Default, "exec", json!({"prompt":"x"}), vec![failed]);
        assert_eq!(reply["result"]["isError"], true);
    }

    #[test]
    fn a_host_is_offered_the_agent_profile_only() {
        let status = json!({"profile":"Agent", "space":"Agents", "agent":"Codex"});
        let (_, reply) = ask(Mode::Default, "browser_profiles", Value::Null, vec![status]);
        let listed = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(listed).unwrap(),
            json!([{"profile_id":"agent", "name":"Agent", "space":"Agents"}])
        );
        for (name, arguments) in [
            ("repl", json!({"code":"1", "profile_id":"Default"})),
            ("exec", json!({"prompt":"x", "profile_id":"new:work"})),
            ("exec", json!({"prompt":"x", "permission":"full-access"})),
            ("repl", json!({"code":1})),
            ("memory_search", json!({"queries":[]})),
        ] {
            let (calls, reply) = ask(Mode::Default, name, arguments.clone(), vec![]);
            assert!(calls.is_empty(), "{name} {arguments}");
            assert_eq!(reply["result"]["isError"], true);
        }
    }

    #[test]
    fn mcp_exposes_the_shared_schema_and_dispatches_only_fixed_tools() {
        let input = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"claude-code","version":"2"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":"schema","method":"tools/list"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"Runtime.evaluate","arguments":{}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"snapshot","arguments":{"tab":"t1","title":"Read fixture","session_title":"Read the docs"}}}
"#;
        let mut output = Vec::new();
        let mut calls = Vec::new();
        let origin = Origin {
            conversation: Some("one".into()),
            ..Origin::default()
        };
        serve(
            &input[..],
            &mut output,
            origin,
            Mode::Fixed,
            |request, origin| {
                calls.push((request, origin.clone()));
                Err(CallError::Refused("Pairing required".into()))
            },
        )
        .unwrap();
        assert_eq!(
            calls,
            vec![(
                Request::Tool {
                    name: "snapshot".into(),
                    arguments: json!({"tab":"t1","title":"Read fixture"}),
                },
                Origin {
                    agent: Some("Claude Code".into()),
                    conversation: Some("one".into()),
                    session_title: Some("Read the docs".into()),
                },
            )]
        );
        let mut output = output.as_slice();
        let initialized: Value = read_frame(&mut output, REPLY_LIMIT).unwrap();
        assert_eq!(initialized["result"]["serverInfo"]["name"], "jaal");
        let list: Value = read_frame(&mut output, REPLY_LIMIT).unwrap();
        assert_eq!(list["id"], "schema");
        let listed = list["result"]["tools"].as_array().unwrap();
        assert_eq!(listed.len(), tools().as_array().unwrap().len());
        for tool in listed {
            assert!(tool["inputSchema"]["properties"]["session_title"].is_object());
        }
        let rejected: Value = read_frame(&mut output, REPLY_LIMIT).unwrap();
        assert_eq!(rejected["error"]["code"], -32602);
        let pairing: Value = read_frame(&mut output, REPLY_LIMIT).unwrap();
        assert_eq!(pairing["result"]["isError"], true);
        assert_eq!(pairing["result"]["content"][0]["text"], "Pairing required");
        assert!(output.is_empty());
    }
}
