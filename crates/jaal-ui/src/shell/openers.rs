//! Where a tab opened from another tab goes: right under the tab it came
//! from, after the tabs that tab opened before, as in Chrome and Arc. New
//! tabs the app opens (Ctrl+T, the address bar) still go to the top of
//! Today.
//!
//! The engine doesn't say which tab opened a tab, but Chrome's own placement
//! does: a tab opened from a link goes right after the active tab, past the
//! tabs the active tab already opened (TabStripModel's insertion index for
//! link transitions), while a tab the app asks for goes to the end. So a new
//! tab inserted there that the app didn't ask for came from the active tab.
//! Chrome puts a reopened closed tab back at its old index, so the app
//! counts the reopens it asks for. A link from another app, or a tab an
//! extension opens, goes to the end, so when the active tab's run ends the
//! strip, such a tab lands under it too, unless the active tab is blank.

use super::Shell;
use crate::log;
use crate::sidebar::Place;
use gpui::Context;
use jaal_engine::Tab;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Openers {
    /// Tabs the app asked for whose insert hasn't arrived.
    ours: HashSet<Tab>,
    /// Closed tabs the app asked Chrome to reopen whose insert hasn't
    /// arrived.
    reopens: usize,
    /// Tabs opened from links, by the tab they came from.
    opened_by: HashMap<Tab, Tab>,
}

impl Openers {
    pub(super) fn expect_restored_tab(&mut self) {
        self.reopens += 1;
    }
}

impl Shell {
    pub fn open_tab(&mut self, url: &str, cx: &mut Context<Self>) {
        if crate::settings::is_settings_url(url) {
            self.open_settings(crate::settings::Section::General, String::new(), cx);
            return;
        }
        self.close_settings(false, cx);
        if let Err(error) = self.open_own_tab(url, true) {
            log(&format!("ui: could not open {url}: {error}"));
        }
    }

    pub(super) fn open_typed_url(&mut self, url: &str, foreground: bool) {
        match self
            .engine
            .open_typed_tab(self.engine_window, url, foreground)
        {
            Ok(tab) => {
                self.openers.ours.insert(tab);
            }
            Err(jaal_engine::Error::Unsupported | jaal_engine::Error::NotInMock) => {
                let _ = self.open_own_tab(url, foreground);
            }
            Err(_) => {}
        }
    }

    /// Opens a tab for the app, not for a page.
    pub(super) fn open_own_tab(
        &mut self,
        url: &str,
        foreground: bool,
    ) -> Result<Tab, jaal_engine::Error> {
        let tab = self.engine.open_tab(self.engine_window, url, foreground)?;
        self.openers.ours.insert(tab);
        Ok(tab)
    }

    /// The place of the tab a new tab at `index` of the strip, not yet in it,
    /// was opened from, when it was opened from a Today tab or a thread's
    /// tab. Pinned tabs and favorites send their links to the top of Today.
    pub(super) fn opener_place(
        &mut self,
        tab: Tab,
        index: usize,
        lease: Option<u64>,
        cx: &mut Context<Self>,
    ) -> Option<Place> {
        if self.openers.ours.remove(&tab) {
            return None;
        }
        if self.openers.reopens > 0 {
            self.openers.reopens -= 1;
            return None;
        }
        if let Some(place) = self.adopt_agent_popup(tab, index, lease, cx) {
            return Some(place);
        }
        let active = self.active?;
        // A blank tab has no links, and the launch tab is blank and last,
        // where every tab from outside the app lands.
        if self
            .row_for(active)
            .is_none_or(|row| row.url.is_empty() || row.url == "about:blank")
        {
            return None;
        }
        let at = self.strip.iter().position(|other| *other == active)?;
        let earlier = self.strip[at + 1..]
            .iter()
            .take_while(|other| self.openers.opened_by.get(other) == Some(&active))
            .count();
        if !(at + 1..=at + 1 + earlier).contains(&index) {
            return None;
        }
        let place = match self.places.get(&active)? {
            place @ (Place::Today(_) | Place::Thread { .. }) => *place,
            Place::Pinned(_) | Place::Favorite(_) => return None,
        };
        self.openers.opened_by.insert(tab, active);
        log(&format!("ui: tab opened under its opener at {index}"));
        Some(place)
    }

    pub(super) fn forget_opener(&mut self, tab: Tab) {
        self.openers.ours.remove(&tab);
        self.openers
            .opened_by
            .retain(|child, opener| *child != tab && *opener != tab);
    }
}
