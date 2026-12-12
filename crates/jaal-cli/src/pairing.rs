use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use crate::Request;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Access {
    Read,
    ReadAndAct,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Authorization {
    PairingRequired,
    TaskApprovalRequired,
    UnknownTool,
    Allowed,
}

/// The UI owns this state for one authenticated client. Pipe and session names
/// are routing information and never produce a grant.
#[derive(Default)]
pub struct Pairing {
    grant: Option<Grant>,
    requests: HashSet<String>,
}

struct Grant {
    access: Access,
    idle_lifetime: Duration,
    expires: Instant,
}

impl Pairing {
    pub fn is_active(&self, now: Instant) -> bool {
        self.grant.as_ref().is_some_and(|grant| now < grant.expires)
    }

    pub fn approve(&mut self, now: Instant, access: Access, idle_lifetime: Duration) {
        self.restore(now, access, idle_lifetime, idle_lifetime);
    }

    pub fn restore(
        &mut self,
        now: Instant,
        access: Access,
        idle_lifetime: Duration,
        remaining: Duration,
    ) {
        self.requests.clear();
        self.grant = Some(Grant {
            access,
            idle_lifetime,
            expires: now + remaining,
        });
    }

    pub fn revoke(&mut self) {
        self.grant = None;
        self.requests.clear();
    }

    pub fn reserve_request(&mut self, id: String, request: &Request) -> bool {
        matches!(
            request,
            Request::Status {}
                | Request::SessionList {}
                | Request::SessionInspect { .. }
                | Request::SecretList {}
        ) || self.requests.insert(id)
    }

    pub fn authorize(&mut self, now: Instant, request: &Request) -> Authorization {
        if !self.is_active(now) {
            self.revoke();
            return Authorization::PairingRequired;
        }
        let Some(grant) = self.grant.as_mut() else {
            return Authorization::PairingRequired;
        };
        if let Request::Tool { name, .. } = request
            && !crate::known_tool(name)
        {
            return Authorization::UnknownTool;
        }
        if grant.access == Access::Read && !read_only(request) {
            return Authorization::TaskApprovalRequired;
        }
        grant.expires = now + grant.idle_lifetime;
        Authorization::Allowed
    }
}

fn read_only(request: &Request) -> bool {
    match request {
        Request::Status {}
        | Request::SessionList {}
        | Request::SessionInspect { .. }
        | Request::SessionStop { .. }
        | Request::SessionArchive { .. }
        | Request::MemorySearch { .. }
        | Request::MemoryRead { .. }
        | Request::HistorySearch { .. }
        | Request::HistoryRead { .. }
        | Request::SecretList {}
        | Request::SecretClear { .. } => true,
        Request::Tool { name, arguments } => {
            let Some(args) = arguments.as_object() else {
                return false;
            };
            match name.as_str() {
                "tabs" => args.get("attach").is_none(),
                "open" | "snapshot" | "read" | "find" | "screenshot" => true,
                _ => false,
            }
        }
        // Steering or delegating can cause the built-in agent to act.
        Request::SessionSteer { .. }
        | Request::SessionQueue { .. }
        | Request::Exec { .. }
        | Request::Repl { .. }
        | Request::SecretSet { .. } => false,
    }
}

/// An agent's own name, such as an MCP host's `clientInfo.name`, as one short
/// line for a thread title. Anything but letters, digits and plain
/// punctuation, such as a bidi override, becomes a space.
pub fn agent_name(name: Option<&str>) -> Option<String> {
    let words: Vec<_> = name?
        .split(|c: char| !(c.is_alphanumeric() || "-_.()/+:'".contains(c)))
        .filter(|word| !word.is_empty())
        .collect();
    let name: String = words.join(" ").chars().take(40).collect();
    let name = name.trim_end().to_owned();
    (!name.is_empty()).then_some(name)
}

/// A session title an agent gave, as one plain line. Characters that could
/// reorder or hide text in the sidebar become spaces.
pub fn session_title(title: Option<&str>) -> Option<String> {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
    };
    let words: Vec<_> = title?
        .split(|c: char| c.is_whitespace() || hidden(c))
        .filter(|word| !word.is_empty())
        .collect();
    let title: String = words.join(" ").chars().take(80).collect();
    let title = title.trim_end().to_owned();
    (!title.is_empty()).then_some(title)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn agent_names_are_one_short_plain_line() {
        assert_eq!(agent_name(Some("Claude Code")), Some("Claude Code".into()));
        assert_eq!(
            agent_name(Some(" Codex\n\u{202e}cli\t")),
            Some("Codex cli".into())
        );
        assert_eq!(agent_name(Some(&"x".repeat(90))), Some("x".repeat(40)));
        assert_eq!(agent_name(Some(" \n\u{200b} ")), None);
        assert_eq!(agent_name(None), None);
    }

    #[test]
    fn session_titles_are_one_plain_line() {
        let title = |text: &str| session_title(Some(text));
        assert_eq!(title("Pay rent, 3 of 4?"), Some("Pay rent, 3 of 4?".into()));
        assert_eq!(
            title("Book\n\u{202e}a\u{200b}flight "),
            Some("Book a flight".into())
        );
        assert_eq!(title(&"é".repeat(200)), Some("é".repeat(80)));
        assert_eq!(title("\u{2066}\n"), None);
        assert_eq!(session_title(None), None);
    }

    #[test]
    fn consent_expires_and_revocation_invalidates_existing_sessions() {
        let now = Instant::now();
        let idle = Duration::from_secs(10);
        let mut pairing = Pairing::default();
        let act = Request::Tool {
            name: "act".into(),
            arguments: json!({"tab":"t1"}),
        };
        assert_eq!(
            pairing.authorize(now, &Request::Status {}),
            Authorization::PairingRequired
        );
        pairing.approve(now, Access::Read, idle);
        assert_eq!(
            pairing.authorize(now, &Request::Status {}),
            Authorization::Allowed
        );
        assert_eq!(
            pairing.authorize(now + idle / 2, &act),
            Authorization::TaskApprovalRequired
        );
        assert_eq!(
            pairing.authorize(now + idle, &act),
            Authorization::PairingRequired
        );
        pairing.approve(now + idle, Access::ReadAndAct, idle);
        assert_eq!(pairing.authorize(now + idle, &act), Authorization::Allowed);
        assert!(pairing.reserve_request("a".into(), &act));
        assert!(!pairing.reserve_request("a".into(), &act));
        pairing.revoke();
        assert_eq!(
            pairing.authorize(now + idle, &act),
            Authorization::PairingRequired
        );
    }
}
