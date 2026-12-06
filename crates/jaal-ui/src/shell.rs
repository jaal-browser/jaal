//! The sidebar, and the state of one browser window.
//!
//! The engine owns the window and the page. This view is a GPUI window that
//! the engine keeps as a child of its own, down the left edge. The command
//! bar is a second GPUI window the engine keeps over the page
//! (`command_bar.rs`). Tabs live in the engine: this view only mirrors what
//! the engine's events say.

mod downloads_view;
mod library_ops;
mod media_view;
#[cfg(feature = "mock")]
mod mock_view;
mod setup;
mod sidebar_view;
mod site_panel;

use crate::overlay::{self, Hosted};

use crate::bar_model::{self, CommandState, OpenTab, Resume, Run, Site};
use crate::close_prompt::{self, ClosePrompt};
use crate::command_bar::{BarContext, BarMode, CommandBar, ThisTab};
use crate::crash_view::CrashView;
use crate::find_bar::{self, FindBar};
use crate::icons;
use crate::log;
use crate::look::Look;
use crate::menu::OpenMenu;
use crate::motion;
use crate::sidebar::{Id, Layout, Place};
use crate::space_editor::SpaceEditor;
use crate::text_input::TextInput;
use crate::theme::{
    self, PAGE_FRAME, PAGE_RADIUS, SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH, SIDEBAR_WIDTH, Theme,
};
use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::{
    App, Bounds, Context, DispatchPhase, Entity, FocusHandle, Focusable, FontWeight, KeyBinding,
    MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, RenderImage,
    ScrollWheelEvent, SharedString, Subscription, Task, UniformListScrollHandle, Window, actions,
    canvas, div, img, linear_color_stop, linear_gradient, prelude::*, px, rgb, svg, uniform_list,
};
use jaal_engine::NativeView;
use jaal_engine::{
    Crash, Engine, Event, ImageId, Key, NavAction, Placement, Rect, Tab, TabCommand, TabState,
    ViewOptions, WindowInfo, WindowState, WindowStyle,
};
use jaal_shared::bench::{frames_enabled, mark};
use jaal_shared::bench_modes::{self as bench, BenchConfig};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

actions!(
    jaal,
    [
        NewTab,
        CloseTab,
        FocusAddress,
        ToggleCommandBar,
        ToggleFullscreen,
        ReopenClosedTab,
        ShowHistory,
        Find,
        FindNext,
        FindPrevious,
        ToggleSidebar,
        Reload,
        ReloadHard,
        GoBack,
        GoForward,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        Print,
        DevTools,
        DevToolsConsole,
        DevToolsInspect,
        ViewSource,
        TaskManager,
        ShowDownloads,
        ClearBrowsingData,
        NextTab,
        PreviousTab,
        SelectTab1,
        SelectTab2,
        SelectTab3,
        SelectTab4,
        SelectTab5,
        SelectTab6,
        SelectTab7,
        SelectTab8,
        SelectLastTab
    ]
);

pub fn bind_keys(cx: &mut App) {
    sidebar_view::bind_keys(cx);
    cx.bind_keys([
        KeyBinding::new("secondary-t", NewTab, None),
        KeyBinding::new("secondary-w", CloseTab, None),
        KeyBinding::new("secondary-l", FocusAddress, None),
        KeyBinding::new("secondary-k", ToggleCommandBar, None),
        KeyBinding::new("f11", ToggleFullscreen, None),
        KeyBinding::new("secondary-shift-t", ReopenClosedTab, None),
        KeyBinding::new("secondary-h", ShowHistory, None),
        KeyBinding::new("secondary-f", Find, None),
        KeyBinding::new("f3", FindNext, None),
        KeyBinding::new("shift-f3", FindPrevious, None),
        KeyBinding::new("secondary-s", ToggleSidebar, None),
        // Chrome's own shortcuts, for when the sidebar has focus. While the
        // page has it they come back from the engine (shortcut_for).
        KeyBinding::new("secondary-r", Reload, None),
        KeyBinding::new("f5", Reload, None),
        KeyBinding::new("secondary-shift-r", ReloadHard, None),
        KeyBinding::new("secondary-f5", ReloadHard, None),
        KeyBinding::new("shift-f5", ReloadHard, None),
        KeyBinding::new("secondary-=", ZoomIn, None),
        KeyBinding::new("secondary-+", ZoomIn, None),
        KeyBinding::new("secondary--", ZoomOut, None),
        KeyBinding::new("secondary-0", ZoomReset, None),
        KeyBinding::new("secondary-p", Print, None),
        KeyBinding::new("f12", DevTools, None),
        KeyBinding::new("secondary-shift-i", DevTools, None),
        KeyBinding::new("secondary-shift-j", DevToolsConsole, None),
        KeyBinding::new("secondary-shift-c", DevToolsInspect, None),
        KeyBinding::new("secondary-u", ViewSource, None),
        KeyBinding::new("shift-escape", TaskManager, None),
        KeyBinding::new("secondary-j", ShowDownloads, None),
        KeyBinding::new("secondary-shift-delete", ClearBrowsingData, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-pagedown", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, None),
        KeyBinding::new("ctrl-pageup", PreviousTab, None),
        KeyBinding::new("secondary-1", SelectTab1, None),
        KeyBinding::new("secondary-2", SelectTab2, None),
        KeyBinding::new("secondary-3", SelectTab3, None),
        KeyBinding::new("secondary-4", SelectTab4, None),
        KeyBinding::new("secondary-5", SelectTab5, None),
        KeyBinding::new("secondary-6", SelectTab6, None),
        KeyBinding::new("secondary-7", SelectTab7, None),
        KeyBinding::new("secondary-8", SelectTab8, None),
        KeyBinding::new("secondary-9", SelectLastTab, None),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("alt-left", GoBack, None),
        KeyBinding::new("alt-right", GoForward, None),
    ]);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("ctrl-cmd-f", ToggleFullscreen, None),
        KeyBinding::new("cmd-[", GoBack, None),
        KeyBinding::new("cmd-]", GoForward, None),
        KeyBinding::new("cmd-g", FindNext, None),
        KeyBinding::new("cmd-shift-g", FindPrevious, None),
    ]);
}

// Windows virtual-key codes, as the engine reports keys.
/// The height of a tab row and of a test row, in DIPs.
const ROW_HEIGHT: f32 = 30.;

const VK_K: u32 = 0x4b;
const VK_L: u32 = 0x4c;
const VK_T: u32 = 0x54;
const VK_W: u32 = 0x57;
const VK_F11: u32 = 0x7a;
const VK_H: u32 = 0x48;
const VK_F: u32 = 0x46;
const VK_G: u32 = 0x47;
const VK_F3: u32 = 0x72;
const VK_S: u32 = 0x53;
const VK_R: u32 = 0x52;
const VK_P: u32 = 0x50;
const VK_I: u32 = 0x49;
const VK_J: u32 = 0x4a;
const VK_C: u32 = 0x43;
const VK_U: u32 = 0x55;
const VK_0: u32 = 0x30;
const VK_1: u32 = 0x31;
const VK_9: u32 = 0x39;
const VK_F5: u32 = 0x74;
const VK_F12: u32 = 0x7b;
const VK_LEFT: u32 = 0x25;
const VK_RIGHT: u32 = 0x27;
const VK_TAB: u32 = 0x09;
const VK_ESCAPE: u32 = 0x1b;
const VK_DELETE: u32 = 0x2e;
const VK_PRIOR: u32 = 0x21;
const VK_NEXT: u32 = 0x22;
const VK_ADD: u32 = 0x6b;
const VK_SUBTRACT: u32 = 0x6d;
const VK_NUMPAD0: u32 = 0x60;
// The keys right of 0 on a US keyboard: =/+ and -/_. Ctrl and + is Ctrl,
// Shift and = there.
const VK_OEM_PLUS: u32 = 0xbb;
const VK_OEM_MINUS: u32 = 0xbd;

/// The strip at the window's left edge that brings a hidden sidebar back:
/// the frame around the page, as wide as it is.
const EDGE: i32 = PAGE_FRAME;
/// Room right of a sliding sidebar for its shadow over the page.
const SLIDE_SHADOW: i32 = 24;

/// How long the pointer may be away before a slid-out sidebar hides again.
const HIDE_AFTER: std::time::Duration = std::time::Duration::from_millis(350);

/// Chrome's history page, until jaal has its own.
const HISTORY_URL: &str = "chrome://history";
/// Chrome's "Delete browsing data", as Ctrl+Shift+Delete opens it.
const CLEAR_DATA_URL: &str = "chrome://settings/clearBrowserData";

fn ctrl(code: u32) -> Key {
    Key {
        code,
        shift: false,
        ctrl: true,
        alt: false,
        meta: false,
    }
}

fn plain(code: u32) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
        meta: false,
    }
}

fn alt(code: u32) -> Key {
    Key {
        alt: true,
        ..plain(code)
    }
}

fn shift(code: u32) -> Key {
    Key {
        shift: true,
        ..plain(code)
    }
}

fn ctrl_shift(code: u32) -> Key {
    Key {
        shift: true,
        ..ctrl(code)
    }
}

/// The shortcuts a page must never get, because the user expects them to
/// work whatever the page does. The engine asks this from the middle of
/// Chrome's key handling, so it only looks the key up.
pub fn is_reserved_shortcut(key: Key) -> bool {
    // Chrome reserves switching tabs too: a page never gets Ctrl+Tab.
    key == ctrl(VK_T)
        || key == ctrl(VK_W)
        || key == ctrl(VK_L)
        || key == ctrl_shift(VK_T)
        || key == ctrl(VK_TAB)
        || key == ctrl_shift(VK_TAB)
        || key == ctrl(VK_NEXT)
        || key == ctrl(VK_PRIOR)
}

/// What a key that came back from the engine does. Reserved keys arrive
/// before the page saw them; the rest only after the page left them alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    NewTab,
    CloseTab,
    FocusAddress,
    ToggleCommandBar,
    ToggleFullscreen,
    ReopenClosedTab,
    ShowHistory,
    Find,
    FindNext,
    FindPrevious,
    ToggleSidebar,
    Reload,
    ReloadHard,
    GoBack,
    GoForward,
    /// One of Chrome's own commands on the active tab: zoom, print,
    /// DevTools, view source, the task manager.
    Command(TabCommand),
    /// The Library, on its downloads (Ctrl+J).
    ShowDownloads,
    /// Chrome's "Delete browsing data" (Ctrl+Shift+Delete).
    ClearBrowsingData,
    NextTab,
    PreviousTab,
    /// Ctrl+1 to Ctrl+8: that tab in the sidebar's order, from 1. Ctrl+9 is
    /// [`Shortcut::LastTab`], as in Chrome.
    SelectTab(usize),
    LastTab,
}

pub fn shortcut_for(key: Key) -> Option<Shortcut> {
    if key == ctrl(VK_T) {
        Some(Shortcut::NewTab)
    } else if key == ctrl_shift(VK_T) {
        Some(Shortcut::ReopenClosedTab)
    } else if key == ctrl(VK_H) {
        Some(Shortcut::ShowHistory)
    } else if key == ctrl(VK_W) {
        Some(Shortcut::CloseTab)
    } else if key == ctrl(VK_L) {
        Some(Shortcut::FocusAddress)
    } else if key == ctrl(VK_K) {
        Some(Shortcut::ToggleCommandBar)
    } else if key.code == VK_F11 && !key.ctrl && !key.alt && !key.shift && !key.meta {
        Some(Shortcut::ToggleFullscreen)
    } else if key == ctrl(VK_S) {
        Some(Shortcut::ToggleSidebar)
    } else if key == ctrl(VK_F) {
        Some(Shortcut::Find)
    } else if key == ctrl(VK_G) || key == plain(VK_F3) {
        Some(Shortcut::FindNext)
    } else if key == ctrl_shift(VK_G) || key == shift(VK_F3) {
        Some(Shortcut::FindPrevious)
    } else if key == ctrl(VK_R) || key == plain(VK_F5) {
        Some(Shortcut::Reload)
    } else if key == ctrl_shift(VK_R) || key == ctrl(VK_F5) || key == shift(VK_F5) {
        Some(Shortcut::ReloadHard)
    } else if key == alt(VK_LEFT) {
        Some(Shortcut::GoBack)
    } else if key == alt(VK_RIGHT) {
        Some(Shortcut::GoForward)
    } else if key == ctrl(VK_OEM_PLUS) || key == ctrl_shift(VK_OEM_PLUS) || key == ctrl(VK_ADD) {
        Some(Shortcut::Command(TabCommand::ZoomIn))
    } else if key == ctrl(VK_OEM_MINUS)
        || key == ctrl_shift(VK_OEM_MINUS)
        || key == ctrl(VK_SUBTRACT)
    {
        Some(Shortcut::Command(TabCommand::ZoomOut))
    } else if key == ctrl(VK_0) || key == ctrl(VK_NUMPAD0) {
        Some(Shortcut::Command(TabCommand::ZoomReset))
    } else if key == ctrl(VK_P) {
        Some(Shortcut::Command(TabCommand::Print))
    } else if key == plain(VK_F12) || key == ctrl_shift(VK_I) {
        Some(Shortcut::Command(TabCommand::DevTools))
    } else if key == ctrl_shift(VK_J) {
        Some(Shortcut::Command(TabCommand::DevToolsConsole))
    } else if key == ctrl_shift(VK_C) {
        Some(Shortcut::Command(TabCommand::DevToolsInspect))
    } else if key == ctrl(VK_U) {
        Some(Shortcut::Command(TabCommand::ViewSource))
    } else if key == shift(VK_ESCAPE) {
        Some(Shortcut::Command(TabCommand::TaskManager))
    } else if key == ctrl(VK_J) {
        Some(Shortcut::ShowDownloads)
    } else if key == ctrl_shift(VK_DELETE) {
        Some(Shortcut::ClearBrowsingData)
    } else if key == ctrl(VK_TAB) || key == ctrl(VK_NEXT) {
        Some(Shortcut::NextTab)
    } else if key == ctrl_shift(VK_TAB) || key == ctrl(VK_PRIOR) {
        Some(Shortcut::PreviousTab)
    } else if key.ctrl && !key.shift && !key.alt && !key.meta && (VK_1..VK_9).contains(&key.code) {
        Some(Shortcut::SelectTab((key.code - VK_1 + 1) as usize))
    } else if key == ctrl(VK_9) {
        Some(Shortcut::LastTab)
    } else {
        None
    }
}

/// A URL as the address field shows it at rest: the host, then the rest.
pub fn split_url(url: &str) -> (String, String) {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    if url.starts_with("file:") {
        // A local file has no host worth showing; its name is what matters.
        let name = rest.rsplit('/').next().unwrap_or(rest);
        return ("file".into(), format!("/{name}"));
    }
    let (host, path) = match rest.find(['/', '?', '#']) {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    let host = host.strip_prefix("www.").unwrap_or(host);
    (
        host.into(),
        if path == "/" {
            String::new()
        } else {
            path.into()
        },
    )
}

/// A tab's row: its title, or the address while the page has none.
pub fn tab_label(title: &str, url: &str) -> String {
    if !title.trim().is_empty() {
        return title.into();
    }
    let (host, path) = split_url(url);
    if host.is_empty() {
        "New tab".into()
    } else {
        format!("{host}{path}")
    }
}

pub struct TabRow {
    pub tab: Tab,
    pub title: SharedString,
    pub url: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// The page's favicon and the engine's ID for it, so a state event with
    /// the same ID doesn't copy the pixels again.
    pub favicon: Option<(ImageId, Arc<RenderImage>)>,
    /// Whether the tab plays sound, and whether it is muted.
    pub audible: bool,
    pub muted: bool,
    /// The page's zoom in percent, 100 when not zoomed.
    pub zoom_percent: u32,
    /// Whether the page is gone, and why. The app draws the crash page.
    pub crash: Crash,
}

/// An extension as the active tab sees it, with its icon ready to draw.
#[derive(Clone)]
pub struct ExtensionRow {
    pub info: jaal_engine::Extension,
    pub icon: Option<Arc<RenderImage>>,
}

/// What a launch asked for, from the environment.
pub struct Config {
    pub urls: Vec<String>,
    /// The engine is bringing the last session back: restored tabs take
    /// their places from the sidebar's file.
    pub restore: bool,
    /// How many fixture rows to show beneath the tabs for the scroll benchmark.
    pub fake_rows: usize,
    pub dark: Option<bool>,
    pub frameless: bool,
    pub shared_overlay: bool,
    /// UI benchmark settings from `JAAL_BENCH_*`.
    pub bench: BenchConfig,
}

pub struct Shell {
    engine: Engine,
    engine_window: jaal_engine::Window,
    /// The latest setup choice, while its import may still apply another engine.
    setup_search_engine: Option<&'static str>,
    #[cfg(windows)]
    pub(crate) pending_update: Option<crate::updates::PendingUpdate>,
    /// This sidebar's own native view.
    view: NativeView,
    tabs: Vec<TabRow>,
    active: Option<Tab>,
    rows: Rc<[SharedString]>,
    scroll: UniformListScrollHandle,
    last_logged_scroll: usize,
    /// This sidebar's GPUI window, for what runs after the command bar
    /// closes and needs it.
    window_handle: gpui::AnyWindowHandle,
    shared_overlay: bool,
    native_modal: bool,
    command_bar: Option<Hosted<CommandBar>>,
    /// The find bar, its view and the tab it searches.
    find_bar: Option<(Hosted<FindBar>, Tab)>,
    /// The crash page over a crashed active tab.
    crash_view: Option<Hosted<CrashView>>,
    /// "Downloads are still running", while Chrome waits for the answer.
    close_prompt: Option<Hosted<ClosePrompt>>,
    /// The user chose "Quit when done": quit once no download runs.
    quit_when_downloads_done: bool,
    /// What the find bar looked for last, for the next Ctrl+F, as in Chrome.
    last_find: String,
    /// The site panel under the address, and its focus for Esc.
    site_panel_open: bool,
    site_panel_focus: FocusHandle,
    /// Where each extension's tile in the panel is.
    extension_tiles: site_panel::TileBounds,
    /// The active tab's extensions, from the engine.
    extensions: Vec<ExtensionRow>,
    /// Extension icons already copied out of the engine, by image ID.
    extension_icons: HashMap<ImageId, Arc<RenderImage>>,
    /// Where the site icon and the pinned extension buttons were drawn last,
    /// in client DIPs: popovers and popups open from there.
    site_button: Rc<Cell<Bounds<Pixels>>>,
    /// Where the engine was last told to hang Chrome's prompts from: the
    /// address field, in client DIPs.
    prompt_anchor: Rc<Cell<Option<Rect>>>,
    extension_buttons: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    info: Option<WindowInfo>,
    /// Favorites, spaces and pinned items, and where it is saved.
    layout: Layout,
    layout_path: Option<PathBuf>,
    /// The window's tabs in the engine's order.
    strip: Vec<Tab>,
    /// Where each open tab belongs.
    places: HashMap<Tab, Place>,
    /// The last session's places by position, until it is back.
    restoring: Option<Vec<Place>>,
    /// The tab each space showed last.
    last_active: HashMap<Id, Tab>,
    /// Set when the sidebar closes the active tab: the engine's next pick
    /// may be in another space, and the sidebar stays in this one.
    hold_space: bool,
    /// The window is closing: nothing more is saved.
    closing: bool,
    menu: Option<OpenMenu>,
    /// Holds the keyboard while a menu is open, for Esc.
    menu_focus: FocusHandle,
    space_editor: Option<Entity<SpaceEditor>>,
    /// Whether the space editor's icon picker is open: the window reaches
    /// further for it. The editor says so, since it can't be read while it
    /// is the one asking.
    space_editor_picker: bool,
    /// How wide the sidebar's window must be for an open submenu; 0 when
    /// none is.
    menu_reach: i32,
    /// The tab the media player above the foot shows.
    media: Option<media_view::Media>,
    /// The Library's records and its file.
    library: crate::library::Library,
    library_path: Option<PathBuf>,
    /// The Library's window over the page, while it is open.
    library_view: Option<Hosted<crate::library_view::LibraryView>>,
    /// What each open tab showed, for the Journal.
    tracks: HashMap<Tab, library_ops::Track>,
    toast: Option<library_ops::Toast>,
    /// Tabs back from Later that haven't been looked at yet.
    woke: std::collections::HashSet<Tab>,
    /// How many tabs went to the Library since it was last opened.
    archived_line: usize,
    /// Where the page is, for the Library over it.
    page_placement: Placement,
    /// A tab came to the front while the Library was open: it closes once
    /// the event is handled.
    pending_library_close: bool,
    /// The color the last new folder took; the next takes the one after.
    last_folder_color: crate::sidebar::FolderColor,
    /// The folder being renamed, with its field.
    renaming: Option<(Id, Entity<TextInput>, Subscription)>,
    focus_rename: bool,
    dark: bool,
    /// The layout last given to the engine, and the sidebar's width then.
    layout_mode: Option<LayoutMode>,
    applied_width: i32,
    applied_reach: i32,
    /// The side the layout was last applied for.
    applied_right: bool,
    /// While the sidebar's edge is dragged: where the drag started, in
    /// DIPs, and the width then.
    resizing: Option<(f32, i32)>,
    /// With the sidebar hidden: it is out over the page, after the pointer
    /// touched the window's left edge or the address field was asked for.
    sidebar_out: bool,
    /// The pointer is over the slid-out sidebar.
    sidebar_hovered: bool,
    /// The window's profile's recent downloads, newest first.
    downloads: Vec<jaal_engine::Download>,
    /// The downloads popover is open, with this focus for Esc.
    downloads_open: bool,
    downloads_focus: FocusHandle,
    /// Hides a slid-out sidebar once the pointer has been away a moment.
    hide_task: Option<Task<()>>,
    /// The slid-out sidebar moving: in (`true`) or away, since when, and
    /// the frames drawn so far (logged, so a check can tell it moved).
    slide: Option<(bool, std::time::Instant, u32)>,
    /// A sideways swipe over the sidebar, as it goes (swipe.rs).
    swipe: crate::swipe::Swipe,
    /// Which way the last space switch went: 1 to a space further right,
    /// -1 further left. Rows coming in start on that side.
    space_shift: f32,
    /// The window's colors fading from the last space's hues, since when.
    color_change: Option<(Look, std::time::Instant)>,
    theme: Theme,
    bench: BenchConfig,
    /// The first tab has finished loading once.
    first_load_marked: bool,
    #[cfg(feature = "mock")]
    mock_loads: Option<Task<()>>,
    /// A scroll run is going: `render` marks frames.
    bench_running: bool,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(
        engine: Engine,
        engine_window: jaal_engine::Window,
        config: &Config,
        mut events: UnboundedReceiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let dark = config.dark.unwrap_or_else(|| {
            matches!(
                window.appearance(),
                gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
            )
        });
        let profile_dir = match engine.profile_dir(engine_window) {
            Ok(dir) => Some(dir),
            Err(error) => {
                log(&format!(
                    "ui: no profile folder, the sidebar won't be saved: {error}"
                ));
                None
            }
        };
        let layout_path = profile_dir.as_deref().map(Layout::path);
        let (library, library_path) = Shell::load_library(profile_dir.as_deref());
        let layout = layout_path.as_deref().map(Layout::load).unwrap_or_default();
        let space = layout.active();
        let theme = Theme::of_space(space, dark);
        let restoring = config.restore.then(|| layout.tabs.clone());
        let view = if engine.is_mock() {
            NativeView::from_raw(std::ptr::null_mut())
        } else {
            crate::native_view(window)
        };
        let shared_overlay = !engine.is_mock()
            && config.shared_overlay
            && overlay::attach(engine, engine_window, window);
        mark(if shared_overlay {
            "overlay_shared"
        } else {
            "overlay_fix_a"
        });

        let subscriptions = vec![
            // A click on the page takes the keyboard from the sidebar: what
            // floats over the sidebar closes, as a menu does on a click
            // outside it.
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.close_site_panel(cx);
                    this.close_menu(cx);
                    this.close_downloads(cx);
                }
            }),
        ];

        #[cfg(feature = "mock")]
        let subscriptions = if engine.is_mock() {
            let mut subscriptions = subscriptions;
            subscriptions.push(cx.observe_window_bounds(window, |this, window, cx| {
                this.mock_window_changed(window, cx);
            }));
            subscriptions
        } else {
            subscriptions
        };

        // Engine events arrive from Chromium's loop, outside any GPUI update,
        // so they cross over on a channel.
        cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = events.next().await {
                let alive = this.update_in(cx, |this, window, cx| {
                    this.on_engine_event(event, window, cx)
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        log(&format!("ui: {} test rows", config.fake_rows));
        let mut this = Self {
            engine,
            engine_window,
            setup_search_engine: None,
            #[cfg(windows)]
            pending_update: None,
            view,
            tabs: Vec::new(),
            active: None,
            rows: jaal_shared::fake_rows(config.fake_rows)
                .into_iter()
                .map(|row| row.title.into())
                .collect(),
            scroll: UniformListScrollHandle::new(),
            last_logged_scroll: 0,
            window_handle: window.window_handle(),
            shared_overlay,
            native_modal: false,
            command_bar: None,
            find_bar: None,
            crash_view: None,
            close_prompt: None,
            quit_when_downloads_done: false,
            last_find: String::new(),
            site_panel_open: false,
            site_panel_focus: cx.focus_handle(),
            extension_tiles: Default::default(),
            extensions: Vec::new(),
            extension_icons: HashMap::new(),
            site_button: Rc::default(),
            prompt_anchor: Rc::default(),
            extension_buttons: Rc::default(),
            info: None,
            layout,
            layout_path,
            strip: Vec::new(),
            places: HashMap::new(),
            restoring,
            last_active: HashMap::new(),
            hold_space: false,
            closing: false,
            menu: None,
            menu_focus: cx.focus_handle(),
            space_editor: None,
            space_editor_picker: false,
            menu_reach: 0,
            media: None,
            library,
            library_path,
            library_view: None,
            tracks: HashMap::new(),
            toast: None,
            woke: std::collections::HashSet::new(),
            archived_line: 0,
            page_placement: Placement::inset(SIDEBAR_WIDTH, PAGE_FRAME, PAGE_FRAME, PAGE_FRAME),
            pending_library_close: false,
            // Gray, so the first new folder is amber, the design's first.
            last_folder_color: crate::sidebar::FolderColor::Gray,
            renaming: None,
            focus_rename: false,
            dark,
            layout_mode: None,
            applied_width: 0,
            applied_reach: 0,
            applied_right: false,
            resizing: None,
            sidebar_out: false,
            sidebar_hovered: false,
            downloads: Vec::new(),
            downloads_open: false,
            downloads_focus: cx.focus_handle(),
            hide_task: None,
            slide: None,
            space_shift: 1.,
            swipe: crate::swipe::Swipe::default(),
            color_change: None,
            theme,
            bench: config.bench.clone(),
            first_load_marked: false,
            #[cfg(feature = "mock")]
            mock_loads: None,
            bench_running: false,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        if engine.is_mock() {
            #[cfg(feature = "mock")]
            this.prepare_mock_window(window, cx);
        } else if !shared_overlay {
            this.engine
                .attach_view(
                    engine_window,
                    view,
                    ViewOptions::opaque(Placement {
                        left: Some(0),
                        top: Some(0),
                        bottom: Some(0),
                        width: Some(SIDEBAR_WIDTH),
                        ..Placement::default()
                    }),
                )
                .expect("attach the sidebar");
        }
        if !engine.is_mock() {
            this.engine
                .set_window_style(
                    engine_window,
                    WindowStyle {
                        background_top: theme::argb(this.theme.chrome_top),
                        background_bottom: theme::argb(this.theme.chrome_bottom),
                        page_corner_radius: PAGE_RADIUS,
                        page_shadow_color: theme::argb(this.theme.card_shadow),
                        page_shadow_blur: 10.,
                        page_shadow_offset_y: 2.,
                        page_outline_color: theme::argb(this.theme.card_outline),
                    },
                )
                .expect("style the window");
        }
        this.start_library_clock(cx);
        this
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn tabs(&self) -> &[TabRow] {
        &self.tabs
    }

    fn active_row(&self) -> Option<&TabRow> {
        self.tabs.iter().find(|row| Some(row.tab) == self.active)
    }

    fn on_engine_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        let event_kind = match &event {
            Event::TabInserted(_) => EventKind::Inserted,
            _ => EventKind::Other,
        };
        match event {
            #[cfg(feature = "mock")]
            Event::WindowClosed(closed)
                if self.engine.is_mock() && closed == self.engine_window =>
            {
                window.remove_window();
                cx.quit();
            }
            Event::TabInserted(state) | Event::TabState(state) => {
                if matches!(event_kind, EventKind::Inserted) {
                    self.on_tab_inserted(state.tab, state.index);
                }
                let loaded = !state.loading && !state.url.is_empty();
                #[cfg(feature = "mock")]
                if self.engine.is_mock() && state.loading {
                    self.schedule_mock_loads(cx);
                }
                self.on_tab_state(state, cx);
                if loaded && !self.first_load_marked {
                    self.first_load_marked = true;
                    mark("first_load");
                    self.start_frame_bench(window, cx);
                }
            }
            Event::TabRemoved {
                tab,
                window_closing,
            } => {
                self.journal_tab(tab, window_closing, cx);
                self.on_tab_removed(tab, window_closing);
                if self.find_bar_tab() == Some(tab) {
                    self.close_find_bar(false, cx);
                }
                self.tabs.retain(|row| row.tab != tab);
                if self.media.is_some_and(|media| media.tab == tab) {
                    self.media = self.audible_fallback();
                }
                if self.active == Some(tab) {
                    self.active = None;
                }
                cx.notify();
            }
            Event::Key { key, .. } => {
                if let Some(shortcut) = shortcut_for(key) {
                    self.run_shortcut(shortcut, window, cx);
                }
            }
            Event::ExtensionsChanged => self.refresh_extensions(cx),
            Event::SuggestionsChanged(changed) if changed == self.engine_window => {
                if let Some(bar) = &self.command_bar {
                    match self.engine.suggestions(changed) {
                        Ok(suggestions) => {
                            bar.entity
                                .update(cx, |bar, cx| bar.set_suggestions(suggestions, cx));
                        }
                        Err(error) => log(&format!("ui: could not read suggestions: {error}")),
                    }
                }
            }
            Event::DownloadsChanged => {
                self.refresh_downloads(cx);
                self.quit_if_downloads_done();
            }
            Event::CloseWithDownloads {
                window: asking,
                downloads,
            } if asking == self.engine_window => self.open_close_prompt(downloads, cx),
            Event::DownloadStarted(started) if started == self.engine_window => {
                self.on_download_started(window, cx)
            }
            Event::FindResult {
                tab,
                matches,
                active,
                last,
            } => {
                if last {
                    log(&format!("ui: found {active} of {matches}"));
                }
                if let Some((bar, searched)) = &self.find_bar
                    && *searched == tab
                {
                    bar.entity
                        .update(cx, |bar, cx| bar.set_result(matches, active, cx));
                }
            }
            Event::TabMoved { tab, index } => {
                self.on_tab_moved(tab, index);
                cx.notify();
            }
            Event::SessionRestored(restored) if restored == self.engine_window => {
                self.on_session_restored();
                log(&format!("ui: session restored, {} tabs", self.tabs.len()));
                // A first start, or a last session with no tabs.
                if self.tabs.is_empty() {
                    self.open_tab("about:blank", cx);
                }
            }
            Event::WindowState(info) if info.window == self.engine_window => {
                self.info = Some(info);
                self.apply_layout(cx);
                cx.notify();
            }
            Event::NativeModal { window, active }
                if window == self.engine_window && self.shared_overlay =>
            {
                self.native_modal = active;
                if active {
                    self.close_command_bar(false, cx);
                    self.close_menu(cx);
                    self.close_site_panel(cx);
                    self.close_downloads(cx);
                    self.close_space_editor(cx);
                }
                cx.notify();
            }
            _ => {}
        }
    }

    fn on_tab_state(&mut self, state: TabState, cx: &mut Context<Self>) {
        let title: SharedString = tab_label(&state.title, &state.url).into();
        let index = match self.tabs.iter().position(|row| row.tab == state.tab) {
            Some(index) => index,
            None => {
                self.tabs.push(TabRow {
                    tab: state.tab,
                    title: title.clone(),
                    url: String::new(),
                    loading: false,
                    can_go_back: false,
                    can_go_forward: false,
                    favicon: None,
                    audible: false,
                    muted: false,
                    zoom_percent: 100,
                    crash: Crash::None,
                });
                self.tabs.len() - 1
            }
        };
        self.track_page(state.tab, &state.url, &state.title);
        let current = self.tabs[index].favicon.take();
        let favicon = self.favicon_for(state.favicon, current);
        let row = &mut self.tabs[index];
        row.title = title;
        row.url = state.url;
        row.loading = state.loading;
        row.can_go_back = state.can_go_back;
        row.can_go_forward = state.can_go_forward;
        row.favicon = favicon;
        row.muted = state.muted;
        row.zoom_percent = state.zoom_percent;
        let crash_changed = row.crash != state.crash;
        row.crash = state.crash;
        if crash_changed {
            log(&format!("ui: tab crash {:?}", state.crash));
        }
        if row.audible != state.audible {
            row.audible = state.audible;
            self.on_tab_audio(state.tab, state.audible);
        }
        if state.active && self.active != Some(state.tab) {
            self.track_front(self.active, state.tab);
            if self.pending_library_close {
                self.close_library(false, cx);
            }
            self.active = Some(state.tab);
            // Find belongs to the page it searched, as in Chrome's tabs.
            if self.find_bar_tab().is_some_and(|tab| tab != state.tab) {
                self.close_find_bar(false, cx);
            }
            self.on_active_changed(state.tab, cx);
            // Badges and icons are per tab.
            self.refresh_extensions(cx);
        }
        self.sync_crash_view(cx);
        cx.notify();
    }

    // Crashes, and closing with downloads --------------------------------------

    /// Shows the crash page while the active tab's page is gone, and takes it
    /// away once it isn't.
    fn sync_crash_view(&mut self, cx: &mut Context<Self>) {
        let crashed = self
            .active_row()
            .filter(|row| row.crash != Crash::None)
            .map(|row| (row.tab, row.crash, split_url(&row.url).0));
        match (crashed, &self.crash_view) {
            (None, None) => {}
            (None, Some(_)) => self.close_crash_view(cx),
            // Another crashed tab became active, or this one crashed again.
            (Some((tab, crash, host)), Some(page)) => {
                page.entity
                    .update(cx, |page, cx| page.show(tab, crash, host, cx));
            }
            (Some((tab, crash, host)), None) => {
                if self.shared_overlay || self.engine.is_mock() {
                    self.later_in_window(cx, move |this, window, cx| {
                        let shell = cx.entity().downgrade();
                        let active = this.info.is_some_and(|info| info.active);
                        let page = cx.new(|cx| {
                            CrashView::new(
                                shell,
                                tab,
                                crash,
                                host,
                                this.theme.clone(),
                                active,
                                window,
                                cx,
                            )
                        });
                        this.crash_view = Some(Hosted::inline(page));
                        log("ui: crash page shown");
                        cx.notify();
                    });
                    return;
                }
                let page = CrashView::open(
                    cx.entity().downgrade(),
                    self.engine,
                    self.engine_window,
                    tab,
                    crash,
                    host,
                    self.theme.clone(),
                    self.page_placement,
                    self.info.is_some_and(|info| info.active),
                    cx,
                )
                .and_then(|(child, view)| Hosted::attached(child, view, cx));
                match page {
                    Some(opened) => {
                        log("ui: crash page shown");
                        self.crash_view = Some(opened);
                    }
                    None => log("ui: could not show the crash page"),
                }
            }
        }
    }

    fn close_crash_view(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.crash_view.take() else {
            return;
        };
        log("ui: crash page gone");
        page.close(self.engine, self.engine_window, cx);
        cx.notify();
    }

    /// The crash page's Reload: loads the crashed page again, which brings
    /// its renderer back.
    pub fn reload_crashed(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let _ = self.engine.navigate(tab, NavAction::Reload);
        let _ = self.engine.focus_page(self.engine_window);
        cx.notify();
    }

    fn open_close_prompt(&mut self, downloads: u32, cx: &mut Context<Self>) {
        // A second question replaces the first; the engine already counted
        // the first as "keep downloading".
        self.close_close_prompt(cx);
        self.close_command_bar(false, cx);
        if self.shared_overlay || self.engine.is_mock() {
            self.later_in_window(cx, move |this, window, cx| {
                let shell = cx.entity().downgrade();
                let prompt =
                    cx.new(|cx| ClosePrompt::new(shell, downloads, this.theme.clone(), window, cx));
                crate::activate(window);
                this.close_prompt = Some(Hosted::inline(prompt));
                log(&format!("ui: close prompt for {downloads} downloads"));
                cx.notify();
            });
            return;
        }
        let prompt = ClosePrompt::open(
            cx.entity().downgrade(),
            self.engine,
            self.engine_window,
            downloads,
            self.theme.clone(),
            self.page_left(),
            self.page_right(),
            cx,
        )
        .and_then(|(child, view)| Hosted::attached(child, view, cx));
        match prompt {
            Some(opened) => {
                log(&format!("ui: close prompt for {downloads} downloads"));
                self.close_prompt = Some(opened);
            }
            None => {
                // With no way to ask, keep the downloads: closing would lose
                // them without the user knowing.
                log("ui: could not ask about the downloads; keeping them");
                let _ = self.engine.confirm_close(self.engine_window, false);
            }
        }
    }

    fn close_close_prompt(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self.close_prompt.take() else {
            return;
        };
        prompt.close(self.engine, self.engine_window, cx);
        cx.notify();
    }

    /// The user answered "Downloads are still running".
    pub fn answer_close_prompt(&mut self, answer: close_prompt::Answer, cx: &mut Context<Self>) {
        use close_prompt::Answer;
        self.close_close_prompt(cx);
        let close = answer == Answer::CloseNow;
        self.quit_when_downloads_done = answer == Answer::QuitWhenDone;
        if let Err(error) = self.engine.confirm_close(self.engine_window, close) {
            log(&format!("ui: could not answer the close prompt: {error}"));
        }
        if !close {
            let _ = self.engine.focus_page(self.engine_window);
        }
        cx.notify();
    }

    /// After "Quit when done": quits once the last running download ends,
    /// however it ends.
    fn quit_if_downloads_done(&mut self) {
        if !self.quit_when_downloads_done {
            return;
        }
        let running = self
            .downloads
            .iter()
            .any(|download| download.state == jaal_engine::DownloadState::InProgress);
        if !running {
            log("ui: downloads done, quitting");
            self.quit_when_downloads_done = false;
            let _ = self.engine.quit();
        }
    }

    /// Asks the engine for the active tab's extensions again, for the
    /// address's pinned buttons and the site panel.
    fn refresh_extensions(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.active else {
            return;
        };
        let extensions = match self.engine.extensions(tab) {
            Ok(extensions) => extensions,
            Err(error) => {
                log(&format!("ui: could not list extensions: {error}"));
                return;
            }
        };
        let mut icons = HashMap::new();
        let rows: Vec<ExtensionRow> = extensions
            .into_iter()
            .map(|info| {
                let icon = info.icon.and_then(|id| {
                    let icon = match self.extension_icons.get(&id) {
                        Some(icon) => Some(icon.clone()),
                        None => self.engine.copy_image(id).ok().and_then(render_image),
                    }?;
                    icons.insert(id, icon.clone());
                    Some(icon)
                });
                ExtensionRow { info, icon }
            })
            .collect();
        // Only the icons still in use stay copied.
        self.extension_icons = icons;
        log(&format!("ui: {} extensions", rows.len()));
        self.extensions = rows;
        cx.notify();
    }

    /// What a click on the extension's button does in Chrome. `anchor` is
    /// where the button is, in client DIPs; its popup drops down from there.
    pub fn run_extension(&mut self, id: &str, anchor: Rect, _cx: &mut Context<Self>) {
        let Some(tab) = self.active else {
            return;
        };
        match self.engine.run_extension_action(tab, id, anchor) {
            Ok(()) => log(&format!("ui: ran extension {id}")),
            Err(error) => log(&format!("ui: could not run extension {id}: {error}")),
        }
    }

    pub fn set_extension_pinned(&mut self, id: &str, pinned: bool, _cx: &mut Context<Self>) {
        log(&format!("ui: extension {id} pinned {pinned}"));
        // The change comes back as an ExtensionsChanged event.
        if let Err(error) = self
            .engine
            .set_extension_pinned(self.engine_window, id, pinned)
        {
            log(&format!("ui: could not pin extension {id}: {error}"));
        }
    }

    pub fn open_tab(&mut self, url: &str, _cx: &mut Context<Self>) {
        if let Err(error) = self.engine.open_tab(self.engine_window, url, true) {
            log(&format!("ui: could not open {url}: {error}"));
        }
    }

    /// A pinned extension's button in the address: its icon, its badge, and
    /// a click that runs it.
    fn render_extension_button(
        &self,
        row: &ExtensionRow,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let id = row.info.id.clone();
        let buttons = self.extension_buttons.clone();
        let measured = id.clone();
        let badge = row.info.badge.clone();
        let badge_color = parse_hex_color(&row.info.badge_color).unwrap_or(0x5f6368);
        div()
            .id(SharedString::from(format!("extension-button-{id}")))
            .relative()
            .size(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .hover(|style| style.bg(theme.line))
            .on_click(cx.listener(move |this, _, window, cx| {
                // The field's own click would start editing the address.
                cx.stop_propagation();
                let anchor = this
                    .extension_buttons
                    .borrow()
                    .get(&id)
                    .map(|bounds| bounds_to_rect(*bounds, this.sidebar_origin_x(window)));
                if let Some(anchor) = anchor {
                    this.run_extension(&id, anchor, cx);
                }
            }))
            .child(
                canvas(
                    move |bounds, _, _| {
                        buttons.borrow_mut().insert(measured, bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(favicon(&row.info.name, row.icon.as_ref(), theme))
            .when(!badge.is_empty(), |button| {
                // Chrome's badge: the extension's color, white text, over the
                // icon's bottom-right corner.
                button.child(
                    div()
                        .absolute()
                        .right(px(-3.))
                        .bottom(px(-1.))
                        .h(px(12.))
                        .min_w(px(12.))
                        .px(px(2.5))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .bg(rgb(badge_color))
                        .text_size(px(8.5))
                        .line_height(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(gpui::white())
                        .child(badge),
                )
            })
    }

    /// The icon a tab shows after a state event that named `id`.
    fn favicon_for(
        &self,
        id: Option<ImageId>,
        current: Option<(ImageId, Arc<RenderImage>)>,
    ) -> Option<(ImageId, Arc<RenderImage>)> {
        let id = id?;
        if current.as_ref().is_some_and(|(known, _)| *known == id) {
            return current;
        }
        match self.engine.copy_image(id) {
            Ok(image) => match render_image(image) {
                Some(render) => Some((id, render)),
                None => {
                    log(&format!("ui: favicon {} has a wrong size", id.0));
                    current
                }
            },
            // The icon changed again before this event arrived; the event
            // with the newer ID is already on its way. Keep what's shown.
            Err(jaal_engine::Error::Gone) => current,
            Err(error) => {
                log(&format!("ui: could not copy favicon {}: {error}", id.0));
                current
            }
        }
    }

    /// What the engine paints around the page, in the active space's colors.
    fn apply_window_style(&self) {
        let _ = self
            .engine
            .set_window_paint(self.engine_window, &self.theme.paint);
        let page_alone = self.layout_mode == Some(LayoutMode::PageAlone);
        let _ = self.engine.set_window_style(
            self.engine_window,
            WindowStyle {
                background_top: theme::argb(self.theme.chrome_top),
                background_bottom: theme::argb(self.theme.chrome_bottom),
                page_corner_radius: if page_alone { 0. } else { PAGE_RADIUS },
                page_shadow_color: theme::argb(self.theme.card_shadow),
                page_shadow_blur: 10.,
                page_shadow_offset_y: 2.,
                page_outline_color: theme::argb(self.theme.card_outline),
            },
        );
    }

    /// With the sidebar: the page is a card inside a frame of chrome. In
    /// fullscreen the page takes the whole window and the sidebar hides.
    /// Hidden (compact), the page takes the window inside the frame, and the
    /// sidebar is a strip at the left edge that slides back over the page.
    fn apply_layout(&mut self, cx: &mut Context<Self>) {
        let Some(info) = self.info else { return };
        let mode = if info.state == WindowState::Fullscreen {
            LayoutMode::PageAlone
        } else if !self.layout.compact {
            LayoutMode::SidebarAndPage
        } else if self.sidebar_out {
            LayoutMode::SidebarOut
        } else {
            LayoutMode::SidebarHidden
        };
        let width = self.sidebar_width();
        // While the site panel is open the sidebar's window reaches over the
        // page for it; outside the sidebar it is clear.
        let reach = if self.site_panel_open {
            site_panel::reach()
        } else if self.space_editor.is_some() {
            crate::space_editor::reach(self.space_editor_picker)
        } else {
            self.menu_reach
        };
        let right = self.layout.sidebar_right;
        if self.layout_mode == Some(mode)
            && self.applied_width == width
            && self.applied_reach == reach
            && self.applied_right == right
        {
            return;
        }
        self.applied_right = right;
        self.applied_reach = reach;
        if self.layout_mode != Some(mode) {
            log(&format!("ui: layout {mode:?}"));
        }
        self.layout_mode = Some(mode);
        self.applied_width = width;
        let sidebar = |width: i32| Placement {
            left: (!right).then_some(0),
            right: right.then_some(0),
            top: Some(0),
            bottom: Some(0),
            width: Some(width),
            ..Placement::default()
        };
        let (view, page) = match mode {
            LayoutMode::SidebarAndPage => (
                ViewOptions::opaque(sidebar(width.max(reach))),
                if right {
                    Placement::inset(PAGE_FRAME, PAGE_FRAME, width, PAGE_FRAME)
                } else {
                    Placement::inset(width, PAGE_FRAME, PAGE_FRAME, PAGE_FRAME)
                },
            ),
            LayoutMode::PageAlone => (
                ViewOptions {
                    visible: false,
                    ..ViewOptions::opaque(sidebar(width))
                },
                Placement::inset(0, 0, 0, 0),
            ),
            LayoutMode::SidebarHidden => (
                ViewOptions::opaque(sidebar(EDGE)),
                Placement::inset(PAGE_FRAME, PAGE_FRAME, PAGE_FRAME, PAGE_FRAME),
            ),
            // Over the page, with room for its shadow: the view's clear
            // pixels show the page through.
            LayoutMode::SidebarOut => (
                ViewOptions::opaque(sidebar((width + SLIDE_SHADOW).max(reach))),
                Placement::inset(PAGE_FRAME, PAGE_FRAME, PAGE_FRAME, PAGE_FRAME),
            ),
        };
        if !self.shared_overlay {
            let _ = self.engine.update_view(self.engine_window, self.view, view);
        }
        let _ = self.engine.set_page_placement(self.engine_window, page);
        self.place_library(page);
        if let Some((bar, _)) = &self.find_bar
            && let Some((_, view)) = bar.child
        {
            let _ = self.engine.update_view(
                self.engine_window,
                view,
                find_bar::view_options(self.page_right()),
            );
        }
        self.apply_window_style();
        if mode == LayoutMode::PageAlone {
            self.close_command_bar(false, cx);
        }
        cx.notify();
    }

    /// Where the page's left edge is, for what centers over the page.
    fn page_left(&self) -> i32 {
        match self.layout_mode {
            Some(LayoutMode::SidebarAndPage) | None if !self.layout.sidebar_right => {
                self.sidebar_width()
            }
            Some(LayoutMode::PageAlone) => 0,
            _ => PAGE_FRAME,
        }
    }

    /// How far the page's right edge is from the window's.
    fn page_right(&self) -> i32 {
        match self.layout_mode {
            Some(LayoutMode::SidebarAndPage) | None if self.layout.sidebar_right => {
                self.sidebar_width()
            }
            Some(LayoutMode::PageAlone) => 0,
            _ => PAGE_FRAME,
        }
    }

    fn sidebar_origin_x(&self, window: &Window) -> i32 {
        if self.shared_overlay {
            return 0;
        }
        self.info.map_or(0, |info| {
            sidebar_origin_x(
                self.layout.sidebar_right,
                info.client_width,
                window.viewport_size().width,
            )
        })
    }

    /// Puts the sidebar at the window's other edge, and remembers it.
    pub(super) fn set_sidebar_right(&mut self, right: bool, cx: &mut Context<Self>) {
        if self.layout.sidebar_right == right {
            return;
        }
        self.layout.sidebar_right = right;
        log(&format!(
            "ui: sidebar on the {}",
            if right { "right" } else { "left" }
        ));
        self.close_command_bar(false, cx);
        self.apply_layout(cx);
        self.save_layout();
    }

    /// The sidebar's width in DIPs.
    pub(crate) fn sidebar_width(&self) -> i32 {
        self.layout
            .sidebar_width
            .clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH)
    }

    /// The sidebar's edge moved to `x` while dragged: the sidebar takes the
    /// new width at once, and the page gives way.
    fn resize_sidebar_to(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some((start_x, start_width)) = self.resizing else {
            return;
        };
        let width = if self.layout.sidebar_right && (self.shared_overlay || self.engine.is_mock()) {
            (start_width as f32 - (x - start_x)).round() as i32
        } else if self.layout.sidebar_right {
            // The sidebar's window grows to the left, so its own
            // coordinates move with it: `start_x` is where in the edge the
            // press was, and the edge follows the pointer.
            (self.sidebar_width() as f32 - (x - start_x)).round() as i32
        } else {
            (start_width as f32 + x - start_x).round() as i32
        };
        let width = width.clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH);
        if width != self.layout.sidebar_width {
            self.layout.sidebar_width = width;
            self.apply_layout(cx);
        }
    }

    fn end_sidebar_resize(&mut self, cx: &mut Context<Self>) {
        if self.resizing.take().is_some() {
            log(&format!("ui: sidebar width {}", self.sidebar_width()));
            self.save_layout();
            cx.notify();
        }
    }

    /// The strip along the sidebar's inner edge (toward the page) that
    /// resizes it. A double click puts back the design's width.
    fn render_resize_edge(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let right = self.layout.sidebar_right;
        div()
            .id("sidebar-resize")
            .absolute()
            .top_0()
            .bottom_0()
            .when(right, |edge| edge.left_0())
            .when(!right, |edge| edge.right_0())
            .w(px(6.))
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        this.resizing = None;
                        this.layout.sidebar_width = SIDEBAR_WIDTH;
                        this.apply_layout(cx);
                        this.save_layout();
                        log(&format!("ui: sidebar width {SIDEBAR_WIDTH}"));
                    } else {
                        this.resizing = Some((event.position.x.into(), this.sidebar_width()));
                    }
                }),
            )
    }

    /// A press on a part of the sidebar with nothing on it (the top row's
    /// gaps, the room under Today, the foot's gaps): it moves the window,
    /// as a title bar does, and a double click maximizes it or puts it back.
    pub(crate) fn grab_window(&mut self, event: &MouseDownEvent, window: &mut Window) {
        if self.engine.is_mock() && event.click_count != 2 {
            window.start_window_move();
            return;
        }
        if event.click_count == 2 {
            let maximized = self
                .info
                .is_some_and(|info| info.state == WindowState::Maximized);
            self.set_window_state(
                if maximized {
                    WindowState::Normal
                } else {
                    WindowState::Maximized
                },
                window,
            );
        } else {
            log("ui: window drag");
            let _ = self.engine.begin_window_drag(self.engine_window);
        }
    }

    /// Hides the sidebar, or brings it back, and remembers the choice.
    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.layout.compact = !self.layout.compact;
        self.sidebar_out = false;
        self.sidebar_hovered = false;
        self.hide_task = None;
        self.slide = None;
        log(&format!(
            "ui: sidebar {}",
            if self.layout.compact {
                "hidden"
            } else {
                "shown"
            }
        ));
        self.save_layout();
        self.apply_layout(cx);
    }

    /// The pointer touched the left edge (`pointer_inside`: it is now over
    /// the sidebar), or something needs the sidebar, such as Ctrl+L: it
    /// slides out over the page.
    fn slide_sidebar_out(&mut self, pointer_inside: bool, cx: &mut Context<Self>) {
        if !self.layout.compact || self.sidebar_out {
            return;
        }
        self.sidebar_out = true;
        self.sidebar_hovered = pointer_inside;
        self.slide = Some((true, std::time::Instant::now(), 0));
        self.apply_layout(cx);
        if !pointer_inside {
            self.hide_sidebar_soon(cx);
        }
    }

    /// Hides a slid-out sidebar a moment after the pointer left it, unless
    /// something in it is in use: a menu, the space editor, a rename, the
    /// address field, a drag.
    fn hide_sidebar_soon(&mut self, cx: &mut Context<Self>) {
        if matches!(self.slide, Some((false, ..))) {
            return;
        }
        self.hide_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HIDE_AFTER).await;
            let _ = this.update(cx, |this, cx| {
                let in_use = this.sidebar_hovered
                    || this.downloads_open
                    || this.site_panel_open
                    || this.menu.is_some()
                    || this.space_editor.is_some()
                    || this.renaming.is_some()
                    || cx.has_active_drag();
                if this.sidebar_out && !in_use {
                    this.slide_sidebar_away(cx);
                }
            });
        }));
    }

    /// The slid-out sidebar leaves over the left edge; once it is gone the
    /// window shrinks back to the strip.
    fn slide_sidebar_away(&mut self, cx: &mut Context<Self>) {
        self.slide = Some((false, std::time::Instant::now(), 0));
        cx.notify();
        self.hide_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(motion::duration(motion::GO))
                .await;
            let _ = this.update(cx, |this, cx| {
                if matches!(this.slide, Some((false, ..))) {
                    this.end_slide();
                    this.sidebar_out = false;
                    this.apply_layout(cx);
                }
            });
        }));
    }

    fn end_slide(&mut self) {
        if let Some((inward, _, frames)) = self.slide.take() {
            log(&format!(
                "ui: sidebar slid {} in {frames} frames",
                if inward { "out" } else { "away" }
            ));
        }
    }

    /// Where the slid-out sidebar is now, in DIPs from its resting place,
    /// and whether it is still moving.
    fn slide_offset(&mut self) -> (f32, bool) {
        let width = self.sidebar_width() as f32;
        let Some((inward, start, frames)) = self.slide.as_mut() else {
            return (0., false);
        };
        *frames += 1;
        let elapsed = start.elapsed();
        if *inward {
            let length = motion::duration(motion::ARRIVE);
            if elapsed >= length {
                self.end_slide();
                return (0., false);
            }
            let t = elapsed.as_secs_f32() / length.as_secs_f32();
            (motion::mix(-width, 0., motion::spring(t)), true)
        } else {
            let length = motion::duration(motion::GO);
            let t = (elapsed.as_secs_f32() / length.as_secs_f32()).min(1.);
            (motion::mix(0., -width, motion::leave(t)), elapsed < length)
        }
    }

    /// A scroll over the sidebar. Mostly sideways, it is a swipe between
    /// spaces: two fingers on a touchpad, or a mouse wheel tilted. Returns
    /// whether it was one, so the lists don't scroll with it.
    fn swipe_spaces(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) -> bool {
        match self.swipe.feed(dx, dy, std::time::Instant::now()) {
            crate::swipe::Verdict::Pass => false,
            crate::swipe::Verdict::Swallow => true,
            crate::swipe::Verdict::Step(step) => {
                log(&format!("ui: swipe to space {step:+}"));
                self.step_space(step, cx);
                true
            }
        }
    }

    /// The active space's look, which the window's colors come from.
    fn theme_hues(&self) -> Look {
        self.layout.active().look.clone()
    }

    /// The window's colors fade from `from` to the active space's.
    fn start_color_change(&mut self, from: Look) {
        if from != self.theme_hues() {
            self.color_change = Some((from, std::time::Instant::now()));
        }
    }

    /// Steps the colors one frame on; true while they are still changing.
    fn step_color_change(&mut self) -> bool {
        let Some((from, start)) = self.color_change.clone() else {
            return false;
        };
        let length = motion::duration(motion::ARRIVE);
        let to = self.theme_hues();
        let t = start.elapsed().as_secs_f32() / length.as_secs_f32();
        if t >= 1. {
            self.color_change = None;
            self.theme = Theme::from_look(&to, self.dark);
        } else {
            // The colors, opacity and grain move together; a look of another
            // shape applies at once.
            let e = motion::ease_out(t);
            self.theme = Theme::from_look(&from.between(&to, e), self.dark);
        }
        self.apply_window_style();
        self.color_change.is_some()
    }

    fn on_sidebar_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.sidebar_hovered = hovered;
        if hovered {
            self.hide_task = None;
            if matches!(self.slide, Some((false, ..))) {
                self.slide = None;
                cx.notify();
            }
        } else {
            self.hide_sidebar_soon(cx);
        }
    }

    fn run_shortcut(&mut self, shortcut: Shortcut, window: &mut Window, cx: &mut Context<Self>) {
        log(&format!("ui: shortcut {shortcut:?}"));
        match shortcut {
            Shortcut::NewTab => self.open_command_bar(BarMode::NewTab, cx),
            Shortcut::CloseTab => self.close_active_tab(),
            Shortcut::ReopenClosedTab => match self.engine.restore_closed_tab(self.engine_window) {
                Ok(()) => {}
                Err(jaal_engine::Error::Cancelled) => log("ui: no closed tab to reopen"),
                Err(error) => log(&format!("ui: could not reopen a closed tab: {error}")),
            },
            Shortcut::ShowHistory => self.open_tab(HISTORY_URL, cx),
            Shortcut::Find => self.open_find_bar(cx),
            Shortcut::ToggleSidebar => self.toggle_sidebar(cx),
            Shortcut::FindNext | Shortcut::FindPrevious => {
                let forward = shortcut == Shortcut::FindNext;
                match &self.find_bar {
                    Some((bar, _)) => {
                        bar.entity.update(cx, |bar, cx| bar.step(forward, cx));
                    }
                    // As in Chrome: F3 with no bar opens it on the last
                    // search.
                    None => self.open_find_bar(cx),
                }
            }
            Shortcut::FocusAddress => self.edit_address(cx),
            Shortcut::Reload => self.navigate_active(NavAction::Reload),
            Shortcut::GoBack => self.navigate_active(NavAction::Back),
            Shortcut::GoForward => self.navigate_active(NavAction::Forward),
            Shortcut::ReloadHard => self.run_tab_command(TabCommand::ReloadHard),
            Shortcut::Command(command) => self.run_tab_command(command),
            Shortcut::ShowDownloads => {
                self.open_library(crate::library_view::Section::Downloads, cx)
            }
            Shortcut::ClearBrowsingData => self.open_tab(CLEAR_DATA_URL, cx),
            Shortcut::NextTab | Shortcut::PreviousTab => {
                let order = self.tab_order();
                let at = self
                    .active
                    .and_then(|active| order.iter().position(|tab| *tab == active));
                let next = match (at, shortcut == Shortcut::NextTab) {
                    (_, _) if order.is_empty() => None,
                    (Some(at), true) => Some(order[(at + 1) % order.len()]),
                    (Some(at), false) => Some(order[(at + order.len() - 1) % order.len()]),
                    (None, _) => order.first().copied(),
                };
                if let Some(tab) = next {
                    self.activate_tab(tab, cx);
                }
            }
            Shortcut::SelectTab(number) => {
                if let Some(tab) = self.tab_order().get(number.saturating_sub(1)) {
                    self.activate_tab(*tab, cx);
                }
            }
            Shortcut::LastTab => {
                if let Some(tab) = self.tab_order().last() {
                    self.activate_tab(*tab, cx);
                }
            }
            Shortcut::ToggleCommandBar => {
                if self.command_bar.is_some() {
                    self.close_command_bar(true, cx);
                } else {
                    self.open_command_bar(BarMode::Navigate, cx);
                }
            }
            Shortcut::ToggleFullscreen => {
                let fullscreen = self
                    .info
                    .is_some_and(|info| info.state == WindowState::Fullscreen);
                self.set_window_state(
                    if fullscreen {
                        WindowState::Normal
                    } else {
                        WindowState::Fullscreen
                    },
                    window,
                );
            }
        }
    }

    /// Runs one of Chrome's commands on the active tab.
    pub(super) fn run_tab_command(&mut self, command: TabCommand) {
        let Some(tab) = self.active else {
            return;
        };
        match self.engine.tab_command(tab, command) {
            Ok(()) => log(&format!("ui: {command:?}")),
            Err(error) => log(&format!("ui: {command:?}: {error}")),
        }
    }

    fn close_active_tab(&mut self) {
        if let Some(tab) = self.active {
            self.close_tab_in_place(tab);
        }
    }

    /// Loads what was typed in the active tab: a URL, a bare host, or a
    /// search.
    pub fn navigate(&mut self, text: &str, _cx: &mut Context<Self>) {
        let Some(url) = self.resolve_address(text) else {
            return;
        };
        log(&format!("ui: navigate {url}"));
        match self.active {
            Some(tab) => {
                let _ = self.engine.load(tab, &url);
            }
            None => {
                self.open_typed_url(&url);
            }
        }
    }

    /// Loads what was typed in `tab`, or in a new tab if it has closed.
    pub fn navigate_in(&mut self, tab: Tab, text: &str) {
        let Some(url) = self.resolve_address(text) else {
            return;
        };
        log(&format!("ui: navigate {url}"));
        if self.engine.load(tab, &url).is_err() {
            self.open_typed_url(&url);
        }
    }

    pub fn open_in_new_tab(&mut self, text: &str) {
        if let Some(url) = self.resolve_address(text) {
            log(&format!("ui: new tab {url}"));
            self.open_typed_url(&url);
        }
    }

    fn resolve_address(&self, text: &str) -> Option<String> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if let Some(url) = jaal_shared::address_url(text) {
            return Some(url);
        }
        match self.engine.search_url(self.engine_window, text) {
            Ok(url) => Some(url),
            Err(jaal_engine::Error::Unsupported | jaal_engine::Error::NotInMock) => {
                jaal_shared::normalize_url(text)
            }
            Err(error) => {
                log(&format!("ui: could not build a search URL: {error}"));
                None
            }
        }
    }

    fn open_typed_url(&self, url: &str) {
        if matches!(
            self.engine.open_typed_tab(self.engine_window, url, true),
            Err(jaal_engine::Error::Unsupported | jaal_engine::Error::NotInMock)
        ) {
            let _ = self.engine.open_tab(self.engine_window, url, true);
        }
    }

    pub fn activate_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.engine.activate_tab(tab).is_ok() {
            self.close_library(false, cx);
            let _ = self.engine.focus_page(self.engine_window);
        }
    }

    /// Ctrl+L, or a click on the address: the tab's address lifts into the
    /// command bar in the middle, selected, and loads in this tab.
    fn edit_address(&mut self, cx: &mut Context<Self>) {
        self.open_command_bar(BarMode::ThisTab, cx);
        // The acceptance runs wait for this line, as when the address was
        // edited in the sidebar.
        log("ui: address focused");
    }

    fn open_command_bar(&mut self, mode: BarMode, cx: &mut Context<Self>) {
        if self.native_modal || self.layout_mode == Some(LayoutMode::PageAlone) {
            return;
        }
        self.close_command_bar(false, cx);
        let shell = cx.entity().downgrade();
        let context = self.bar_context(mode);
        let owned_popup = self.shared_overlay
            && self
                .info
                .is_some_and(|info| info.client_width < crate::command_bar::BAR_WIDTH);
        if self.engine.is_mock() || (self.shared_overlay && !owned_popup) {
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

    /// What the command bar lists from this window: its tabs, the active
    /// space's sites, the Library's last tasks in it, and the commands.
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

        let active = self
            .active_row()
            .map(|row| (row.tab, row.url.clone(), is_today(row.tab)));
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
            this_tab: active.map(|(tab, url, today)| ThisTab { tab, url, today }),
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

    /// A shortcut pressed while the command bar has the keyboard.
    pub fn run_shortcut_later(&mut self, shortcut: Shortcut, cx: &mut Context<Self>) {
        self.later_in_window(cx, move |this, window, cx| {
            this.run_shortcut(shortcut, window, cx)
        });
    }

    fn later_in_window(
        &mut self,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let this = cx.entity().downgrade();
        let handle = self.window_handle;
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| run(this, window, cx));
            });
        });
    }

    /// Closes the command bar. `refocus_page` hands keyboard focus back to
    /// the page; pass false when focus already went somewhere on purpose.
    pub fn close_command_bar(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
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

    fn refocus_page(&mut self, cx: &mut Context<Self>) {
        if self.engine.is_mock() {
            let focus = self.focus_handle.clone();
            self.later_in_window(cx, move |_, window, _| window.focus(&focus));
        } else {
            let _ = self.engine.focus_page(self.engine_window);
        }
    }

    fn find_bar_tab(&self) -> Option<Tab> {
        self.find_bar.as_ref().map(|(_, tab)| *tab)
    }

    /// The find bar's text as the user types it, for the next Ctrl+F.
    pub fn set_last_find(&mut self, text: &str) {
        self.last_find = text.to_string();
    }

    /// Opens find over the active tab, or focuses it when it is open.
    fn open_find_bar(&mut self, cx: &mut Context<Self>) {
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
            self.refocus_page(cx);
        }
        cx.notify();
    }

    fn start_frame_bench(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bench.scroll {
            self.bench_tick(std::time::Instant::now(), window, cx);
        }
    }

    /// Scroll one frame at a time so `render` can mark the actual frame gaps.
    fn bench_tick(
        &mut self,
        started: std::time::Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if started.elapsed() >= bench::RUN_TIME {
            self.bench_running = false;
            let _ = self.engine.quit();
            return;
        }
        self.bench_running = true;
        let handle = self.scroll.0.borrow().base_handle.clone();
        let offset = handle.offset();
        let mut y = offset.y - px(bench::SCROLL_PX_PER_FRAME);
        if -y > handle.max_offset().height {
            y = px(0.);
        }
        handle.set_offset(gpui::point(offset.x, y));
        cx.notify();
        let this = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |this, cx| this.bench_tick(started, window, cx));
        });
    }

    fn navigate_active(&mut self, action: NavAction) {
        if let Some(tab) = self.active {
            let _ = self.engine.navigate(tab, action);
            let _ = self.engine.focus_page(self.engine_window);
        }
    }

    fn set_window_state(&mut self, state: WindowState, window: &mut Window) {
        if self.engine.is_mock() {
            match state {
                WindowState::Minimized => window.minimize_window(),
                WindowState::Fullscreen => window.toggle_fullscreen(),
                WindowState::Normal if window.is_fullscreen() => window.toggle_fullscreen(),
                WindowState::Normal | WindowState::Maximized => window.zoom_window(),
            }
        } else {
            let _ = self.engine.set_window_state(self.engine_window, state);
        }
    }

    fn render_top_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let maximized = self
            .info
            .is_some_and(|info| info.state == WindowState::Maximized);
        let caption_button = |id: &'static str, icon: &'static str| {
            div()
                .id(id)
                .w(px(27.))
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .hover(|style| style.bg(theme.fill))
                .active(|style| style.bg(theme.line))
                // The row under the buttons drags the window.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(svg().path(icon).size(px(10.)).text_color(theme.ink))
        };
        let active = self.active_row();
        let has_tab = active.is_some();
        let can_go_back = active.is_some_and(|row| row.can_go_back);
        let can_go_forward = active.is_some_and(|row| row.can_go_forward);
        let loading = active.is_some_and(|row| row.loading);
        // A 16 px icon in a 26 px target. A button with nothing to do keeps
        // its place and goes quiet.
        let nav_button = |id: &'static str, icon: &'static str, enabled: bool| {
            div()
                .id(id)
                .size(px(26.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when(enabled, |button| {
                    button
                        .hover(|style| style.bg(theme.fill))
                        .active(|style| style.bg(theme.line))
                })
                .child(svg().path(icon).size(px(16.)).text_color(if enabled {
                    theme.ink_2
                } else {
                    theme.ink_3
                }))
        };
        div()
            .id("top")
            .h(px(42.))
            .flex_none()
            .flex()
            .items_center()
            // The window has no system title bar, so this row is one: drag
            // it to move the window, double-click it to maximize.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, _| {
                    this.grab_window(event, window)
                }),
            )
            .child(
                nav_button("sidebar", icons::SIDEBAR, true)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx)))
                    // Which edge the sidebar sits on is the window's
                    // setting, next to the button that hides it.
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            let right = this.layout.sidebar_right;
                            let entries = vec![crate::menu::Entry::item(
                                Some(icons::SIDEBAR),
                                if right {
                                    "Put the sidebar on the left"
                                } else {
                                    "Put the sidebar on the right"
                                },
                                crate::menu::Action::SidebarRight(!right),
                            )];
                            this.open_menu(entries, event, window, cx);
                        }),
                    ),
            )
            .child(
                nav_button("back", icons::BACK, can_go_back)
                    .on_click(cx.listener(|this, _, _, _| this.navigate_active(NavAction::Back))),
            )
            .child(
                nav_button("forward", icons::FORWARD, can_go_forward).on_click(
                    cx.listener(|this, _, _, _| this.navigate_active(NavAction::Forward)),
                ),
            )
            .child(
                // While the page loads, reload becomes stop.
                nav_button(
                    "reload",
                    if loading { icons::CLOSE } else { icons::RELOAD },
                    has_tab,
                )
                .on_click(cx.listener(move |this, _, _, _| {
                    this.navigate_active(if loading {
                        NavAction::Stop
                    } else {
                        NavAction::Reload
                    })
                })),
            )
            .child(div().flex_1())
            .when(!self.engine.is_mock(), |row| {
                row.child(
                    div()
                        .flex()
                        .mr(px(-4.))
                        .child(caption_button("minimize", icons::WINDOW_MINIMIZE).on_click(
                            cx.listener(|this, _, window, _| {
                                this.set_window_state(WindowState::Minimized, window)
                            }),
                        ))
                        .child(
                            caption_button(
                                "maximize",
                                if maximized {
                                    icons::WINDOW_RESTORE
                                } else {
                                    icons::WINDOW_MAXIMIZE
                                },
                            )
                            .on_click(cx.listener(
                                move |this, _, window, _| {
                                    this.set_window_state(
                                        if maximized {
                                            WindowState::Normal
                                        } else {
                                            WindowState::Maximized
                                        },
                                        window,
                                    )
                                },
                            )),
                        )
                        .child(
                            caption_button("close", icons::WINDOW_CLOSE).on_click(cx.listener(
                                |this, _, _, _| {
                                    let _ = this.engine.close_window(this.engine_window);
                                },
                            )),
                        ),
                )
            })
    }

    fn render_address(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let field = div()
            .id("address")
            .h(px(32.))
            .flex_none()
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(9.))
            .text_size(px(12.5))
            .line_height(px(18.))
            .overflow_hidden();
        let (host, path) = self
            .active_row()
            .map(|row| split_url(&row.url))
            .unwrap_or_default();
        let loading = self.active_row().is_some_and(|row| row.loading);
        field
            .relative()
            .when(loading, |field| {
                // The design's loading mark: an accent line along the
                // field's bottom edge.
                field.child(
                    div()
                        .absolute()
                        .left_0()
                        .bottom_0()
                        .h(px(2.))
                        .w(gpui::relative(0.55))
                        .bg(theme.accent),
                )
            })
            .bg(theme.fill)
            .hover(|style| style.bg(theme.line))
            .on_click(cx.listener(|this, _, _, cx| this.edit_address(cx)))
            .child(if host.is_empty() {
                div()
                    .flex_1()
                    .truncate()
                    .text_color(theme.ink_3)
                    .child("Search or enter address")
            } else {
                div()
                    .flex_1()
                    .flex()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.ink)
                            .child(host),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.ink_2)
                            .child(path),
                    )
            })
            // Pinned extensions, after the address as in Chrome's toolbar and
            // Zen's.
            .children(
                self.extensions
                    .iter()
                    .filter(|row| row.info.pinned)
                    .map(|row| self.render_extension_button(row, cx).into_any_element())
                    .collect::<Vec<_>>(),
            )
            // The site panel's button at the right end, as in Zen.
            .child({
                let site_button = self.site_button.clone();
                div()
                    .id("site-controls")
                    .relative()
                    .size(px(22.))
                    .mr(px(-3.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .when(self.site_panel_open, |button| button.bg(theme.line))
                    .hover(|style| style.bg(theme.line))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.toggle_site_panel(window, cx);
                    }))
                    .child(
                        canvas(move |bounds, _, _| site_button.set(bounds), |_, _, _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(
                        svg()
                            .path(icons::SITE)
                            .size(px(16.))
                            .flex_none()
                            .text_color(theme.ink_2),
                    )
            })
    }
}

fn tab_element_id(tab: Tab) -> usize {
    // Unique per live tab: the handle's slot, and its generation so a reused
    // slot is a new element.
    let handle = tab.raw();
    (handle.slot as usize) << 32 | handle.generation as usize
}

fn sidebar_origin_x(right: bool, client_width: i32, view_width: Pixels) -> i32 {
    if right {
        client_width - f32::from(view_width).round() as i32
    } else {
        0
    }
}

/// The engine takes client DIPs. GPUI's bounds start at the sidebar view.
fn bounds_to_rect(bounds: Bounds<Pixels>, origin_x: i32) -> Rect {
    Rect {
        x: origin_x + f32::from(bounds.origin.x).round() as i32,
        y: f32::from(bounds.origin.y).round() as i32,
        width: f32::from(bounds.size.width).round() as i32,
        height: f32::from(bounds.size.height).round() as i32,
    }
}

/// `#rrggbb` as a number for `gpui::rgb`.
pub(crate) fn parse_hex_color(color: &str) -> Option<u32> {
    let hex = color.strip_prefix('#')?;
    (hex.len() == 6)
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

/// Turns the engine's BGRA pixels into an image GPUI can draw. GPUI keeps
/// images as BGRA with straight alpha, the engine's format, so no conversion.
/// `None` when the buffer doesn't match the size.
pub(crate) fn render_image(image: jaal_engine::Image) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(image.width, image.height, image.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// A tab's icon: the page's favicon, or until it has one, its site's first
/// letter on a tile whose color comes from the host.
pub(crate) fn favicon(
    host: &str,
    image: Option<&Arc<RenderImage>>,
    theme: &Theme,
) -> gpui::AnyElement {
    favicon_sized(host, image, theme, 16.)
}

/// [`favicon`] at another size, such as the command bar's top hit's.
pub(crate) fn favicon_sized(
    host: &str,
    image: Option<&Arc<RenderImage>>,
    theme: &Theme,
    size: f32,
) -> gpui::AnyElement {
    if let Some(image) = image {
        // The engine sends the pixels for the window's scale; GPUI draws them
        // into the 16 px box without resampling on a matching display.
        return img(image.clone())
            .size(px(size))
            .flex_none()
            .into_any_element();
    }
    let letter = host
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "·".into());
    let hue = host.bytes().fold(0u32, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(byte as u32)
    }) % 360;
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(size / 4.))
        .bg(theme::oklch(
            if theme.dark { 0.62 } else { 0.56 },
            0.13,
            hue as f32,
            1.,
        ))
        .text_size(px(size * 9. / 16.))
        .font_weight(FontWeight::BOLD)
        .text_color(gpui::white())
        .child(letter)
        .into_any_element()
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Shell {
    fn render_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        if self.bench_running && frames_enabled() {
            mark("frame");
        }
        // The acceptance run reads how far the list has scrolled.
        // Rows have one height, so the offset tells which row is at the top.
        let top = (-f32::from(self.scroll.0.borrow().base_handle.offset().y) / ROW_HEIGHT)
            .round()
            .max(0.) as usize;
        if top != self.last_logged_scroll {
            self.last_logged_scroll = top;
            log(&format!("ui: list top row {top}"));
        }

        if self.step_color_change() {
            window.request_animation_frame();
        }
        let theme = self.theme.clone();
        let rows = self.rows.clone();
        let row_ink = theme.ink_2;
        let row_hover = theme.fill_hover;
        let chrome = linear_gradient(
            180.,
            linear_color_stop(theme.chrome_top, 0.),
            linear_color_stop(theme.chrome_bottom, 1.),
        );

        if self.layout_mode == Some(LayoutMode::SidebarHidden) && !self.engine.is_mock() {
            // Only the strip of frame at the window's left edge. Touching it
            // brings the sidebar back.
            // The strip is this whole window, so any move in it counts.
            return div()
                .id("sidebar-edge")
                .size_full()
                .when(self.shared_overlay, |edge| {
                    edge.w(px(EDGE as f32))
                        .relative()
                        .child(overlay::body("sidebar-edge", 0., 0.))
                })
                .on_mouse_move(
                    cx.listener(|this, _: &MouseMoveEvent, _, cx| this.slide_sidebar_out(true, cx)),
                )
                .into_any_element();
        }
        let out = self.layout_mode == Some(LayoutMode::SidebarOut);
        let (slide, sliding) = if out {
            self.slide_offset()
        } else {
            (0., false)
        };
        if sliding {
            window.request_animation_frame();
        }

        let sidebar = div()
            .id("sidebar")
            .when(out, |sidebar| {
                sidebar
                    .absolute()
                    .top_0()
                    .when(!self.layout.sidebar_right, |sidebar| {
                        sidebar.left(px(slide))
                    })
                    .when(self.layout.sidebar_right, |sidebar| {
                        sidebar.right(px(slide))
                    })
                    .w(px(self.sidebar_width() as f32))
                    .h_full()
                    .shadow(theme.pop_shadow.clone())
            })
            .when(
                !out && self.applied_reach == 0 && !self.shared_overlay,
                |sidebar| sidebar.size_full(),
            )
            .when(
                !out && (self.applied_reach > 0 || self.shared_overlay),
                |sidebar| sidebar.w(px(self.sidebar_width() as f32)).h_full(),
            )
            .relative()
            .when(self.shared_overlay, |sidebar| {
                sidebar.child(overlay::body("sidebar", 0., 0.))
            })
            .flex()
            .flex_col()
            .px(px(10.))
            // Beside the page the sidebar is clear: the engine's paint, over
            // the blurred desktop, shows through it and around the page as
            // one surface. Slid out over the page, it carries the paint as
            // solid colors, since the page under it isn't blurred.
            .when(out, |sidebar| sidebar.bg(chrome))
            .font_family(theme::FONT)
            .text_size(px(13.))
            .line_height(px(17.))
            .text_color(theme.ink)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                this.run_shortcut(Shortcut::NewTab, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.run_shortcut(Shortcut::CloseTab, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusAddress, window, cx| {
                this.run_shortcut(Shortcut::FocusAddress, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleCommandBar, window, cx| {
                this.run_shortcut(Shortcut::ToggleCommandBar, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ReopenClosedTab, window, cx| {
                this.run_shortcut(Shortcut::ReopenClosedTab, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowHistory, window, cx| {
                this.run_shortcut(Shortcut::ShowHistory, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Find, window, cx| {
                this.run_shortcut(Shortcut::Find, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FindNext, window, cx| {
                this.run_shortcut(Shortcut::FindNext, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FindPrevious, window, cx| {
                this.run_shortcut(Shortcut::FindPrevious, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleFullscreen, window, cx| {
                this.run_shortcut(Shortcut::ToggleFullscreen, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, window, cx| {
                this.run_shortcut(Shortcut::ToggleSidebar, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Reload, window, cx| {
                this.run_shortcut(Shortcut::Reload, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ReloadHard, window, cx| {
                this.run_shortcut(Shortcut::ReloadHard, window, cx)
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| {
                this.run_shortcut(Shortcut::GoBack, window, cx)
            }))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| {
                this.run_shortcut(Shortcut::GoForward, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::ZoomIn), window, cx)
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::ZoomOut), window, cx)
            }))
            .on_action(cx.listener(|this, _: &ZoomReset, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::ZoomReset), window, cx)
            }))
            .on_action(cx.listener(|this, _: &Print, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::Print), window, cx)
            }))
            .on_action(cx.listener(|this, _: &DevTools, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::DevTools), window, cx)
            }))
            .on_action(cx.listener(|this, _: &DevToolsConsole, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::DevToolsConsole), window, cx)
            }))
            .on_action(cx.listener(|this, _: &DevToolsInspect, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::DevToolsInspect), window, cx)
            }))
            .on_action(cx.listener(|this, _: &ViewSource, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::ViewSource), window, cx)
            }))
            .on_action(cx.listener(|this, _: &TaskManager, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::TaskManager), window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowDownloads, window, cx| {
                this.run_shortcut(Shortcut::ShowDownloads, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ClearBrowsingData, window, cx| {
                this.run_shortcut(Shortcut::ClearBrowsingData, window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.run_shortcut(Shortcut::NextTab, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                this.run_shortcut(Shortcut::PreviousTab, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab1, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(1), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab2, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(2), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab3, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(3), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab4, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(4), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab5, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(5), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab6, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(6), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab7, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(7), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab8, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(8), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectLastTab, window, cx| {
                this.run_shortcut(Shortcut::LastTab, window, cx)
            }))
            .child(self.render_top_row(cx))
            .child({
                // Chrome's prompts ("Save password?", a site asking for
                // notifications) hang from the address field, as they hang
                // from Chrome's address bar.
                let engine = self.engine;
                let engine_window = self.engine_window;
                let sent = self.prompt_anchor.clone();
                let origin_x = self.sidebar_origin_x(window);
                div()
                    .relative()
                    .flex_none()
                    .child(match self.render_library_address(cx) {
                        Some(library) => library,
                        None => self.render_address(cx).into_any_element(),
                    })
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                let rect = bounds_to_rect(bounds, origin_x);
                                if sent.get() != Some(rect)
                                    && engine.set_prompt_anchor(engine_window, rect).is_ok()
                                {
                                    sent.set(Some(rect));
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
            })
            .child(self.render_lists(window, cx))
            .when(!rows.is_empty(), |sidebar| {
                sidebar
                    .child(
                        div()
                            .h(px(28.))
                            .flex_none()
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(11.))
                            .text_color(theme.ink_3)
                            .child("Test rows")
                            .child(div().flex_1().h(px(1.)).bg(theme.line)),
                    )
                    .child(
                        uniform_list("rows", rows.len(), move |range, _window, _cx| {
                            range
                                .map(|ix| {
                                    div()
                                        .id(ix)
                                        .h(px(ROW_HEIGHT))
                                        .px(px(9.))
                                        .flex()
                                        .items_center()
                                        .rounded(px(8.))
                                        .text_color(row_ink)
                                        .hover(|style| style.bg(row_hover))
                                        .child(rows[ix].clone())
                                })
                                .collect()
                        })
                        .track_scroll(self.scroll.clone())
                        .flex_1(),
                    )
            })
            .children(self.render_toast(cx))
            .children(self.render_media(cx))
            .children({
                #[cfg(windows)]
                let pending = self.pending_update.is_some();
                #[cfg(not(windows))]
                let pending = false;
                pending.then(|| {
                    div()
                        .id("restart-to-update")
                        .h(px(ROW_HEIGHT))
                        .flex_none()
                        .px(px(9.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .text_color(row_ink)
                        .hover(|style| style.bg(row_hover))
                        .cursor_pointer()
                        .on_click(cx.listener(|_this, _, _, _| {
                            #[cfg(windows)]
                            if let Some(update) = &_this.pending_update {
                                update.restart(_this.engine);
                            }
                        }))
                        .child("Restart to update")
                })
            })
            .child(self.render_foot(cx))
            .children(self.render_favorite_drop(cx))
            .when(!self.native_modal, |sidebar| {
                sidebar.children(self.render_overlay(window, cx))
            })
            .child(self.render_resize_edge(cx))
            // The mouse's back and forward buttons, over the sidebar, move
            // between spaces; over the page they go back and forward.
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, _, _, cx| this.step_space(-1, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(|this, _, _, cx| this.step_space(1, cx)),
            )
            .when(
                !self.site_panel_open && self.space_editor.is_none(),
                |sidebar| {
                    // Heard before the lists scroll, so a sideways swipe doesn't
                    // also move them.
                    let shell = cx.entity().downgrade();
                    let width = self.sidebar_width() as f32;
                    let right = self.layout.sidebar_right;
                    sidebar.child(
                        canvas(
                            |_, _, _| {},
                            move |_, _, window, _| {
                                let shell = shell.clone();
                                window.on_mouse_event(
                                    move |event: &ScrollWheelEvent, phase, window, cx| {
                                        let x = f32::from(event.position.x);
                                        // Over the sidebar only, not where its
                                        // window reaches over the page.
                                        let view_width = f32::from(window.viewport_size().width);
                                        let over = if right {
                                            x >= view_width - width
                                        } else {
                                            x <= width
                                        };
                                        if phase != DispatchPhase::Capture || !over {
                                            return;
                                        }
                                        let delta = event.delta.pixel_delta(window.line_height());
                                        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
                                        let swiped = shell
                                            .update(cx, |this, cx| this.swipe_spaces(dx, dy, cx))
                                            .unwrap_or(false);
                                        if swiped {
                                            cx.stop_propagation();
                                        }
                                    },
                                );
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                },
            )
            .when(self.resizing.is_some(), |sidebar| {
                // GPUI captures the pointer on a press, so the drag goes on
                // over the page; these hear it anywhere in the window.
                let shell = cx.entity().downgrade();
                sidebar.child(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window, _| {
                            let moved = shell.clone();
                            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                                if phase == DispatchPhase::Capture {
                                    let _ = moved.update(cx, |this, cx| {
                                        if event.pressed_button == Some(MouseButton::Left) {
                                            this.resize_sidebar_to(f32::from(event.position.x), cx);
                                        } else {
                                            this.end_sidebar_resize(cx);
                                        }
                                    });
                                }
                            });
                            let released = shell.clone();
                            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                                if phase == DispatchPhase::Capture {
                                    let _ =
                                        released.update(cx, |this, cx| this.end_sidebar_resize(cx));
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_full(),
                )
            });
        #[cfg(feature = "mock")]
        if self.engine.is_mock() {
            return self.render_mock(sidebar.into_any_element(), chrome, cx);
        }
        if out {
            // The rest of the view is clear, over the page, for the shadow.
            // Whether the pointer is over the sidebar comes from the
            // window's own moves and its leaving: GPUI's hover listeners
            // don't hear the pointer leave the window.
            let shell = cx.entity().downgrade();
            let width = self.sidebar_width() as f32;
            let right = self.layout.sidebar_right;
            div()
                .size_full()
                .when(self.shared_overlay && right, |view| {
                    view.flex().justify_end()
                })
                .child(sidebar)
                .child(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window, _| {
                            let moved = shell.clone();
                            window.on_mouse_event(
                                move |event: &MouseMoveEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Bubble {
                                        let x = f32::from(event.position.x);
                                        let view_width = f32::from(window.viewport_size().width);
                                        let over = if right {
                                            x > view_width - width
                                        } else {
                                            x < width
                                        };
                                        let _ = moved.update(cx, |this, cx| {
                                            if over != this.sidebar_hovered {
                                                this.on_sidebar_hover(over, cx);
                                            }
                                        });
                                    }
                                },
                            );
                            let left = shell.clone();
                            window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                                if phase == DispatchPhase::Bubble {
                                    let _ = left
                                        .update(cx, |this, cx| this.on_sidebar_hover(false, cx));
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_full(),
                )
                .into_any_element()
        } else if self.applied_reach > 0 || self.shared_overlay {
            // Clear over the page, where the site panel reaches. With the
            // sidebar on the right the window reaches left of it.
            div()
                .size_full()
                .flex()
                .when(self.layout.sidebar_right, |view| view.justify_end())
                .child(sidebar)
                .into_any_element()
        } else {
            sidebar.into_any_element()
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.shared_overlay && !self.engine.is_mock() {
            return self.render_sidebar(window, cx);
        }
        let sidebar = if self.engine.is_mock() {
            Some(
                div()
                    .absolute()
                    .inset_0()
                    .child(self.render_sidebar(window, cx)),
            )
        } else {
            let mode = self.layout_mode;
            let hidden_at_right =
                mode == Some(LayoutMode::SidebarHidden) && self.layout.sidebar_right;
            (mode != Some(LayoutMode::PageAlone)).then(|| {
                let sidebar = self.render_sidebar(window, cx);
                div()
                    .absolute()
                    .inset_0()
                    .when(hidden_at_right, |view| view.flex().justify_end())
                    .child(sidebar)
            })
        };
        if self.native_modal {
            return div().size_full().children(sidebar).into_any_element();
        }
        let command_bar = self
            .command_bar
            .as_ref()
            .filter(|bar| bar.child.is_none())
            .map(|bar| {
                let placement = bar
                    .entity
                    .read(cx)
                    .placement((self.page_left(), self.page_right()));
                gpui::deferred(overlay::place(window, placement).child(bar.entity.clone()))
                    .with_priority(4)
            });
        let find_bar = self
            .find_bar
            .as_ref()
            .filter(|(bar, _)| bar.child.is_none())
            .map(|(bar, _)| {
                let placement = find_bar::view_options(self.page_right()).placement;
                gpui::deferred(overlay::place(window, placement).child(bar.entity.clone()))
                    .with_priority(3)
            });
        let library = self
            .library_view
            .as_ref()
            .filter(|view| view.child.is_none());
        let crash = self.crash_view.as_ref().filter(|view| view.child.is_none());
        let page_view = library
            .map(|view| gpui::AnyView::from(view.entity.clone()))
            .or_else(|| crash.map(|view| gpui::AnyView::from(view.entity.clone())))
            .map(|view| overlay::place(window, self.page_placement).child(view));
        let prompt = self
            .close_prompt
            .as_ref()
            .filter(|view| view.child.is_none())
            .map(|view| {
                let placement =
                    close_prompt::view_options(self.page_left(), self.page_right()).placement;
                gpui::deferred(overlay::place(window, placement).child(view.entity.clone()))
                    .with_priority(6)
            });
        let prompt_scrim = prompt.is_some().then(|| {
            gpui::deferred(div().absolute().inset_0().occlude().child(overlay::body(
                "modal-scrim",
                0.,
                0.,
            )))
            .with_priority(5)
        });
        let dismiss = command_bar.is_some()
            || self.site_panel_open
            || self.menu.is_some()
            || self.downloads_open
            || self.space_editor.is_some();
        let outside = dismiss.then(|| {
            let dismiss = cx.listener(|this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.close_command_bar(true, cx);
                this.close_menu(cx);
                this.close_site_panel(cx);
                this.close_downloads(cx);
                this.close_space_editor(cx);
            });
            overlay::place(window, self.page_placement)
                .id("overlay-dismiss")
                .block_mouse_except_scroll()
                .on_any_mouse_down(dismiss)
                .child(overlay::dismiss_area())
        });
        let (mock_content, sidebar) = if self.engine.is_mock() {
            (sidebar, None)
        } else {
            (None, sidebar)
        };
        div()
            .size_full()
            .relative()
            .children(mock_content)
            .children(page_view)
            .children(outside)
            .children(sidebar)
            .children(find_bar)
            .children(command_bar)
            .children(prompt_scrim)
            .children(prompt)
            .into_any_element()
    }
}

/// How the window is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayoutMode {
    /// The sidebar, and the page as a card beside it.
    SidebarAndPage,
    /// Fullscreen: the page alone, edge to edge.
    PageAlone,
    /// The sidebar hidden: the page inside the frame, the sidebar a strip at
    /// the left edge.
    SidebarHidden,
    /// The hidden sidebar, slid out over the page.
    SidebarOut,
}

#[derive(Clone, Copy)]
enum EventKind {
    Inserted,
    Other,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_native_anchor_follows_the_sidebar_side_and_expanded_view() {
        let anchor = |right, viewport, x| {
            bounds_to_rect(
                Bounds::new(gpui::point(px(x), px(42.)), gpui::size(px(20.), px(20.))),
                sidebar_origin_x(right, 1000, px(viewport)),
            )
        };
        assert_eq!(anchor(false, 236., 204.).x, 204);
        assert_eq!(anchor(true, 236., 204.).x, 968);
        // The same address button shifts inside the expanded child view.
        assert_eq!(anchor(true, 312., 280.).x, 968);
        assert_eq!(anchor(true, 312., 60.).x, 748);
    }

    fn key(code: u32, ctrl: bool, shift: bool) -> Key {
        Key {
            code,
            shift,
            ctrl,
            alt: false,
            meta: false,
        }
    }

    #[test]
    fn chromes_own_shortcuts_reach_chromes_commands() {
        let cases = [
            (key(VK_R, true, false), Shortcut::Reload),
            (key(VK_F5, false, false), Shortcut::Reload),
            (key(VK_R, true, true), Shortcut::ReloadHard),
            (key(VK_F5, true, false), Shortcut::ReloadHard),
            (alt(VK_LEFT), Shortcut::GoBack),
            (alt(VK_RIGHT), Shortcut::GoForward),
            // Ctrl and + is Ctrl, Shift and = on a US keyboard.
            (
                key(VK_OEM_PLUS, true, false),
                Shortcut::Command(TabCommand::ZoomIn),
            ),
            (
                key(VK_OEM_PLUS, true, true),
                Shortcut::Command(TabCommand::ZoomIn),
            ),
            (
                key(VK_ADD, true, false),
                Shortcut::Command(TabCommand::ZoomIn),
            ),
            (
                key(VK_OEM_MINUS, true, false),
                Shortcut::Command(TabCommand::ZoomOut),
            ),
            (
                key(VK_0, true, false),
                Shortcut::Command(TabCommand::ZoomReset),
            ),
            (key(VK_P, true, false), Shortcut::Command(TabCommand::Print)),
            (
                key(VK_F12, false, false),
                Shortcut::Command(TabCommand::DevTools),
            ),
            (
                key(VK_I, true, true),
                Shortcut::Command(TabCommand::DevTools),
            ),
            (
                key(VK_J, true, true),
                Shortcut::Command(TabCommand::DevToolsConsole),
            ),
            (
                key(VK_C, true, true),
                Shortcut::Command(TabCommand::DevToolsInspect),
            ),
            (
                key(VK_U, true, false),
                Shortcut::Command(TabCommand::ViewSource),
            ),
            (
                key(VK_ESCAPE, false, true),
                Shortcut::Command(TabCommand::TaskManager),
            ),
            (key(VK_J, true, false), Shortcut::ShowDownloads),
            (key(VK_DELETE, true, true), Shortcut::ClearBrowsingData),
            (key(VK_TAB, true, false), Shortcut::NextTab),
            (key(VK_NEXT, true, false), Shortcut::NextTab),
            (key(VK_TAB, true, true), Shortcut::PreviousTab),
            (key(VK_PRIOR, true, false), Shortcut::PreviousTab),
            (key(VK_1, true, false), Shortcut::SelectTab(1)),
            (key(VK_1 + 7, true, false), Shortcut::SelectTab(8)),
            (key(VK_9, true, false), Shortcut::LastTab),
        ];
        for (pressed, expected) in cases {
            assert_eq!(shortcut_for(pressed), Some(expected), "{pressed:?}");
        }
        // Plain keys stay the page's: Escape, a C, a 1, and C with Ctrl
        // (copy).
        assert_eq!(shortcut_for(key(VK_ESCAPE, false, false)), None);
        assert_eq!(shortcut_for(key(VK_C, true, false)), None);
        assert_eq!(shortcut_for(key(VK_1, false, false)), None);
        assert_eq!(shortcut_for(key(VK_1, true, true)), None);
    }

    #[test]
    fn switching_tabs_is_reserved_and_the_rest_go_to_the_page_first() {
        assert!(is_reserved_shortcut(key(VK_TAB, true, false)));
        assert!(is_reserved_shortcut(key(VK_TAB, true, true)));
        assert!(is_reserved_shortcut(key(VK_NEXT, true, false)));
        assert!(is_reserved_shortcut(key(VK_PRIOR, true, false)));
        // A page may take these first, as in Chrome: a web app's own Ctrl+P
        // or F12.
        assert!(!is_reserved_shortcut(key(VK_P, true, false)));
        assert!(!is_reserved_shortcut(key(VK_F12, false, false)));
        assert!(!is_reserved_shortcut(key(VK_R, true, false)));
        assert!(!is_reserved_shortcut(key(VK_1, true, false)));
    }

    #[test]
    fn ctrl_f_f3_and_ctrl_g_find_and_pages_get_them_first() {
        assert_eq!(shortcut_for(key(VK_F, true, false)), Some(Shortcut::Find));
        assert_eq!(
            shortcut_for(key(VK_F3, false, false)),
            Some(Shortcut::FindNext)
        );
        assert_eq!(
            shortcut_for(key(VK_F3, false, true)),
            Some(Shortcut::FindPrevious)
        );
        assert_eq!(
            shortcut_for(key(VK_G, true, false)),
            Some(Shortcut::FindNext)
        );
        assert_eq!(
            shortcut_for(key(VK_G, true, true)),
            Some(Shortcut::FindPrevious)
        );
        assert_eq!(shortcut_for(key(VK_F, false, false)), None);
        assert_eq!(shortcut_for(key(VK_F3, true, false)), None);
        // As in Chrome, a page such as a document editor may take Ctrl+F.
        assert!(!is_reserved_shortcut(key(VK_F, true, false)));
        assert!(!is_reserved_shortcut(key(VK_F3, false, false)));
    }

    #[test]
    fn ctrl_t_w_l_and_shift_t_are_reserved_and_nothing_else_is() {
        assert!(is_reserved_shortcut(key(VK_T, true, false)));
        assert!(is_reserved_shortcut(key(VK_W, true, false)));
        assert!(is_reserved_shortcut(key(VK_L, true, false)));
        // Reopening a closed tab works whatever the page does, as in Chrome.
        assert!(is_reserved_shortcut(key(VK_T, true, true)));
        // Ctrl+K and Ctrl+H act only after the page left them.
        assert!(!is_reserved_shortcut(key(VK_K, true, false)));
        assert!(!is_reserved_shortcut(key(VK_H, true, false)));
        // A plain letter and a different chord belong to the page.
        assert!(!is_reserved_shortcut(key(VK_T, false, false)));
        assert!(!is_reserved_shortcut(key(VK_W, true, true)));
        assert!(!is_reserved_shortcut(key(VK_F11, false, false)));
    }

    #[test]
    fn keys_map_to_their_shortcuts() {
        assert_eq!(shortcut_for(key(VK_T, true, false)), Some(Shortcut::NewTab));
        assert_eq!(
            shortcut_for(key(VK_W, true, false)),
            Some(Shortcut::CloseTab)
        );
        assert_eq!(
            shortcut_for(key(VK_L, true, false)),
            Some(Shortcut::FocusAddress)
        );
        assert_eq!(
            shortcut_for(key(VK_K, true, false)),
            Some(Shortcut::ToggleCommandBar)
        );
        assert_eq!(
            shortcut_for(key(VK_F11, false, false)),
            Some(Shortcut::ToggleFullscreen)
        );
        assert_eq!(
            shortcut_for(key(VK_T, true, true)),
            Some(Shortcut::ReopenClosedTab)
        );
        assert_eq!(
            shortcut_for(key(VK_H, true, false)),
            Some(Shortcut::ShowHistory)
        );
        assert_eq!(shortcut_for(key(VK_K, false, false)), None);
        assert_eq!(shortcut_for(key(0x42, true, false)), None);
    }

    #[test]
    fn a_url_splits_into_the_host_and_the_rest() {
        assert_eq!(
            split_url("https://www.example.com/a/b?c=d"),
            ("example.com".into(), "/a/b?c=d".into())
        );
        assert_eq!(
            split_url("https://example.com/"),
            ("example.com".into(), String::new())
        );
        assert_eq!(
            split_url("https://example.com"),
            ("example.com".into(), String::new())
        );
        assert_eq!(
            split_url("file:///C:/src/jaal/engine/test/m2-page.html"),
            ("file".into(), "/m2-page.html".into())
        );
        assert_eq!(split_url(""), (String::new(), String::new()));
    }

    #[test]
    fn a_tab_is_labelled_by_its_title_or_else_its_address() {
        assert_eq!(
            tab_label("Example Domain", "https://example.com/"),
            "Example Domain"
        );
        assert_eq!(
            tab_label("", "https://example.com/docs"),
            "example.com/docs"
        );
        assert_eq!(tab_label("  ", ""), "New tab");
    }

    #[test]
    fn engine_pixels_become_an_image_and_a_wrong_size_is_refused() {
        let image = render_image(jaal_engine::Image {
            width: 2,
            height: 1,
            bgra: vec![0, 0, 255, 255, 255, 0, 0, 128],
        })
        .expect("a 2 by 1 image with 8 bytes");
        assert_eq!(
            image.size(0),
            gpui::size(gpui::DevicePixels(2), gpui::DevicePixels(1))
        );
        // GPUI draws these bytes as they are: BGRA, straight alpha.
        assert_eq!(
            image.as_bytes(0),
            Some(&[0, 0, 255, 255, 255, 0, 0, 128][..])
        );

        assert!(
            render_image(jaal_engine::Image {
                width: 2,
                height: 2,
                bgra: vec![0; 8],
            })
            .is_none()
        );
    }
}
