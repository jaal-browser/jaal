//! An outside agent's `act` batch that fills a secret by its handle. The
//! value joins the batch here, in the browser process, and never reaches
//! jaal-ai, the thread or the agent.

use jaal_cli::secrets::SecretText;

use super::*;

const LOCKED: &str = "The vault is locked. Ask the user to unlock it.";
const INSECURE: &str = "A secret fills only on an https page. Do not try another route.";

/// One part of the batch, in order.
pub(super) enum Step {
    /// Plain actions the engine takes together.
    Act(Vec<Value>),
    Fill {
        reference: String,
        value: SecretText,
    },
}

/// `{"secret":"NAME"}` where a fill's text would be.
fn handle(action: &Value) -> Option<&str> {
    action["text"]["secret"].as_str()
}

/// https, or a page this computer serves itself, as the engine's own rule.
fn secure(url: &str) -> bool {
    let Some(origin) = crate::vault::origin(url) else {
        return false;
    };
    let host = origin.split_once("://").map_or("", |(_, host)| host);
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    origin.starts_with("https://")
        || matches!(name, "localhost" | "127.0.0.1" | "::1")
        || name.ends_with(".localhost")
}

impl Shell {
    /// The steps of `frame`, or an error when it was answered here instead.
    pub(super) fn secret_steps_or_refuse(
        &mut self,
        tab: Tab,
        frame: &Value,
    ) -> Result<Option<Vec<Step>>, ()> {
        self.secret_steps(tab, frame)
            .map_err(|error| self.browser_reply(frame, Err(error.into())))
    }

    /// Takes the secrets of an outside run's pairing out of its answer. A
    /// screenshot goes as it is: the seal refuses one of a filled tab, and a
    /// random match would break any other.
    pub(super) fn hide_secrets_in_reply(&self, frame: &Value, response: &mut Value) {
        let Some(pairing) = self.outside_pairing_of(frame) else {
            return;
        };
        if frame["call"]["method"] == "screenshot" {
            return;
        }
        for part in ["value", "error"] {
            if let Some(part) = response.get_mut(part) {
                self.hide_outside_secrets(&pairing, part);
            }
        }
    }

    /// The pairing whose run sent `frame`, or None for a built-in thread.
    pub(in crate::shell) fn outside_pairing_of(&self, frame: &Value) -> Option<String> {
        let run = self.thread_browser.runs.get(frame["runId"].as_str()?)?;
        Some(run.outside.as_ref()?.pairing.clone())
    }

    pub(super) fn hide_secrets_in_receipt(
        &self,
        outside: Option<&Outside>,
        text: String,
    ) -> String {
        let Some(outside) = outside else { return text };
        let mut text = Value::String(text);
        self.hide_outside_secrets(&outside.pairing, &mut text);
        text.as_str().unwrap_or_default().to_owned()
    }

    /// The batch with its values, or None when it names no secret. The tab
    /// is sealed here, before anything types, so a later read can't win.
    fn secret_steps(&mut self, tab: Tab, frame: &Value) -> Result<Option<Vec<Step>>, &'static str> {
        let actions = frame["call"]["actions"].as_array();
        let actions = actions.map(Vec::as_slice).unwrap_or_default();
        if !actions.iter().any(|action| handle(action).is_some()) {
            return Ok(None);
        }
        let owned = self.thread_browser.tabs.get(&tab).ok_or(BLOCKED)?;
        let run = self.thread_browser.runs.get(&owned.run);
        let pairing = run
            .and_then(|run| run.outside.as_ref())
            .map(|outside| outside.pairing.clone())
            .ok_or(BLOCKED)?;
        let page = owned.page.as_ref().map(|(url, _)| url.clone());
        let page = page.filter(|url| secure(url)).ok_or(INSECURE)?;
        if self.thread_browser.vault.locked {
            return Err(LOCKED);
        }
        let mut steps = Vec::new();
        let mut fields = Vec::new();
        for action in actions {
            if let Some(name) = handle(action) {
                let reference = action["ref"].as_str().unwrap_or_default().to_owned();
                let value = self.outside_secret(&pairing, name)?;
                fields.push(reference.clone());
                steps.push(Step::Fill { reference, value });
            } else if let Some(Step::Act(batch)) = steps.last_mut() {
                batch.push(action.clone());
            } else {
                steps.push(Step::Act(vec![action.clone()]));
            }
        }
        let seals = &mut self.thread_browser.vault.seals;
        seals.seal_until_left(tab, &page, fields);
        Ok(Some(steps))
    }
}

/// Runs the batch and answers as one `act`, with one entry in `diffs` per
/// action that ran.
pub(super) async fn run(
    engine: jaal_engine::Engine,
    lease: BrowserLease,
    steps: Vec<Step>,
) -> Result<Value, Error> {
    let mut diffs = Vec::new();
    let mut last = json!({});
    for step in steps {
        last = match step {
            Step::Act(actions) => act(engine, lease, actions).await?,
            Step::Fill { reference, value } => fill(engine, lease, &reference, &value).await?,
        };
        if let Some(Value::Array(step)) = last.get_mut("diffs").map(Value::take) {
            diffs.extend(step);
        }
        if last.get("stopped").is_some() {
            break;
        }
    }
    last["diffs"] = diffs.into();
    Ok(last)
}

async fn fill(
    engine: jaal_engine::Engine,
    lease: BrowserLease,
    reference: &str,
    value: &SecretText,
) -> Result<Value, Error> {
    let (send, receive) = futures::channel::oneshot::channel();
    let sent = engine.vault_fill_value(lease, reference, value.reveal(), move |result| {
        let _ = send.send(result);
    });
    if sent == Err(Error::Unsupported) {
        // An engine before ABI 1.30. Its `act` refuses a password field with
        // "Use sign_in".
        let fill = json!({"type":"fill", "ref":reference, "text":value.reveal()});
        return act(engine, lease, vec![fill]).await;
    }
    sent?;
    let status = receive.await.unwrap_or(Err(Error::Cancelled))?;
    Ok(match status.as_str() {
        // The seal hides what changed, so there is no diff to report.
        "filled" => json!({"diffs":[{"upsert":[], "removed":[]}]}),
        stopped => json!({"diffs":[], "stopped":stopped}),
    })
}

async fn act(
    engine: jaal_engine::Engine,
    lease: BrowserLease,
    actions: Vec<Value>,
) -> Result<Value, Error> {
    let (send, receive) = futures::channel::oneshot::channel();
    engine.browser_act(lease, &Value::Array(actions), move |result| {
        let _ = send.send(result);
    })?;
    receive.await.unwrap_or(Err(Error::Cancelled))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_fill_on_https_and_this_computer_only() {
        for url in [
            "https://example.com/login",
            "http://localhost:3000/",
            "http://127.0.0.1:8080/a",
            "http://[::1]:9000/",
            "http://app.localhost/",
        ] {
            assert!(secure(url), "{url}");
        }
        for url in [
            "http://example.com/",
            "http://localhost.example.com/",
            "http://127.0.0.1.example.com/",
            "data:text/html,x",
            "",
        ] {
            assert!(!secure(url), "{url}");
        }
    }
}
