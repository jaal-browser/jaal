//! Outside conversations as the sidebar groups them: one group per
//! conversation, with the agent's name, its title and the tabs it holds.

use jaal_cli::callers::Conversation;
use jaal_engine::Tab;

use super::*;

/// One conversation of an outside agent, such as one Claude Code window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::shell) struct OutsideGroup {
    /// Stable while jaal runs, for element IDs and fold state.
    pub id: u64,
    /// "Claude Code", or "jaal CLI" when the agent gave no name.
    pub agent: String,
    /// What the agent says the conversation is about. Plain text, one line.
    pub title: Option<String>,
    /// The conversation's threads, the running one first, then newest first.
    pub threads: Vec<String>,
    /// The thread that runs now.
    pub running: Option<String>,
    /// The tabs its running session holds. `browser_thread_tabs(thread)` has
    /// their titles, icons and states.
    pub tabs: Vec<Tab>,
}

pub(super) fn agent(conversation: &Conversation) -> String {
    // Every client reaches jaal through the jaal command, so its executable
    // never names the agent.
    let agent = conversation.agent.clone();
    agent.unwrap_or_else(|| "jaal CLI".into())
}

impl Shell {
    /// Every outside conversation that has a session, the newest first.
    pub(in crate::shell) fn outside_groups(&self) -> Vec<OutsideGroup> {
        let conversations = self.outside_agents.callers.list().into_iter();
        conversations
            .map(|conversation| self.outside_group(conversation))
            .filter(|group| !group.threads.is_empty())
            .collect()
    }

    fn outside_group(&self, conversation: &Conversation) -> OutsideGroup {
        let sessions = &conversation.sessions;
        let running = sessions.active().map(|session| session.thread.clone());
        let held = self.thread_browser.tabs.iter();
        let mut tabs: Vec<_> = held
            .filter(|(_, owned)| running.as_ref() == Some(&owned.thread))
            .map(|(tab, _)| *tab)
            .collect();
        tabs.sort_by_key(|tab| crate::shell::vault_ops::tab_key(*tab));
        OutsideGroup {
            id: conversation.id,
            agent: agent(conversation),
            title: conversation.title.clone(),
            threads: sessions.list().map(|item| item.thread.clone()).collect(),
            running,
            tabs,
        }
    }

    /// `jaal status`: the caller's own conversation and nobody else's.
    pub(super) fn outside_status(&self, caller: &Caller) -> serde_json::Value {
        let callers = &self.outside_agents.callers;
        let id = callers.get(caller).map(|conversation| conversation.id);
        let groups = self.outside_groups();
        let group = groups.iter().find(|group| Some(group.id) == id);
        let session = group.and_then(|group| {
            let thread = group.running.as_ref()?;
            let status = self.ai.transcript(thread).status;
            Some(json!({"id":thread, "status":status, "tabs":group.tabs.len()}))
        });
        let agent = callers.get(caller).map(agent);
        let title = callers.get(caller).and_then(|known| known.title.as_ref());
        json!({
            "profile":"Agent", "space":"Agents", "agent":agent, "title":title, "session":session,
        })
    }
}
