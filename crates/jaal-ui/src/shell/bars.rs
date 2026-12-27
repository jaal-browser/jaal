use gpui::{AppContext, Context};
use jaal_engine::Tab;
use std::rc::Rc;

use super::{LayoutMode, Shell, Shortcut};
use crate::bar_model::{
    self, ActiveTab, CommandState, OpenTab, Resume, Run, ThreadRow, ThreadState,
};
use crate::command_bar::{BarContext, BarMode, CommandBar, fit::Fit};
use crate::composer::{Entry, Source};
use crate::{find_bar::FindBar, log, overlay::Hosted, sidebar::Place};

/// How long words typed into a closed bar wait for it to open again.
const KEEP_TYPED: std::time::Duration = std::time::Duration::from_secs(30);

/// Readies the window's bar: Chrome's composer catalog, and its address-bar
/// providers. The first suggestion query builds the providers, and with them
/// the history index that matches words inside visited addresses and titles.
/// That index loads from the history database in the background, so the
/// first query of a session finished without those matches and nothing asked
/// again. Building it as the window opens, with nothing typed and so nothing
/// sent to the search engine, starts that load when Chrome's own omnibox
/// does. A private window has no history to load and skips it.
pub(super) fn prepare(
    engine: jaal_engine::Engine,
    window: jaal_engine::Window,
) -> Result<(), jaal_engine::Error> {
    let composer = engine.refresh_composer(window);
    if !matches!(composer, Err(jaal_engine::Error::Denied))
        && engine.suggest(window, "", 0, true).is_ok()
    {
        let _ = engine.stop_suggesting(window);
    }
    composer
}

impl Shell {
    fn ask_available(&self) -> bool {
        self.settings.ai.threads_on() && self.ai.available()
    }

    pub(super) fn ask_menu_entry(&self, tab: Tab) -> Option<crate::menu::Entry> {
        (self.ask_available()
            && self
                .row_for(tab)
                .is_some_and(|row| crate::ai::is_web_page(&row.url)))
        .then(|| {
            crate::menu::Entry::item(
                Some(crate::icons::SPARKLE),
                "Ask about this page",
                crate::menu::Action::AskAboutTab(tab),
            )
        })
    }

    pub(super) fn edit_address(&mut self, cx: &mut Context<Self>) {
        self.open_command_bar(BarMode::ThisTab, cx);
        // Acceptance checks wait for this log entry.
        log("ui: address focused");
    }

    pub(super) fn open_command_bar(&mut self, mode: BarMode, cx: &mut Context<Self>) {
        self.open_bar(mode, None, cx);
    }

    pub(super) fn open_ask_for_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.open_bar(BarMode::Ask, Some(tab), cx);
    }

    fn open_bar(&mut self, mode: BarMode, ask_tab: Option<Tab>, cx: &mut Context<Self>) {
        if self.native_modal
            || self.layout_mode == Some(LayoutMode::PageAlone)
            || (mode == BarMode::Ask && !self.ask_available())
        {
            return;
        }
        // A bar acts on the tab Settings or the Library covers, so it takes
        // their place instead of opening over them.
        self.close_settings(false, cx);
        self.close_library(false, cx);
        self.close_command_bar(false, cx);
        self.composer_input = (matches!(mode, BarMode::NewTab | BarMode::Ask)).then(Vec::new);
        let _ = self.engine.refresh_composer(self.engine_window);
        let shell = cx.entity().downgrade();
        let mut context = self.bar_context(mode);
        if ask_tab.is_some() {
            context.ask_tab = ask_tab;
        }
        context.restore = self
            .composer_kept
            .take()
            .filter(|(kept, _, at)| *kept == mode && at.elapsed() < KEEP_TYPED)
            .map(|(_, text, _)| text);
        let fit = self.bar_fit();
        let owned_popup = self.shared_overlay
            && self
                .info
                .is_some_and(|info| Fit::overflows(info.client_width));
        if self.engine.is_mock() || (self.shared_overlay && !owned_popup) {
            self.later_in_window(cx, move |this, window, cx| {
                if matches!(mode, BarMode::NewTab | BarMode::Ask) && this.composer_input.is_none() {
                    return;
                }
                let theme = this.theme.clone();
                let bar = cx.new(|cx| {
                    CommandBar::new(
                        shell,
                        this.engine,
                        this.engine_window,
                        context,
                        theme,
                        fit,
                        true,
                        window,
                        cx,
                    )
                });
                crate::activate(window);
                this.command_bar = Some(Hosted::inline(bar));
                this.replay_composer_input(cx);
                log(&format!(
                    "ui: command bar opened ({mode:?}), {} wide, margin {}",
                    fit.width, fit.margin
                ));
                cx.notify();
            });
            return;
        }
        let bar = CommandBar::open(
            shell,
            self.engine,
            self.engine_window,
            context,
            self.theme.clone(),
            fit,
            owned_popup,
            cx,
        )
        .and_then(|(bar, view)| Hosted::attached(bar, view, cx));
        match bar {
            Some(bar) => {
                log(&format!(
                    "ui: command bar opened ({mode:?}), {} wide, margin {}",
                    fit.width, fit.margin
                ));
                self.command_bar = Some(bar);
                self.replay_composer_input(cx);
            }
            None => {
                self.composer_input = None;
                log("ui: could not open the command bar");
            }
        }
    }

    fn replay_composer_input(&mut self, cx: &mut Context<Self>) {
        let Some(queue) = self.composer_input.take() else {
            return;
        };
        let Some(bar) = self.command_bar.as_ref().map(|bar| bar.entity.clone()) else {
            return;
        };
        if !queue.is_empty() {
            // Replaying Enter or Escape can close the bar and update Shell.
            // Run after Shell's current update has released the entity.
            cx.defer(move |cx| {
                for (text, key) in queue {
                    if bar.update(cx, |bar, cx| bar.buffered_input(&text, key, cx)) {
                        break;
                    }
                }
            });
        }
    }

    pub(super) fn update_composer_catalog(&mut self, json: String, cx: &mut Context<Self>) {
        let parse = cx
            .background_executor()
            .spawn(async move { crate::composer::Catalog::from_engine(&json) });
        self.composer_catalog_task = Some(cx.spawn(async move |shell, cx| {
            let catalog = match parse.await {
                Ok(catalog) => Rc::new(catalog),
                Err(error) => {
                    log(&format!("ui: composer catalog: {error}"));
                    return;
                }
            };
            let _ = shell.update(cx, |shell, cx| {
                shell.history_visits = Rc::new(catalog.visits());
                shell.composer_catalog = catalog.clone();
                shell.push_library(cx);
                if let Some(bar) = &shell.command_bar {
                    bar.entity
                        .update(cx, |bar, cx| bar.set_catalog(catalog, cx));
                }
            });
        }));
    }

    /// The bar's width and place for this window's size and layout.
    /// The window or the sidebar changed under an open bar: fit it again.
    pub(super) fn refit_command_bar(&self, cx: &mut Context<Self>) {
        let Some(bar) = self.command_bar.as_ref().map(|bar| bar.entity.clone()) else {
            return;
        };
        let fit = self.bar_fit();
        // A layout change can come from inside the bar's own update, such as
        // a pick that opens the Library.
        cx.defer(move |cx| bar.update(cx, |bar, cx| bar.set_fit(fit, cx)));
    }

    fn bar_fit(&self) -> Fit {
        let (width, height) = self.info.map_or((i32::MAX, i32::MAX), |info| {
            (info.client_width, info.client_height)
        });
        Fit::new(self.page_left(), self.page_right(), width, height)
    }

    /// The window's open tabs, for switching to and for `@`.
    pub(super) fn open_tabs(&self) -> Vec<OpenTab> {
        self.tabs
            .iter()
            .map(|row| OpenTab {
                tab: row.tab,
                title: row.title.to_string(),
                url: row.url.clone(),
                pinned: matches!(
                    self.places.get(&row.tab),
                    Some(Place::Pinned(_) | Place::Favorite(_))
                ),
            })
            .collect()
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn bar_context(&self, mode: BarMode) -> BarContext {
        let place_of = |tab: Tab| self.places.get(&tab).copied();
        let is_today = |tab: Tab| matches!(place_of(tab), Some(Place::Today(_)));
        // Loading into this tab, the tab itself is no place to switch to.
        let loads_here = matches!(mode, BarMode::ThisTab | BarMode::Navigate);
        let close_targets = self.open_tabs();
        let tabs = close_targets
            .iter()
            .filter(|row| !(loads_here && Some(row.tab) == self.active))
            .cloned()
            .collect();
        let mut recent: Vec<OpenTab> = (self.tab_order().into_iter())
            .filter_map(|tab| close_targets.iter().find(|open| open.tab == tab).cloned())
            .collect();
        let last_seen = |open: &OpenTab| self.tracks.get(&open.tab).map(|track| track.last_seen);
        recent.sort_by_key(|open| std::cmp::Reverse(last_seen(open)));
        let space = self.layout.active();
        let mut sites: Vec<(Place, &crate::sidebar::Saved)> = self
            .layout
            .favorites
            .iter()
            .map(|saved| (Place::Favorite(saved.id), saved))
            .collect();
        fn pinned_items<'a>(
            nodes: &'a [crate::sidebar::Node],
            out: &mut Vec<&'a crate::sidebar::Saved>,
        ) {
            for node in nodes {
                match node {
                    crate::sidebar::Node::Item(saved) => out.push(saved),
                    crate::sidebar::Node::Folder { children, .. } => pinned_items(children, out),
                }
            }
        }
        let mut pinned = Vec::new();
        pinned_items(&space.pinned, &mut pinned);
        sites.extend(
            pinned
                .into_iter()
                .map(|saved| (Place::Pinned(saved.id), saved)),
        );

        let now = crate::library::now();
        let offset = crate::library::local_offset();
        let resume = self
            .library
            .tasks
            .iter()
            .rev()
            .filter(|task| task.space == space.id)
            .filter_map(|task| {
                // Reopen opens where the tab stopped, so the row is named
                // after that page, not after the task.
                let last = task.last_page()?;
                Some(Resume {
                    task: task.id,
                    title: if last.title.is_empty() {
                        task.title.clone()
                    } else {
                        last.title.clone()
                    },
                    url: last.url.clone(),
                    kind: library_label(task, now, offset),
                })
            })
            .take(bar_model::MAX_CONTINUE)
            .collect();

        let active = self.active_row().map(|row| ActiveTab {
            tab: row.tab,
            url: row.url.clone(),
            in_today: is_today(row.tab),
        });
        let commands = bar_model::commands(&CommandState {
            threads: self.settings.ai.threads_on(),
            sidebar_hidden: self.layout.compact,
            space_name: space.name.clone(),
            today: self.today_tabs(space.id).len(),
            other_spaces: self
                .layout
                .spaces
                .iter()
                .filter(|other| other.id != space.id)
                .map(|other| (other.id, other.name.clone()))
                .collect(),
            tab: active.clone(),
        });
        let library = sites
            .iter()
            .map(|(place, saved)| {
                Entry::new(
                    if matches!(place, Place::Favorite(_)) {
                        Source::Favorite
                    } else {
                        Source::Pinned
                    },
                    saved.title.clone(),
                    saved.url.clone(),
                    bar_model::Pick::OpenSite(*place, saved.url.clone()),
                    1,
                    0,
                )
            })
            .chain(self.library.tasks.iter().rev().filter_map(|task| {
                let last = task.last_page()?;
                Some(
                    Entry::new(
                        if task.later.is_some() {
                            Source::Later
                        } else {
                            Source::Journal
                        },
                        task.title.clone(),
                        last.url.clone(),
                        bar_model::Pick::Reopen(task.id),
                        1,
                        task.closed,
                    )
                    .with_label(library_label(task, now, offset)),
                )
            }))
            .chain(
                self.downloads
                    .iter()
                    .filter(|file| {
                        file.state == jaal_engine::DownloadState::Complete
                            && !file.dangerous
                            && file.file_exists
                    })
                    .map(|file| {
                        Entry::new(
                            Source::Download,
                            file.name.clone(),
                            String::new(),
                            bar_model::Pick::Run(Run::OpenDownload(file.id)),
                            1,
                            0,
                        )
                    }),
            )
            .collect();
        BarContext {
            ai_available: self.ask_available(),
            mode,
            tabs,
            recent,
            close_targets,
            catalog: self.composer_catalog.clone(),
            learning: self.composer_learning.clone(),
            library,
            favicons: self.favicons.clone(),
            threads: self.composer_threads(),
            resume,
            commands,
            ask_tab: self
                .active_row()
                .filter(|row| crate::ai::is_web_page(&row.url))
                .map(|row| row.tab),
            this_tab: active,
            restore: None,
        }
    }

    /// The space's open threads for the composer, running ones first, then
    /// newest first: what each is doing and the pages it works in.
    fn composer_threads(&self) -> Vec<ThreadRow> {
        if !self.settings.ai.threads_on() {
            return Vec::new();
        }
        let mut rows: Vec<ThreadRow> = (self.ai.threads.iter())
            .filter(|thread| !thread.closed && thread.space == self.layout.active_space)
            .map(|thread| {
                let agent: Vec<(Tab, &super::thread_browser::AgentTab)> =
                    (self.thread_browser.tabs)
                        .iter()
                        .filter(|(_, owned)| owned.thread == thread.id)
                        .map(|(tab, owned)| (*tab, owned))
                        .collect();
                let waiting = agent
                    .iter()
                    .any(|(_, owned)| owned.sign_in.is_some() || !owned.approvals.is_empty());
                let state = match self.browser_thread_step(&thread.id) {
                    _ if waiting => ThreadState::NeedsYou,
                    Some(step) => ThreadState::Working(step),
                    None => ThreadState::Idle,
                };
                // An outside agent's tab has no sidebar row; its own record
                // keeps the page.
                let agent_pages = agent.iter().filter_map(|(tab, owned)| {
                    let row = self.row_for(*tab).map(|row| row.url.clone());
                    row.or_else(|| owned.page.as_ref().map(|(url, _)| url.clone()))
                });
                let owned_pages = (self.owned_thread_tabs(thread).into_iter())
                    .filter_map(|tab| self.row_for(tab).map(|row| row.url.clone()));
                let mut pages: Vec<String> = Vec::new();
                for url in agent_pages.chain(owned_pages) {
                    if crate::ai::is_web_page(&url) && !pages.contains(&url) && pages.len() < 3 {
                        pages.push(url);
                    }
                }
                ThreadRow {
                    pick: bar_model::Pick::OpenThread(thread.id.clone()),
                    title: thread.title.clone(),
                    provider: thread.provider.clone(),
                    state,
                    pages,
                    top: false,
                }
            })
            .collect();
        rows.sort_by_key(|row| matches!(row.state, ThreadState::Idle));
        rows
    }

    /// The bar's Library row and Ctrl+Shift+Enter: the Library at
    /// `section`, with `query` in its search.
    pub fn open_library_query(
        &mut self,
        section: crate::library_view::Section,
        query: String,
        cx: &mut Context<Self>,
    ) {
        self.open_library(section, cx);
        self.later_in_window(cx, move |this, _, cx| {
            if let Some(library) = &this.library_view {
                let query = query.clone();
                match library.child {
                    Some((window, _)) => {
                        cx.defer(move |cx| {
                            let _ = window.update(cx, |view, _, cx| view.search_for(query, cx));
                        });
                    }
                    None => library
                        .entity
                        .update(cx, |view, cx| view.search_for(query, cx)),
                }
            }
        });
    }

    /// Runs a command the bar picked, once the bar's own update is over:
    /// some need this window, which only the shell's window update has.
    pub fn run_bar_command(&mut self, run: Run, cx: &mut Context<Self>) {
        self.later_in_window(cx, move |this, window, cx| {
            log(&format!("ui: bar runs {run:?}"));
            match run {
                Run::Settings(section, query) => this.open_settings(section, query.into(), cx),
                Run::Shortcut(shortcut) => this.run_shortcut(shortcut, window, cx),
                Run::Menu(action) => this.run_menu_action(action, window, cx),
                Run::ClearToday => this.clear_today(cx),
                Run::NewThread => this.open_new_thread(String::new(), cx),
                Run::OpenPage(url) => this.open_tab(url, cx),
                Run::SwitchSpace(id) => this.set_active_space(id, true, cx),
                Run::SetDarkMode => {
                    this.change_setting(crate::settings::Setting::Theme, "dark", cx)
                }
                Run::CloseTabs { host, tabs } => {
                    for tab in tabs {
                        if this.tabs.iter().any(|open| {
                            open.tab == tab && crate::composer::matches_domain(&open.url, &host)
                        }) {
                            this.close_tab_in_place(tab);
                        }
                    }
                }
                Run::OpenDownload(id) => {
                    this.act_on_download(id, jaal_engine::DownloadAction::Open, cx)
                }
                Run::SetUpAgain => this.open_setup(crate::onboarding::steps::Mode::Again, cx),
                Run::ImportFromBrowser => {
                    this.open_setup(crate::onboarding::steps::Mode::ImportOnly, cx)
                }
            }
        });
    }

    pub fn run_shortcut_later(&mut self, shortcut: Shortcut, cx: &mut Context<Self>) {
        self.later_in_window(cx, move |this, window, cx| {
            this.run_shortcut(shortcut, window, cx)
        });
    }

    /// The bar closed without a pick. Words typed into Ctrl+T or Ctrl+K
    /// come back if it opens again soon; Ctrl+L starts from the address.
    pub(crate) fn keep_composer_text(&mut self, mode: BarMode, typed: Option<String>) {
        self.composer_kept = typed
            .filter(|_| matches!(mode, BarMode::NewTab | BarMode::Navigate))
            .map(|text| (mode, text, std::time::Instant::now()));
    }

    pub fn close_command_bar(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
        self.composer_input = None;
        let Some(bar) = self.command_bar.take() else {
            return;
        };
        log("ui: command bar closed");
        bar.close(self.engine, self.engine_window, cx);
        if refocus_page {
            self.refocus_page(cx);
        }
        cx.notify();
    }

    /// Moves the keyboard between the page and the sidebar's own controls.
    pub(super) fn keyboard_subscriptions(
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> [gpui::Subscription; 2] {
        [
            // A click on the page takes the keyboard from the sidebar: what
            // floats over the sidebar closes, as a menu does on a click
            // outside it.
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.close_site_panel(cx);
                    this.close_menu(cx);
                    this.close_inline_peek(cx);
                    // A drag can't outlive the window's focus, and Ctrl+W from
                    // the page closes its own tab, not rows picked earlier.
                    this.finish_drag(false, cx);
                    this.selection.clear();
                }
            }),
            // A field that took the keyboard (a rename, the space editor's
            // name, a Clean up rule) closed and left nothing focused: the
            // page had the keyboard before it opened, and gets it back.
            cx.on_focus_lost(window, |this, window, cx| {
                if crate::has_keyboard(window) {
                    this.refocus_page(cx);
                }
            }),
        ]
    }

    pub(super) fn refocus_page(&mut self, cx: &mut Context<Self>) {
        if self.engine.is_mock() {
            let focus = self.focus_handle.clone();
            self.later_in_window(cx, move |_, window, _| window.focus(&focus));
        } else {
            let _ = self.engine.focus_page(self.engine_window);
        }
    }

    pub(super) fn find_bar_tab(&self) -> Option<Tab> {
        self.find_bar.as_ref().map(|(_, tab)| *tab)
    }

    pub fn set_last_find(&mut self, text: &str) {
        self.last_find = text.to_string();
    }

    pub(super) fn open_find_bar(&mut self, cx: &mut Context<Self>) {
        if self.native_modal {
            return;
        }
        if let Some((bar, _)) = &self.find_bar {
            if let Some((child, _)) = bar.child {
                let _ = child.update(cx, |bar, window, cx| bar.refocus(window, cx));
            } else {
                let bar = bar.entity.clone();
                self.later_in_window(cx, move |_, window, cx| {
                    bar.update(cx, |bar, cx| bar.refocus(window, cx));
                });
            }
            return;
        }
        let Some(tab) = self.active else {
            return;
        };
        self.close_command_bar(false, cx);
        if self.shared_overlay || self.engine.is_mock() {
            self.later_in_window(cx, move |this, window, cx| {
                let shell = cx.entity().downgrade();
                let bar = cx.new(|cx| {
                    FindBar::new(
                        shell,
                        this.engine,
                        tab,
                        this.last_find.clone(),
                        this.theme.clone(),
                        true,
                        window,
                        cx,
                    )
                });
                crate::activate(window);
                bar.update(cx, |bar, cx| bar.search(true, cx));
                this.find_bar = Some((Hosted::inline(bar), tab));
                log("ui: find bar opened");
                cx.notify();
            });
            return;
        }
        let bar = FindBar::open(
            cx.entity().downgrade(),
            self.engine,
            self.engine_window,
            tab,
            &self.last_find,
            self.theme.clone(),
            (self.page_right(), self.agent_bar_room()),
            cx,
        )
        .and_then(|(bar, view)| Hosted::attached(bar, view, cx));
        match bar {
            Some(bar) => {
                log("ui: find bar opened");
                self.find_bar = Some((bar, tab));
            }
            None => log("ui: could not open the find bar"),
        }
    }

    /// Closes find: the page's highlights go and its selected match stays
    /// selected. `refocus_page` hands keyboard focus back to the page.
    pub fn close_find_bar(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
        let Some((bar, tab)) = self.find_bar.take() else {
            return;
        };
        log("ui: find bar closed");
        // A closed tab has nothing left to stop.
        let _ = self.engine.stop_finding(tab);
        bar.close(self.engine, self.engine_window, cx);
        if refocus_page {
            self.refocus_page(cx);
        }
        cx.notify();
    }
}

/// What a Library entry says at the right of its row: "Closed 4:20 PM",
/// "Closed yesterday", "Closed Dec 3", or "Later · 6:00 PM".
pub(crate) fn library_label(task: &crate::library::Task, now: i64, offset: i64) -> String {
    use crate::library::{How, clock_12, day_label};
    if let Some(later) = &task.later {
        let when = if later.wake == crate::library::NEVER {
            "someday".into()
        } else if day_label(later.wake, now, offset) == "Today" {
            clock_12(later.wake, offset)
        } else if (later.wake + offset).div_euclid(86_400) - (now + offset).div_euclid(86_400) == 1
        {
            "tomorrow".into()
        } else {
            later.label.to_lowercase()
        };
        return format!("Later \u{b7} {when}");
    }
    let verb = if task.how == How::Archived {
        "Archived"
    } else {
        "Closed"
    };
    match day_label(task.closed, now, offset).as_str() {
        "Today" => format!("{verb} {}", clock_12(task.closed, offset)),
        "Yesterday" => format!("{verb} yesterday"),
        day => format!("{verb} {day}"),
    }
}

#[cfg(test)]
mod tests {
    use super::library_label;
    use crate::library::{NEVER, Task};
    use serde_json::json;

    // 2024-07-02 15:00 UTC, a Tuesday; offsets are 0 here.
    const NOW: i64 = 1_719_878_400 + 15 * 3600;
    const HOUR: i64 = 3600;

    fn task(closed: i64, how: &str, later: Option<(i64, &str)>) -> Task {
        serde_json::from_value(json!({
            "id": 1, "title": "Notes", "named": "longest", "space": 1,
            "pages": [{ "url": "https://notes.example/", "title": "Notes" }],
            "opened": closed - 60, "closed": closed, "how": how,
            "later": later.map(|(wake, label)| json!({ "wake": wake, "label": label, "count": 1 })),
        }))
        .unwrap()
    }

    #[test]
    fn library_rows_say_when_they_closed_or_come_back() {
        let label = |task: &Task| library_label(task, NOW, 0);
        assert_eq!(
            label(&task(NOW - 2 * HOUR, "closed", None)),
            "Closed 1:00 PM"
        );
        assert_eq!(
            label(&task(NOW - 24 * HOUR, "closed", None)),
            "Closed yesterday"
        );
        assert_eq!(
            label(&task(NOW - 30 * 24 * HOUR, "archived", None)),
            "Archived Jun 2"
        );
        let evening = NOW + 3 * HOUR;
        assert_eq!(
            label(&task(NOW, "snoozed", Some((evening, "This evening")))),
            "Later \u{b7} 6:00 PM"
        );
        let tomorrow = NOW + 18 * HOUR;
        assert_eq!(
            label(&task(NOW, "snoozed", Some((tomorrow, "Tomorrow")))),
            "Later \u{b7} tomorrow"
        );
        let saturday = NOW + 4 * 24 * HOUR;
        assert_eq!(
            label(&task(NOW, "snoozed", Some((saturday, "This weekend")))),
            "Later \u{b7} this weekend"
        );
        assert_eq!(
            label(&task(NOW, "snoozed", Some((NEVER, "Indefinitely")))),
            "Later \u{b7} someday"
        );
    }
}
