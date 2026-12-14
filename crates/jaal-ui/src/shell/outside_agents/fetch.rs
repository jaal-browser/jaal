//! `fetch` in `jaal repl`: one HTTPS request that carries a secret to the
//! host it is bound to. The request leaves from here, so the value never
//! reaches jaal-ai or the agent, and [`Shell::browser_reply`] takes it out of
//! the answer.

use std::{io::Read as _, time::Duration};

use jaal_cli::secrets::SecretText;
use serde::Deserialize;
use serde_json::{Value, json};
use ureq::http;
use url::Url;

use super::*;

const TIME: Duration = Duration::from_secs(60);
/// A longer answer is refused. Cutting one could leave half a value.
const BODY: u64 = 256 * 1024;
const HEADERS: usize = 32;

const NO_SECRET: &str = "fetch needs a header with a secret bound to the address's host. \
     Use jaal secret set NAME --host HOST";
const FORBIDDEN: &[&str] = &[
    "connection",
    "content-length",
    "cookie",
    "expect",
    "host",
    "keep-alive",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    url: String,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    headers: Vec<(String, Vec<Part>)>,
    #[serde(default)]
    body: Option<String>,
}

/// A piece of a header's value.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Part {
    Text(String),
    Secret { secret: String },
}

struct Prepared {
    url: String,
    method: http::Method,
    headers: Vec<(http::HeaderName, SecretText)>,
    body: Option<String>,
}

/// Checks the call and puts the values in. `secret` finds one by its name
/// and the host it would go to.
fn prepare(
    call: Value,
    secret: impl Fn(&str, &str) -> Result<SecretText, &'static str>,
) -> Result<Prepared, &'static str> {
    let call: Call = serde_json::from_value(call)
        .map_err(|_| "Give fetch an address and {method, headers, body}")?;
    let url = Url::parse(&call.url).map_err(|_| "fetch needs a full https address")?;
    let host = url
        .host_str()
        .filter(|_| url.scheme() == "https" && url.port().is_none())
        .ok_or("fetch needs a full https address, on the usual port")?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Put a login in a header, never in the address");
    }
    let method = match call.method.as_deref().unwrap_or("GET") {
        "GET" => http::Method::GET,
        "HEAD" => http::Method::HEAD,
        "POST" => http::Method::POST,
        "PUT" => http::Method::PUT,
        "PATCH" => http::Method::PATCH,
        "DELETE" => http::Method::DELETE,
        _ => return Err("fetch takes GET, HEAD, POST, PUT, PATCH and DELETE"),
    };
    if call.body.is_some() && matches!(method, http::Method::GET | http::Method::HEAD) {
        return Err("A GET or HEAD request has no body");
    }
    if call.headers.len() > HEADERS {
        return Err("fetch takes at most 32 headers");
    }
    let mut carries = false;
    let mut headers = Vec::new();
    for (name, parts) in call.headers {
        let name = http::HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| "A header's name isn't valid")?;
        if FORBIDDEN.contains(&name.as_str()) || name.as_str().starts_with("proxy-") {
            return Err("fetch sets that header itself, and it sends no cookies");
        }
        let mut value = String::new();
        for part in parts {
            match part {
                Part::Text(text) => value.push_str(&text),
                Part::Secret { secret: name } => {
                    value.push_str(secret(&name, host)?.reveal());
                    carries = true;
                }
            }
        }
        let value = SecretText::new(value);
        if !value
            .reveal()
            .bytes()
            .all(|byte| (b' '..=b'~').contains(&byte))
        {
            return Err("A header's value must be one line of plain ASCII text");
        }
        headers.push((name, value));
    }
    if !carries {
        return Err(NO_SECRET);
    }
    Ok(Prepared {
        url: url.into(),
        method,
        headers,
        body: call.body,
    })
}

fn agent(https_only: bool) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(https_only)
        // A redirect would take the secret wherever the answer says.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_global(Some(TIME))
        .user_agent("jaal")
        .build()
        .into()
}

fn send(agent: &ureq::Agent, call: Prepared) -> Result<Value, String> {
    let mut request = http::Request::builder().method(call.method).uri(call.url);
    for (name, value) in &call.headers {
        let mut value = http::HeaderValue::from_str(value.reveal())
            .map_err(|_| "A header's value isn't valid")?;
        value.set_sensitive(true);
        request = request.header(name, value);
    }
    let failed = |error: ureq::Error| format!("The request failed: {error}");
    let response = match call.body {
        Some(body) => agent.run(request.body(body).map_err(|_| "The request isn't valid")?),
        None => agent.run(request.body(()).map_err(|_| "The request isn't valid")?),
    };
    let response = response.map_err(failed)?;
    let status = response.status().as_u16();
    let headers: serde_json::Map<String, Value> = response
        .headers()
        .iter()
        .filter(|(name, _)| !name.as_str().starts_with("set-cookie"))
        .map(|(name, value)| {
            let text = String::from_utf8_lossy(value.as_bytes());
            (name.as_str().to_owned(), json!(text))
        })
        .collect();
    let mut body = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(BODY + 1)
        .read_to_end(&mut body)
        .map_err(|error| format!("The answer broke off: {error}"))?;
    if body.len() as u64 > BODY {
        return Err("The answer is larger than 256 KiB".into());
    }
    // UTF-16 would carry the value with a NUL in every character, where
    // nothing looks for it.
    if body.contains(&0) {
        return Err("The answer isn't text".into());
    }
    let body = String::from_utf8_lossy(&body);
    Ok(json!({"status":status, "headers":headers, "body":body}))
}

impl Shell {
    /// Answers a script's `fetch`. Only an outside agent's `repl` has one.
    pub(in crate::shell) fn outside_fetch(&self, frame: Value, cx: &mut Context<Self>) {
        let result = self
            .outside_pairing_of(&frame)
            .ok_or("fetch works in jaal repl only")
            .and_then(|pairing| {
                if self.thread_browser.vault.locked {
                    return Err("The vault is locked. Ask the user to unlock it.");
                }
                let mut call = frame["call"].clone();
                if let Some(call) = call.as_object_mut() {
                    // The `fetch` word and the step the user sees.
                    call.remove("method");
                    call.remove("title");
                    if let Some(verb) = call.remove("verb") {
                        call.insert("method".into(), verb);
                    }
                }
                prepare(call, |name, host| {
                    let secrets = &self.outside_agents.secrets;
                    secrets.take_for_fetch(&pairing, name, host, Instant::now())
                })
            });
        let call = match result {
            Ok(call) => call,
            Err(error) => return self.browser_reply(&frame, Err(error.into())),
        };
        let (send_result, result) = oneshot::channel();
        std::thread::spawn(move || {
            let _ = send_result.send(send(&agent(true), call));
        });
        cx.spawn(async move |this, cx| {
            let result = result
                .await
                .unwrap_or_else(|_| Err("The request failed".into()));
            let _ = this.update(cx, |shell, _| shell.browser_reply(&frame, result));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead as _, BufReader, Write as _},
        net::TcpListener,
    };

    use super::*;

    const VALUE: &str = "sk-correct-horse";

    fn secret(name: &str, host: &str) -> Result<SecretText, &'static str> {
        if (name, host) == ("KEY", "api.example.com") {
            Ok(SecretText::new(VALUE.into()))
        } else {
            Err("not for this host")
        }
    }

    fn call(url: &str) -> Value {
        json!({"url":url, "headers":[["Authorization", ["Bearer ", {"secret":"KEY"}]]]})
    }

    #[test]
    fn a_secret_goes_to_its_own_host_over_https_only() {
        let sent = prepare(call("https://api.example.com/v1?x=1"), secret).unwrap();
        assert_eq!(sent.url, "https://api.example.com/v1?x=1");
        assert_eq!(sent.method, http::Method::GET);
        assert_eq!(sent.headers[0].1.reveal(), format!("Bearer {VALUE}"));

        for url in [
            "http://api.example.com/",
            "https://api.example.com:8443/",
            "https://api.example.com.evil.example/",
            "https://evil.example/?api.example.com",
            "https://api.example.com@evil.example/",
            "https://user:pass@api.example.com/",
            "https://example.com/",
            "api.example.com",
            "file:///C:/",
        ] {
            assert!(prepare(call(url), secret).is_err(), "{url}");
        }
    }

    #[test]
    fn a_secret_goes_in_a_header_only_and_every_call_needs_one() {
        let base = || call("https://api.example.com/");
        let with = |key: &str, value: Value| {
            let mut call = base();
            call[key] = value;
            prepare(call, secret).err()
        };
        assert_eq!(with("method", json!("POST")), None);
        assert_eq!(
            with("headers", json!([["X-Plain", ["a"]]])),
            Some(NO_SECRET)
        );
        assert_eq!(with("headers", json!([])), Some(NO_SECRET));
        for (key, value) in [
            ("url", json!({"secret":"KEY"})),
            ("body", json!({"secret":"KEY"})),
            ("body", json!("a GET has none")),
            ("method", json!("TRACE")),
            ("credentials", json!("include")),
            ("headers", json!([["Cookie", [{"secret":"KEY"}]]])),
            (
                "headers",
                json!([["Host", ["evil.example"]], ["A", [{"secret":"KEY"}]]]),
            ),
            (
                "headers",
                json!([["A", ["x\r\nHost: evil.example", {"secret":"KEY"}]]]),
            ),
            ("headers", json!([["A", [{"secret":"OTHER"}]]])),
        ] {
            assert!(with(key, value.clone()).is_some(), "{key} {value}");
        }
    }

    /// Answers one request on this computer and returns what it was sent.
    fn exchange(response: &'static str, call: Value) -> (String, Result<Value, String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = String::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            while !request.ends_with("\r\n\r\n") {
                reader.read_line(&mut request).unwrap();
            }
            stream.write_all(response.as_bytes()).unwrap();
            request
        });
        let mut call = prepare(call, secret).unwrap();
        call.url = format!("http://127.0.0.1:{port}/");
        let answer = send(&agent(false), call);
        (server.join().unwrap(), answer)
    }

    #[test]
    fn the_answer_comes_back_without_following_a_redirect_or_a_cookie() {
        let response = "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\n\
             Set-Cookie: a=b\r\nContent-Length: 2\r\nConnection: close\r\n\r\nno";
        let (request, answer) = exchange(response, call("https://api.example.com/"));
        let sent = format!("authorization: bearer {VALUE}");
        assert!(request.to_lowercase().contains(&sent), "{request}");
        assert!(!request.to_lowercase().contains("cookie"));
        let answer = answer.unwrap();
        assert_eq!(answer["status"], 302);
        assert_eq!(answer["headers"]["location"], "http://127.0.0.1:1/");
        assert_eq!(answer["headers"]["set-cookie"], Value::Null);
        assert_eq!(answer["body"], "no");
    }

    #[test]
    fn an_answer_that_could_hide_a_value_is_refused() {
        let wide = "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\ns\0k\0-\0";
        let (_, answer) = exchange(wide, call("https://api.example.com/"));
        assert_eq!(answer, Err("The answer isn't text".into()));
        let (_, answer) = exchange("not HTTP\r\n\r\n", call("https://api.example.com/"));
        assert!(!answer.unwrap_err().contains(VALUE));
    }

    #[test]
    fn plain_http_is_refused_by_the_agent_too() {
        let mut call = prepare(call("https://api.example.com/"), secret).unwrap();
        call.url = "http://127.0.0.1:9/".into();
        assert!(send(&agent(true), call).is_err());
    }
}
