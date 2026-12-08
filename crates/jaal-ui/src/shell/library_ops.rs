//! The shell's side of the Library (library.rs, library_view.rs): what tabs
//! showed while open, the Journal entry a closed tab leaves, snoozing and
//! waking, tabs going to sleep after ARCHIVE_AFTER_SECS, the toast that
//! offers Undo, and the Library button at the left of the foot.

use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::*, px, svg};
use jaal_engine::{Placement, Tab};

use super::{RecentClose, Shell, TabClose};
use crate::downloads;
use crate::icons;
use crate::library::{self, How, Later, Library, Page};
use crate::library_view::{LibraryView, Section, Snapshot};
use crate::log;
use crate::motion;
use crate::sidebar::{Id, Node, Place};
use crate::theme::TypeScale;

/// How often snoozed tabs and sleepy tabs are looked at.
const TICK: Duration = Duration::from_secs(30);
const TOAST_FOR: Duration = Duration::from_millis(6500);

/// What a tab showed while it was open.
pub(super) struct Track {
    pub pages: Vec<Page>,
    /// Unix seconds.
    pub opened: i64,
    pub last_seen: i64,
    /// Since when its page has been in front, while it is the active tab.
    pub front_since: Option<Instant>,
}

/// Why a tab the shell closes is leaving.
#[derive(Debug, Clone)]
pub(super) enum Leaving {
    Snoozed { wake: i64, label: String },
    Archived,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reopen {
    Library,
    Wake,
    UndoClose,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToastAction {
    /// Opens the task again, out of Later.
    Undo(Id),
    /// Takes a task that keeps being snoozed out of Later.
    CloseIt(Id),
}

pub(super) struct Toast {
    pub text: String,
    pub action: Option<(&'static str, ToastAction)>,
    pub shown: Instant,
}

impl Shell {
    pub(super) fn load_library(
        dir: Option<&std::path::Path>,
    ) -> (Library, Option<std::path::PathBuf>) {
        let path = dir.map(Library::path);
        let library = path.as_deref().map(Library::load).unwrap_or_default();
        (library, path)
    }

    fn save_library(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = &self.library_path
            && let Err(error) = self.library.save(path)
        {
            log(&format!("ui: could not save the library: {error}"));
        }
        self.push_library(cx);
    }

    /// Starts the clock that wakes snoozed tabs and puts sleepy ones away.
    /// It also runs once at start, which catches up on what woke while jaal
    /// was closed.
    pub(super) fn start_library_clock(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                if this.update(cx, |this, cx| this.library_tick(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(TICK).await;
            }
        })
        .detach();
    }

    fn library_tick(&mut self, cx: &mut Context<Self>) {
        if self.restoring.is_some() {
            return;
        }
        let now = library::now();
        // Snoozed tabs whose time came, at the top of their space's Today.
        let woken = self.library.wake_due(now);
        for task in &woken {
            self.reopen(
                task.space,
                task.last_page().map(|page| page.url.clone()),
                Reopen::Wake,
                cx,
            );
        }
        if !woken.is_empty() {
            log(&format!("ui: {} snoozed tabs came back", woken.len()));
            self.save_library(cx);
        }
        // Today tabs no one looked at for a long while go to sleep, into
        // the Library. Not the tab in front, nor one playing sound.
        let sleepy: Vec<Tab> = self
            .tracks
            .iter()
            .filter(|(tab, track)| {
                self.settings
                    .archive
                    .seconds()
                    .is_some_and(|seconds| now - track.last_seen >= seconds)
                    && Some(**tab) != self.active
                    && matches!(self.places.get(tab), Some(Place::Today(_)))
                    && !self.row_for(**tab).is_some_and(|row| row.audible)
            })
            .map(|(tab, _)| *tab)
            .collect();
        if !sleepy.is_empty() {
            log(&format!("ui: {} tabs went to the library", sleepy.len()));
            self.archived_line += sleepy.len();
            for tab in sleepy {
                self.record_tab(tab, Some(Leaving::Archived), cx);
                self.close_tab_in_place(tab);
            }
            cx.notify();
        }
    }

    /// A tab's page or title changed.
    pub(super) fn track_page(&mut self, tab: Tab, url: &str, title: &str) {
        let now = library::now();
        let track = self.tracks.entry(tab).or_insert_with(|| Track {
            pages: Vec::new(),
            opened: now,
            last_seen: now,
            front_since: None,
        });
        if url.is_empty() {
            return;
        }
        match track.pages.last_mut() {
            Some(page) if page.url == url => page.title = title.to_string(),
            _ => {
                // The time the last page was in front so far stays with it.
                if let (Some(since), Some(page)) = (track.front_since, track.pages.last_mut()) {
                    page.front_secs += since.elapsed().as_secs();
                    track.front_since = Some(Instant::now());
                }
                track.pages.push(Page {
                    url: url.to_string(),
                    title: title.to_string(),
                    front_secs: 0,
                });
            }
        }
    }

    /// The tab in front changed from `from` to `to`.
    pub(super) fn track_front(&mut self, from: Option<Tab>, to: Tab) {
        let now = library::now();
        if let Some(track) = from.and_then(|tab| self.tracks.get_mut(&tab)) {
            if let (Some(since), Some(page)) = (track.front_since.take(), track.pages.last_mut()) {
                page.front_secs += since.elapsed().as_secs();
            }
            track.last_seen = now;
        }
        if let Some(track) = self.tracks.get_mut(&to) {
            track.front_since = Some(Instant::now());
            track.last_seen = now;
        }
        // A tab back from Later loses its mark once it has been looked at.
        self.woke.remove(&to);
        // Looking at a tab ends a look at the Library.
        if self.library_view.is_some() {
            self.pending_library_close = true;
        }
    }

    pub(super) fn remember_tab_close(&mut self, tab: Tab, request: Option<TabClose>) {
        match request {
            Some(TabClose::Close) => {
                if let Some(Place::Pinned(id)) = self.places.get(&tab)
                    && let Some(space) = self.layout.space_of_node(*id)
                    && let Some(pin) = self.layout.saved(*id)
                {
                    let url = self
                        .row_for(tab)
                        .filter(|row| !row.url.is_empty())
                        .map_or_else(|| pin.url.clone(), |row| row.url.clone());
                    self.recent_closes.push(RecentClose::Pin { space, url });
                }
            }
            // Close events that came from Chrome may have added a newer
            // native restore entry. Let Chrome handle those first.
            None if !self.recent_closes.is_empty() => self.recent_closes.push(RecentClose::Chrome),
            _ => {}
        }
    }

    pub(super) fn close_unloaded_pin(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(space) = self.layout.space_of_node(id) else {
            return;
        };
        let Some(Node::Item(pin)) = self.layout.take_node(id) else {
            return;
        };
        let page = Page {
            url: pin.url.clone(),
            title: pin.title,
            front_secs: 0,
        };
        let now = library::now();
        self.library
            .record(space, vec![page], now, now, How::Closed);
        self.recent_closes.push(RecentClose::Pin {
            space,
            url: pin.url,
        });
        self.save_library(cx);
        self.save_layout();
        cx.notify();
    }

    pub(super) fn reopen_closed_tab(&mut self, cx: &mut Context<Self>) {
        // The engine closes UI-requested pins without adding them to
        // Chromium's restore history. Keep them in the shortcut's order
        // with closes that Chrome did record.
        while matches!(self.recent_closes.last(), Some(RecentClose::Chrome)) {
            match self.engine.restore_closed_tab(self.engine_window) {
                Ok(()) => {
                    self.recent_closes.pop();
                    return;
                }
                Err(jaal_engine::Error::Cancelled) => {
                    self.recent_closes.pop();
                }
                Err(error) => {
                    log(&format!("ui: could not reopen a closed tab: {error}"));
                    return;
                }
            }
        }
        if let Some(RecentClose::Pin { space, url }) = self.recent_closes.last().cloned() {
            if self.reopen(space, Some(url), Reopen::UndoClose, cx) {
                self.recent_closes.pop();
            }
            return;
        }
        match self.engine.restore_closed_tab(self.engine_window) {
            Ok(()) => {}
            Err(jaal_engine::Error::Cancelled) => log("ui: no closed tab to reopen"),
            Err(error) => log(&format!("ui: could not reopen a closed tab: {error}")),
        }
    }

    /// The Journal keeps what a Today or pinned tab showed when it closed.
    /// Unloading keeps the pin, and closing the window saves its session.
    /// Snoozed and auto-archived tabs were recorded before closing.
    pub(super) fn journal_tab(&mut self, tab: Tab, skip: bool, cx: &mut Context<Self>) {
        self.woke.remove(&tab);
        if skip || self.closing {
            self.tracks.remove(&tab);
            return;
        }
        self.record_tab(tab, None, cx);
    }

    /// Writes `tab`'s task into the Journal now, before it closes.
    fn record_tab(&mut self, tab: Tab, leaving: Option<Leaving>, cx: &mut Context<Self>) {
        let Some(mut track) = self.tracks.remove(&tab) else {
            return;
        };
        let Some(space) = self
            .places
            .get(&tab)
            .and_then(|place| self.space_of(*place))
        else {
            return;
        };
        if let (Some(since), Some(page)) = (track.front_since.take(), track.pages.last_mut()) {
            page.front_secs += since.elapsed().as_secs();
        }
        let how = match &leaving {
            Some(Leaving::Snoozed { .. }) => How::Snoozed,
            Some(Leaving::Archived) => How::Archived,
            None => How::Closed,
        };
        let Some(id) = self
            .library
            .record(space, track.pages, track.opened, library::now(), how)
        else {
            return;
        };
        if let Some(Leaving::Snoozed { wake, label }) = leaving
            && let Some(count) = self.library.snooze(id, wake, &label)
        {
            log(&format!("ui: snoozed until {label}"));
            let again = count >= library::SNOOZES_BEFORE_CLOSE;
            let line = library::comes_back(&Later { wake, label, count });
            self.show_toast(
                if again {
                    format!("Snoozed {count} times. {line}")
                } else {
                    line
                },
                Some(if again {
                    ("Close it", ToastAction::CloseIt(id))
                } else {
                    ("Undo", ToastAction::Undo(id))
                }),
                cx,
            );
        }
        self.save_library(cx);
    }

    /// Snoozes an open tab: it goes into Later now and comes back at
    /// `wake`. The window keeps a tab, so snoozing the last one doesn't
    /// close it.
    pub(super) fn snooze_tab(
        &mut self,
        tab: Tab,
        wake: i64,
        label: String,
        cx: &mut Context<Self>,
    ) {
        self.record_tab(tab, Some(Leaving::Snoozed { wake, label }), cx);
        if self.strip.len() <= 1 {
            self.open_tab("about:blank", cx);
        }
        self.close_tab_in_place(tab);
    }

    /// Opens a page again in the space's Today. Tabs returning from Later
    /// always go to the top without taking the front.
    fn reopen(
        &mut self,
        space: Id,
        url: Option<String>,
        source: Reopen,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(url) = url else { return false };
        let space = if self.layout.space(space).is_some() {
            space
        } else {
            self.layout.active_space
        };
        let woke = source == Reopen::Wake;
        match self.engine.open_tab(self.engine_window, &url, !woke) {
            Ok(tab) => {
                self.places.insert(tab, Place::Today(space));
                if woke {
                    self.woke.insert(tab);
                }
                if woke || (source == Reopen::Library && self.settings.new_tabs_at_top) {
                    self.new_today.push(tab);
                }
            }
            Err(error) => {
                log(&format!("ui: could not open {url}: {error}"));
                return false;
            }
        }
        cx.notify();
        true
    }

    // What the Library asks for ---------------------------------------------

    pub fn open_task(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(task) = self.library.task_mut(id) else {
            return;
        };
        task.clear_later();
        let (space, url) = (task.space, task.last_page().map(|page| page.url.clone()));
        log(&format!("ui: library opened task {id}"));
        self.close_library(false, cx);
        self.reopen(space, url, Reopen::Library, cx);
        self.save_library(cx);
    }

    pub fn open_task_page(&mut self, id: Id, url: &str, cx: &mut Context<Self>) {
        let Some(task) = self.library.task(id) else {
            return;
        };
        let space = task.space;
        self.close_library(false, cx);
        self.reopen(space, Some(url.to_string()), Reopen::Library, cx);
    }

    /// A page from History, in a new tab in the current space.
    pub fn open_history_page(&mut self, url: &str, cx: &mut Context<Self>) {
        log("ui: library opened a history page");
        self.close_library(false, cx);
        let space = self.layout.active_space;
        self.reopen(space, Some(url.to_string()), Reopen::Library, cx);
    }

    pub fn snooze_task(&mut self, id: Id, wake: i64, label: &str, cx: &mut Context<Self>) {
        self.library.snooze(id, wake, label);
        self.save_library(cx);
    }

    pub fn toggle_task_saved(&mut self, id: Id, cx: &mut Context<Self>) {
        if let Some(task) = self.library.task_mut(id) {
            task.saved = !task.saved;
        }
        self.save_library(cx);
    }

    pub fn forget_task(&mut self, id: Id, cx: &mut Context<Self>) {
        if let Some(task) = self.library.forget(id) {
            self.show_toast(format!("Forgot {}", task.title), None, cx);
        }
        self.save_library(cx);
    }

    pub fn rename_task(&mut self, id: Id, title: &str, cx: &mut Context<Self>) {
        self.library.rename(id, title);
        self.save_library(cx);
    }

    // The Library's window ---------------------------------------------------

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            library: self.library.clone(),
            downloads: self.downloads.clone(),
            spaces: self
                .layout
                .spaces
                .iter()
                .map(|space| (space.id, space.name.clone()))
                .collect(),
            theme: self.theme.clone(),
            favicons: self.favicons.clone(),
            threads: self.ai.threads.clone(),
            history: self.history_visits.clone(),
        }
    }

    /// Sends the Library's window fresh records.
    pub(super) fn push_library(&mut self, cx: &mut Context<Self>) {
        let Some(library) = &self.library_view else {
            return;
        };
        let data = self.snapshot();
        let library = library.entity.clone();
        // The Library may be the view asking; update it after.
        cx.defer(move |cx| {
            library.update(cx, |view, cx| view.update_data(data, cx));
        });
    }

    pub(super) fn open_library(&mut self, section: Section, cx: &mut Context<Self>) {
        self.close_settings(false, cx);
        self.hide_thread(false, cx);
        self.finish_library_exit(cx);
        if let Some(library) = &self.library_view {
            if let Some((window, _)) = library.child {
                cx.defer(move |cx| {
                    let _ = window.update(cx, |view, window, cx| {
                        crate::activate(window);
                        view.show_section(section, cx);
                        view.focus_search(window, cx);
                    });
                });
            } else {
                let library = library.entity.clone();
                self.later_in_window(cx, move |_, window, cx| {
                    crate::activate(window);
                    library.update(cx, |view, cx| {
                        view.show_section(section, cx);
                        view.focus_search(window, cx);
                    });
                });
            }
            return;
        }
        self.close_command_bar(false, cx);
        self.close_downloads(cx);
        self.close_menu(cx);
        self.refresh_downloads(cx);
        // History lists Chrome's history from the composer's catalog; read
        // it again so today's visits are there.
        let _ = self.engine.refresh_composer(self.engine_window);
        let shell = cx.entity().downgrade();
        if self.shared_overlay || self.engine.is_mock() {
            self.later_in_window(cx, move |this, window, cx| {
                let data = this.snapshot();
                let library = cx.new(|cx| {
                    LibraryView::new(
                        shell,
                        this.engine,
                        this.engine_window,
                        data,
                        section,
                        window,
                        cx,
                    )
                });
                crate::activate(window);
                this.library_view = Some(super::Hosted::inline(library));
                this.archived_line = 0;
                log(&format!("ui: library opened ({section:?})"));
                cx.notify();
            });
            return;
        }
        let library = LibraryView::open(
            shell,
            self.engine,
            self.engine_window,
            self.snapshot(),
            section,
            self.page_placement,
            cx,
        )
        .and_then(|(child, view)| super::Hosted::attached(child, view, cx));
        match library {
            Some(opened) => {
                log(&format!("ui: library opened ({section:?})"));
                self.library_view = Some(opened);
                self.archived_line = 0;
            }
            None => log("ui: could not open the library"),
        }
        cx.notify();
    }

    /// Closes the Library. `refocus_page` hands the keyboard back to the
    /// page.
    pub fn close_library(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
        self.pending_library_close = false;
        let Some(library) = self.library_view.take() else {
            return;
        };
        log("ui: library closed");
        // It fades out over the page for motion::CLOSE, taking no more
        // actions, while the keyboard goes back to the page at once.
        self.finish_library_exit(cx);
        library.entity.update(cx, |view, cx| view.leave(cx));
        self.library_leaving = Some(library);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(motion::duration(motion::CLOSE.duration))
                .await;
            let _ = this.update(cx, |this, cx| this.finish_library_exit(cx));
        })
        .detach();
        if refocus_page {
            self.refocus_page(cx);
        }
        cx.notify();
    }

    /// Removes the Library that is fading out, if one is.
    fn finish_library_exit(&mut self, cx: &mut Context<Self>) {
        if let Some(library) = self.library_leaving.take() {
            library.close(self.engine, self.engine_window, cx);
            cx.notify();
        }
    }

    /// Keeps the Library over the page as the layout changes.
    pub(super) fn place_library(&mut self, placement: Placement) {
        self.page_placement = placement;
        if let Some((_, view)) = self
            .settings_view
            .as_ref()
            .and_then(|settings| settings.child)
        {
            let _ = self.engine.update_view(
                self.engine_window,
                view,
                jaal_engine::ViewOptions::opaque(placement),
            );
        }
        if let Some((_, view)) = self.thread_view.as_ref().and_then(|thread| thread.child) {
            let _ = self.engine.update_view(
                self.engine_window,
                view,
                jaal_engine::ViewOptions::opaque(placement),
            );
        }
        // The crash page covers the page the same way.
        if let Some((_, view)) = self.crash_view.as_ref().and_then(|page| page.child) {
            let _ = self.engine.update_view(
                self.engine_window,
                view,
                jaal_engine::ViewOptions::opaque(placement),
            );
        }
        if let Some((_, view)) = self.library_view.as_ref().and_then(|library| library.child) {
            let _ = self.engine.update_view(
                self.engine_window,
                view,
                jaal_engine::ViewOptions::opaque(placement),
            );
        }
    }

    // Toasts ------------------------------------------------------------------

    pub(super) fn show_toast(
        &mut self,
        text: String,
        action: Option<(&'static str, ToastAction)>,
        cx: &mut Context<Self>,
    ) {
        let shown = Instant::now();
        self.toast = Some(Toast {
            text,
            action,
            shown,
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_FOR).await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .toast
                    .as_ref()
                    .is_some_and(|toast| toast.shown == shown)
                {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn run_toast(&mut self, action: ToastAction, cx: &mut Context<Self>) {
        self.toast = None;
        match action {
            ToastAction::Undo(id) => self.open_task(id, cx),
            ToastAction::CloseIt(id) => {
                if let Some(task) = self.library.task_mut(id) {
                    task.later = None;
                }
                self.save_library(cx);
            }
        }
        cx.notify();
    }

    pub(super) fn render_toast(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let toast = self.toast.as_ref()?;
        let theme = &self.theme;
        Some(
            div()
                .mt(px(6.))
                .min_h(px(38.))
                .flex_none()
                .px(px(12.))
                .py(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(11.))
                .bg(if theme.dark { theme.raised } else { theme.ink })
                .text_color(if theme.dark { theme.ink } else { theme.raised })
                .caption()
                // min_w_0 lets a long line wrap inside the sidebar.
                .child(div().flex_1().min_w_0().child(toast.text.clone()))
                .children(toast.action.map(|(label, action)| {
                    div()
                        .id("toast-action")
                        .strong()
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| this.run_toast(action, cx)))
                }))
                .into_any_element(),
        )
    }

    /// "3 tabs went to the Library · Review", at the top of Today.
    pub(super) fn render_archived_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.archived_line == 0 {
            return None;
        }
        let theme = &self.theme;
        let count = self.archived_line;
        Some(
            div()
                .id("archived-line")
                .h(px(30.))
                .flex_none()
                .px(px(9.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(8.))
                .caption()
                .text_color(theme.ink_3)
                .hover(|style| style.bg(theme.fill_hover))
                .on_click(cx.listener(|this, _, _, cx| this.open_library(Section::Archive, cx)))
                .child(
                    svg()
                        .path(icons::LIBRARY)
                        .size(px(14.))
                        .text_color(theme.ink_3),
                )
                .child(div().flex_1().truncate().child(format!(
                    "{count} {} went to the Library",
                    if count == 1 { "tab" } else { "tabs" }
                )))
                .child(div().text_color(theme.accent_ink).child("Review"))
                .into_any_element(),
        )
    }

    /// The Library's button at the left of the foot, where Downloads was.
    /// While something downloads it takes the accent, with a bar under it.
    pub(super) fn render_library_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let open = self.library_view.is_some();
        let running = downloads::any_running(&self.downloads);
        let (received, total) = self
            .downloads
            .iter()
            .filter(|download| {
                download.state == jaal_engine::DownloadState::InProgress && download.total > 0.
            })
            .fold((0., 0.), |(received, total), download| {
                (received + download.received, total + download.total)
            });
        div()
            .id("library")
            .relative()
            .size(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .when(open, |button| button.bg(theme.fill))
            .hover(|style| style.bg(theme.fill_hover))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.library_view.is_some() {
                    this.close_library(true, cx);
                } else {
                    this.open_library(Section::History, cx);
                }
            }))
            .child(
                svg()
                    .path(icons::LIBRARY)
                    .size(px(16.))
                    .text_color(if running || open {
                        theme.accent_ink
                    } else {
                        theme.ink_2
                    }),
            )
            .when(running, |button| {
                let share = if total > 0. {
                    (received / total) as f32
                } else {
                    0.3
                };
                button.child(
                    div()
                        .absolute()
                        .bottom(px(2.))
                        .left(px(6.))
                        .w(px(16.))
                        .h(px(2.))
                        .rounded(px(1.))
                        .bg(theme.line)
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(share.clamp(0.05, 1.)))
                                .bg(theme.accent),
                        ),
                )
            })
    }

    /// While the Library is open, the address shows it.
    pub(super) fn render_library_address(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.library_view.as_ref()?;
        let theme = &self.theme;
        Some(
            div()
                .id("library-address")
                .h(px(32.))
                .flex_none()
                .px(px(9.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(9.))
                .bg(theme.fill)
                .text_size(px(12.5))
                .on_click(cx.listener(|this, _, _, cx| this.close_library(true, cx)))
                .child(
                    svg()
                        .path(icons::LIBRARY)
                        .size(px(15.))
                        .text_color(theme.ink_2),
                )
                .child(div().flex_1().text_color(theme.ink).child("Library"))
                .child(
                    div()
                        .px(px(5.))
                        .rounded(px(4.))
                        .bg(theme.fill)
                        .caption()
                        .text_color(theme.ink_3)
                        .child("Esc"),
                )
                .into_any_element(),
        )
    }

    /// The tab menu's snoozes, with when each ends at the right.
    pub(super) fn snooze_entries(&self, tab: Tab) -> Vec<crate::menu::Entry> {
        let choices = library::snooze_choices(library::now(), library::local_offset());
        let mut entries = Vec::new();
        for choice in choices {
            if choice.wake == library::NEVER {
                entries.push(crate::menu::Entry::Separator);
            }
            entries.push(
                crate::menu::Entry::item(
                    None,
                    choice.label.clone(),
                    crate::menu::Action::Snooze(tab, choice.wake, choice.label),
                )
                .with_shortcut(choice.when),
            );
        }
        entries
    }
}
