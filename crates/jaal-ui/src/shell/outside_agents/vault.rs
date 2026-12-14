//! Which vault an outside agent signs in with: the Agent profile's, under
//! rules and grants that belong to one pairing.

use jaal_engine::{Tab, Window};

use super::*;
use crate::vault::AGENT_PROFILE;

fn home(pairing: &str) -> String {
    format!("{AGENT_PROFILE}:{pairing}")
}

impl Shell {
    /// The Agent window, once a paired agent has opened it.
    pub(in crate::shell) fn outside_window(&self) -> Option<Window> {
        self.outside_agents.window
    }

    /// The name of the outside agent behind `thread`.
    pub(in crate::shell) fn outside_agent_of(&self, thread: &str) -> Option<String> {
        let conversations = self.outside_agents.callers.list();
        conversations
            .into_iter()
            .find(|known| known.sessions.list().any(|item| item.thread == thread))
            .map(groups::agent)
    }

    /// The profile name and window for a tab an outside agent drives. The name
    /// carries the pairing's ID, never its token.
    pub(in crate::shell) fn outside_vault_home(&self, tab: Tab) -> Option<(String, Window)> {
        let (pairing, window) = self.outside_driver(tab)?;
        let client = self.outside_agents.connected.get(pairing);
        // Without its pairing the tab still never falls back to the user's
        // own vault.
        Some((home(client.map_or("", |client| &client.id)), window))
    }

    /// Ends the grants of the pairing with `id`.
    pub(super) fn end_outside_grants(&mut self, id: &str) {
        let profile = home(id);
        self.thread_browser
            .vault
            .end(None, |grants| grants.profile_ended(&profile));
    }
}
