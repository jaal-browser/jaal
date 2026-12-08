//! The Library covers the page area beside the sidebar: History, Archive,
//! Rewind, Later, Saved and Downloads. It is a sheet of glass over the
//! page: the engine blurs the page under it, and the Library draws a tint
//! on top. Search comes first, the sections sit on one row under it, and
//! everything reads down one centered column, so a title and its time are
//! never far apart however wide the window is. A row's actions show in its
//! time's place on hover or when it is selected.
//!
//! It is a GPUI window of its own that the engine keeps over the page, as
//! the command bar is. The shell owns the records (library.rs) and sends a
//! fresh copy whenever they change; every action goes back to the shell.
//!
//! Built from the tokens in theme.rs and the components in ui.rs, with the
//! glass's own row in library_view/row.rs, as the jaal-design skill
//! describes.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnimationExt, AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, KeyBinding,
    KeyDownEvent, Rgba, ScrollHandle, Subscription, WeakEntity, Window, WindowBackgroundAppearance,
    WindowBounds, WindowHandle, WindowKind, WindowOptions, actions, canvas, div, point, prelude::*,
    px, size,
};
use jaal_engine::{Download, Engine, NativeView, Placement, ViewOptions};

use crate::favicons::{Favicons, Ground};
use crate::library::{self, Library, Task};
use crate::log;
use crate::motion;
use crate::shell::Shell;
use crate::sidebar::Id;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{FONT, PAGE_RADIUS, Theme, TypeScale, size as sizes, space};

actions!(
    library_view,
    [
        CloseLibrary,
        SelectNext,
        SelectPrevious,
        OpenSelected,
        RemoveSelected,
        ExpandSelected,
        CollapseSelected
    ]
);

mod downloads_list;
mod history;
mod later_menu;
mod rewind;
mod row;
mod sections;
mod tasks;

const CONTEXT: &str = "Library";
/// The column the search, the sections and the rows share, and its width
/// in a Library from WIDE_FROM across.
const COLUMN: f32 = 760.;
const COLUMN_WIDE: f32 = 840.;
const WIDE_FROM: f32 = 1400.;
/// Below this width a row drops its host to keep the title readable.
const HOST_FROM: f32 = 480.;
/// How much the engine blurs the page under the Library: a Gaussian sigma
/// in DIPs, enough that no word of the page stays readable.
const BLUR: f32 = 40.;
/// The tint over the blurred page, nearly solid: whatever page is behind,
/// it only warms or cools the Library and never colors it. Dark takes more
/// of it: most pages are white, and a thin dark tint over white turns
/// mid-grey.
const TINT_LIGHT: f32 = 0.9;
const TINT_DARK: f32 = 0.92;

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", CloseLibrary, Some(CONTEXT)),
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("up", SelectPrevious, Some(CONTEXT)),
        KeyBinding::new("enter", OpenSelected, Some(CONTEXT)),
        KeyBinding::new("delete", RemoveSelected, Some(CONTEXT)),
        KeyBinding::new("right", ExpandSelected, Some(CONTEXT)),
        KeyBinding::new("left", CollapseSelected, Some(CONTEXT)),
    ]);
}

/// How the Library sits in the engine's window: over the page at
/// `placement`, see-through, with the page under it blurred.
pub(crate) fn view_options(placement: Placement) -> ViewOptions {
    ViewOptions {
        placement,
        visible: true,
        backdrop_blur: BLUR,
        backdrop_inset: 0,
        backdrop_corner_radius: PAGE_RADIUS,
    }
}

/// The space on each side of the Library's column, to where its text
/// starts.
fn gutter(width: f32) -> f32 {
    let column = if width >= WIDE_FROM {
        COLUMN_WIDE
    } else {
        COLUMN
    };
    ((width - column) / 2.).max(space::S4)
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
    /// The section open before this one: where the pill slides from.
    section_from: Section,
    selected: Option<Id>,
    /// The picked page in History, by its URL.
    picked_page: Option<String>,
    /// Tasks showing their pages under their rows, and those whose pages
    /// are folding away.
    expanded: Vec<Id>,
    folding: Vec<Id>,
    query: Entity<TextInput>,
    query_text: String,
    renaming: Option<(Id, Entity<TextInput>)>,
    later_for: Option<LaterFor>,
    /// The Library's own width as last laid out. Hosted inline, the
    /// window is wider than the Library.
    laid_out_width: Rc<Cell<f32>>,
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
        placement: Placement,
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
                    // Even for glass: a child window's surface already
                    // blends over the page by its own alpha, as the command
                    // bar's does.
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
            .attach_view(engine_window, view, view_options(placement))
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
                section.search_prompt(),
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
                    this.later_for = None;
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
            section_from: section,
            selected: None,
            picked_page: None,
            expanded: Vec::new(),
            folding: Vec::new(),
            query,
            query_text: String::new(),
            renaming: None,
            later_for: None,
            laid_out_width: Rc::default(),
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
        self.section_from = self.section;
        self.section = section;
        self.selected = None;
        self.picked_page = None;
        self.later_for = None;
        self.renaming = None;
        self.query.update(cx, |input, cx| {
            input.set_placeholder(section.search_prompt(), cx)
        });
        cx.notify();
    }

    pub(super) fn focus_search(&self, window: &mut Window, cx: &App) {
        window.focus(&self.query.focus_handle(cx));
    }

    /// The composer's "Search the Library for …": the words in the field.
    pub fn search_for(&mut self, query: String, cx: &mut Context<Self>) {
        self.query
            .update(cx, |input, cx| input.set_text(query.clone(), cx));
        self.query_text = query;
        self.selected = None;
        self.picked_page = None;
        cx.notify();
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search_for(String::new(), cx);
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

    /// Escape closes an open menu first, then the Library.
    fn close(&mut self, cx: &mut Context<Self>) {
        if self.later_for.take().is_some() {
            cx.notify();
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

    /// A search across the tasks in Archive, Later and Saved: from every
    /// section but History and Downloads, which search themselves.
    fn searching_tasks(&self) -> bool {
        self.searching() && !matches!(self.section, Section::History | Section::Downloads)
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

    /// A letter typed while a row has the keyboard goes to the search, so
    /// searching never needs a click on the field first.
    fn type_to_search(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke.modifiers;
        if keys.control || keys.alt || keys.platform || keys.function {
            return;
        }
        let Some(typed) = event
            .keystroke
            .key_char
            .as_deref()
            .filter(|typed| !typed.trim().is_empty() && !typed.chars().any(char::is_control))
        else {
            return;
        };
        if self.renaming.is_some() || self.query.focus_handle(cx).is_focused(window) {
            return;
        }
        self.search_for(format!("{}{typed}", self.query_text), cx);
        self.focus_search(window, cx);
        cx.stop_propagation();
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

    /// The glass: the surface's color, thin enough that the blurred page
    /// shows through. The mock has no page to blur, so there it is solid.
    fn sheet(&self) -> Rgba {
        let theme = &self.data.theme;
        if self.engine.is_mock() {
            return theme.surface;
        }
        Rgba {
            a: if theme.dark { TINT_DARK } else { TINT_LIGHT },
            ..theme.surface
        }
    }
}

impl Focusable for LibraryView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl LibraryView {
    /// Keeps `laid_out_width` current, and draws again when it changed.
    fn measure_width(&self) -> impl IntoElement {
        let laid_out = self.laid_out_width.clone();
        canvas(
            move |bounds, window, _| {
                let width = f32::from(bounds.size.width);
                if (laid_out.get() - width).abs() > 0.5 {
                    laid_out.set(width);
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    /// A section's rows in a scrolling column, in a Library `width` wide.
    /// After a keyboard move, the child at `picked` scrolls into view.
    fn scroll_list(
        &mut self,
        children: Vec<AnyElement>,
        picked: Option<usize>,
        width: f32,
    ) -> AnyElement {
        if std::mem::take(&mut self.reveal_selected)
            && let Some(index) = picked
        {
            self.list_scroll.scroll_to_item(index);
        }
        div()
            .id("library-list")
            .size_full()
            // A row's fill reaches a step past the text on both sides.
            .px(px(gutter(width) - space::S2))
            .pb(px(space::S8))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .children(children)
            .into_any_element()
    }

    /// An empty section's message, in the list's place. It rises in like a
    /// list's first row.
    fn empty_list(&self, empty: gpui::Div) -> AnyElement {
        div()
            .id("library-list")
            .size_full()
            .flex()
            .flex_col()
            .child(row::arriving(
                div().size_full().child(empty).into_any_element(),
                self.list_key(),
                0,
            ))
            .into_any_element()
    }

    /// Names the list on screen: a row's arriving sweep plays again only
    /// when this changes, so not on every letter typed or record changed.
    fn list_key(&self) -> usize {
        let section = Section::ALL
            .iter()
            .position(|section| *section == self.section)
            .unwrap_or(0);
        section + if self.searching_tasks() { Section::ALL.len() } else { 0 }
    }
}

impl Render for LibraryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.data.theme.clone();
        let width = match self.laid_out_width.get() {
            laid_out if laid_out > 0. => laid_out,
            _ => f32::from(window.viewport_size().width),
        };
        let body: AnyElement = match self.section {
            Section::History => self.render_history(width, cx),
            Section::Downloads => self.render_downloads(width, cx),
            Section::Rewind if !self.searching() => self.render_rewind(),
            _ => self.render_list(width, cx),
        };
        let inset = gutter(width) - space::S2;
        let head = div()
            .flex_none()
            .px(px(inset))
            .pt(px(space::S6))
            .flex()
            .flex_col()
            .gap(px(space::S3))
            .child(self.render_search(window, cx))
            .child(self.render_sections(width - 2. * inset, window, cx));
        let content = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(head)
            .child(div().flex_1().min_h_0().child(body));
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
        let blur = if self.engine.is_mock() { 0. } else { BLUR };
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &CloseLibrary, _, cx| this.close(cx)))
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
            .on_key_down(cx.listener(Self::type_to_search))
            .size_full()
            .rounded(px(PAGE_RADIUS))
            .relative()
            .child(self.measure_width())
            .child(crate::overlay::body("library", PAGE_RADIUS, blur))
            .bg(self.sheet())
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
    use super::{COLUMN, COLUMN_WIDE, gutter, time_range};
    use crate::theme::space;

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

    #[test]
    fn the_column_is_centered_and_never_wider_than_it_reads_well() {
        // The Library beside the sidebar in a 1366 and a 1920 window.
        assert_eq!(1122. - 2. * gutter(1122.), COLUMN);
        assert_eq!(1676. - 2. * gutter(1676.), COLUMN_WIDE);
    }

    #[test]
    fn a_narrow_library_keeps_a_margin_and_gives_the_rest_to_the_column() {
        assert_eq!(gutter(500.), space::S4);
        assert_eq!(gutter(COLUMN), space::S4);
    }
}
