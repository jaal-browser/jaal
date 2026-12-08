//! The Library covers the page area beside the sidebar: History, Rewind,
//! Later, Saved and Downloads. A list fills the width; at laptop widths and
//! up, the selected task's details sit in a panel on the right.
//!
//! It is a GPUI window of its own that the engine keeps over the page, as
//! the command bar is. The shell owns the records (library.rs) and sends a
//! fresh copy whenever they change; every action goes back to the shell.
//!
//! Built from the components in ui.rs and the tokens in theme.rs, as the
//! jaal-design skill describes; it is the example new pages follow.

use gpui::{
    AnimationExt, AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, KeyBinding,
    ScrollHandle, Subscription, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, actions, div, point, prelude::*, px, relative, size,
};
use jaal_engine::{Download, DownloadAction, DownloadState, Engine, NativeView};

use crate::downloads;
use crate::favicons::{Favicons, Ground};
use crate::icons;
use crate::library::{self, Library, SnoozeChoice, Task};
use crate::log;
use crate::motion;
use crate::shell::{Shell, split_url};
use crate::sidebar::Id;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{FONT, PAGE_RADIUS, Theme, TypeScale, size as sizes, space};
use crate::ui::{self, Button, EmptyState, ListRow, MenuItem, NavItem};

actions!(
    library_view,
    [CloseLibrary, SelectNext, SelectPrevious, OpenSelected]
);

const CONTEXT: &str = "Library";
/// Below this width the details panel would squeeze the list, so it goes
/// away and a click on a row opens it.
const DETAILS_FROM: f32 = 760.;
/// The details panel's width: a third of the Library, within these.
const DETAILS_MIN: f32 = 320.;
const DETAILS_MAX: f32 = 440.;
/// Below this width a row drops its host to keep the title readable.
const HOST_FROM: f32 = 480.;
/// History shows this many of the newest pages, or of the matches while
/// searching; drawing ten thousand rows would stall a frame.
const HISTORY_SHOWN: usize = 300;

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", CloseLibrary, Some(CONTEXT)),
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("up", SelectPrevious, Some(CONTEXT)),
        KeyBinding::new("enter", OpenSelected, Some(CONTEXT)),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// Chrome's history: every page visited, by day.
    History,
    /// Tabs that went to the Library, archived or closed: jaal's tasks.
    Archive,
    /// docs/ai.md's Rewind, still being built: the section says what it
    /// will do.
    Rewind,
    Later,
    Saved,
    Downloads,
}

impl Section {
    const ALL: [Section; 6] = [
        Self::History,
        Self::Archive,
        Self::Rewind,
        Self::Later,
        Self::Saved,
        Self::Downloads,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::History => "History",
            Self::Archive => "Archive",
            Self::Rewind => "Rewind",
            Self::Later => "Later",
            Self::Saved => "Saved",
            Self::Downloads => "Downloads",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::History => "library-history",
            Self::Archive => "library-archive",
            Self::Rewind => "library-rewind",
            Self::Later => "library-later",
            Self::Saved => "library-saved",
            Self::Downloads => "library-downloads",
        }
    }
}

/// A page in Chrome's history, at its latest visit (Unix seconds).
#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub at: i64,
}

#[derive(Clone)]
pub struct Snapshot {
    pub library: Library,
    pub downloads: Vec<Download>,
    pub spaces: Vec<(Id, String)>,
    pub theme: Theme,
    pub(crate) favicons: Favicons,
    pub(crate) threads: Vec<crate::ai::Thread>,
    /// Newest first.
    pub history: std::rc::Rc<Vec<Visit>>,
}

pub struct LibraryView {
    shell: WeakEntity<Shell>,
    engine: Engine,
    engine_window: jaal_engine::Window,
    pub view: NativeView,
    data: Snapshot,
    section: Section,
    selected: Option<Id>,
    /// The picked page in History, by its place in the list shown.
    picked_page: Option<usize>,
    query: Entity<TextInput>,
    query_text: String,
    renaming: Option<Entity<TextInput>>,
    later_menu: bool,
    /// Set when the shell has closed the Library and it is fading out. It
    /// takes no more actions.
    leaving: bool,
    list_scroll: ScrollHandle,
    /// After a keyboard move, scroll the selected row into view.
    reveal_selected: bool,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl LibraryView {
    pub fn open(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        data: Snapshot,
        section: Section,
        placement: jaal_engine::Placement,
        cx: &mut App,
    ) -> Option<(WindowHandle<LibraryView>, NativeView)> {
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(0.), px(0.)),
                        size(px(1000.), px(700.)),
                    ))),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: None,
                        appears_transparent: false,
                        traffic_light_position: None,
                    }),
                    focus: false,
                    show: false,
                    kind: WindowKind::PopUp,
                    is_movable: false,
                    is_resizable: false,
                    is_minimizable: false,
                    window_background: WindowBackgroundAppearance::Opaque,
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        LibraryView::new(shell, engine, engine_window, data, section, window, cx)
                    })
                },
            )
            .map_err(|error| log(&format!("ui: library window: {error}")))
            .ok()?;
        let view = window
            .update(cx, |library, window, _| {
                crate::activate(window);
                library.view
            })
            .ok()?;
        engine
            .attach_view(
                engine_window,
                view,
                jaal_engine::ViewOptions::opaque(placement),
            )
            .ok()?;
        Some((window, view))
    }

    pub(crate) fn new(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        data: Snapshot,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = &data.theme;
        let query = cx.new(|cx| {
            TextInput::new(
                "Search the Library",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            )
        });
        window.focus(&query.focus_handle(cx));
        let subscriptions = vec![cx.subscribe_in(
            &query,
            window,
            |this: &mut Self, _, event, _, cx| match event {
                TextInputEvent::Changed(text) => {
                    this.query_text = text.clone();
                    this.selected = None;
                    this.picked_page = None;
                    this.later_menu = false;
                    cx.notify();
                }
                TextInputEvent::Submit(_) => this.open_selected(cx),
                TextInputEvent::Cancel => this.close(cx),
            },
        )];
        let view = crate::native_view(window);
        LibraryView {
            shell,
            engine,
            engine_window,
            view,
            data,
            section,
            selected: None,
            picked_page: None,
            query,
            query_text: String::new(),
            renaming: None,
            later_menu: false,
            leaving: false,
            list_scroll: ScrollHandle::new(),
            reveal_selected: false,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub fn update_data(&mut self, data: Snapshot, cx: &mut Context<Self>) {
        self.data = data;
        cx.notify();
    }

    pub fn show_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        self.selected = None;
        self.picked_page = None;
        self.later_menu = false;
        self.renaming = None;
        cx.notify();
    }

    pub(super) fn focus_search(&self, window: &mut Window, cx: &App) {
        window.focus(&self.query.focus_handle(cx));
    }

    /// The shell closed the Library: fade out, and take no more actions.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.leaving = true;
        self.later_menu = false;
        cx.notify();
    }

    fn call(
        &self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Shell, &mut Context<Shell>) + 'static,
    ) {
        if self.leaving {
            return;
        }
        let shell = self.shell.clone();
        // The shell may close this window; it does so outside this update.
        cx.defer(move |cx| {
            let _ = shell.update(cx, action);
        });
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.call(cx, |shell, cx| shell.close_library(true, cx));
    }

    fn searching(&self) -> bool {
        !self.query_text.trim().is_empty()
    }

    /// History lists pages, not tasks, and searches its own pages.
    fn in_history(&self) -> bool {
        self.section == Section::History
    }

    /// The tasks a search across the Library looks through: everywhere
    /// but History, which searches its pages.
    fn searching_tasks(&self) -> bool {
        self.searching() && !self.in_history()
    }

    /// History's pages: the newest, or those matching the search.
    fn pages(&self) -> Vec<&Visit> {
        let query = self.query_text.trim().to_lowercase();
        self.data
            .history
            .iter()
            .filter(|visit| {
                query.is_empty()
                    || visit.title.to_lowercase().contains(&query)
                    || visit.url.to_lowercase().contains(&query)
            })
            .take(HISTORY_SHOWN)
            .collect()
    }

    fn visible(&self) -> Vec<&Task> {
        let library = &self.data.library;
        if self.searching_tasks() {
            return library.search(&self.query_text);
        }
        match self.section {
            Section::Archive => library.tasks.iter().rev().collect(),
            Section::Later => library.waiting(),
            Section::Saved => library
                .tasks
                .iter()
                .rev()
                .filter(|task| task.saved)
                .collect(),
            Section::History | Section::Rewind | Section::Downloads => Vec::new(),
        }
    }

    /// The selected task: the one picked, or else the first in the list, so
    /// Enter always has something to open.
    fn current(&self) -> Option<&Task> {
        let visible = self.visible();
        self.selected
            .and_then(|id| visible.iter().find(|task| task.id == id).copied())
            .or_else(|| visible.first().copied())
    }

    fn move_selection(&mut self, step: isize, cx: &mut Context<Self>) {
        if self.in_history() {
            let count = self.pages().len();
            if count > 0 {
                let at = self.picked_page.map_or(-1, |at| at as isize);
                self.picked_page = Some((at + step).clamp(0, count as isize - 1) as usize);
                self.reveal_selected = true;
                cx.notify();
            }
            return;
        }
        let ids: Vec<Id> = self.visible().iter().map(|task| task.id).collect();
        if ids.is_empty() {
            return;
        }
        let at = self
            .current()
            .and_then(|task| ids.iter().position(|id| *id == task.id))
            .unwrap_or(0) as isize;
        let next = (at + step).clamp(0, ids.len() as isize - 1) as usize;
        self.selected = Some(ids[next]);
        self.later_menu = false;
        self.renaming = None;
        self.reveal_selected = true;
        cx.notify();
    }

    fn open_selected(&mut self, cx: &mut Context<Self>) {
        if self.in_history() {
            let pages = self.pages();
            if let Some(url) = pages
                .get(self.picked_page.unwrap_or(0))
                .map(|visit| visit.url.clone())
            {
                self.call(cx, move |shell, cx| shell.open_history_page(&url, cx));
            }
            return;
        }
        if let Some(id) = self.current().map(|task| task.id) {
            self.call(cx, move |shell, cx| shell.open_task(id, cx));
        }
    }

    fn space_name(&self, id: Id) -> String {
        self.data
            .spaces
            .iter()
            .find(|(space, _)| *space == id)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| "A deleted space".into())
    }

    fn start_rename(&mut self, task: &Task, window: &mut Window, cx: &mut Context<Self>) {
        let theme = &self.data.theme;
        let id = task.id;
        let input = cx.new(|cx| {
            let mut input = TextInput::new(
                "Name",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            );
            input.set_text(task.title.clone(), cx);
            input.select_all_text(cx);
            input
        });
        window.focus(&input.focus_handle(cx));
        self._subscriptions.push(cx.subscribe_in(
            &input,
            window,
            move |this: &mut Self, _, event, window, cx| match event {
                TextInputEvent::Submit(text) => {
                    let text = text.clone();
                    this.renaming = None;
                    this.call(cx, move |shell, cx| shell.rename_task(id, &text, cx));
                    window.focus(&this.focus_handle);
                }
                TextInputEvent::Cancel => {
                    this.renaming = None;
                    window.focus(&this.focus_handle);
                    cx.notify();
                }
                TextInputEvent::Changed(_) => {}
            },
        ));
        self.renaming = Some(input);
        cx.notify();
    }

    fn page_favicon(&self, url: &str) -> AnyElement {
        let image = self.data.favicons.image(url);
        self.data.favicons.render_page(
            "library",
            url,
            image.as_ref(),
            Ground::of(&self.data.theme),
            sizes::ICON,
        )
    }
}

impl Focusable for LibraryView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl LibraryView {
    /// The sections on the left of the top bar, the search on the right.
    /// `search_width` matches the details panel below it, so the two share
    /// both edges. Without the panel (`None`), the search gets its own row
    /// under the sections, so a narrow window never hides a section.
    fn render_bar(
        &self,
        search_width: Option<f32>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.data.theme;
        let searching = self.searching_tasks();
        let library = &self.data.library;
        let count = |section: Section| match section {
            Section::Later => library.waiting().len(),
            Section::Downloads => self
                .data
                .downloads
                .iter()
                .filter(|download| download.state == DownloadState::InProgress)
                .count(),
            _ => 0,
        };
        let focused = self.query.focus_handle(cx).is_focused(window);
        let search = div()
            .when_some(search_width, |search, width| {
                search.w(px(width)).flex_shrink().min_w(px(160.))
            })
            .child(ui::search_field(&self.query, focused, theme));
        div()
            .flex_none()
            .px(px(space::S4))
            .pt(px(space::S4))
            .pb(px(space::S2))
            .flex()
            .when(search_width.is_some(), |bar| bar.items_center())
            .when(search_width.is_none(), |bar| bar.flex_col())
            .gap(px(if search_width.is_some() {
                space::S4
            } else {
                space::S2
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(space::S1))
                    .overflow_hidden()
                    .children(Section::ALL.into_iter().map(|section| {
                        let n = count(section);
                        NavItem::new(section.id(), section.label(), theme)
                            .selected(self.section == section && !searching)
                            .when(n > 0, |item| item.badge(ui::count(n, theme)))
                            .when(section == Section::Rewind, |item| {
                                item.badge(ui::chip("Soon", theme))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.query
                                    .update(cx, |input, cx| input.set_text(String::new(), cx));
                                this.query_text.clear();
                                this.show_section(section, cx);
                                window.focus(&this.focus_handle);
                            }))
                    })),
            )
            .child(search)
    }

    fn render_task_row(
        &self,
        task: &Task,
        selected: bool,
        show_host: bool,
        opens_on_click: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.data.theme;
        let url = task.last_page().map_or("", |page| page.url.as_str());
        let (host, _) = split_url(url);
        let detail = match task.pages.len() {
            0 | 1 => host,
            count => format!("{count} pages"),
        };
        let id = task.id;
        let offset = library::local_offset();
        let meta = if self.section == Section::Later && !self.searching() {
            None
        } else {
            Some(library::clock_12(task.closed, offset))
        };
        ListRow::new(("task", id as usize), task.title.clone(), theme)
            .leading(self.page_favicon(url))
            .when(show_host && !detail.is_empty(), |row| row.detail(detail))
            .when(task.saved && self.section != Section::Saved, |row| {
                row.trailing(ui::icon(icons::BOOKMARK, theme.ink_3))
            })
            .when_some(meta, |row, meta| row.meta(meta))
            .selected(selected)
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.selected = Some(id);
                this.later_menu = false;
                this.renaming = None;
                if opens_on_click || event.click_count() >= 2 {
                    this.call(cx, move |shell, cx| shell.open_task(id, cx));
                }
                cx.notify();
            }))
            .into_any_element()
    }

    fn render_list(
        &mut self,
        width: f32,
        with_details: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.data.theme.clone();
        let searching = self.searching();
        let show_host = width >= HOST_FROM;
        let now = library::now();
        let offset = library::local_offset();
        let mut children: Vec<AnyElement> = Vec::new();
        if self.section == Section::Archive || searching {
            let query = self.query_text.trim().to_lowercase();
            let threads: Vec<_> = self
                .data
                .threads
                .iter()
                .filter(|thread| thread.title.to_lowercase().contains(&query))
                .cloned()
                .collect();
            if !threads.is_empty() {
                children.push(ui::section_header("Threads", &theme).into_any_element());
                children.extend(threads.into_iter().map(|thread| {
                    let id = thread.id.clone();
                    ListRow::new(
                        gpui::SharedString::from(format!("library-ai-thread-{id}")),
                        thread.title.clone(),
                        &theme,
                    )
                    .leading(ui::icon(icons::SPARKLE, theme.ink_3))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let id = id.clone();
                        this.call(cx, move |shell, cx| shell.reopen_thread(&id, cx));
                    }))
                    .into_any_element()
                }));
            }
        }
        let tasks = self.visible();
        let current = self.current().map(|task| task.id);
        if tasks.is_empty() && children.is_empty() {
            let empty = if searching {
                EmptyState::new(
                    icons::SEARCH,
                    "No matches",
                    format!(
                        "Nothing in Archive, Later or Saved matches “{}”.",
                        self.query_text.trim()
                    ),
                    &theme,
                )
            } else {
                match self.section {
                    Section::Later => EmptyState::new(
                        icons::CLOCK,
                        "Nothing waiting",
                        "Snooze a tab from its menu. It closes now and comes back at the time you pick.",
                        &theme,
                    ),
                    Section::Saved => EmptyState::new(
                        icons::BOOKMARK,
                        "Nothing saved yet",
                        "Save a task from its details in Archive to keep it here.",
                        &theme,
                    ),
                    _ => EmptyState::new(
                        icons::LIBRARY,
                        "Nothing archived yet",
                        "Tabs you close, and tabs that go to sleep, land here by day, ready to restore.",
                        &theme,
                    ),
                }
            };
            return div()
                .id("library-list")
                .flex_1()
                .min_w_0()
                .child(empty)
                .into_any_element();
        }
        let mut last_header = String::new();
        let mut selected_index = None;
        let rows: Vec<(String, Id)> = tasks
            .iter()
            .map(|task| {
                let heading = if self.section == Section::Later && !searching {
                    task.later
                        .as_ref()
                        .map(library::comes_back)
                        .unwrap_or_default()
                } else {
                    library::day_label(task.closed, now, offset)
                };
                (heading, task.id)
            })
            .collect();
        for (heading, id) in rows {
            if heading != last_header {
                children.push(ui::section_header(heading.clone(), &theme).into_any_element());
                last_header = heading;
            }
            let Some(task) = self.data.library.task(id) else {
                continue;
            };
            let selected = with_details && current == Some(id);
            if selected {
                selected_index = Some(children.len());
            }
            children.push(self.render_task_row(task, selected, show_host, !with_details, cx));
        }
        if self.reveal_selected {
            self.reveal_selected = false;
            if let Some(index) = selected_index {
                self.list_scroll.scroll_to_item(index);
            }
        }
        div()
            .id("library-list")
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(space::S2))
            .pb(px(space::S6))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .children(children)
            .into_any_element()
    }

    fn render_details(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = &self.data.theme;
        let task = self.current()?;
        let id = task.id;
        let offset = library::local_offset();
        let now = library::now();
        let minutes = match task.minutes() {
            0 => "under a minute".to_string(),
            minutes => format!("{minutes} min"),
        };
        let facts = format!(
            "{}, {} · {minutes} · {}",
            library::day_label(task.closed, now, offset),
            time_range(task.opened, task.closed, offset),
            self.space_name(task.space)
        );
        let title: AnyElement = match &self.renaming {
            Some(input) => div()
                .h(px(sizes::CONTROL))
                .px(px(space::S2))
                .flex()
                .items_center()
                .rounded(px(crate::theme::radius::MEDIUM))
                .bg(theme.surface)
                .border_1()
                .border_color(theme.accent)
                .title()
                .child(input.clone())
                .into_any_element(),
            None => div()
                .id("task-title")
                .mx(px(-space::S2))
                .px(px(space::S2))
                .py(px(space::S1))
                .rounded(px(crate::theme::radius::MEDIUM))
                .title()
                .text_color(theme.ink)
                .hover(|style| style.bg(theme.fill_hover))
                .child(task.title.clone())
                .on_click({
                    let task = task.clone();
                    cx.listener(move |this, _, window, cx| this.start_rename(&task, window, cx))
                })
                .into_any_element(),
        };
        let choices = library::snooze_choices(now, offset);
        let later_menu = self.later_menu.then(|| {
            ui::menu(theme)
                .absolute()
                .top(px(sizes::CONTROL + space::S1))
                .left_0()
                .w(px(crate::menu::WIDTH))
                .occlude()
                .children(choices.into_iter().enumerate().map(
                    |(index, SnoozeChoice { label, wake, when })| {
                        let name = label.clone();
                        MenuItem::new(("snooze-choice", index), label, theme)
                            .hint(when)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.later_menu = false;
                                let label = name.clone();
                                this.call(cx, move |shell, cx| {
                                    shell.snooze_task(id, wake, &label, cx)
                                });
                                cx.notify();
                            }))
                    },
                ))
        });
        let open_label = if task.later.is_some() {
            "Open now"
        } else {
            "Restore"
        };
        let actions = div()
            .mt(px(space::S4))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                Button::primary("task-open", open_label, theme)
                    .icon(icons::PLAY)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.call(cx, move |shell, cx| shell.open_task(id, cx));
                    })),
            )
            .when(task.later.is_none(), |actions| {
                actions.child(
                    div()
                        .relative()
                        .child(
                            Button::secondary("task-later", "Later", theme)
                                .icon(icons::CLOCK)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.later_menu = !this.later_menu;
                                    cx.notify();
                                })),
                        )
                        .children(later_menu),
                )
            })
            .child(
                Button::secondary(
                    "task-save",
                    if task.saved { "Saved" } else { "Save" },
                    theme,
                )
                .icon(icons::BOOKMARK)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.call(cx, move |shell, cx| shell.toggle_task_saved(id, cx));
                })),
            );
        // Forgetting is rare and can't be undone: away from the actions
        // used every day, under what it would forget.
        let forget = Button::ghost("task-forget", "Forget this task", theme)
            .icon(icons::TRASH)
            .danger_on_hover(theme)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = None;
                this.call(cx, move |shell, cx| shell.forget_task(id, cx));
            }));
        let pages: Vec<AnyElement> = task
            .pages
            .iter()
            .rev()
            .enumerate()
            .map(|(index, page)| {
                let url = page.url.clone();
                let (host, _) = split_url(&page.url);
                ListRow::new(("task-page", index), page.title.clone(), theme)
                    .leading(self.page_favicon(&page.url))
                    .detail(host)
                    .when(index == 0 && task.pages.len() > 1, |row| {
                        row.meta("Last open")
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let url = url.clone();
                        this.call(cx, move |shell, cx| shell.open_task_page(id, &url, cx));
                    }))
                    .into_any_element()
            })
            .collect();
        let details = div()
            .flex()
            .flex_col()
            .child(div().caption().text_color(theme.ink_3).child(facts))
            .child(div().mt(px(space::S2)).child(title))
            .children(task.later.as_ref().map(|later| {
                div()
                    .mt(px(space::S1))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .text_color(theme.ink_2)
                    .child(ui::icon(icons::CLOCK, theme.ink_3))
                    .child(library::comes_back(later))
            }))
            .child(actions)
            .child(
                div()
                    .mt(px(space::S4))
                    .mx(px(-space::S2))
                    .flex()
                    .flex_col()
                    .child(ui::section_header("Pages", theme))
                    .children(pages),
            )
            .child(div().mt(px(space::S4)).flex().child(forget));
        // A new selection fades in rather than blinking.
        Some(
            details
                .with_animation(
                    ("library-details", id as usize),
                    motion::SWITCH.animation(),
                    |details, t| details.opacity(motion::SWITCH.ease(t)),
                )
                .into_any_element(),
        )
    }

    /// Downloads by day, newest first. A finished file opens on a click; a
    /// running one shows how far along it is under its row.
    fn render_downloads(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        if self.data.downloads.is_empty() {
            return EmptyState::new(
                icons::DOWNLOAD,
                "No downloads",
                "Files you download show up here, newest first.",
                theme,
            )
            .into_any_element();
        }
        let now = library::now();
        let offset = library::local_offset();
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut last_header = String::new();
        for download in &self.data.downloads {
            // Engines before Dec 2026 don't say when a download started.
            if download.started > 0. {
                let heading = library::day_label(download.started as i64, now, offset);
                if heading != last_header {
                    rows.push(ui::section_header(heading.clone(), theme).into_any_element());
                    last_header = heading;
                }
            }
            let id = download.id;
            let done = download.state == DownloadState::Complete;
            let act = |action: DownloadAction| {
                cx.listener(move |this: &mut Self, _, _, cx| {
                    log(&format!("ui: download {id} {action:?}"));
                    if let Err(error) = this.engine.act_on_download(this.engine_window, id, action)
                    {
                        log(&format!("ui: could not {action:?} download {id}: {error}"));
                    }
                    this.call(cx, |shell, cx| shell.refresh_downloads(cx));
                })
            };
            let row = ListRow::new(
                ("library-download", id as usize),
                download.name.clone(),
                theme,
            )
            .leading(ui::icon(downloads::icon(&download.name), theme.ink_3))
            .detail(downloads::status(download));
            let row = if done && download.file_exists {
                row.trailing(
                    Button::ghost(
                        ("library-download-folder", id as usize),
                        "Show in folder",
                        theme,
                    )
                    .on_click(act(DownloadAction::ShowInFolder)),
                )
                .on_click(act(DownloadAction::Open))
            } else if download.state == DownloadState::InProgress {
                row.trailing(
                    Button::ghost(("library-download-cancel", id as usize), "Cancel", theme)
                        .on_click(act(DownloadAction::Cancel)),
                )
            } else {
                row
            };
            // A 2 px bar under the name, from the text's left edge to the
            // row's right padding.
            let bar = downloads::progress(download).map(|done| {
                div()
                    .absolute()
                    .bottom(px(space::S1))
                    .left(px(space::S2 + sizes::ICON + space::S3))
                    .right(px(space::S2))
                    .h(px(2.))
                    .rounded_full()
                    .bg(theme.fill)
                    .child(
                        div()
                            .h_full()
                            .w(relative(done))
                            .rounded_full()
                            .bg(theme.accent),
                    )
            });
            rows.push(div().relative().child(row).children(bar).into_any_element());
        }
        div()
            .id("library-downloads-list")
            .flex_1()
            .h_full()
            .px(px(space::S2))
            .pb(px(space::S6))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .children(rows)
            .into_any_element()
    }

    /// Chrome's history by day: one row a page, newest first. A click
    /// opens the page in a new tab.
    fn render_history(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.data.theme.clone();
        let show_host = width >= HOST_FROM;
        let now = library::now();
        let offset = library::local_offset();
        let pages: Vec<Visit> = self.pages().into_iter().cloned().collect();
        if pages.is_empty() {
            let empty = if self.searching() {
                EmptyState::new(
                    icons::SEARCH,
                    "No pages match",
                    format!("No page you visited matches “{}”.", self.query_text.trim()),
                    &theme,
                )
            } else {
                EmptyState::new(
                    icons::CLOCK,
                    "No history yet",
                    "Every page you visit shows up here by day.",
                    &theme,
                )
            };
            return div()
                .id("library-list")
                .flex_1()
                .min_w_0()
                .child(empty)
                .into_any_element();
        }
        let mut children: Vec<AnyElement> = Vec::new();
        let mut last_header = String::new();
        let mut picked_index = None;
        let shown = pages.len();
        for (index, visit) in pages.into_iter().enumerate() {
            let heading = library::day_label(visit.at, now, offset);
            if heading != last_header {
                children.push(ui::section_header(heading.clone(), &theme).into_any_element());
                last_header = heading;
            }
            let picked = self.picked_page == Some(index);
            if picked {
                picked_index = Some(children.len());
            }
            let (host, _) = split_url(&visit.url);
            let title = if visit.title.trim().is_empty() {
                crate::bar_model::plain_address(&visit.url).to_string()
            } else {
                visit.title.clone()
            };
            let url = visit.url.clone();
            children.push(
                ListRow::new(("history-page", index), title, &theme)
                    .leading(self.page_favicon(&visit.url))
                    .when(show_host && !host.is_empty(), |row| row.detail(host))
                    .meta(library::clock_12(visit.at, offset))
                    .selected(picked)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.picked_page = Some(index);
                        let url = url.clone();
                        this.call(cx, move |shell, cx| shell.open_history_page(&url, cx));
                    }))
                    .into_any_element(),
            );
        }
        if shown == HISTORY_SHOWN {
            children.push(
                div()
                    .px(px(space::S2))
                    .pt(px(space::S4))
                    .caption()
                    .text_color(theme.ink_3)
                    .child(if self.searching() {
                        format!("The newest {HISTORY_SHOWN} matches. Search for more words to narrow it.")
                    } else {
                        format!("The newest {HISTORY_SHOWN} pages. Search to find older ones.")
                    })
                    .into_any_element(),
            );
        }
        if self.reveal_selected {
            self.reveal_selected = false;
            if let Some(index) = picked_index {
                self.list_scroll.scroll_to_item(index);
            }
        }
        div()
            .id("library-list")
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(space::S2))
            .pb(px(space::S6))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .children(children)
            .into_any_element()
    }

    fn render_rewind(&self) -> AnyElement {
        EmptyState::new(
            icons::ACTIVITY,
            "Rewind is coming",
            "Search anything you’ve seen, and bring back the tabs you had open on any day. \
             It stays on this computer and is off until you turn it on.",
            &self.data.theme,
        )
        .into_any_element()
    }
}

impl Render for LibraryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.data.theme.clone();
        let width = f32::from(window.viewport_size().width);
        let searching = self.searching();
        let with_details = width >= DETAILS_FROM;
        let details_width = (width / 3.).clamp(DETAILS_MIN, DETAILS_MAX);
        // The details panel's own width, inside its right margin.
        let search_width = with_details.then_some(details_width - space::S4);
        let list_width = if with_details {
            width - details_width
        } else {
            width
        };
        let body: AnyElement = match self.section {
            Section::History => self.render_history(width, cx),
            Section::Downloads if !searching => self.render_downloads(cx),
            Section::Rewind if !searching => self.render_rewind(),
            _ => {
                let list = self.render_list(list_width, with_details, cx);
                let details =
                    with_details
                        .then(|| self.render_details(cx))
                        .flatten()
                        .map(|details| {
                            div()
                                .id("library-detail")
                                .w(px(details_width - space::S4))
                                .flex_none()
                                .mr(px(space::S4))
                                .mb(px(space::S4))
                                .p(px(space::S6))
                                .rounded(px(crate::theme::radius::LARGE))
                                .bg(theme.surface_2)
                                .overflow_y_scroll()
                                .child(details)
                        });
                div()
                    .size_full()
                    .flex()
                    .gap(px(space::S2))
                    .child(list)
                    .children(details)
                    .into_any_element()
            }
        };
        // A section change slides the new content up a little as it fades
        // in, so the eye follows it; the bar above stays still.
        let switch_key = Section::ALL
            .iter()
            .position(|section| *section == self.section)
            .unwrap_or(0)
            + if self.searching_tasks() { 10 } else { 0 };
        let body = div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(body)
            .with_animation(
                ("library-section", switch_key),
                motion::SWITCH.animation(),
                |body, t| {
                    let t = motion::SWITCH.ease(t);
                    body.opacity(t).top(px(motion::mix(space::S1, 0., t)))
                },
            );
        let content = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(self.render_bar(search_width, window, cx))
            .child(body);
        // Opening rises the whole page into place; leaving fades it out
        // faster than it came.
        let content: AnyElement = if self.leaving {
            content
                .with_animation("library-leave", motion::CLOSE.animation(), |content, t| {
                    let t = motion::CLOSE.ease(t);
                    content
                        .opacity(1. - t)
                        .top(px(motion::mix(0., space::S1, t)))
                })
                .into_any_element()
        } else {
            content
                .with_animation("library-open", motion::OPEN.animation(), |content, t| {
                    content.opacity(motion::ease_out(t)).top(px(motion::mix(
                        space::S2,
                        0.,
                        motion::OPEN.ease(t),
                    )))
                })
                .into_any_element()
        };
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &CloseLibrary, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_selection(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &OpenSelected, _, cx| this.open_selected(cx)))
            .size_full()
            .rounded(px(PAGE_RADIUS))
            .relative()
            .child(crate::overlay::body("library", PAGE_RADIUS, 0.))
            .bg(theme.surface)
            .font_family(FONT)
            .body()
            .text_color(theme.ink)
            .child(content)
    }
}

/// "8:44 – 8:58 AM", or "11:40 AM – 12:10 PM" across noon.
fn time_range(from: i64, to: i64, offset: i64) -> String {
    let (start, end) = (
        library::clock_12(from, offset),
        library::clock_12(to, offset),
    );
    match (start.rsplit_once(' '), end.rsplit_once(' ')) {
        (Some((time, half)), Some((_, end_half))) if half == end_half => {
            format!("{time} – {end}")
        }
        _ => format!("{start} – {end}"),
    }
}

#[cfg(test)]
mod tests {
    use super::time_range;

    #[test]
    fn a_time_range_says_am_or_pm_once_unless_it_crosses_noon() {
        let nine = 9 * 3600;
        assert_eq!(time_range(nine, nine + 14 * 60, 0), "9:00 – 9:14 AM");
        assert_eq!(
            time_range(nine + 3 * 3600, nine + 4 * 3600, 0),
            "12:00 – 1:00 PM"
        );
        assert_eq!(
            time_range(nine + 2 * 3600, nine + 4 * 3600, 0),
            "11:00 AM – 1:00 PM"
        );
    }
}
