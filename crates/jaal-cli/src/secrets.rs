//! Secrets an agent may use without seeing them. jaal holds each value in
//! memory for 30 minutes. The agent gets a name, and everything jaal sends
//! back to it goes through [`Answer`], which takes the values out.

use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc::SyncSender},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    Reply,
    scrub::{self, Needle, SHORTEST},
};

/// How long a value stays usable.
pub const LIFETIME: Duration = Duration::from_secs(30 * 60);
pub const PER_PAIRING: usize = 50;
pub const VALUE_LIMIT: usize = 64 * 1024;
/// Used values per pairing that jaal still takes out of replies after they
/// lapse. Past this the oldest is dropped.
const REMEMBERED: usize = 200;

/// A secret's value. It prints as `[secret]`, and its memory is cleared when
/// it is dropped.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretText(String);

impl SecretText {
    pub fn new(value: String) -> Self {
        Self(value)
    }

    /// The value itself, for the one call that fills or sends it.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[secret]")
    }
}

impl Drop for SecretText {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.fill(0);
        // Keeps the write above from being dropped as dead.
        std::hint::black_box(&bytes[..]);
    }
}

struct Secret {
    name: String,
    host: Option<String>,
    value: SecretText,
    needle: Needle,
    expires: Instant,
    /// A page or a server has had it, so replies may carry it.
    used: bool,
    /// Lapsed, cleared or replaced. It can't be used again.
    gone: bool,
}

/// Every pairing's secrets. Clones share one store, so an [`Answer`] made
/// before a secret was set still takes it out.
#[derive(Clone, Default)]
pub struct Secrets(Arc<Mutex<HashMap<String, Vec<Secret>>>>);

impl Secrets {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Vec<Secret>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps `value` under `name`, in place of an earlier one.
    pub fn set(
        &self,
        pairing: &str,
        name: &str,
        host: Option<&str>,
        value: SecretText,
        now: Instant,
    ) -> Result<(), &'static str> {
        valid_name(name)?;
        let host = host.map(valid_host).transpose()?;
        if value.0.len() > VALUE_LIMIT {
            return Err("A secret can be at most 64 KiB");
        }
        if value.0.chars().count() < SHORTEST {
            return Err("A secret needs at least 6 characters, or jaal can't hide it in replies");
        }
        self.expire(now);
        let mut all = self.lock();
        let kept = all.entry(pairing.to_owned()).or_default();
        retire(kept, |secret| secret.name == name);
        if kept.iter().filter(|secret| !secret.gone).count() >= PER_PAIRING {
            return Err("jaal already keeps 50 secrets here. Clear one first");
        }
        kept.push(Secret {
            name: name.to_owned(),
            host,
            needle: Needle::new(name, &value.0),
            value,
            expires: now + LIFETIME,
            used: false,
            gone: false,
        });
        Ok(())
    }

    /// Names, hosts and expiry times, never values.
    pub fn list(&self, pairing: &str, now: Instant) -> Value {
        let all = self.lock();
        let live = all.get(pairing).into_iter().flatten();
        live.filter(|secret| !secret.gone && now < secret.expires)
            .map(|secret| {
                let left = secret.expires.saturating_duration_since(now).as_secs();
                json!({"name":secret.name, "host":secret.host, "expires_in_secs":left})
            })
            .collect()
    }

    /// Drops one secret, or all of them, and returns how many.
    pub fn clear(&self, pairing: &str, name: Option<&str>) -> usize {
        self.lock().get_mut(pairing).map_or(0, |kept| {
            retire(kept, |secret| name.is_none_or(|name| secret.name == name))
        })
    }

    /// The value behind a handle, for a field on a page at `host`. A page
    /// that reads the field could send the value back in a form replies
    /// can't be cleaned of, so it fills only on the host it is bound to.
    /// From here on the value is taken out of replies even after it lapses.
    pub fn take_for_fill(
        &self,
        pairing: &str,
        name: &str,
        host: &str,
        now: Instant,
    ) -> Result<SecretText, &'static str> {
        self.take(pairing, name, now, |bound| match bound {
            Some(bound) if bound == host => Ok(()),
            Some(_) => Err(OTHER_HOST),
            None => Err(NO_FILL_HOST),
        })
    }

    /// The value behind a handle, for a request to `host`.
    pub fn take_for_fetch(
        &self,
        pairing: &str,
        name: &str,
        host: &str,
        now: Instant,
    ) -> Result<SecretText, &'static str> {
        self.take(pairing, name, now, |bound| match bound {
            Some(bound) if bound == host => Ok(()),
            Some(_) => Err(OTHER_HOST),
            None => Err("This secret has no host. Set it again with --host to use it in fetch"),
        })
    }

    fn take(
        &self,
        pairing: &str,
        name: &str,
        now: Instant,
        allowed: impl Fn(Option<&str>) -> Result<(), &'static str>,
    ) -> Result<SecretText, &'static str> {
        let mut all = self.lock();
        let secret = all
            .get_mut(pairing)
            .into_iter()
            .flatten()
            .find(|secret| secret.name == name && !secret.gone && now < secret.expires)
            .ok_or(UNKNOWN)?;
        allowed(secret.host.as_deref())?;
        secret.used = true;
        Ok(secret.value.clone())
    }

    /// Lets lapsed values go. Call it on a clock, so they don't wait in
    /// memory for the next request.
    pub fn expire(&self, now: Instant) {
        self.lock().retain(|_, kept| {
            retire(kept, |secret| now >= secret.expires);
            !kept.is_empty()
        });
    }

    /// Forgets a revoked pairing.
    pub fn forget(&self, pairing: &str) {
        self.lock().remove(pairing);
    }

    pub fn forget_all(&self) {
        self.lock().clear();
    }

    /// Takes the pairing's values out of `value`.
    pub fn scrub(&self, pairing: &str, value: &mut Value) {
        let all = self.lock();
        let needles: Vec<_> = all
            .get(pairing)
            .into_iter()
            .flatten()
            .map(|secret| &secret.needle)
            .collect();
        scrub::scrub(&needles, value);
    }
}

const OTHER_HOST: &str = "This secret is bound to another host";
const NO_FILL_HOST: &str = "This secret has no host. Ask the user to set it again with jaal secret set NAME --host SITE, where SITE is the page's host";

/// What an unknown, lapsed or cleared name gets.
pub const UNKNOWN: &str = "No secret has this name. Ask the user to run jaal secret set";

/// Ends the secrets `matches` picks and returns how many. One that never
/// left jaal is dropped; one that did stays to be taken out of replies.
fn retire(kept: &mut Vec<Secret>, matches: impl Fn(&Secret) -> bool) -> usize {
    let mut ended = 0;
    kept.retain_mut(|secret| {
        if secret.gone || !matches(secret) {
            return true;
        }
        ended += 1;
        secret.gone = true;
        secret.used
    });
    let extra = kept
        .iter()
        .filter(|secret| secret.gone)
        .count()
        .saturating_sub(REMEMBERED);
    for _ in 0..extra {
        if let Some(oldest) = kept.iter().position(|secret| secret.gone) {
            kept.remove(oldest);
        }
    }
    ended
}

pub fn valid_name(name: &str) -> Result<(), &'static str> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if name.is_empty()
        || name.len() > 64
        || name.starts_with(|c: char| c.is_ascii_digit())
        || !name.chars().all(plain)
    {
        return Err("A secret's name is up to 64 letters, digits and underscores");
    }
    Ok(())
}

/// One exact host name, in lower case.
pub fn valid_host(host: &str) -> Result<String, &'static str> {
    let label = |label: &str| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    };
    let letters = |host: &str| {
        let last = host.rsplit('.').next();
        last.is_some_and(|last| last.bytes().any(|c| c.is_ascii_alphabetic()))
    };
    if host.len() > 253 || !host.contains('.') || !host.split('.').all(label) || !letters(host) {
        return Err("Give --host one host name, such as api.example.com");
    }
    Ok(host.to_ascii_lowercase())
}

/// The way back to the caller. It takes the pairing's secrets out of
/// whatever jaal answers, so no caller of it can forget to.
pub struct Answer {
    reply: SyncSender<Reply>,
    secrets: Secrets,
    pairing: String,
}

impl Answer {
    pub fn new(reply: SyncSender<Reply>, secrets: Secrets, pairing: &str) -> Self {
        Self {
            reply,
            secrets,
            pairing: pairing.to_owned(),
        }
    }

    pub fn ok(self, mut value: Value) {
        self.secrets.scrub(&self.pairing, &mut value);
        let _ = self.reply.try_send(Reply::Ok { value });
    }

    /// Sends a PNG as it is. Text can't be found in pixels, and a random
    /// match would break the picture.
    pub fn image(self, png: Value) {
        let _ = self.reply.try_send(Reply::Ok { value: png });
    }

    pub fn error(self, message: impl Into<String>) {
        let mut message = Value::String(message.into());
        self.secrets.scrub(&self.pairing, &mut message);
        let message = message.as_str().unwrap_or_default().to_owned();
        let _ = self.reply.try_send(Reply::Error { message });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;

    use super::*;

    const VALUE: &str = "correct horse 9";

    fn text(value: &str) -> SecretText {
        SecretText::new(value.into())
    }

    const SITE: &str = "example.com";

    fn store(now: Instant) -> Secrets {
        let secrets = Secrets::default();
        secrets
            .set("pair", "KEY", Some(SITE), text(VALUE), now)
            .unwrap();
        secrets
    }

    fn scrubbed(secrets: &Secrets, pairing: &str) -> String {
        let mut value = json!(format!("it is {VALUE}"));
        secrets.scrub(pairing, &mut value);
        value.as_str().unwrap().to_owned()
    }

    #[test]
    fn a_value_never_prints() {
        let value = text(VALUE);
        assert_eq!(
            format!("{value:?} {:?}", Some(&value)),
            "[secret] Some([secret])"
        );
        let panicked = std::panic::catch_unwind(|| {
            panic!("a fixture failure: {:?}", text(VALUE));
        });
        let message = panicked.unwrap_err();
        let message = message.downcast_ref::<String>().unwrap();
        assert!(message.contains("[secret]") && !message.contains("horse"));
    }

    #[test]
    fn a_list_shows_names_hosts_and_expiry_only() {
        let now = Instant::now();
        let secrets = store(now);
        secrets
            .set(
                "pair",
                "API",
                Some("API.Example.com"),
                text("sk-12345678"),
                now,
            )
            .unwrap();
        let later = now + Duration::from_secs(60);
        assert_eq!(
            secrets.list("pair", later),
            json!([
                {"name":"KEY", "host":"example.com", "expires_in_secs":1740},
                {"name":"API", "host":"api.example.com", "expires_in_secs":1740},
            ])
        );
        assert_eq!(secrets.list("another", now), json!([]));
        assert_eq!(secrets.clear("pair", Some("KEY")), 1);
        assert_eq!(secrets.clear("pair", None), 1);
        assert_eq!(secrets.list("pair", now), json!([]));
    }

    #[test]
    fn a_secret_lapses_and_stays_hidden_once_used() {
        let now = Instant::now();
        let secrets = store(now);
        let fill = |secrets: &Secrets, now| secrets.take_for_fill("pair", "KEY", SITE, now);
        assert!(secrets.take_for_fill("another", "KEY", SITE, now).is_err());
        assert_eq!(fill(&secrets, now).unwrap().reveal(), VALUE);
        let late = now + LIFETIME;
        assert!(fill(&secrets, late).is_err());
        secrets.expire(late);
        assert_eq!(secrets.list("pair", now), json!([]));
        assert_eq!(scrubbed(&secrets, "pair"), "it is [secret KEY]");

        let unused = store(now);
        unused.expire(late);
        assert!(unused.lock().is_empty(), "the value is out of memory");

        secrets
            .set("pair", "KEY", None, text("another value"), late)
            .unwrap();
        assert_eq!(scrubbed(&secrets, "pair"), "it is [secret KEY]");
        secrets.forget("pair");
        assert!(secrets.lock().is_empty());
    }

    #[test]
    fn limits_and_names_are_checked() {
        let now = Instant::now();
        let secrets = Secrets::default();
        let set = |name: &str, host: Option<&str>, value: &str| {
            secrets.set("pair", name, host, text(value), now)
        };
        for name in ["", "1KEY", "MY KEY", "KEY]", &"K".repeat(65)] {
            assert!(set(name, None, VALUE).is_err(), "{name}");
        }
        for host in [
            "",
            "localhost",
            "https://a.example",
            "a.example/x",
            "*.a.example",
            "a.example:8443",
            "u@a.example",
            "a..example",
            "127.0.0.1",
        ] {
            assert!(set("KEY", Some(host), VALUE).is_err(), "{host}");
        }
        assert!(set("KEY", None, "short").is_err());
        assert!(set("KEY", None, &"x".repeat(VALUE_LIMIT + 1)).is_err());
        for index in 0..PER_PAIRING {
            set(&format!("K{index}"), None, VALUE).unwrap();
        }
        assert!(set("ONE_MORE", None, VALUE).is_err());
        assert!(set("K0", None, VALUE).is_ok(), "it replaces one");
    }

    #[test]
    fn a_secret_fills_only_on_its_own_host() {
        let now = Instant::now();
        let secrets = Secrets::default();
        secrets.set("pair", "FREE", None, text(VALUE), now).unwrap();
        let fill = |name, host| secrets.take_for_fill("pair", name, host, now);
        let refused = fill("FREE", SITE).unwrap_err();
        assert!(refused.contains("--host"), "{refused}");
        assert!(!refused.contains(VALUE));

        secrets
            .set("pair", "KEY", Some(SITE), text(VALUE), now)
            .unwrap();
        for host in [
            "evil.example",
            "www.example.com",
            "example.com.evil.example",
        ] {
            assert_eq!(fill("KEY", host).unwrap_err(), OTHER_HOST, "{host}");
        }
        assert_eq!(fill("KEY", SITE).unwrap().reveal(), VALUE);
    }

    #[test]
    fn a_request_gets_a_value_for_its_own_host_only() {
        let now = Instant::now();
        let secrets = store(now);
        let host = "api.example.com";
        secrets
            .set("pair", "API", Some("API.example.com"), text(VALUE), now)
            .unwrap();
        let take = |name: &str, host: &str, now| secrets.take_for_fetch("pair", name, host, now);
        assert_eq!(take("API", host, now).unwrap().reveal(), VALUE);
        assert!(take("API", "example.com", now).is_err());
        assert!(take("API", "api.example.com.evil.example", now).is_err());
        secrets.set("pair", "FREE", None, text(VALUE), now).unwrap();
        assert!(take("FREE", host, now).is_err(), "it has no host");
        assert!(take("API", host, now + LIFETIME).is_err());
        assert!(secrets.take_for_fetch("another", "API", host, now).is_err());
    }

    #[test]
    fn every_answer_is_scrubbed_even_for_a_later_secret() {
        let now = Instant::now();
        let secrets = Secrets::default();
        let (send, replies) = sync_channel(3);
        let answer = || Answer::new(send.clone(), secrets.clone(), "pair");
        let (ok, error, image) = (answer(), answer(), answer());
        secrets.set("pair", "KEY", None, text(VALUE), now).unwrap();
        ok.ok(json!({"text":[format!("it is {VALUE}")]}));
        error.error(format!("Could not use {VALUE}"));
        image.image(json!("iVBOR"));
        let sent: Vec<_> = replies
            .try_iter()
            .map(|reply| serde_json::to_string(&reply).unwrap())
            .collect();
        assert_eq!(sent.len(), 3);
        assert!(sent[0].contains("it is [secret KEY]"));
        assert!(sent[1].contains("Could not use [secret KEY]"));
        assert!(sent.iter().all(|reply| !reply.contains("horse")));
    }
}
