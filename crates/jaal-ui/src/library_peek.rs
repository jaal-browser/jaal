//! The Library peek: a glass panel that grows out of the Library button
//! over the sidebar and the page, for the quick jobs. A rail names every
//! part of the Library, so the peek also teaches what is in there; the
//! pane beside it lists that part, and Recent shows a little of each. A
//! file drags straight out into a page or a folder, and "Open Library"
//! grows the peek into the full page at the same part.
//!
//! Like the find bar it is a see-through child window over the page, with
//! the engine blurring what is under it, or an inline view in the shared
//! overlay and the mock.

mod model;
mod panes;
mod rewind_strip;

use crate::command_bar::{child_window_options, glass_shadow};
use crate::library_view::{Section, Snapshot};
use crate::log;
use crate::motion;
use crate::rewind::{RecordingPolicy, Store};
use crate::shell::Shell;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{self, Theme, TypeScale, size, space};
use crate::ui;
use gpui::{
    AnimationExt, App, Context, Entity, FocusHandle, Focusable, KeyBinding, KeyDownEvent, Pixels,
    Point, Subscription, WeakEntity, Window, WindowHandle, actions, div, prelude::*, px,
};
use jaal_engine::{DownloadAction, DownloadState, NativeView, Placement, ViewOptions};
use std::rc::Rc;

use model::Item;
pub use model::{Pane, Stretch, stretches};

pub const WIDTH: i32 = 600;
pub const HEIGHT: i32 = 500;
/// The shortest the peek gets in a short window before it stops shrinking.
const MIN_HEIGHT: i32 = 320;
const RAIL: f32 = 164.;
const RADIUS: f32 = 14.;
/// From the window's edge and bottom to the peek: over the sidebar, its
/// corner just above the Library button.
const EDGE: i32 = 8;
const BOTTOM: i32 = 48;
/// Room around the panel for its shadow. The window covers it.
const MARGIN: i32 = 24;
const BLUR: f32 = 28.;
/// How far a press on a file moves before it is a drag.
const DRAG_SLOP: f32 = 5.;

actions!(
    library_peek,
    [
        SelectNext,
        SelectPrevious,
        ShowInLibrary,
        ClosePeek,
        TogglePeek
    ]
);

const CONTEXT: &str = "LibraryPeek";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("up", SelectPrevious, Some(CONTEXT)),
        KeyBinding::new("secondary-enter", ShowInLibrary, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-l", ClosePeek, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-l", TogglePeek, None),
    ]);
}

/// What the peek asks the shell to do.
#[derive(Clone, Debug, PartialEq)]
pub enum PeekAction {
    /// Brings back a tab from Archive, or wakes one from Later.
    OpenTask(crate::sidebar::Id),
    OpenPage(String),
    Download(u32, DownloadAction),
    DragFile(u32),
    CopyFile(u32),
    /// Grows the peek into the Library at a section, searching for the
    /// text.
    Expand(Section, String),
    TurnOnRewind,
    /// Esc and Ctrl+Shift+L: the keyboard goes back to the page.
    Close,
    /// A click elsewhere: the keyboard stays where the user put it.
    Dismiss,
}

/// Today in Rewind, as the shell read it from the store.
#[derive(Clone)]
pub enum RewindToday {
    Off,
    On {
        /// Local midnight, in Unix milliseconds.
        day_start: i64,
        stretches: Rc<Vec<Stretch>>,
        paused: bool,
        store: Option<Rc<Store>>,
        policy: Rc<RecordingPolicy>,
    },
}

#[derive(Clone)]
pub struct PeekData {
    pub snapshot: Snapshot,
    pub rewind: RewindToday,
    /// Where a file from an engine that doesn't send paths would be.
    pub downloads_dir: Option<std::path::PathBuf>,
}

impl PeekData {
    fn stretches(&self) -> &[Stretch] {
        match &self.rewind {
            RewindToday::On { stretches, .. } => stretches,
            RewindToday::Off => &[],
        }
    }
}

/// The peek's height in a window `window_height` tall.
pub fn height(window_height: i32) -> i32 {
    (window_height - BOTTOM - 2 * EDGE).clamp(MIN_HEIGHT, HEIGHT)
}

/// Over the sidebar's bottom corner, on the side the sidebar is on.
pub fn view_options(sidebar_right: bool, height: i32) -> ViewOptions {
    let edge = Some(EDGE - MARGIN);
    ViewOptions {
        placement: Placement {
            left: if sidebar_right { None } else { edge },
            right: if sidebar_right { edge } else { None },
            width: Some(WIDTH + 2 * MARGIN),
            top: None,
            height: Some(height + 2 * MARGIN),
            bottom: Some(BOTTOM - MARGIN),
        },
        visible: true,
        backdrop_blur: BLUR,
        backdrop_inset: MARGIN,
        backdrop_corner_radius: RADIUS,
    }
}

pub struct LibraryPeek {
    shell: WeakEntity<Shell>,
    data: PeekData,
    pane: Pane,
    input: Entity<TextInput>,
    query: String,
    /// The Rewind store's matches for the query: their pages' addresses.
    rewind_matches: Vec<(String, String)>,
    selected: usize,
    /// The row at `selected`, worked out once a frame: each row asks
    /// whether it is the one, and listing a pane filters all of history.
    selected_item: Option<Item>,
    shared: bool,
    height: i32,
    focus: FocusHandle,
    /// A press on a file, until it moves far enough to be a drag.
    press: Option<(u32, Point<Pixels>)>,
    was_active: bool,
    _subscriptions: Vec<Subscription>,
}

impl LibraryPeek {
    /// Opens the peek in its own child window at `pane`, bringing it
    /// forward when `take_focus`.
    pub fn open(
        shell: WeakEntity<Shell>,
        data: PeekData,
        pane: Pane,
        take_focus: bool,
        options: ViewOptions,
        cx: &mut App,
    ) -> Option<(WindowHandle<LibraryPeek>, NativeView)> {
        let height = options.placement.height.unwrap_or(HEIGHT + 2 * MARGIN) - 2 * MARGIN;
        let peek = cx
            .open_window(
                child_window_options(WIDTH + 2 * MARGIN, height + 2 * MARGIN),
                |window, cx| {
                    cx.new(|cx| LibraryPeek::new(shell, data, pane, false, height, window, cx))
                },
            )
            .map_err(|error| log(&format!("ui: library peek window: {error}")))
            .ok()?;
        let view = peek
            .update(cx, |_, window, _| {
                if take_focus {
                    crate::activate(window);
                }
                crate::native_view(window)
            })
            .ok()?;
        Some((peek, view))
    }

    pub(crate) fn new(
        shell: WeakEntity<Shell>,
        data: PeekData,
        pane: Pane,
        shared: bool,
        height: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = data.snapshot.theme.clone();
        let input = cx.new(|cx| {
            TextInput::new(
                pane.placeholder(),
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            )
        });
        window.focus(&input.read(cx).focus_handle(cx));
        let mut subscriptions =
            vec![
                cx.subscribe_in(
                    &input,
                    window,
                    |this, _, event: &TextInputEvent, _, cx| match event {
                        TextInputEvent::Changed(text) => this.set_query(text.clone(), cx),
                        TextInputEvent::Submit(_) => this.open_selected(cx),
                        TextInputEvent::Cancel if this.query.is_empty() => {
                            this.ask(PeekAction::Close, cx)
                        }
                        TextInputEvent::Cancel => {
                            this.input.update(cx, |input, cx| input.set_text("", cx));
                            this.set_query(String::new(), cx);
                        }
                    },
                ),
            ];
        if !shared {
            // In its own window, a click anywhere else takes the keyboard
            // away, which closes the peek, as it does the command bar.
            subscriptions.push(cx.observe_window_activation(window, |this, window, cx| {
                if this.was_active && !window.is_window_active() {
                    this.ask(PeekAction::Dismiss, cx);
                }
                this.was_active = window.is_window_active();
            }));
        }
        Self {
            shell,
            data,
            pane,
            input,
            query: String::new(),
            rewind_matches: Vec::new(),
            selected: 0,
            selected_item: None,
            shared,
            height,
            focus: cx.focus_handle(),
            press: None,
            was_active: false,
            _subscriptions: subscriptions,
        }
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn set_snapshot(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.data.snapshot = snapshot;
        self.clamp_selection();
        cx.notify();
    }

    pub fn set_rewind(&mut self, rewind: RewindToday, cx: &mut Context<Self>) {
        self.data.rewind = rewind;
        self.rewind_matches = self.search_rewind();
        self.clamp_selection();
        cx.notify();
    }

    /// Shows `pane`, as a click on the rail or the shell's Downloads do.
    /// `take_focus` brings the peek's window forward with the keyboard in
    /// its search field; a download that starts on its own leaves the
    /// keyboard where the user is typing.
    pub fn show(
        &mut self,
        pane: Pane,
        take_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pane != pane {
            log(&format!("ui: library peek pane {pane:?}"));
        }
        self.pane = pane;
        self.selected = 0;
        self.input.update(cx, |input, cx| {
            input.set_placeholder(pane.placeholder(), cx);
        });
        self.set_query(self.query.clone(), cx);
        if take_focus {
            crate::activate(window);
            window.focus(&self.input.read(cx).focus_handle(cx));
        }
    }

    fn set_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.query = query;
        self.selected = 0;
        self.rewind_matches = self.search_rewind();
        cx.notify();
    }

    /// The Rewind store's best matches for the query, newest wins ties.
    fn search_rewind(&self) -> Vec<(String, String)> {
        let RewindToday::On {
            store: Some(store),
            policy,
            ..
        } = &self.data.rewind
        else {
            return Vec::new();
        };
        if self.query.trim().is_empty() || !matches!(self.pane, Pane::Recent | Pane::Rewind) {
            return Vec::new();
        }
        let limit = model::SEARCH_GROUP as u32;
        match store.ranked(Some(&self.query), (0, i64::MAX), None, limit, 0, policy) {
            Ok(found) => found
                .into_iter()
                .map(|excerpt| (excerpt.url, excerpt.title))
                .collect(),
            Err(error) => {
                log(&format!("ui: library peek: rewind search: {error}"));
                Vec::new()
            }
        }
    }

    /// The rows the arrows move through, top to bottom.
    fn items(&self) -> Vec<Item> {
        let snapshot = &self.data.snapshot;
        let stretches = self.data.stretches();
        let rewind: Vec<String> = self
            .rewind_matches
            .iter()
            .map(|(url, _)| url.clone())
            .collect();
        match self.pane {
            Pane::Recent if !self.query.trim().is_empty() => model::search(
                &snapshot.library,
                &snapshot.downloads,
                &snapshot.history,
                &rewind,
                &self.query,
            )
            .into_iter()
            .flat_map(|(_, items)| items)
            .collect(),
            Pane::Recent => model::recent_items(&snapshot.library, &snapshot.downloads, stretches),
            pane => model::pane_items(
                pane,
                &snapshot.library,
                &snapshot.downloads,
                &snapshot.history,
                stretches,
                &rewind,
                &self.query,
            ),
        }
    }

    fn clamp_selection(&mut self) {
        let count = self.items().len();
        self.selected = self.selected.min(count.saturating_sub(1));
    }

    fn move_selection(&mut self, step: isize, cx: &mut Context<Self>) {
        let count = self.items().len();
        if count > 0 {
            self.selected = (self.selected as isize + step).rem_euclid(count as isize) as usize;
            cx.notify();
        }
    }

    fn is_selected(&self, item: &Item) -> bool {
        self.selected_item.as_ref() == Some(item)
    }

    fn open_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = self.items().get(self.selected).cloned() {
            self.activate(&item, cx);
        }
    }

    /// What a click or Enter on a row does.
    fn activate(&self, item: &Item, cx: &mut Context<Self>) {
        let action = match item {
            // Chrome opens only a finished file that is still there; a
            // running one keeps the peek open to watch it.
            Item::Download(id) => {
                let done = self.data.snapshot.downloads.iter().any(|download| {
                    download.id == *id
                        && download.state == DownloadState::Complete
                        && download.file_exists
                });
                if !done {
                    return;
                }
                PeekAction::Download(*id, DownloadAction::Open)
            }
            Item::Task(id) => PeekAction::OpenTask(*id),
            Item::Page(url) => PeekAction::OpenPage(url.clone()),
            Item::Stretch(key) => match self.data.stretches().iter().find(|s| s.key == *key) {
                Some(stretch) => PeekAction::OpenPage(stretch.url.clone()),
                None => return,
            },
        };
        self.ask(action, cx);
    }

    fn expand(&self, cx: &mut Context<Self>) {
        self.ask(
            PeekAction::Expand(self.pane.section(), self.query.clone()),
            cx,
        );
    }

    /// Hands `action` to the shell, after this update: the shell may close
    /// the peek, and the peek may be the view asking.
    fn ask(&self, action: PeekAction, cx: &mut Context<Self>) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            let _ = shell.update(cx, |shell, cx| shell.peek_action(action, cx));
        });
    }

    /// Ctrl+C on a selected file copies the file, unless the search field
    /// has text selected to copy.
    fn copy_selected_file(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.key != "c" || !keys.modifiers.secondary() || keys.modifiers.shift {
            return;
        }
        if !self.input.read(cx).selected_range().is_empty() {
            return;
        }
        if let Some(Item::Download(id)) = self.items().get(self.selected) {
            self.ask(PeekAction::CopyFile(*id), cx);
            cx.stop_propagation();
        }
    }

    /// A press on a file: a drag once it moves [`DRAG_SLOP`].
    fn press_file(&mut self, id: u32, at: Point<Pixels>) {
        self.press = Some((id, at));
    }

    fn move_pointer(&mut self, at: Point<Pixels>, pressed: bool, cx: &mut Context<Self>) {
        let Some((id, from)) = self.press else {
            return;
        };
        if !pressed {
            self.press = None;
            return;
        }
        let moved = at - from;
        if f32::from(moved.x).hypot(f32::from(moved.y)) >= DRAG_SLOP {
            self.press = None;
            self.ask(PeekAction::DragFile(id), cx);
        }
    }
}

impl Focusable for LibraryPeek {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl LibraryPeek {
    fn render_rail(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.data.snapshot.theme.clone();
        let item = |pane: Pane, cx: &mut Context<Self>| {
            ui::NavItem::new(pane.id(), pane.label(), &theme)
                .icon(pane.icon())
                .selected(self.pane == pane)
                .when_some(self.badge(pane), |item, badge| item.badge(badge))
                .on_click(cx.listener(move |this, _, window, cx| this.show(pane, true, window, cx)))
        };
        div()
            .w(px(RAIL))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(space::S1 / 2.))
            .p(px(space::S2))
            .border_r_1()
            .border_color(theme.line)
            .child(item(Pane::Recent, cx))
            .child(
                div()
                    .mx(px(space::S2))
                    .my(px(space::S1))
                    .h(px(1.))
                    .bg(theme.line),
            )
            .children(Pane::ALL[1..].iter().map(|pane| item(*pane, cx)))
            .child(div().flex_1())
            .child(
                ui::NavItem::new("peek-open-library", "Open Library", &theme)
                    .icon(crate::icons::EXPAND)
                    .on_click(cx.listener(|this, _, _, cx| this.expand(cx))),
            )
    }

    /// The number or state after a part's name on the rail: how much is in
    /// Archive, what is due in Later, how far the downloads are.
    fn badge(&self, pane: Pane) -> Option<gpui::Div> {
        let theme = &self.data.snapshot.theme;
        let snapshot = &self.data.snapshot;
        let quiet = |text: String| {
            div()
                .ml_auto()
                .caption()
                .text_color(theme.ink_3)
                .child(text)
        };
        match pane {
            Pane::Archive => {
                let count = model::archive(&snapshot.library).len();
                (count > 0).then(|| quiet(count.to_string()))
            }
            Pane::Later => {
                let waiting = snapshot.library.waiting();
                let today_end = panes::end_of_today();
                let due = waiting
                    .iter()
                    .filter(|task| {
                        task.later
                            .as_ref()
                            .is_some_and(|later| later.wake <= today_end)
                    })
                    .count();
                if due > 0 {
                    Some(
                        div()
                            .ml_auto()
                            .caption()
                            .text_color(theme.accent_ink)
                            .child(format!("{due} today")),
                    )
                } else {
                    (!waiting.is_empty()).then(|| quiet(waiting.len().to_string()))
                }
            }
            Pane::Downloads => panes::downloads_badge(&snapshot.downloads, theme),
            Pane::Rewind if matches!(self.data.rewind, RewindToday::Off) => {
                Some(quiet("Off".into()))
            }
            _ => None,
        }
    }

    fn render_footer(&self) -> impl IntoElement + use<> {
        let theme = &self.data.snapshot.theme;
        let searching = !self.query.trim().is_empty();
        let hint = |key: &'static str, text: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(space::S1))
                .child(ui::keycap(key, theme))
                .child(text)
        };
        let drag = div()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .child(ui::icon(crate::icons::GRIP, theme.ink_3))
            .child("Drag a file into a page or a folder");
        let hints: Vec<gpui::AnyElement> = match self.pane {
            _ if searching => vec![
                hint("Enter", "Open").into_any_element(),
                hint("Ctrl Enter", "Every match in the Library").into_any_element(),
            ],
            Pane::Recent => vec![drag.into_any_element()],
            Pane::Downloads => vec![
                drag.into_any_element(),
                hint("Ctrl C", "Copy the file").into_any_element(),
            ],
            Pane::Rewind => vec![hint("Ctrl Enter", "The full timeline").into_any_element()],
            _ => vec![
                hint("Enter", "Open").into_any_element(),
                hint("Ctrl Enter", "Open in the Library").into_any_element(),
            ],
        };
        div()
            .h(px(size::ROW))
            .flex_none()
            .px(px(space::S3))
            .flex()
            .items_center()
            .gap(px(space::S4))
            .border_t_1()
            .border_color(theme.line)
            .caption()
            .text_color(theme.ink_3)
            .children(hints)
    }

    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let searching = !self.query.trim().is_empty();
        match self.pane {
            Pane::Recent if searching => self.render_search(cx),
            Pane::Recent => self.render_recent(window, cx),
            Pane::Rewind if !searching => self.render_rewind(cx),
            pane => self.render_list(pane, cx),
        }
    }
}

impl Render for LibraryPeek {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme: Theme = self.data.snapshot.theme.clone();
        let focused = self.input.focus_handle(cx).is_focused(window);
        self.selected_item = self.items().get(self.selected).cloned();
        let body = self.render_body(window, cx);
        let shortcut = ui::keycap("Ctrl Shift L", &theme);
        div()
            .size_full()
            .relative()
            .p(px(MARGIN as f32))
            .children(glass_shadow(
                MARGIN as f32,
                WIDTH as f32,
                self.height as f32,
                RADIUS,
                theme.pop_shadow.clone(),
            ))
            .font_family(theme::FONT)
            .body()
            .text_color(theme.ink)
            .child(
                div()
                    .id("library-peek")
                    .key_context(CONTEXT)
                    .track_focus(&self.focus)
                    .on_action(
                        cx.listener(|this, _: &SelectNext, _, cx| this.move_selection(1, cx)),
                    )
                    .on_action(
                        cx.listener(|this, _: &SelectPrevious, _, cx| this.move_selection(-1, cx)),
                    )
                    .on_action(cx.listener(|this, _: &ShowInLibrary, _, cx| this.expand(cx)))
                    .on_action(
                        cx.listener(|this, _: &ClosePeek, _, cx| this.ask(PeekAction::Close, cx)),
                    )
                    .capture_key_down(
                        cx.listener(|this, event, _, cx| this.copy_selected_file(event, cx)),
                    )
                    .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                        let pressed = event.pressed_button == Some(gpui::MouseButton::Left);
                        this.move_pointer(event.position, pressed, cx);
                    }))
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, _| this.press = None),
                    )
                    .size_full()
                    .flex()
                    .rounded(px(RADIUS))
                    .overflow_hidden()
                    .when(self.shared, |peek| {
                        // Drawn in the sidebar's window, a click on the
                        // sidebar doesn't move the keyboard, so it closes
                        // the peek here.
                        peek.occlude()
                            .relative()
                            .on_mouse_down_out(
                                cx.listener(|this, _, _, cx| this.ask(PeekAction::Dismiss, cx)),
                            )
                            .child(crate::overlay::body("library-peek", RADIUS, BLUR))
                    })
                    .bg(theme.glass)
                    .border_1()
                    .border_color(theme.glass_edge)
                    .child(self.render_rail(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(div().flex_none().p(px(space::S3)).pb(px(space::S2)).child(
                                ui::search_field(&self.input, focused, &theme).child(shortcut),
                            ))
                            .child(
                                div()
                                    .id("library-peek-pane")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .px(px(space::S3))
                                    .pb(px(space::S3))
                                    .child(body),
                            )
                            .child(self.render_footer()),
                    ),
            )
            .with_animation("library-peek-in", motion::pop_in(), |peek, t| {
                let t = motion::pop(t);
                peek.opacity(t.clamp(0., 1.))
                    .relative()
                    .top(px(motion::mix(10., 0., t)))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_peek_sits_over_the_sidebar_corner_above_the_library_button() {
        let left = view_options(false, HEIGHT);
        assert_eq!(left.placement.left, Some(EDGE - MARGIN));
        assert_eq!(left.placement.right, None);
        assert_eq!(left.placement.bottom, Some(BOTTOM - MARGIN));
        assert_eq!(left.placement.width, Some(WIDTH + 2 * MARGIN));
        assert_eq!(left.placement.height, Some(HEIGHT + 2 * MARGIN));
        assert_eq!(left.backdrop_inset, MARGIN);
        // With the sidebar on the right, from the right edge.
        let right = view_options(true, HEIGHT);
        assert_eq!(
            (right.placement.left, right.placement.right),
            (None, Some(EDGE - MARGIN))
        );
    }

    #[test]
    fn a_short_window_shrinks_the_peek_to_a_floor() {
        assert_eq!(height(900), HEIGHT);
        assert_eq!(height(500), 500 - BOTTOM - 2 * EDGE);
        assert_eq!(height(200), MIN_HEIGHT);
    }
}
