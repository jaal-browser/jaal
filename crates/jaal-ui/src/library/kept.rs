//! Pages kept from History with Save or Later. They are tasks of their own
//! (How::Kept), so Saved and Later list them, but Archive doesn't: they
//! never were tabs.

use super::{How, Library, Page, Task};
use crate::sidebar::Id;

impl Library {
    /// The task that keeps `url` from History, if there is one.
    pub fn kept(&self, url: &str) -> Option<&Task> {
        self.tasks.iter().rev().find(|task| {
            task.how == How::Kept && task.last_page().is_some_and(|page| page.url == url)
        })
    }

    /// Saves a page from History, or takes it out of Saved when it is
    /// there already. Returns whether the page is saved now.
    pub fn toggle_kept(&mut self, space: Id, page: Page, now: i64) -> bool {
        let Some(id) = self
            .kept(&page.url)
            .map(|task| task.id)
            .or_else(|| self.record(space, vec![page], now, now, How::Kept))
        else {
            return false;
        };
        let Some(task) = self.task_mut(id) else {
            return false;
        };
        task.saved = !task.saved;
        let (saved, waiting) = (task.saved, task.later.is_some());
        if !saved && !waiting {
            self.forget(id);
        }
        saved
    }

    /// Puts a page from History in Later until `wake`.
    pub fn keep_for_later(
        &mut self,
        space: Id,
        page: Page,
        now: i64,
        wake: i64,
        label: &str,
    ) -> Option<u32> {
        let id = match self.kept(&page.url) {
            Some(task) => task.id,
            None => self.record(space, vec![page], now, now, How::Kept)?,
        };
        self.snooze(id, wake, label)
    }

    /// Archive: the tabs that left the sidebar, newest first.
    pub fn archived(&self) -> Vec<&Task> {
        self.tasks
            .iter()
            .rev()
            .filter(|task| task.how != How::Kept)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://example.com/recipe";

    fn page() -> Page {
        Page {
            url: URL.into(),
            title: "A recipe".into(),
            front_secs: 0,
        }
    }

    #[test]
    fn a_page_saved_from_history_is_in_saved_and_not_in_archive() {
        let mut library = Library::default();
        library.record(1, vec![page()], 10, 20, How::Closed);

        assert!(library.toggle_kept(1, page(), 30));

        let kept = library.kept(URL).expect("the page is kept");
        assert!(kept.saved);
        assert_eq!(library.archived().len(), 1);
        assert_eq!(library.archived()[0].how, How::Closed);
    }

    #[test]
    fn saving_a_saved_page_again_lets_it_go() {
        let mut library = Library::default();
        library.toggle_kept(1, page(), 30);

        assert!(!library.toggle_kept(1, page(), 40));

        assert!(library.kept(URL).is_none());
        assert!(library.tasks.is_empty());
    }

    #[test]
    fn a_page_put_off_from_history_waits_in_later_and_stays_unsaved() {
        let mut library = Library::default();

        assert_eq!(
            library.keep_for_later(1, page(), 30, 3_600, "In an hour"),
            Some(1)
        );

        let waiting = library.waiting();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].how, How::Kept);
        assert!(!waiting[0].saved);
        assert!(library.archived().is_empty());
    }

    #[test]
    fn unsaving_a_page_that_waits_in_later_keeps_it_waiting() {
        let mut library = Library::default();
        library.keep_for_later(1, page(), 30, 3_600, "In an hour");
        library.toggle_kept(1, page(), 40);

        library.toggle_kept(1, page(), 50);

        assert_eq!(library.waiting().len(), 1);
    }
}
