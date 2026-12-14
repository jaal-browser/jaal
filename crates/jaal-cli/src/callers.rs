//! Who is calling. Every agent on a machine runs the same `jaal` command and
//! shares its pairing, so a conversation ID keeps their sessions apart.
//!
//! The ID and the names are what the caller says they are. They pick a list
//! of sessions and label it. The pairing is what grants access.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use crate::sessions::{Session, Sessions};

/// Conversation IDs longer than this are refused.
pub const ID_LIMIT: usize = 256;
/// Sessions one pairing may run at once, across its conversations.
const RUNNING: usize = 8;
/// Conversations remembered before the longest unused one is dropped.
const CONVERSATIONS: usize = 64;
/// A session whose client drives tabs ends after this long without a call.
pub const DRIVEN_IDLE: Duration = Duration::from_secs(10 * 60);
/// How long one with `repl` bindings does.
pub const REPL_IDLE: Duration = Duration::from_secs(30 * 60);

/// What a call says about where it comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    /// The agent's name, such as "Claude Code".
    pub agent: Option<String>,
    /// The agent's conversation, however it names one.
    pub conversation: Option<String>,
    /// What the conversation is about, for the user.
    pub session_title: Option<String>,
}

impl Origin {
    /// Reads the variables each coding agent sets in its shell.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Self {
        let set = |key: &str| var(key).filter(|value| !value.trim().is_empty());
        let agent = set("JAAL_AGENT").or_else(|| {
            [
                ("CLAUDECODE", "Claude Code"),
                ("CODEX_THREAD_ID", "Codex"),
                ("CURSOR_AGENT", "Cursor"),
            ]
            .into_iter()
            .find(|(key, _)| set(key).is_some())
            .map(|(_, name)| name.to_owned())
        });
        // An agent that starts another leaves its own ID in the child's
        // environment, so all of them together name the inner conversation.
        let ids: Vec<_> = [
            "T3CODE_THREAD_ID",
            "CLAUDE_CODE_SESSION_ID",
            "CODEX_THREAD_ID",
        ]
        .into_iter()
        .filter_map(set)
        .collect();
        Self {
            agent,
            conversation: set("JAAL_CONVERSATION")
                .or_else(|| (!ids.is_empty()).then(|| ids.join("+"))),
            session_title: set("JAAL_SESSION_TITLE"),
        }
    }
}

/// An MCP host's `clientInfo.name` as the user knows the agent.
pub fn host_name(name: &str) -> &str {
    match name {
        "claude-code" => "Claude Code",
        "codex-mcp-client" => "Codex",
        "cursor-vscode" => "Cursor",
        name => name,
    }
}

/// One conversation of one pairing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Caller {
    pub pairing: String,
    conversation: String,
}

impl Caller {
    /// An agent that gives no conversation ID shares one with every other
    /// process of the same name.
    pub fn new(pairing: &str, agent: Option<&str>, conversation: Option<&str>) -> Self {
        Self {
            pairing: pairing.to_owned(),
            conversation: match (conversation, agent) {
                (Some(id), _) => format!("id:{id}"),
                (None, agent) => format!("agent:{}", agent.unwrap_or_default()),
            },
        }
    }
}

/// What jaal knows about a conversation.
pub struct Conversation {
    /// Stable while jaal runs.
    pub id: u64,
    pub agent: Option<String>,
    pub title: Option<String>,
    pub sessions: Sessions,
    last_used: Instant,
}

#[derive(Default)]
pub struct Callers {
    map: HashMap<Caller, Conversation>,
    next: u64,
}

impl Callers {
    pub fn get(&self, caller: &Caller) -> Option<&Conversation> {
        self.map.get(caller)
    }

    pub fn sessions(&self, caller: &Caller) -> Option<&Sessions> {
        Some(&self.map.get(caller)?.sessions)
    }

    pub fn sessions_mut(&mut self, caller: &Caller) -> Option<&mut Sessions> {
        Some(&mut self.map.get_mut(caller)?.sessions)
    }

    /// Every conversation, newest first.
    pub fn list(&self) -> Vec<&Conversation> {
        let mut all: Vec<_> = self.map.values().collect();
        all.sort_by_key(|conversation| std::cmp::Reverse(conversation.id));
        all
    }

    /// Records a call. A name or title it leaves out keeps the last one.
    pub fn heard(
        &mut self,
        caller: &Caller,
        agent: Option<String>,
        title: Option<String>,
        now: Instant,
    ) {
        if !self.map.contains_key(caller) {
            self.make_room();
            self.next += 1;
        }
        let id = self.next;
        let entry = self
            .map
            .entry(caller.clone())
            .or_insert_with(|| Conversation {
                id,
                agent: None,
                title: None,
                sessions: Sessions::default(),
                last_used: now,
            });
        entry.agent = agent.or(entry.agent.take());
        entry.title = title.or(entry.title.take());
        entry.last_used = now;
    }

    fn make_room(&mut self) {
        if self.map.len() < CONVERSATIONS {
            return;
        }
        let oldest = self
            .map
            .iter()
            .filter(|(_, conversation)| conversation.sessions.active().is_none())
            .min_by_key(|(_, conversation)| conversation.last_used)
            .map(|(caller, _)| caller.clone());
        if let Some(oldest) = oldest {
            self.map.remove(&oldest);
        }
    }

    /// Whether the pairing may run one more session.
    pub fn has_room(&self, pairing: &str) -> Result<(), &'static str> {
        let running = self
            .map
            .iter()
            .filter(|(caller, _)| caller.pairing == pairing)
            .filter(|(_, conversation)| conversation.sessions.active().is_some())
            .count();
        if running >= RUNNING {
            return Err("Your agents already run 8 sessions. Stop one first");
        }
        Ok(())
    }

    /// The conversation whose running session is on `thread`.
    pub fn running_on(&self, thread: &str) -> Option<Caller> {
        self.map
            .iter()
            .find(|(_, conversation)| conversation.sessions.active_on(thread).is_some())
            .map(|(caller, _)| caller.clone())
    }

    /// Whether `thread` is the session whose tabs the caller drives now.
    pub fn drives(&self, caller: &Caller, thread: &str) -> bool {
        self.sessions(caller)
            .and_then(|sessions| sessions.active_on(thread))
            .is_some_and(|session| !session.delegated)
    }

    /// Conversations driving tabs that went quiet.
    pub fn idle(&self, now: Instant) -> Vec<Caller> {
        self.map
            .iter()
            .filter(|(_, conversation)| {
                let quiet = now.saturating_duration_since(conversation.last_used);
                conversation.sessions.active().is_some_and(|session| {
                    let limit = if session.scripted {
                        REPL_IDLE
                    } else {
                        DRIVEN_IDLE
                    };
                    !session.delegated && quiet >= limit
                })
            })
            .map(|(caller, _)| caller.clone())
            .collect()
    }

    /// Forgets a revoked pairing and returns what it was running.
    pub fn forget_pairing(&mut self, pairing: &str) -> Vec<Session> {
        let mut running = Vec::new();
        self.map.retain(|caller, conversation| {
            if caller.pairing != pairing {
                return true;
            }
            running.extend(conversation.sessions.end());
            false
        });
        running
    }

    /// Ends every running session and returns them.
    pub fn end_all(&mut self) -> Vec<Session> {
        self.map
            .values_mut()
            .filter_map(|conversation| conversation.sessions.end())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(
        pairs: &'static [(&'static str, &'static str)],
    ) -> impl Fn(&str) -> Option<String> + 'static {
        move |key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn the_agent_is_named_from_its_shell() {
        for (pairs, name) in [
            (&[("CLAUDECODE", "1")][..], Some("Claude Code")),
            (&[("CODEX_THREAD_ID", "t")], Some("Codex")),
            (&[("CURSOR_AGENT", "1")], Some("Cursor")),
            (&[("JAAL_AGENT", "Muse"), ("CLAUDECODE", "1")], Some("Muse")),
            (&[("CLAUDECODE", "")], None),
            (&[], None),
        ] {
            assert_eq!(Origin::from_env(env(pairs)).agent.as_deref(), name);
        }
    }

    #[test]
    fn each_agent_conversation_has_its_own_id() {
        let id = |pairs| Origin::from_env(env(pairs)).conversation;
        let claude = id(&[("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", "a")]);
        assert_eq!(claude.as_deref(), Some("a"));
        assert_ne!(
            claude,
            id(&[("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", "b")])
        );
        let nested = id(&[("CLAUDE_CODE_SESSION_ID", "a"), ("CODEX_THREAD_ID", "c")]);
        assert!(nested.is_some() && nested != claude, "Codex inside Claude");
        assert_eq!(id(&[("CURSOR_AGENT", "1")]), None);
        assert_eq!(
            id(&[("JAAL_CONVERSATION", "mine"), ("CODEX_THREAD_ID", "c")]),
            Some("mine".into())
        );
    }

    fn run(callers: &mut Callers, caller: &Caller, thread: &str, delegated: bool, now: Instant) {
        callers.heard(caller, None, None, now);
        callers.sessions_mut(caller).unwrap().begin(Session::new(
            thread.into(),
            thread.into(),
            delegated,
        ));
    }

    #[test]
    fn conversations_on_one_pairing_never_reach_each_others_sessions() {
        let now = Instant::now();
        let mut callers = Callers::default();
        let one = Caller::new("pair", Some("Claude Code"), Some("a"));
        let two = Caller::new("pair", Some("Claude Code"), Some("b"));
        let codex = Caller::new("pair", Some("Codex"), None);
        let other = Caller::new("another pairing", Some("Claude Code"), Some("a"));
        for (index, caller) in [&one, &two, &codex, &other].into_iter().enumerate() {
            run(&mut callers, caller, &format!("t{index}"), false, now);
        }
        for (index, caller) in [&one, &two, &codex, &other].into_iter().enumerate() {
            let sessions = callers.sessions(caller).unwrap();
            let seen: Vec<_> = sessions.list().map(|item| item.thread.clone()).collect();
            assert_eq!(seen, [format!("t{index}")]);
            assert_eq!(callers.running_on(&seen[0]).as_ref(), Some(caller));
        }
        assert_eq!(callers.forget_pairing("pair").len(), 3);
        assert!(callers.sessions(&one).is_none());
        assert!(callers.sessions(&other).unwrap().active().is_some());
    }

    #[test]
    fn a_title_stays_until_the_agent_gives_another() {
        let now = Instant::now();
        let mut callers = Callers::default();
        let caller = Caller::new("pair", None, Some("a"));
        let say = |callers: &mut Callers, title: Option<&str>| {
            callers.heard(&caller, Some("Codex".into()), title.map(str::to_owned), now);
            callers.get(&caller).unwrap().title.clone()
        };
        assert_eq!(say(&mut callers, None), None);
        assert_eq!(
            say(&mut callers, Some("Book flights")).as_deref(),
            Some("Book flights")
        );
        assert_eq!(say(&mut callers, None).as_deref(), Some("Book flights"));
        assert_eq!(
            say(&mut callers, Some("Pay rent")).as_deref(),
            Some("Pay rent")
        );
        assert_eq!(callers.list().len(), 1);
    }

    #[test]
    fn only_quiet_driven_sessions_go_idle() {
        let start = Instant::now();
        let mut callers = Callers::default();
        let driving = Caller::new("pair", None, Some("driving"));
        let busy = Caller::new("pair", None, Some("busy"));
        let task = Caller::new("pair", None, Some("task"));
        run(&mut callers, &driving, "t1", false, start);
        run(&mut callers, &busy, "t2", false, start);
        run(&mut callers, &task, "t3", true, start);
        let later = start + DRIVEN_IDLE;
        callers.heard(&busy, None, None, later);
        assert_eq!(callers.idle(later), [driving]);
    }

    #[test]
    fn a_session_with_bindings_waits_longer_and_only_its_caller_drives_it() {
        let start = Instant::now();
        let mut callers = Callers::default();
        let caller = Caller::new("pair", None, Some("scripts"));
        run(&mut callers, &caller, "t1", false, start);
        let sessions = callers.sessions_mut(&caller).unwrap();
        sessions.driven_mut().unwrap().scripted = true;
        assert!(callers.idle(start + DRIVEN_IDLE).is_empty());
        assert_eq!(
            callers.idle(start + REPL_IDLE),
            std::slice::from_ref(&caller)
        );

        assert!(callers.drives(&caller, "t1"));
        let other = Caller::new("pair", None, Some("other"));
        run(&mut callers, &other, "t2", true, start);
        assert!(!callers.drives(&other, "t1"));
        assert!(!callers.drives(&other, "t2"), "jaal's agent runs it");
        callers.sessions_mut(&caller).unwrap().end();
        assert!(!callers.drives(&caller, "t1"));
    }

    #[test]
    fn running_sessions_and_remembered_conversations_are_capped() {
        let start = Instant::now();
        let mut callers = Callers::default();
        let caller = |index: usize| Caller::new("pair", None, Some(&index.to_string()));
        for index in 0..RUNNING {
            assert!(callers.has_room("pair").is_ok());
            run(
                &mut callers,
                &caller(index),
                &index.to_string(),
                false,
                start,
            );
        }
        assert!(callers.has_room("pair").is_err());
        assert!(callers.has_room("another pairing").is_ok());
        for index in RUNNING..CONVERSATIONS * 2 {
            let now = start + Duration::from_secs(index as u64);
            callers.heard(&caller(index), None, None, now);
        }
        assert_eq!(callers.list().len(), CONVERSATIONS);
        assert!(callers.get(&caller(0)).is_some(), "it is running");
        assert!(callers.get(&caller(RUNNING)).is_none());
    }
}
