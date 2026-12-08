//! The Library's Rewind. Its page is docs/design/2026-12-08/a7b-rewind.md;
//! until that lands here, the section says what Rewind will do.

use gpui::AnyElement;

use super::{LibraryView, Section, row};

impl LibraryView {
    pub(super) fn render_rewind(&self) -> AnyElement {
        self.empty_list(row::empty(
            Section::Rewind.icon(),
            "Rewind is coming",
            "Search anything you’ve seen, and bring back the tabs you had open on any day. \
             It stays on this computer and is off until you turn it on.",
            None,
            &self.data.theme,
        ))
    }
}
