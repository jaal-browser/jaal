use std::io::{self, BufRead, Read, Write};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

#[cfg(windows)]
pub mod grants;
pub mod pairing;
#[cfg(windows)]
pub mod windows;

pub const VERSION: u16 = 1;
pub const REQUEST_LIMIT: usize = 256 * 1024;
pub const REPLY_LIMIT: usize = 16 * 1024 * 1024;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status {},
    Tool { name: String, arguments: Value },
    SessionList {},
    SessionSteer { session: String, text: String },
    SessionStop { session: String },
    Exec { task: String },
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
    let frame: Envelope = read_frame(input, REQUEST_LIMIT)?;
    if frame.version != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unsupported jaal pipe version",
        ));
    }
    validate_request_id(&frame.id)?;
    Ok(frame)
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

#[cfg(windows)]
pub fn call(request: Request) -> Result<Value, String> {
    call_with_id(request, uuid::Uuid::new_v4().to_string())
}

#[cfg(windows)]
pub fn call_with_id(request: Request, id: String) -> Result<Value, String> {
    send(request, id, None)
}

/// A call on behalf of an agent that named itself.
#[cfg(windows)]
pub fn call_as(request: Request, client: Option<&str>) -> Result<Value, String> {
    send(request, uuid::Uuid::new_v4().to_string(), client)
}

#[cfg(windows)]
fn send(request: Request, id: String, client: Option<&str>) -> Result<Value, String> {
    use std::io::BufReader;

    validate_request_id(&id).map_err(|error| error.to_string())?;
    let suffix = windows::fixture_suffix().map_err(|error| error.to_string())?;
    let mut pipe = windows::connect(&suffix)
        .map_err(|error| format!("Could not connect to jaal. Open jaal and retry. ({error})"))?;
    write_frame(
        &mut pipe,
        &Envelope {
            version: VERSION,
            id,
            credential: windows::credential().map_err(|error| error.to_string())?,
            client: client.map(str::to_owned),
            request,
        },
        REQUEST_LIMIT,
    )
    .map_err(|error| error.to_string())?;
    match read_frame(&mut BufReader::new(pipe), REPLY_LIMIT).map_err(|error| error.to_string())? {
        Reply::Ok { value } => Ok(value),
        Reply::Error { message } => Err(message),
        Reply::Paired { credential } => {
            windows::save_credential(&credential).map_err(|error| error.to_string())?;
            Err("Pairing approved in jaal. Retry the command.".into())
        }
    }
}

#[cfg(not(windows))]
pub fn call(_: Request) -> Result<Value, String> {
    Err("The jaal agent pipe is available on Windows".into())
}

#[cfg(not(windows))]
pub fn call_with_id(request: Request, _: String) -> Result<Value, String> {
    call(request)
}

#[cfg(not(windows))]
pub fn call_as(request: Request, _: Option<&str>) -> Result<Value, String> {
    call(request)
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

pub fn serve_mcp(
    mut input: impl BufRead,
    mut output: impl Write,
    mut call: impl FnMut(Request, Option<&str>) -> Result<Value, String>,
) -> io::Result<()> {
    let tools = tools();
    let mut client: Option<String> = None;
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
                client = frame["params"]["clientInfo"]["name"]
                    .as_str()
                    .map(str::to_owned);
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
            Some("tools/list") => rpc_result(id, json!({"tools": tools})),
            Some("tools/call") => {
                let params = &frame["params"];
                let name = params["name"].as_str().unwrap_or_default();
                if !known_tool(name) {
                    rpc_error(id, -32602, "Unknown browser tool")
                } else {
                    let result = call(
                        Request::Tool {
                            name: name.to_owned(),
                            arguments: params["arguments"].clone(),
                        },
                        client.as_deref(),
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
    }

    #[test]
    fn mcp_exposes_the_shared_schema_and_dispatches_only_fixed_tools() {
        let input = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"Claude Code","version":"2"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":"schema","method":"tools/list"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"Runtime.evaluate","arguments":{}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"snapshot","arguments":{"tab":"t1","title":"Read fixture"}}}
"#;
        let mut output = Vec::new();
        let mut calls = Vec::new();
        serve_mcp(&input[..], &mut output, |request, client| {
            calls.push((request, client.map(str::to_owned)));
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
                Some("Claude Code".into()),
            )]
        );
        let mut output = output.as_slice();
        let initialized: Value = read_frame(&mut output, REPLY_LIMIT).unwrap();
        assert_eq!(initialized["result"]["serverInfo"]["name"], "jaal");
        let list: Value = read_frame(&mut output, REPLY_LIMIT).unwrap();
        assert_eq!(list["id"], "schema");
        assert_eq!(&list["result"]["tools"], tools());
        let rejected: Value = read_frame(&mut output, REPLY_LIMIT).unwrap();
        assert_eq!(rejected["error"]["code"], -32602);
        let pairing: Value = read_frame(&mut output, REPLY_LIMIT).unwrap();
        assert_eq!(pairing["result"]["isError"], true);
        assert_eq!(pairing["result"]["content"][0]["text"], "Pairing required");
        assert!(output.is_empty());
    }
}
