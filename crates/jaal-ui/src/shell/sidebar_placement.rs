use super::*;

impl Shell {
    /// The space a tab's place is in. Favorites are in every space.
    pub(super) fn space_of(&self, place: Place) -> Option<Id> {
        match place {
            Place::Today(space) | Place::Thread { space, .. } => Some(space),
            Place::Pinned(id) => self.layout.space_of_node(id),
            Place::Favorite(_) => None,
        }
    }

    /// A space's Today tabs, with new tabs first while Chromium moves them.
    pub(super) fn today_tabs(&self, space: Id) -> Vec<Tab> {
        self.new_today
            .iter()
            .rev()
            .chain(
                self.strip
                    .iter()
                    .filter(|tab| !self.new_today.contains(tab)),
            )
            .copied()
            .filter(|tab| match self.places.get(tab) {
                Some(Place::Today(id)) => *id == space,
                Some(Place::Thread { space: id, .. }) => {
                    *id == space && !self.settings.ai.threads_on()
                }
                _ => false,
            })
            .collect()
    }

    /// A new tab: where the last session had it, where the sidebar asked for
    /// it, or in the active space's Today.
    pub(super) fn on_tab_inserted(
        &mut self,
        tab: Tab,
        index: Option<usize>,
        opener_lease: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let index = index.unwrap_or(self.strip.len()).min(self.strip.len());
        let launching = self.launch_tabs > 0;
        self.launch_tabs = self.launch_tabs.saturating_sub(1);
        let fresh = self.restoring.is_none() && !launching && !self.startup_pages;
        let opener = (fresh && !self.places.contains_key(&tab))
            .then(|| self.opener_place(tab, index, opener_lease, cx))
            .flatten();
        self.strip.insert(index, tab);
        let restored = self
            .restoring
            .as_ref()
            .and_then(|places| places.get(index).copied())
            .filter(|place| self.place_is_free(*place));
        let place = restored
            .or(opener)
            .unwrap_or(Place::Today(self.layout.active_space));
        if let std::collections::hash_map::Entry::Vacant(entry) = self.places.entry(tab) {
            entry.insert(place);
            // A tab from a link keeps the place Chrome gave it, under its
            // opener.
            if fresh && opener.is_none() && self.settings.new_tabs_at_top {
                self.new_today.push(tab);
            }
        }
        self.save_layout();
        self.schedule_tab_strip_sync(cx);
    }

    /// Whether a restored tab may take this place: its item or space still
    /// exists, and no other tab has it.
    pub(super) fn place_is_free(&self, place: Place) -> bool {
        match place {
            Place::Today(space) => self.layout.space(space).is_some(),
            Place::Thread { space, owner } => {
                self.layout.space(space).is_some()
                    && self.ai.threads.iter().any(|thread| {
                        thread.space == space && !thread.closed && thread.owner_key() == Some(owner)
                    })
            }
            Place::Pinned(id) | Place::Favorite(id) => {
                self.layout.saved(id).is_some() && self.tab_for(place).is_none()
            }
        }
    }
}
