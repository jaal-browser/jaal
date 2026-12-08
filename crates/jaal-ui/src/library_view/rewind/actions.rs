//! Rewind's search, opening what it shows, Restore and Delete.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{Context, Focusable, RenderImage, prelude::*};

use super::model::{Visit, day_of};
use super::{CAPTURES_KEPT, DECODE_AHEAD, Popover, Restore};
use crate::library_view::LibraryView;
use crate::text_input::TextInput;

impl LibraryView {
    pub(in crate::library_view) fn rewind_search_changed(&mut self, cx: &mut Context<Self>) {
        let page = &mut self.rewind;
        page.query = self.query_text.clone();
        page.hit = 0;
        page.search_round += 1;
        if !page.searching() {
            page.hits = Rc::default();
            cx.notify();
            return;
        }
        let (source, typed, round) = (page.source.clone(), page.query.clone(), page.search_round);
        let found = cx
            .background_executor()
            .spawn(async move { source.search(&typed) });
        cx.spawn(async move |this, cx| {
            let hits = found.await;
            let _ = this.update(cx, |view, cx| {
                if view.rewind.search_round == round {
                    crate::log(&format!("ui: rewind search {} hits", hits.len()));
                    view.rewind.hits = Rc::new(hits);
                    view.rewind_show_hit(cx);
                }
            });
        })
        .detach();
    }

    /// Puts the playhead on the selected hit, on its day.
    pub(super) fn rewind_show_hit(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.rewind.hits.get(self.rewind.hit).map(|hit| hit.visit.started) else {
            cx.notify();
            return;
        };
        let day = day_of(at, self.rewind.offset);
        self.rewind_show_day(day, at, cx);
    }

    pub(super) fn rewind_clear_search(&mut self, cx: &mut Context<Self>) {
        self.query
            .update(cx, |input, cx| input.set_text(String::new(), cx));
        self.query_text.clear();
        let page = &mut self.rewind;
        page.query.clear();
        page.hits = Rc::default();
        page.hit = 0;
        page.refocus = true;
        cx.notify();
    }

    /// Up and Down: through the hits while searching, else the moment's
    /// rows, tabs then threads.
    pub(in crate::library_view) fn rewind_select(&mut self, step: isize, cx: &mut Context<Self>) {
        let page = &mut self.rewind;
        if page.searching() {
            if page.hits.is_empty() {
                return;
            }
            page.hit = (page.hit as isize + step).clamp(0, page.hits.len() as isize - 1) as usize;
            self.rewind_show_hit(cx);
            return;
        }
        let moment = page.moment();
        let rows = moment.tabs.len() + page.threads_shown(&moment).len();
        if rows == 0 {
            return;
        }
        let at = page.row.or(moment.front_row(&page.day)).map_or(-1, |row| row as isize);
        page.row = Some((at + step).clamp(0, rows as isize - 1) as usize);
        cx.notify();
    }

    /// Enter: jumps to the selected hit and ends the search, or opens the
    /// selected row.
    pub(in crate::library_view) fn rewind_enter(&mut self, cx: &mut Context<Self>) {
        let page = &self.rewind;
        if page.searching() {
            if page.hits.get(page.hit).is_some() {
                self.rewind_show_hit(cx);
                self.rewind_clear_search(cx);
            }
            return;
        }
        let moment = page.moment();
        let row = page.row.or(moment.front_row(&page.day));
        let threads = page.threads_shown(&moment);
        match row {
            Some(row) if row < moment.tabs.len() => {
                let url = moment.tabs[row].url.clone();
                self.call(cx, move |shell, cx| shell.open_history_page(&url, cx));
            }
            Some(row) => {
                if let Some(title) = threads.get(row - moment.tabs.len()) {
                    self.rewind_open_thread(title, cx);
                }
            }
            None => {}
        }
    }

    pub(super) fn rewind_open_thread(&mut self, title: &str, cx: &mut Context<Self>) {
        if let Some(id) = self
            .data
            .threads
            .iter()
            .find(|thread| thread.title == title)
            .map(|thread| thread.id.clone())
        {
            self.call(cx, move |shell, cx| shell.reopen_thread(&id, cx));
        }
    }

    /// Decodes the capture shown, and the visits on each side of it.
    pub(super) fn rewind_decode_near(&mut self, cx: &mut Context<Self>) {
        self.rewind.log_moment();
        let page = &self.rewind;
        let Some(shown) = page.shown_visit() else {
            return;
        };
        let visits = &page.day.visits;
        let at = visits.iter().position(|visit| visit.id == shown.id);
        let mut wanted = vec![shown];
        if let Some(at) = at {
            let from = at.saturating_sub(DECODE_AHEAD);
            let to = (at + DECODE_AHEAD + 1).min(visits.len());
            wanted.extend(visits[from..to].iter().filter(|visit| visit.id != visits[at].id).cloned());
        }
        for visit in wanted {
            self.rewind_decode(visit, cx);
        }
    }

    pub(super) fn rewind_decode(&mut self, visit: Visit, cx: &mut Context<Self>) {
        let page = &mut self.rewind;
        if page.capture(visit.id).is_some() || !page.decoding.insert(visit.id) {
            return;
        }
        let source = page.source.clone();
        let id = visit.id;
        let decoded = cx
            .background_executor()
            .spawn(async move { source.capture(&visit).and_then(|bytes| decode(&bytes)) });
        cx.spawn(async move |this, cx| {
            let image = decoded.await;
            let _ = this.update(cx, |view, cx| {
                let page = &mut view.rewind;
                page.decoding.remove(&id);
                page.captures.retain(|(each, _)| *each != id);
                page.captures.push((id, image));
                if page.captures.len() > CAPTURES_KEPT {
                    page.captures.remove(0);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::library_view) fn rewind_ask_restore(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let page = &self.rewind;
        if page.week || page.searching() || page.moment().tabs.is_empty() {
            return;
        }
        let name = page.folder_name();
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
        window.focus(&input.focus_handle(cx));
        let answers = cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, _, event, _, cx| match event {
                crate::text_input::TextInputEvent::Submit(name) => {
                    let name = name.clone();
                    this.rewind_restore(name, cx);
                }
                crate::text_input::TextInputEvent::Cancel => {
                    this.rewind.popover = None;
                    this.rewind.refocus = true;
                    cx.notify();
                }
                crate::text_input::TextInputEvent::Changed(_) => {}
            },
        );
        self.rewind.popover = Some(Popover::Restore {
            input,
            _answers: answers,
        });
        cx.notify();
    }

    pub(super) fn rewind_restore(&mut self, folder: String, cx: &mut Context<Self>) {
        let folder = if folder.trim().is_empty() {
            self.rewind.folder_name()
        } else {
            folder.trim().to_string()
        };
        let Some(restore) = self.rewind.restore_for(folder) else {
            return;
        };
        self.rewind.popover = None;
        log_restore(&restore);
        self.call(cx, move |shell, cx| shell.restore_rewind(restore, cx));
        cx.notify();
    }

    /// Deletes a span at once on screen; the shell's toast can undo it,
    /// and the store deletes it when the toast goes.
    pub(super) fn rewind_delete(&mut self, start: i64, end: i64, what: &'static str, cx: &mut Context<Self>) {
        let page = &mut self.rewind;
        page.popover = None;
        page.hidden.push((start, end));
        page.loaded = None;
        self.rewind_load(cx);
        self.call(cx, move |shell, cx| shell.delete_rewind_span(start, end, what, cx));
        cx.notify();
    }

    /// The shell's Undo: the span shows again.
    pub(crate) fn rewind_undelete(&mut self, start: i64, end: i64, cx: &mut Context<Self>) {
        self.rewind.hidden.retain(|span| *span != (start, end));
        self.rewind.loaded = None;
        self.rewind_load(cx);
    }
}

fn log_restore(restore: &Restore) {
    crate::log(&format!(
        "ui: rewind restore {} tabs into \"{}\"",
        restore.tabs.len(),
        restore.folder
    ));
}

/// A stored capture as GPUI draws it: straight-alpha BGRA.
fn decode(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let mut pixels = image::load_from_memory(bytes).ok()?.into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}
