//! Pages put off from History with Later. They are tasks of their own
//! (`Task::kept`), so Later lists them, but Archive doesn't: they never
//! were tabs. One that is no longer waiting goes.

use super::{How, Library, Page, Task};
use crate::sidebar::Id;

impl Library {
    /// The task that keeps `url` from History, if there is one.
    pub fn kept(&self, url: &str) -> Option<&Task> {
        self.tasks
            .iter()
            .rev()
            .find(|task| task.kept && task.last_page().is_some_and(|page| page.url == url))
    }

    fn record_kept(&mut self, space: Id, page: Page, now: i64) -> Option<Id> {
        let id = self.record(space, vec![page], now, now, How::Closed)?;
        self.task_mut(id)?.kept = true;
        Some(id)
    }

    /// Forgets kept pages that no longer wait, such as one opened from
    /// Later. No section would show them.
    pub fn drop_loose_kept(&mut self) {
        self.tasks.retain(|task| !task.kept || task.later.is_some());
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
            None => self.record_kept(space, page, now)?,
        };
        self.snooze(id, wake, label)
    }

    /// Archive: the tabs that left the sidebar, newest first.
    pub fn archived(&self) -> Vec<&Task> {
        self.tasks.iter().rev().filter(|task| !task.kept).collect()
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
    fn a_page_put_off_from_history_waits_in_later_and_not_in_archive() {
        let mut library = Library::default();

        assert_eq!(
            library.keep_for_later(1, page(), 30, 3_600, "In an hour"),
            Some(1)
        );

        let waiting = library.waiting();
        assert_eq!(waiting.len(), 1);
        assert!(waiting[0].kept);
        assert!(library.archived().is_empty());
    }

    #[test]
    fn a_kept_page_opened_from_later_goes() {
        let mut library = Library::default();
        library.keep_for_later(1, page(), 30, 3_600, "In an hour");
        let id = library.kept(URL).expect("the page waits").id;

        library.task_mut(id).expect("the task").clear_later();
        library.drop_loose_kept();

        assert!(library.tasks.is_empty());
    }

    #[test]
    fn an_older_build_reads_a_library_with_kept_pages() {
        let mut library = Library::default();
        library.keep_for_later(1, page(), 30, 3_600, "In an hour");
        let text = serde_json::to_string(&library).expect("the library saves");

        let mut old: serde_json::Value = serde_json::from_str(&text).expect("it is JSON");
        let task = &mut old["tasks"][0];
        assert_eq!(task["how"], "closed");
        task.as_object_mut().expect("a task").remove("kept");
        let read: Library = serde_json::from_value(old).expect("it reads without the field");
        assert_eq!(read.tasks.len(), 1);
    }

    #[test]
    fn a_page_saved_from_history_by_an_older_build_goes() {
        let text = format!(
            r#"{{"version":1,"next_id":2,"tasks":[{{"id":1,"title":"A recipe","named":"longest",
            "space":1,"pages":[{{"url":"{URL}","title":"A recipe"}}],"opened":30,"closed":30,
            "how":"closed","saved":true,"kept":true}}]}}"#
        );
        let mut library: Library = serde_json::from_str(&text).expect("it reads the field");

        library.drop_loose_kept();

        assert!(library.tasks.is_empty());
    }
}
