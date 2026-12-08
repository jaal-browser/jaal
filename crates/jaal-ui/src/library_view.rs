//! The Library covers the page area beside the sidebar: History, Archive,
//! Rewind, Later, Saved and Downloads. Each is one list across the width; a
//! row's actions show at its right end on hover or when it is selected.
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
    WindowHandle, WindowKind, WindowOptions, actions, div, point, prelude::*, px, size,
};
use jaal_engine::{Download, DownloadState, Engine, NativeView};

use crate::favicons::{Favicons, Ground};
use crate::library::{self, Library, Task};
use crate::log;
use crate::motion;
use crate::shell::Shell;
use crate::sidebar::Id;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{FONT, PAGE_RADIUS, Theme, TypeScale, size as sizes, space};
use crate::ui::{self, EmptyState, NavItem};

actions!(
    library_view,
    [
        CloseLibrary,
        SelectNext,
        SelectPrevious,
        OpenSelected,
        RemoveSelected,
        ExpandSelected,
        CollapseSelected,
        OpenRewind
    ]
);

mod downloads_list;
mod history;
mod later_menu;
pub mod rewind;
mod tasks;

const CONTEXT: &str = "Library";
/// From this width the search sits at the right of the sections; below it,
/// on a row of its own, so a narrow window never hides a section.
const SEARCH_BESIDE_FROM: f32 = 760.;
/// The search's width beside the sections: a third of the Library, within
/// these.
const SEARCH_MIN: f32 = 280.;
const SEARCH_MAX: f32 = 400.;
/// Below this width a row drops its host to keep the title readable.
const HOST_FROM: f32 = 480.;
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", CloseLibrary, Some(CONTEXT)),
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("up", SelectPrevious, Some(CONTEXT)),
        KeyBinding::new("enter", OpenSelected, Some(CONTEXT)),
        KeyBinding::new("delete", RemoveSelected, Some(CONTEXT)),
        KeyBinding::new("right", ExpandSelected, Some(CONTEXT)),
        KeyBinding::new("left", CollapseSelected, Some(CONTEXT)),
        KeyBinding::new("ctrl-enter", OpenSelected, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-h", OpenRewind, None),
    ]);
    rewind::bind_keys(cx);
}

/// The row whose Later menu is open.
#[derive(Debug, Clone, PartialEq, Eq)]
enum LaterFor {
    Task(Id),
    /// A page in History, by its URL: the list can change under an open
    /// menu when a fresh history arrives.
    Page(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// Chrome's history: every page visited, by day.
    History,
    /// Tabs that went to the Library, archived or closed: jaal's tasks.
    Archive,
    /// docs/ai.md's Rewind: the moments this device recorded.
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
    pub rewind: rewind::Info,
}

pub struct LibraryView {
    shell: WeakEntity<Shell>,
    engine: Engine,
    engine_window: jaal_engine::Window,
    pub view: NativeView,
    data: Snapshot,
    section: Section,
    selected: Option<Id>,
    /// The picked page in History, by its URL.
    picked_page: Option<String>,
    /// Tasks showing their pages under their rows.
    expanded: Vec<Id>,
    query: Entity<TextInput>,
    query_text: String,
    renaming: Option<(Id, Entity<TextInput>)>,
    later_for: Option<LaterFor>,
    rewind: rewind::Page,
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
                rewind::placeholder(section, data.rewind.ai_on),
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            )
        });
        let rewind = rewind::Page::new(&data.rewind, cx);
        window.focus(&match section {
            Section::Rewind => rewind.focus.clone(),
            _ => query.focus_handle(cx),
        });
        let subscriptions = vec![cx.subscribe_in(
            &query,
            window,
            |this: &mut Self, _, event, _, cx| match event {
                TextInputEvent::Changed(text) => {
                    this.query_text = text.clone();
                    this.selected = None;
                    this.picked_page = None;
                    this.later_for = None;
                    if this.section == Section::Rewind {
                        this.rewind_search_changed(cx);
                    }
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
            expanded: Vec::new(),
            query,
            query_text: String::new(),
            renaming: None,
            later_for: None,
            rewind,
            leaving: false,
            list_scroll: ScrollHandle::new(),
            reveal_selected: false,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub fn update_data(&mut self, data: Snapshot, cx: &mut Context<Self>) {
        self.data = data;
        self.rewind_info_changed(cx);
        cx.notify();
    }

    pub fn show_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        self.selected = None;
        self.picked_page = None;
        self.later_for = None;
        self.renaming = None;
        let placeholder = rewind::placeholder(section, self.data.rewind.ai_on);
        self.query
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        cx.notify();
    }

    /// The search, or in Rewind the timeline.
    pub(super) fn focus_search(&self, window: &mut Window, cx: &App) {
        match self.section {
            Section::Rewind => window.focus(&self.rewind.focus),
            _ => window.focus(&self.query.focus_handle(cx)),
        }
    }

    /// The shell closed the Library: fade out, and take no more actions.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.leaving = true;
        self.later_for = None;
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

    /// Escape closes an open Later menu first, then the Library. Rewind
    /// has its own steps first.
    fn close(&mut self, cx: &mut Context<Self>) {
        if self.later_for.take().is_some() {
            cx.notify();
            return;
        }
        if self.section == Section::Rewind && self.rewind_escape(cx) {
            return;
        }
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
        self.searching() && !self.in_history() && self.section != Section::Rewind
    }

    fn visible(&self) -> Vec<&Task> {
        let library = &self.data.library;
        if self.searching_tasks() {
            return library.search(&self.query_text);
        }
        match self.section {
            Section::Archive => library.archived(),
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
        if self.section == Section::Rewind {
            return self.rewind_select(step, cx);
        }
        if self.in_history() {
            let urls: Vec<String> = self.pages().iter().map(|visit| visit.url.clone()).collect();
            let at = self
                .picked_page
                .as_ref()
                .and_then(|picked| urls.iter().position(|url| url == picked))
                .map_or(-1, |at| at as isize);
            if !urls.is_empty() {
                let next = (at + step).clamp(0, urls.len() as isize - 1) as usize;
                self.picked_page = Some(urls[next].clone());
                self.reveal_selected = true;
                cx.notify();
            }
            return;
        }
        let ids: Vec<Id> = self.visible().iter().map(|task| task.id).collect();
        if ids.is_empty() {
            return;
        }
        // With nothing picked yet, the first move picks the first row.
        let at = self
            .selected
            .and_then(|selected| ids.iter().position(|id| *id == selected))
            .map_or(-1, |at| at as isize);
        let next = (at + step).clamp(0, ids.len() as isize - 1) as usize;
        self.selected = Some(ids[next]);
        self.later_for = None;
        self.renaming = None;
        self.reveal_selected = true;
        cx.notify();
    }

    fn open_selected(&mut self, cx: &mut Context<Self>) {
        if self.section == Section::Rewind {
            return self.rewind_enter(cx);
        }
        if self.in_history() {
            let pages = self.pages();
            let picked = self.picked_page.as_ref();
            if let Some(url) = pages
                .iter()
                .find(|visit| Some(&visit.url) == picked)
                .or(pages.first())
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

    /// Delete forgets the selected task, and the next one down takes its
    /// place. History has no way yet to delete a page from Chrome's
    /// history, so Delete does nothing there.
    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        if self.in_history() {
            return;
        }
        let Some(id) = self.selected else {
            return;
        };
        let ids: Vec<Id> = self.visible().iter().map(|task| task.id).collect();
        let at = ids.iter().position(|each| *each == id);
        self.selected = at.and_then(|at| {
            ids.get(at + 1)
                .or_else(|| ids.get(at.checked_sub(1)?))
                .copied()
        });
        self.call(cx, move |shell, cx| shell.forget_task(id, cx));
        cx.notify();
    }

    fn space_name(&self, id: Id) -> String {
        self.data
            .spaces
            .iter()
            .find(|(space, _)| *space == id)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| "A deleted space".into())
    }

    /// Right shows the selected task's pages, Left hides them.
    fn expand_selected(&mut self, expand: bool, cx: &mut Context<Self>) {
        let Some(id) = self.current().map(|task| task.id) else {
            return;
        };
        if self.in_history() || self.expanded.contains(&id) == expand {
            return;
        }
        self.selected = Some(id);
        self.toggle_expanded(id, cx);
    }

    fn toggle_expanded(&mut self, id: Id, cx: &mut Context<Self>) {
        match self.expanded.iter().position(|each| *each == id) {
            Some(at) => {
                self.expanded.remove(at);
            }
            None => self.expanded.push(id),
        }
        cx.notify();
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
        self.renaming = Some((id, input));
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
    /// The sections on the left of the top bar, the search on the right at
    /// `search_width`, or on its own row under the sections when `None`.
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
            .child(ui::search_field(&self.query, focused, theme).children(self.rewind_field_hint(focused)));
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
                    .flex_wrap()
                    .gap(px(space::S1))
                    .children(Section::ALL.into_iter().map(|section| {
                        let n = count(section);
                        NavItem::new(section.id(), section.label(), theme)
                            .selected(self.section == section && !searching)
                            .when(n > 0, |item| item.badge(ui::count(n, theme)))
                            .when_some(
                                self.rewind_nav_chip().filter(|_| section == Section::Rewind),
                                |item, chip| item.badge(chip),
                            )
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

    /// A section's rows in a scrolling column. After a keyboard move, the
    /// child at `picked` scrolls into view.
    fn scroll_list(&mut self, children: Vec<AnyElement>, picked: Option<usize>) -> AnyElement {
        if std::mem::take(&mut self.reveal_selected)
            && let Some(index) = picked
        {
            self.list_scroll.scroll_to_item(index);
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

    /// An empty section's message, in the list's place.
    fn empty_list(&self, empty: EmptyState) -> AnyElement {
        div()
            .id("library-list")
            .flex_1()
            .min_w_0()
            .child(empty)
            .into_any_element()
    }

}

impl Render for LibraryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.data.theme.clone();
        let width = f32::from(window.viewport_size().width);
        let searching = self.searching();
        let search_width =
            (width >= SEARCH_BESIDE_FROM).then(|| (width / 3.).clamp(SEARCH_MIN, SEARCH_MAX));
        let body: AnyElement = match self.section {
            Section::Rewind => self.render_rewind(width, window, cx),
            Section::History => self.render_history(width, cx),
            Section::Downloads if !searching => self.render_downloads(cx),
            _ => self.render_list(width, cx),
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
            .on_action(cx.listener(|this, _: &OpenRewind, window, cx| {
                this.show_section(Section::Rewind, cx);
                this.focus_search(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_selection(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &OpenSelected, _, cx| this.open_selected(cx)))
            .on_action(cx.listener(|this, _: &RemoveSelected, _, cx| this.remove_selected(cx)))
            .on_action(
                cx.listener(|this, _: &ExpandSelected, _, cx| this.expand_selected(true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &CollapseSelected, _, cx| this.expand_selected(false, cx)),
            )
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
