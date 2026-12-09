//! Pages put off from History with Later. They are tasks of their own
//! (`Task::kept`), so Later lists them, but Archive doesn't: they never
//! were tabs. One that is no longer waiting goes.

use super::{How, Library, NEVER, Page, Task};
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

    /// Builds before Saved was removed could save a page from History or a
    /// task from Archive. Those wait in Later, Indefinitely, so nothing the
    /// user saved is dropped or ages out.
    pub(super) fn saved_to_later(mut self) -> Self {
        let saved: Vec<Id> = self
            .tasks
            .iter()
            .filter(|task| task.saved_by_an_older_build && task.later.is_none())
            .map(|task| task.id)
            .collect();
        for id in saved {
            self.snooze(id, NEVER, "Indefinitely");
        }
        self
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
    fn what_an_older_build_saved_waits_in_later_indefinitely() {
        let dir = std::env::temp_dir().join(format!("jaal-saved-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp folder");
        let path = Library::path(&dir);
        let task = |id: u32, url: &str, saved: bool, kept: bool| {
            format!(
                r#"{{"id":{id},"title":"T{id}","named":"longest","space":1,
                "pages":[{{"url":"{url}","title":"T{id}"}}],"opened":30,"closed":30,
                "how":"closed","saved":{saved},"kept":{kept}}}"#
            )
        };
        let tasks = [
            task(1, URL, true, true),
            task(2, "https://saved.example/", true, false),
            task(3, "https://closed.example/", false, false),
        ];
        let text = format!(
            r#"{{"version":{},"next_id":4,"tasks":[{}]}}"#,
            super::super::VERSION,
            tasks.join(",")
        );
        std::fs::write(&path, text).expect("the old file");

        let library = Library::load(&path);
        library.save(&path).expect("the library saves");
        let saved_again = std::fs::read_to_string(&path).expect("the new file");
        std::fs::remove_dir_all(&dir).expect("the temp folder goes");

        let waiting: Vec<_> = library
            .waiting()
            .iter()
            .map(|task| {
                let later = task.later.as_ref().expect("waiting");
                (task.id, later.wake, later.label.as_str())
            })
            .collect();
        assert_eq!(
            waiting,
            [(1, NEVER, "Indefinitely"), (2, NEVER, "Indefinitely")]
        );
        assert_eq!(library.tasks.len(), 3);
        assert!(!saved_again.contains("\"saved\""));
    }
}
