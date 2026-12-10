//! Acting on a moment: Restore's confirmation, deleting a stretch or a
//! day, and asking the small model to name the day's stretches.

use gpui::{AppContext, Context};
use serde_json::{Value, json};

use super::super::LibraryView;
use super::day::{self, DAY_MS};
use super::{Popover, Refocus, Restore};
use crate::library;
use crate::text_input::{TextInput, TextInputEvent};

impl LibraryView {
    pub(super) fn request_names(&self, cx: &mut Context<Self>) {
        let Some(day) = self.rewind.day.as_ref().filter(|_| self.data.rewind.ai) else {
            return;
        };
        let stretches: Vec<Value> = day
            .stretches
            .iter()
            .filter(|stretch| !self.data.rewind.names.contains_key(&stretch.key))
            .map(|stretch| {
                let mut pages: Vec<Value> = Vec::new();
                for visit in &day.visits[stretch.visits.clone()] {
                    if pages.len() < 6 && !pages.iter().any(|page| page["title"] == visit.title) {
                        pages.push(json!({"title": visit.title, "site": day::host(&visit.url)}));
                    }
                }
                json!({"id": stretch.key, "pages": pages})
            })
            .collect();
        if !stretches.is_empty() {
            self.call(cx, move |shell, cx| {
                shell.name_rewind_stretches(stretches, cx)
            });
        }
    }

    pub(super) fn open_restore(&mut self, cx: &mut Context<Self>) {
        let Some(front) = self.front_visit() else {
            return;
        };
        let name = self
            .rewind
            .day
            .as_ref()
            .and_then(|day| {
                day.front(self.rewind.playhead)
                    .and_then(|i| day.stretch_of(i))
            })
            .map(|stretch| self.stretch_name(stretch).0)
            .unwrap_or_else(|| front.title.clone());
        let name = name.trim_matches(['\u{201c}', '\u{201d}']).to_string();
        let theme = &self.data.theme;
        let input = cx.new(|cx| {
            let mut input = TextInput::new(
                "Folder name",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            );
            input.set_text(name, cx);
            input.select_all_text(cx);
            input
        });
        let subscription = cx.subscribe(&input, |this, _, event, cx| match event {
            TextInputEvent::Submit(_) => this.restore(cx),
            TextInputEvent::Cancel => {
                this.rewind.popover = None;
                this.rewind.refocus = Some(Refocus::Page);
                cx.notify();
            }
            TextInputEvent::Changed(_) => {}
        });
        self.rewind.popover = Some(Popover::Restore {
            input,
            _subscription: subscription,
        });
        self.rewind.refocus = Some(Refocus::Restore);
        cx.notify();
    }

    pub(super) fn restore(&mut self, cx: &mut Context<Self>) {
        let Some(Popover::Restore { input, .. }) = self.rewind.popover.take() else {
            return;
        };
        let Some(front) = self.front_visit() else {
            return;
        };
        let tabs = self.moment_tabs();
        let name = input.read(cx).text().trim().to_string();
        let at = self.rewind.playhead / 1_000;
        let offset = self.rewind.offset;
        let restore = Restore {
            space: front.space,
            name: if name.is_empty() {
                front.title.clone()
            } else {
                name
            },
            tabs: tabs
                .iter()
                .map(|tab| (tab.url.clone(), tab.title.clone()))
                .collect(),
            front: tabs.iter().position(|tab| tab.id == front.id).unwrap_or(0),
            from: format!(
                "{}, {}",
                spoken_day(at, offset),
                library::clock_12(at, offset)
            ),
        };
        self.call(cx, move |shell, cx| shell.restore_rewind(restore, cx));
    }

    pub(super) fn delete_rewind(&mut self, stretch: bool, cx: &mut Context<Self>) {
        self.rewind.popover = None;
        let Some(day) = self.rewind.day.clone() else {
            return;
        };
        let (start, end, what) = if stretch {
            let Some(stretch) = day
                .front(self.rewind.playhead)
                .and_then(|front| day.stretch_of(front))
            else {
                return;
            };
            let name = self.stretch_name(stretch).0;
            // Ends after the stretch's last visit started, not when it
            // ended: a visit starting before that belongs to the next.
            let last = day.visits[stretch.visits.end - 1].start;
            (stretch.start, last + 1, format!("{name} from Rewind"))
        } else {
            let label = spoken_day(day.start / 1_000 + 1, self.rewind.offset);
            (
                day.start,
                day.start + DAY_MS,
                format!("{label} from Rewind"),
            )
        };
        self.call(cx, move |shell, cx| {
            shell.delete_rewind(start, end, what, cx)
        });
    }
}

/// "today", "yesterday", "Tuesday" or "Dec 1", to sit inside a sentence.
fn spoken_day(at: i64, offset: i64) -> String {
    match library::day_label(at, library::now(), offset).as_str() {
        "Today" => "today".into(),
        "Yesterday" => "yesterday".into(),
        other => other.into(),
    }
}
