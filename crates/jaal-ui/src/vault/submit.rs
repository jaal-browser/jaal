//! The vault's own sign-in submit and A4's write approval (docs/ai.md
//! sections 5 and 6). A fill submits its form, and A4 holds that POST like
//! any site write. The user already approved the sign-in, so that one POST
//! may go through without a card, under narrow rules. Every other held
//! write on a filled tab shows no field values, and no log ever holds one.

use std::time::{Duration, Instant};

use jaal_engine::Tab;
use serde_json::{Value, json};

/// How long after a fill its form's POST may go through without a card.
const WINDOW: Duration = Duration::from_secs(10);

/// Shown in place of a field's value on a filled tab.
pub(crate) const MASK: &str = "••••••";

/// The submit a vault fill started.
#[derive(Clone, Debug)]
pub(crate) struct Submit {
    pub tab: Tab,
    /// The grant's origin, such as `https://github.com`.
    pub origin: String,
    /// The login the fill used.
    pub username: String,
    pub at: Instant,
}

impl Submit {
    /// Whether `approval`, the first write held on the tab since the fill,
    /// is that fill's own submit: sent to the grant's exact origin within
    /// the window, still carrying the filled username, and not a payment.
    ///
    /// jaal never learns the filled password, so it can't tell whether the
    /// page changed it. A page on the grant's origin can read the filled
    /// field anyway; the origin rule is what keeps it from leaving.
    pub fn covers(&self, approval: &Value, now: Instant) -> bool {
        let fields = fields(approval);
        now.saturating_duration_since(self.at) < WINDOW
            && approval.get("outcome").is_none()
            && approval["url"].as_str().and_then(super::origin).as_deref()
                == Some(self.origin.as_str())
            && fields.iter().any(|(_, value)| *value == self.username)
            && !fields.iter().any(|(name, _)| payment_field(name))
    }
}

fn fields(approval: &Value) -> Vec<(&str, &str)> {
    approval["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|field| Some((field["name"].as_str()?, field["value"].as_str()?)))
        .collect()
}

/// Card number, security code, expiry or IBAN: payment forms always ask.
fn payment_field(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("cc")
        || ["card", "cvc", "cvv", "csc", "expir", "iban", "security"]
            .iter()
            .any(|word| name.contains(word))
}

/// The URL without its query or fragment, where a GET form puts values.
fn without_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// Blanks every field value and the URL's query, whatever the field's type:
/// a page can copy a filled password into any field.
pub(crate) fn mask(approval: &mut Value) {
    if let Some(url) = approval["url"]
        .as_str()
        .map(|url| without_query(url).to_owned())
    {
        approval["url"] = json!(url);
    }
    for field in approval["fields"].as_array_mut().into_iter().flatten() {
        field["value"] = json!(MASK);
    }
}

/// An approval event for the UI log: the request and its field names,
/// never a value. One that's already over names its outcome.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn log_line(lease: &impl std::fmt::Debug, json: &str) -> String {
    let approval: Value = serde_json::from_str(json).unwrap_or_default();
    let names: Vec<&str> = fields(&approval)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let outcome = approval["outcome"]
        .as_str()
        .map(|outcome| format!(", outcome: {outcome}"))
        .unwrap_or_default();
    format!(
        "BrowserApproval {{ lease: {lease:?}, method: {}, url: {}, fields: {names:?}{outcome} }}",
        approval["method"],
        without_query(approval["url"].as_str().unwrap_or(""))
    )
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use jaal_engine::{Tab, sys::jaal_handle};
    use serde_json::{Value, json};

    use super::{MASK, Submit, log_line};
    use crate::vault::Vault;

    const SECRET: &str = "Zq9!vault-Secret#77";

    fn tab(slot: u32) -> Tab {
        Tab::from_raw(jaal_handle {
            slot,
            generation: 1,
        })
    }

    fn filled(at: Instant) -> Vault {
        let mut vault = Vault::open(None);
        vault.seals.seal(tab(1));
        vault.submit = Some(Submit {
            tab: tab(1),
            origin: "https://github.com".into(),
            username: "ada@example.com".into(),
            at,
        });
        vault
    }

    fn post(url: &str, fields: &[(&str, &str)]) -> Value {
        json!({
            "id": "request-1",
            "method": "POST",
            "url": url,
            "origin": "https://github.com",
            "fields": fields
                .iter()
                .map(|(name, value)| json!({"name": name, "value": value}))
                .collect::<Vec<_>>(),
        })
    }

    fn sign_in(url: &str) -> Value {
        post(url, &[("login", "ada@example.com"), ("password", SECRET)])
    }

    fn values(approval: &Value) -> Vec<&str> {
        approval["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|field| field["value"].as_str())
            .collect()
    }

    #[test]
    fn the_fills_own_submit_goes_through_once() {
        let at = Instant::now();
        let mut vault = filled(at);
        let mut first = sign_in("https://github.com/session");
        assert!(vault.held_write(tab(1), &mut first, at + Duration::from_secs(2)));
        let mut second = sign_in("https://github.com/session");
        assert!(!vault.held_write(tab(1), &mut second, at + Duration::from_secs(3)));
        assert_eq!(values(&second), [MASK, MASK]);
    }

    #[test]
    fn a_write_anywhere_but_the_grants_exact_origin_gets_a_card() {
        for url in [
            "https://evil.example/collect",
            "http://github.com/session",
            "https://gist.github.com/session",
            "https://github.com:8443/session",
        ] {
            let at = Instant::now();
            let mut vault = filled(at);
            let mut approval = sign_in(url);
            assert!(!vault.held_write(tab(1), &mut approval, at), "{url}");
            assert_eq!(values(&approval), [MASK, MASK], "{url}");
        }
    }

    #[test]
    fn a_changed_login_a_payment_or_a_late_submit_gets_a_card() {
        let at = Instant::now();
        let cases = [
            (
                post(
                    "https://github.com/session",
                    &[("login", "eve"), ("password", SECRET)],
                ),
                at,
            ),
            (
                post(
                    "https://github.com/session",
                    &[("login", "ada@example.com"), ("cardnumber", "4111")],
                ),
                at,
            ),
            (
                sign_in("https://github.com/session"),
                at + Duration::from_secs(11),
            ),
        ];
        for (mut approval, now) in cases {
            let mut vault = filled(at);
            assert!(!vault.held_write(tab(1), &mut approval, now));
        }
    }

    #[test]
    fn a_download_named_like_the_username_still_asks_and_shows_its_name() {
        let at = Instant::now();
        let mut vault = filled(at);
        let mut download = post(
            "https://github.com/report",
            &[("File", "ada@example.com"), ("From", "github.com")],
        );
        download["kind"] = json!("download");
        assert!(!vault.held_write(tab(1), &mut download, at));
        assert_eq!(values(&download), ["ada@example.com", "github.com"]);
        let mut own = sign_in("https://github.com/session");
        assert!(vault.held_write(tab(1), &mut own, at));
    }

    #[test]
    fn another_tabs_write_leaves_the_submit_for_its_own_tab() {
        let at = Instant::now();
        let mut vault = filled(at);
        let mut elsewhere = sign_in("https://github.com/session");
        assert!(!vault.held_write(tab(2), &mut elsewhere, at));
        assert_eq!(values(&elsewhere), ["ada@example.com", SECRET]);
        let mut own = sign_in("https://github.com/session");
        assert!(vault.held_write(tab(1), &mut own, at));
    }

    #[test]
    fn a_filled_tabs_card_hides_a_copied_secret_in_any_field_and_the_query() {
        let at = Instant::now();
        let mut vault = filled(at);
        vault.submit = None;
        let mut approval = post(
            &format!("https://github.com/notes?draft={SECRET}"),
            &[("comment", &format!("copied {SECRET} here"))],
        );
        assert!(!vault.held_write(tab(1), &mut approval, at));
        assert_eq!(values(&approval), [MASK]);
        assert_eq!(approval["url"], "https://github.com/notes");
    }

    #[test]
    fn masking_ends_when_the_tab_leaves_the_filled_document() {
        let at = Instant::now();
        let mut vault = filled(at);
        vault.submit = None;
        let mut on_filled = post("https://github.com/comment", &[("body", "hello")]);
        assert!(!vault.held_write(tab(1), &mut on_filled, at));
        assert_eq!(values(&on_filled), [MASK]);
        // The engine's VaultSeal event with active 0: a new document.
        vault.seals.unseal(tab(1));
        let mut later = post("https://github.com/comment?draft=1", &[("body", "hello")]);
        assert!(!vault.held_write(tab(1), &mut later, at + Duration::from_secs(1200)));
        assert_eq!(values(&later), ["hello"]);
        assert_eq!(later["url"], "https://github.com/comment?draft=1");
    }

    #[test]
    fn the_log_line_names_fields_but_holds_no_part_of_a_value() {
        let approval = post(
            &format!("https://github.com/session?next={SECRET}"),
            &[("login", "ada@example.com"), ("password", SECRET)],
        );
        let line = log_line(&"lease", &approval.to_string());
        assert!(
            line.contains("\"login\"") && line.contains("\"password\""),
            "{line}"
        );
        for start in 0..SECRET.len() {
            for end in start + 3..=SECRET.len() {
                assert!(!line.contains(&SECRET[start..end]), "{line}");
            }
        }
        assert!(!line.contains("ada@example.com"), "{line}");
    }
}
