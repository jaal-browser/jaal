use std::io::{self, BufRead, Read, Write};
use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use callers::{ID_LIMIT, Origin};
use secrets::SecretText;

pub mod callers;
pub mod console;
#[cfg(windows)]
pub mod grants;
pub mod pairing;
pub mod scrub;
pub mod secrets;
pub mod sessions;
#[cfg(windows)]
pub mod windows;

pub const VERSION: u16 = 1;
pub const REQUEST_LIMIT: usize = 256 * 1024;
pub const REPLY_LIMIT: usize = 16 * 1024 * 1024;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status {},
    Tool {
        name: String,
        arguments: Value,
    },
    SessionList {},
    SessionSteer {
        session: String,
        text: String,
    },
    SessionStop {
        session: String,
    },
    SessionInspect {
        session: String,
        /// One of the client's runs in the session. Without it, the latest.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<String>,
    },
    SessionQueue {
        session: String,
        text: String,
    },
    SessionArchive {
        session: String,
    },
    Exec {
        task: String,
        /// An earlier `exec` session of this client to continue.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<String>,
        /// How long jaal holds the reply before it answers `running`. jaal
        /// caps it at [`EXEC_WAIT`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wait_secs: Option<u64>,
    },
    /// Runs JavaScript against the session's tabs. Top-level bindings stay
    /// for the session's next script.
    Repl {
        code: String,
        /// What the script does, as the step the user sees.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// The running session to use. Without it, the caller's own or a new
        /// one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    /// Keeps a value the caller may fill without seeing.
    SecretSet {
        name: String,
        /// The one host whose pages it fills and `fetch` sends it to. Without
        /// it, the secret is never used.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host: Option<String>,
        value: SecretText,
    },
    SecretList {},
    SecretClear {
        /// Without it, every secret.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
}

/// The longest jaal holds an `exec` reply. The CLI then asks again with
/// `session inspect`, so no pipe call waits on a long task.
pub const EXEC_WAIT: Duration = Duration::from_secs(110);
const INSPECT_EVERY: Duration = Duration::from_secs(2);
/// Failed `inspect` calls in a row before `exec` stops following its task.
const INSPECT_TRIES: u32 = 5;

/// What jaal's side of the pipe sends when nothing answered in time.
#[cfg(any(windows, test))]
const NO_ANSWER: &str = "jaal is waiting for the user";
/// What jaal says to a retry. The first call may have started its task.
pub const DUPLICATE_ID: &str = "jaal already received this request ID";

/// Why a call has no result. A caller that can't tell whether jaal started
/// its task must not start it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallError {
    /// jaal never got the request.
    NotSent(String),
    /// jaal got the request and said no.
    Refused(String),
    /// jaal may have acted on the request, and its answer is missing.
    NoAnswer(String),
}

#[cfg(any(windows, test))]
impl CallError {
    fn from_jaal(message: String) -> Self {
        if message == NO_ANSWER || message == DUPLICATE_ID {
            Self::NoAnswer(message)
        } else {
            Self::Refused(message)
        }
    }
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::NotSent(message) | Self::Refused(message) | Self::NoAnswer(message)) = self;
        f.write_str(message)
    }
}

/// How a delegated task ended, as `jaal exec`'s exit code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskEnd {
    Finished,
    Failed,
    StillRunning,
}

impl TaskEnd {
    pub fn of(reply: &Value) -> Self {
        match reply["status"].as_str() {
            Some("completed") => Self::Finished,
            Some("running") => Self::StillRunning,
            _ => Self::Failed,
        }
    }

    pub fn code(self) -> u8 {
        match self {
            Self::Finished => 0,
            Self::Failed => 1,
            Self::StillRunning => 2,
        }
    }
}

/// Sends an `exec` and waits for the task to end or for `timeout` to pass.
/// A timeout stops the wait only; the task keeps running in jaal. `clock`
/// sleeps for the time it is given and returns the time since the `exec`
/// was sent. If jaal stops answering, the reply stays `running` and carries
/// the error, because the task may well go on.
pub fn wait_for_task(
    mut call: impl FnMut(Request) -> Result<Value, CallError>,
    task: String,
    session: Option<String>,
    timeout: Option<Duration>,
    mut clock: impl FnMut(Duration) -> Duration,
) -> Result<Value, String> {
    let sent = call(Request::Exec {
        task,
        session,
        wait_secs: timeout.map(|limit| limit.min(EXEC_WAIT).as_secs()),
    });
    let mut reply = match sent {
        Err(CallError::NoAnswer(error)) => {
            return Ok(json!({
                "session":null, "run":null, "status":"running", "text":"", "error":error,
            }));
        }
        sent => sent.map_err(|error| error.to_string())?,
    };
    let mut failures = 0;
    loop {
        let left = timeout.map(|limit| limit.saturating_sub(clock(Duration::ZERO)));
        if TaskEnd::of(&reply) != TaskEnd::StillRunning || left == Some(Duration::ZERO) {
            return Ok(reply);
        }
        let session = reply["session"]
            .as_str()
            .ok_or("jaal did not name the running session")?
            .to_owned();
        let run = reply["run"].as_str().map(str::to_owned);
        clock(left.map_or(INSPECT_EVERY, |left| left.min(INSPECT_EVERY)));
        match call(Request::SessionInspect { session, run }) {
            Ok(next) => {
                failures = 0;
                reply = next;
            }
            Err(CallError::Refused(error)) => return Err(error),
            Err(error) => {
                failures += 1;
                if failures == INSPECT_TRIES {
                    reply["error"] = error.to_string().into();
                    return Ok(reply);
                }
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub version: u16,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
    /// The agent's own name when it says one, such as an MCP host's
    /// `clientInfo.name`. The pipe only sees this executable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// See [`Origin::conversation`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<String>,
    /// See [`Origin::session_title`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_title: Option<String>,
    pub request: Request,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Ok { value: Value },
    Error { message: String },
    Paired { credential: String },
}

pub fn read_line(input: &mut impl BufRead, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    input.take(limit as u64 + 1).read_until(b'\n', &mut bytes)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.pop() != Some(b'\n') || bytes.len() >= limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid frame length",
        ));
    }
    Ok(Some(bytes))
}

pub fn read_frame<T: DeserializeOwned>(input: &mut impl BufRead, limit: usize) -> io::Result<T> {
    let bytes = read_line(input, limit)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Missing frame"))?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn write_frame(
    output: &mut impl Write,
    frame: &impl Serialize,
    limit: usize,
) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(frame)?;
    if bytes.len() >= limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Frame too large",
        ));
    }
    bytes.push(b'\n');
    output.write_all(&bytes)?;
    output.flush()
}

pub fn read_request(input: &mut impl BufRead) -> io::Result<Envelope> {
    let bytes = read_line(input, REQUEST_LIMIT)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Missing frame"))?;
    // serde's own message quotes the text it stopped at, which may be a
    // secret's value.
    let frame: Envelope = serde_json::from_slice(&bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid jaal request"))?;
    if frame.version != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unsupported jaal pipe version",
        ));
    }
    validate_request_id(&frame.id)?;
    validate_conversation(frame.conversation.as_deref())?;
    Ok(frame)
}

fn validate_conversation(id: Option<&str>) -> io::Result<()> {
    if id.is_some_and(|id| id.len() > ID_LIMIT) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The conversation ID is too long",
        ));
    }
    Ok(())
}

fn validate_request_id(id: &str) -> io::Result<()> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid jaal request ID",
        ));
    }
    Ok(())
}

/// Sends one request. Without `id`, jaal can't recognise a retry.
#[cfg(windows)]
pub fn call(request: Request, id: Option<String>, origin: &Origin) -> Result<Value, CallError> {
    use std::io::BufReader;

    let not_sent = |error: io::Error| CallError::NotSent(error.to_string());
    let no_answer = |error: io::Error| CallError::NoAnswer(error.to_string());
    let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    validate_request_id(&id).map_err(not_sent)?;
    validate_conversation(origin.conversation.as_deref()).map_err(not_sent)?;
    let suffix = windows::fixture_suffix().map_err(not_sent)?;
    let mut pipe = windows::connect(&suffix).map_err(|error| {
        CallError::NotSent(format!(
            "Could not connect to jaal. Open jaal and retry. ({error})"
        ))
    })?;
    write_frame(
        &mut pipe,
        &Envelope {
            version: VERSION,
            id,
            credential: windows::credential().map_err(not_sent)?,
            client: origin.agent.clone(),
            conversation: origin.conversation.clone(),
            session_title: origin.session_title.clone(),
            request,
        },
        REQUEST_LIMIT,
    )
    .map_err(no_answer)?;
    match read_frame(&mut BufReader::new(pipe), REPLY_LIMIT).map_err(no_answer)? {
        Reply::Ok { value } => Ok(value),
        Reply::Error { message } => Err(CallError::from_jaal(message)),
        Reply::Paired { credential } => {
            windows::save_credential(&credential).map_err(not_sent)?;
            Err(CallError::Refused(
                "Pairing approved in jaal. Retry the command.".into(),
            ))
        }
    }
}

#[cfg(not(windows))]
pub fn call(_: Request, _: Option<String>, _: &Origin) -> Result<Value, CallError> {
    Err(CallError::NotSent(
        "The jaal agent pipe is available on Windows".into(),
    ))
}

pub fn tools() -> &'static Value {
    static TOOLS: OnceLock<Value> = OnceLock::new();
    TOOLS.get_or_init(|| {
        serde_json::from_str(include_str!("../../../ai/browser-tools.json"))
            .expect("embedded browser tool schema")
    })
}

fn known_tool(name: &str) -> bool {
    tools()
        .as_array()
        .is_some_and(|list| list.iter().any(|tool| tool["name"] == name))
}

/// The fixed tools as MCP lists them: each also takes a `session_title`,
/// which jaal's own threads don't need.
fn listed_tools() -> Value {
    let mut tools = tools().clone();
    for tool in tools.as_array_mut().into_iter().flatten() {
        tool["inputSchema"]["properties"]["session_title"] = json!({
            "type":"string", "description":"What this conversation is about, for the user.",
        });
    }
    tools
}

/// Serves MCP over stdio. `origin` names the host's conversation; the host
/// names itself when it connects.
pub fn serve_mcp(
    mut input: impl BufRead,
    mut output: impl Write,
    mut origin: Origin,
    mut call: impl FnMut(Request, &Origin) -> Result<Value, String>,
) -> io::Result<()> {
    while let Some(line) = read_line(&mut input, REQUEST_LIMIT)? {
        let frame = match serde_json::from_slice::<Value>(&line) {
            Ok(frame) => frame,
            Err(_) => {
                write_frame(
                    &mut output,
                    &rpc_error(Value::Null, -32700, "Parse error"),
                    REPLY_LIMIT,
                )?;
                continue;
            }
        };
        let id = frame.get("id").cloned().unwrap_or(Value::Null);
        let frame_method = frame["method"].as_str();
        let reply = match frame_method {
            _ if frame["jsonrpc"] != "2.0" || frame_method.is_none() => {
                rpc_error(id, -32600, "Invalid request")
            }
            _ if frame.get("id").is_none() => continue,
            Some("initialize") => {
                if let Some(name) = frame["params"]["clientInfo"]["name"].as_str() {
                    origin.agent = Some(callers::host_name(name).to_owned());
                }
                rpc_result(
                    id,
                    json!({
                        "protocolVersion": "2025-03-26",
                        "serverInfo": {"name": "jaal", "version": env!("CARGO_PKG_VERSION")},
                        "capabilities": {"tools": {}}
                    }),
                )
            }
            Some("ping") => rpc_result(id, json!({})),
            Some("tools/list") => rpc_result(id, json!({"tools": listed_tools()})),
            Some("tools/call") => {
                let params = &frame["params"];
                let mut arguments = params["arguments"].clone();
                if let Some(title) = arguments
                    .as_object_mut()
                    .and_then(|arguments| arguments.remove("session_title"))
                {
                    origin.session_title = title.as_str().map(str::to_owned);
                }
                let name = params["name"].as_str().unwrap_or_default();
                if !known_tool(name) {
                    rpc_error(id, -32602, "Unknown browser tool")
                } else {
                    let result = call(
                        Request::Tool {
                            name: name.to_owned(),
                            arguments,
                        },
                        &origin,
                    );
                    let body = match result {
                        Ok(Value::String(data)) if name == "screenshot" => {
                            json!({"content":[{"type":"image","mimeType":"image/png","data":data}]})
                        }
                        Ok(result) => {
                            json!({"content":[{"type":"text","text":result.to_string()}]})
                        }
                        Err(message) => {
                            json!({"isError":true,"content":[{"type":"text","text":message}]})
                        }
                    };
                    rpc_result(id, body)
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

    #[test]
    fn rejects_unterminated_large_and_incompatible_frames() {
        assert!(read_line(&mut &b"{}"[..], 8).is_err());
        assert!(read_line(&mut &b"1234\n"[..], 4).is_err());
        assert_eq!(
            read_line(&mut &b"123\n"[..], 4).unwrap(),
            Some(b"123".to_vec())
        );
        assert!(
            read_request(
                &mut &b"{\"version\":99,\"id\":\"a\",\"request\":{\"method\":\"status\"}}\n"[..]
            )
            .is_err()
        );
        assert!(
            read_request(
                &mut &b"{\"version\":1,\"id\":\"a\",\"request\":{\"method\":\"status\",\"raw_cdp\":true}}\n"[..]
            )
            .is_err()
        );
        let long = format!(
            "{{\"version\":1,\"id\":\"a\",\"conversation\":\"{}\",\"request\":{{\"method\":\"status\"}}}}\n",
            "x".repeat(ID_LIMIT + 1)
        );
        assert!(read_request(&mut long.as_bytes()).is_err());
    }

    /// A fake jaal that answers each call from a script and a clock that
    /// moves only when the CLI sleeps.
    fn exec_with(
        replies: Vec<Value>,
        timeout: Option<Duration>,
    ) -> (Result<Value, String>, Vec<Request>, Duration) {
        let mut replies = replies.into_iter();
        let mut sent = Vec::new();
        let mut now = Duration::ZERO;
        let result = wait_for_task(
            |request| {
                sent.push(request);
                replies
                    .next()
                    .ok_or_else(|| CallError::NoAnswer("no reply".into()))
            },
            "Find the price".into(),
            None,
            timeout,
            |pause| {
                now += pause;
                now
            },
        );
        (result, sent, now)
    }

    #[test]
    fn exec_follows_its_own_run_until_it_ends() {
        let running = json!({"session":"s1","run":"r1","status":"running"});
        let done = json!({"session":"s1","run":"r1","status":"completed","text":"$12"});
        let (result, sent, waited) = exec_with(vec![running.clone(), running, done.clone()], None);
        assert_eq!(result, Ok(done.clone()));
        assert_eq!(TaskEnd::of(&done).code(), 0);
        let inspect = || Request::SessionInspect {
            session: "s1".into(),
            run: Some("r1".into()),
        };
        let exec = Request::Exec {
            task: "Find the price".into(),
            session: None,
            wait_secs: None,
        };
        assert_eq!(sent, [exec, inspect(), inspect()]);
        assert_eq!(waited, INSPECT_EVERY * 2);
    }

    #[test]
    fn exec_rides_out_failed_polls_and_never_calls_a_lost_task_failed() {
        let running = json!({"session":"s1","run":"r1","status":"running"});
        let done = json!({"session":"s1","run":"r1","status":"completed"});
        let mut replies = vec![Ok(running.clone())];
        replies.extend((1..INSPECT_TRIES).map(|_| Err(CallError::NotSent("busy".into()))));
        replies.push(Ok(done.clone()));
        let mut replies = replies.into_iter();
        let result = wait_for_task(
            |_| replies.next().expect("one reply per call"),
            "Find the price".into(),
            None,
            None,
            |pause| pause,
        );
        assert_eq!(result, Ok(done));

        let (result, sent, _) = exec_with(vec![running], None);
        let reply = result.unwrap();
        assert_eq!(TaskEnd::of(&reply).code(), 2);
        assert_eq!(reply["session"], "s1");
        assert_eq!(reply["error"], "no reply");
        assert_eq!(sent.len(), 1 + INSPECT_TRIES as usize);
    }

    #[test]
    fn exec_timeout_stops_waiting_and_reports_still_running() {
        let running = json!({"session":"s1","status":"running"});
        let (result, sent, waited) = exec_with(
            vec![running.clone(), running.clone(), running.clone()],
            Some(Duration::from_secs(3)),
        );
        let reply = result.unwrap();
        assert_eq!(TaskEnd::of(&reply), TaskEnd::StillRunning);
        assert_eq!(TaskEnd::of(&reply).code(), 2);
        assert_eq!(waited, Duration::from_secs(3));
        assert_eq!(sent.len(), 3);
        assert!(matches!(
            &sent[0],
            Request::Exec {
                wait_secs: Some(3),
                ..
            }
        ));
        let (_, sent, _) = exec_with(
            vec![json!({"status":"failed"})],
            Some(Duration::from_secs(900)),
        );
        assert!(matches!(
            &sent[0],
            Request::Exec {
                wait_secs: Some(110),
                ..
            }
        ));
    }

    #[test]
    fn exec_fails_only_when_the_task_cannot_be_running() {
        let exec = |replies: Vec<Result<Value, CallError>>| {
            let mut replies = replies.into_iter();
            wait_for_task(
                |_| replies.next().expect("one reply per call"),
                "Order milk".into(),
                None,
                None,
                |pause| pause,
            )
        };
        assert!(exec(vec![Err(CallError::NotSent("closed".into()))]).is_err());
        assert!(exec(vec![Err(CallError::from_jaal("refused".into()))]).is_err());
        for lost in [
            CallError::NoAnswer("the pipe broke".into()),
            CallError::from_jaal(NO_ANSWER.into()),
            CallError::from_jaal(DUPLICATE_ID.into()),
        ] {
            let reply = exec(vec![Err(lost)]).unwrap();
            assert_eq!(TaskEnd::of(&reply).code(), 2, "it may have started");
        }
        let running = json!({"session":"s1","run":"r1","status":"running"});
        let revoked = CallError::Refused("Pairing is no longer active".into());
        assert_eq!(
            exec(vec![Ok(running), Err(revoked)]),
            Err("Pairing is no longer active".into())
        );
    }

    #[test]
    fn exec_reports_failures_and_stops() {
        for status in ["failed", "interrupted", "refused"] {
            let reply = json!({"session":"s1","status":status});
            let (result, sent, _) = exec_with(vec![reply.clone()], None);
            assert_eq!(result, Ok(reply.clone()));
            assert_eq!(TaskEnd::of(&reply).code(), 1);
            assert_eq!(sent.len(), 1);
        }
        let (result, _, _) = exec_with(vec![json!({"status":"running"})], None);
        assert!(
            result.is_err(),
            "a running reply without a session can't be followed"
        );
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
        serve_mcp(&input[..], &mut output, origin, |request, origin| {
            calls.push((request, origin.clone()));
            Err("Pairing required".into())
        })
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
