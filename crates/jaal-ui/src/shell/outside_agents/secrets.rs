//! `jaal secret`: values an outside agent may fill but never sees.

use jaal_cli::secrets::Secrets;
use serde_json::Value;

use super::*;

/// Takes the pairing's secrets out of the text a request puts in a thread,
/// in case the agent was given a value some other way too.
pub(super) fn hide_in_request(secrets: &Secrets, pairing: &str, request: &mut Request) {
    let hide = |text: &mut String| {
        let mut value = Value::String(std::mem::take(text));
        secrets.scrub(pairing, &mut value);
        if let Value::String(clean) = value {
            *text = clean;
        }
    };
    match request {
        Request::Exec { task: text, .. }
        | Request::SessionSteer { text, .. }
        | Request::SessionQueue { text, .. } => hide(text),
        Request::Repl {
            title: Some(title), ..
        } => hide(title),
        Request::Tool { arguments, .. } => {
            if let Some(title) = arguments.get_mut("title") {
                secrets.scrub(pairing, title);
            }
        }
        _ => {}
    }
}

impl Shell {
    pub(super) fn outside_secret_request(&self, caller: &Caller, request: Request, reply: Answer) {
        let secrets = &self.outside_agents.secrets;
        let pairing = &caller.pairing;
        let now = Instant::now();
        match request {
            Request::SecretSet { name, host, value } => {
                match secrets.set(pairing, &name, host.as_deref(), value, now) {
                    Ok(()) => reply.ok(json!({"status":"kept", "name":name})),
                    Err(error) => reply.error(error),
                }
            }
            Request::SecretList {} => reply.ok(secrets.list(pairing, now)),
            Request::SecretClear { name } => {
                let cleared = secrets.clear(pairing, name.as_deref());
                reply.ok(json!({"status":"cleared", "count":cleared}));
            }
            _ => reply.error("Unknown outside request"),
        }
    }

    /// Takes the secrets of the pairing behind `run` out of `value`. A
    /// built-in thread has none.
    pub(in crate::shell) fn hide_outside_secrets(&self, pairing: &str, value: &mut Value) {
        self.outside_agents.secrets.scrub(pairing, value);
    }

    /// The value behind a handle, for one field on a page at `host`.
    pub(in crate::shell) fn outside_secret(
        &self,
        pairing: &str,
        name: &str,
        host: &str,
    ) -> Result<jaal_cli::secrets::SecretText, &'static str> {
        let secrets = &self.outside_agents.secrets;
        secrets.take_for_fill(pairing, name, host, Instant::now())
    }
}
