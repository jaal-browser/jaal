use gpui::{AppContext, Context};
use jaal_engine::Tab;

use super::{LayoutMode, Shell, Shortcut};
use crate::bar_model::{self, ActiveTab, CommandState, OpenTab, Resume, Run, Site};
use crate::command_bar::{BarContext, BarMode, CommandBar};
use crate::{find_bar::FindBar, log, overlay::Hosted, sidebar::Place};

impl Shell {
    pub(super) fn edit_address(&mut self, cx: &mut Context<Self>) {
        self.open_command_bar(BarMode::ThisTab, cx);
        // Acceptance checks wait for this log entry.
        log("ui: address focused");
    }

    pub(super) fn open_command_bar(&mut self, mode: BarMode, cx: &mut Context<Self>) {
        if self.native_modal || self.layout_mode == Some(LayoutMode::PageAlone) {
            return;
        }
        self.close_command_bar(false, cx);
        #[cfg(feature = "mock")]
        if self.engine.is_mock() {
            self.later_in_window(cx, move |this, window, cx| {
                let bar = CommandBar::inline(
                    cx.entity().downgrade(),
                    this.engine,
                    this.engine_window,
                    this.bar_context(mode),
                    this.theme.clone(),
                    window,
                    cx,
                );
                this.command_bar = Some(Hosted::inline(bar));
                log(&format!("ui: command bar opened ({mode:?})"));
                cx.notify();
            });
            return;
        }
        let shell = cx.entity().downgrade();
        let context = self.bar_context(mode);
        let owned_popup = self.shared_overlay
            && self
                .info
                .is_some_and(|info| info.client_width < crate::command_bar::BAR_WIDTH);
        if self.shared_overlay && !owned_popup {
            self.later_in_window(cx, move |this, window, cx| {
                let theme = this.theme.clone();
                let insets = (this.page_left(), this.page_right());
                let bar = cx.new(|cx| {
                    CommandBar::new(
                        shell,
                        this.engine,
                        this.engine_window,
                        context,
                        theme,
                        insets,
                        true,
                        window,
                        cx,
                    )
                });
                crate::activate(window);
                this.command_bar = Some(Hosted::inline(bar));
                log(&format!("ui: command bar opened ({mode:?})"));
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
            (self.page_left(), self.page_right()),
            owned_popup,
            cx,
        )
        .and_then(|(bar, view)| Hosted::attached(bar, view, cx));
        match bar {
            Some(bar) => {
                log(&format!("ui: command bar opened ({mode:?})"));
                self.command_bar = Some(bar);
            }
            None => log("ui: could not open the command bar"),
        }
    }

    fn bar_context(&self, mode: BarMode) -> BarContext {
        let place_of = |tab: Tab| self.places.get(&tab).copied();
        let is_today = |tab: Tab| matches!(place_of(tab), Some(Place::Today(_)));
        // Loading into this tab, the tab itself is no place to switch to.
        let loads_here = mode != BarMode::NewTab;
        let tabs = self
            .tabs
            .iter()
            .filter(|row| !(loads_here && Some(row.tab) == self.active))
            .map(|row| OpenTab {
                tab: row.tab,
                title: row.title.to_string(),
                url: row.url.clone(),
                pinned: matches!(
                    place_of(row.tab),
                    Some(Place::Pinned(_) | Place::Favorite(_))
                ),
            })
            .collect();
        let icons = self
            .tabs
            .iter()
            .filter_map(|row| Some((row.tab, row.favicon.as_ref()?.1.clone())))
            .collect();

        let space = self.layout.active();
        let site = |place: Place, saved: &crate::sidebar::Saved| Site {
            place,
            title: saved.title.clone(),
            url: saved.url.clone(),
            tab: self.tab_for(place),
        };
        let mut sites: Vec<Site> = self
            .layout
            .favorites
            .iter()
            .map(|saved| site(Place::Favorite(saved.id), saved))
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
                .map(|saved| site(Place::Pinned(saved.id), saved)),
        );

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
                    kind: match (&task.later, task.how) {
                        (Some(later), _) => format!("Later \u{b7} {}", later.label),
                        (None, crate::library::How::Archived) => "Archived".into(),
                        (None, _) => "Closed".into(),
                    },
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
        BarContext {
            mode,
            tabs,
            icons,
            sites,
            resume,
            commands,
            space_name: space.name.clone(),
            space_icon: space.icon.clone(),
            space_hue: space.look.accent_hue(),
            this_tab: active,
        }
    }

    /// Runs a command the bar picked, once the bar's own update is over:
    /// some need this window, which only the shell's window update has.
    pub fn run_bar_command(&mut self, run: Run, cx: &mut Context<Self>) {
        self.later_in_window(cx, move |this, window, cx| {
            log(&format!("ui: bar runs {run:?}"));
            match run {
                Run::Shortcut(shortcut) => this.run_shortcut(shortcut, window, cx),
                Run::Menu(action) => this.run_menu_action(action, window, cx),
                Run::ClearToday => this.clear_today(cx),
                Run::OpenPage(url) => this.open_tab(url, cx),
                Run::SwitchSpace(id) => this.set_active_space(id, true, cx),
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

    pub fn close_command_bar(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
        let Some(bar) = self.command_bar.take() else {
            return;
        };
        log("ui: command bar closed");
        bar.close(self.engine, self.engine_window, cx);
        if refocus_page {
            if self.engine.is_mock() {
                let focus = self.focus_handle.clone();
                self.later_in_window(cx, move |_, window, _| window.focus(&focus));
            } else {
                let _ = self.engine.focus_page(self.engine_window);
            }
        }
        cx.notify();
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
        if self.shared_overlay {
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
            self.page_right(),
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
            let _ = self.engine.focus_page(self.engine_window);
        }
        cx.notify();
    }
}
