mod accessors;
mod address_view;
mod bars;
mod cleanup;
mod cleanup_digest;
mod cleanup_rules;
mod downloads_view;
mod drag_view;
mod engine_events;
mod favicon_ops;
mod library_button;
mod library_ops;
mod media_view;
#[cfg(feature = "mock")]
mod mock_view;
mod rewind_recorder;
mod settings_ops;
mod setup;
mod shortcuts;
mod sidebar_frame;
mod sidebar_placement;
mod sidebar_view;
mod site_panel;
mod thread_browser;
mod thread_ops;
mod window_layout;
mod window_prompts;

pub use shortcuts::{Shortcut, is_reserved_shortcut, shortcut_for};

use crate::overlay::{self, Hosted};

use crate::close_prompt::ClosePrompt;
use crate::command_bar::{BarMode, CommandBar};
use crate::crash_view::CrashView;
use crate::favicons::{self, Favicons};
use crate::find_bar::FindBar;
use crate::icons;
use crate::log;
use crate::look::Look;
use crate::menu::OpenMenu;
use crate::motion;
use crate::sidebar::{Id, Layout, Place};
use crate::space_editor::SpaceEditor;
use crate::text_input::TextInput;
use crate::theme::{self, PAGE_FRAME, PAGE_RADIUS, SIDEBAR_WIDTH, Theme};
use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, FontWeight, KeyBinding, MouseButton,
    MouseDownEvent, Pixels, RenderImage, SharedString, Subscription, Task, UniformListScrollHandle,
    Window, actions, canvas, div, prelude::*, px, rgb, svg,
};
use jaal_engine::NativeView;
use jaal_engine::{
    Crash, Engine, Event, ImageId, NavAction, Placement, Rect, Tab, TabCommand, TabState,
    ViewOptions, WindowInfo, WindowState, WindowStyle,
};
use jaal_shared::bench::mark;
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
        OpenSettings,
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
        OpenAsk,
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
    crate::settings_view::bind_keys(cx);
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
        KeyBinding::new("secondary-,", OpenSettings, None),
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
        KeyBinding::new("secondary-j", OpenAsk, None),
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
const ROW_HEIGHT: f32 = 30.;

/// The strip at the window's left edge that brings a hidden sidebar back:
/// the frame around the page, as wide as it is.
const EDGE: i32 = PAGE_FRAME;
const SLIDE_SHADOW: i32 = 24;

const HIDE_AFTER: std::time::Duration = std::time::Duration::from_millis(350);

const HISTORY_URL: &str = "chrome://history";
const CLEAR_DATA_URL: &str = "chrome://settings/clearBrowserData";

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
    pub audible: bool,
    pub muted: bool,
    pub zoom_percent: u32,
    pub crash: Crash,
}

#[derive(Clone)]
pub struct ExtensionRow {
    pub info: jaal_engine::Extension,
    pub icon: Option<Arc<RenderImage>>,
}

pub struct Config {
    pub urls: Vec<String>,
    /// The engine is bringing the last session back: restored tabs take
    /// their places from the sidebar's file.
    pub restore: bool,
    /// The engine is opening the configured startup pages in their saved order.
    pub startup_pages: bool,
    /// How many fixture rows to show beneath the tabs for the scroll benchmark.
    pub fake_rows: usize,
    pub dark: Option<bool>,
    pub frameless: bool,
    pub shared_overlay: bool,
    pub bench: BenchConfig,
}

#[derive(Clone, Copy, PartialEq)]
enum TabClose {
    Close,
    Unload,
}

fn records_tab_close(
    window_closing: bool,
    closed_before_commit: bool,
    request: Option<TabClose>,
    pinned: bool,
) -> bool {
    !window_closing
        && request != Some(TabClose::Unload)
        && (!closed_before_commit || (pinned && request == Some(TabClose::Close)))
}

#[derive(Clone)]
enum RecentClose {
    Pin { space: Id, url: String },
    Chrome,
}

pub struct Shell {
    engine: Engine,
    engine_window: jaal_engine::Window,
    /// The latest setup choice, while its import may still apply another engine.
    setup_search_engine: Option<&'static str>,
    #[cfg(windows)]
    pub(crate) pending_update: Option<crate::updates::PendingUpdate>,
    view: NativeView,
    tabs: Vec<TabRow>,
    favicons: Favicons,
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
    composer_catalog: Rc<crate::composer::Catalog>,
    /// The catalog's history pages, for the Library's History.
    history_visits: Rc<Vec<crate::library_view::Visit>>,
    composer_catalog_task: Option<Task<()>>,
    composer_learning: crate::composer::Learning,
    composer_input: Option<Vec<(String, jaal_engine::Key)>>,
    find_bar: Option<(Hosted<FindBar>, Tab)>,
    crash_view: Option<Hosted<CrashView>>,
    /// "Downloads are still running", while Chrome waits for the answer.
    close_prompt: Option<Hosted<ClosePrompt>>,
    quit_when_downloads_done: bool,
    /// What the find bar looked for last, for the next Ctrl+F, as in Chrome.
    last_find: String,
    /// The site panel under the address, and its focus for Esc.
    site_panel_open: bool,
    site_panel_focus: FocusHandle,
    /// Where each extension's tile in the panel is.
    extension_tiles: site_panel::TileBounds,
    extensions: Vec<ExtensionRow>,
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
    cleanup: cleanup::Cleanup,
    layout_path: Option<PathBuf>,
    strip: Vec<Tab>,
    /// New Today tabs awaiting their move in Chromium, oldest first.
    new_today: Vec<Tab>,
    tab_strip_sync_scheduled: bool,
    /// The list passed at launch already has an explicit order.
    launch_tabs: usize,
    startup_pages: bool,
    places: HashMap<Tab, Place>,
    pending_tab_closes: HashMap<Tab, TabClose>,
    recent_closes: Vec<RecentClose>,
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
    menu_focus: FocusHandle,
    space_editor: Option<Entity<SpaceEditor>>,
    /// Whether the space editor's icon picker is open: the window reaches
    /// further for it. The editor says so, since it can't be read while it
    /// is the one asking.
    space_editor_picker: bool,
    /// How wide the sidebar's window must be for an open submenu; 0 when
    /// none is.
    menu_reach: i32,
    media: Option<media_view::Media>,
    library: crate::library::Library,
    library_path: Option<PathBuf>,
    library_view: Option<Hosted<crate::library_view::LibraryView>>,
    /// The Library fading out after it closed, until its window goes.
    library_leaving: Option<Hosted<crate::library_view::LibraryView>>,
    settings: crate::settings::Settings,
    rewind: rewind_recorder::Recorder,
    settings_path: Option<PathBuf>,
    settings_error: Option<String>,
    settings_view: Option<Hosted<crate::settings_view::SettingsView>>,
    settings_status: Option<String>,
    /// jaal-ai's provider list: the cached one at start, then each check's.
    pub(crate) providers: Option<crate::ai::providers::ProviderList>,
    /// A provider being signed in or out, and what the row says meanwhile.
    provider_busy: Option<(String, String)>,
    provider_checking: bool,
    build_info: (String, String),
    #[cfg(target_os = "windows")]
    pub(crate) update_checking: bool,
    #[cfg(target_os = "windows")]
    pub(crate) update_status: String,
    #[cfg(target_os = "windows")]
    pub(crate) update_restart: crate::updates::Restart,
    ai: crate::ai::Ai,
    thread_browser: thread_browser::BrowserWork,
    thread_view: Option<Hosted<crate::thread_view::ThreadView>>,
    selected_thread: Option<crate::ai::Thread>,
    thread_clock: bool,
    thread_error: Option<String>,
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
    renaming: Option<(Id, Entity<TextInput>, Subscription)>,
    focus_rename: bool,
    dark: bool,
    /// The layout last given to the engine, and the sidebar's width then.
    layout_mode: Option<LayoutMode>,
    applied_width: i32,
    applied_reach: i32,
    applied_right: bool,
    /// While the sidebar's edge is dragged: where the drag started, in
    /// DIPs, and the width then.
    resizing: Option<(f32, i32)>,
    /// With the sidebar hidden: it is out over the page, after the pointer
    /// touched the window's left edge or the address field was asked for.
    sidebar_out: bool,
    sidebar_hovered: bool,
    downloads: Vec<jaal_engine::Download>,
    downloads_open: bool,
    downloads_focus: FocusHandle,
    /// Hides a slid-out sidebar once the pointer has been away a moment.
    hide_task: Option<Task<()>>,
    slide: Option<window_layout::SidebarSlide>,
    swipe: crate::swipe::Swipe,
    /// Which way the last space switch went: 1 to a space further right,
    /// -1 further left. Rows coming in start on that side.
    space_shift: f32,
    /// The window's colors fading from the last space's hues, since when.
    color_change: Option<(Look, std::time::Instant)>,
    theme: Theme,
    bench: BenchConfig,
    first_load_marked: bool,
    #[cfg(feature = "mock")]
    mock_loads: Option<Task<()>>,
    /// A scroll run is going: `render` marks frames.
    bench_running: bool,
    focus_handle: FocusHandle,
    /// Rows being pressed or dragged in the sidebar, and their springs.
    drag: drag_view::DragView,
    /// Rows picked with Ctrl and Shift.
    selection: crate::drag::Selection,
    /// Tab moves the sidebar asked the engine for and already shows, in
    /// order, until the engine's events for them come.
    expected_moves: std::collections::VecDeque<(Tab, usize)>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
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
            // The mock has no profile. This folder stands in for one, so a
            // saved layout (favorites, folders, a sidebar width) can be set
            // up before a screenshot.
            Err(_) if engine.is_mock() && std::env::var_os("JAAL_UI_MOCK_PROFILE").is_some() => {
                std::env::var_os("JAAL_UI_MOCK_PROFILE").map(PathBuf::from)
            }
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
        let settings_path = profile_dir.as_deref().map(crate::settings::Settings::path);
        let (settings, settings_error) = profile_dir
            .as_deref()
            .map_or_else(Default::default, crate::settings::Settings::load_profile);
        let theme = Self::theme_with_settings(&layout.active().look, dark, &settings);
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

        let config_dark = config.dark;
        let subscriptions = vec![
            // A click on the page takes the keyboard from the sidebar: what
            // floats over the sidebar closes, as a menu does on a click
            // outside it.
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.close_site_panel(cx);
                    this.close_menu(cx);
                    this.close_downloads(cx);
                    // A drag can't outlive the window's focus, and Ctrl+W from
                    // the page closes its own tab, not rows picked earlier.
                    this.finish_drag(false, cx);
                    this.selection.clear();
                }
            }),
            cx.observe_window_appearance(window, move |this, window, cx| {
                if config_dark.is_none() {
                    this.dark = matches!(
                        window.appearance(),
                        gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
                    );
                    this.color_change = None;
                    this.apply_space_theme();
                    this.push_library(cx);
                    this.refresh_settings(cx);
                    cx.notify();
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
                    this.rewind_event(&event, cx);
                    this.on_engine_event(event, window, cx)
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        log(&format!("ui: {} test rows", config.fake_rows));
        let composer_access = engine.refresh_composer(engine_window);
        let private_window = matches!(composer_access, Err(jaal_engine::Error::Denied));
        let learning_profile = composer_access.ok().and(profile_dir.as_deref());
        let mut this = Self {
            engine,
            engine_window,
            setup_search_engine: None,
            #[cfg(windows)]
            pending_update: None,
            view,
            tabs: Vec::new(),
            favicons: Favicons::new(engine, engine_window),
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
            composer_catalog: Rc::default(),
            history_visits: Rc::default(),
            composer_catalog_task: None,
            composer_learning: crate::composer::Learning::open(learning_profile),
            composer_input: None,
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
            // An off-the-record window can read its regular profile's rules.
            // Its cleanup moves and folder items stay in memory.
            layout_path: layout_path.filter(|_| !private_window),
            strip: Vec::new(),
            new_today: Vec::new(),
            tab_strip_sync_scheduled: false,
            launch_tabs: config.urls.len(),
            startup_pages: config.startup_pages,
            places: HashMap::new(),
            pending_tab_closes: HashMap::new(),
            recent_closes: Vec::new(),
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
            library_leaving: None,
            ai: crate::ai::Ai::new(profile_dir.as_deref(), &settings.ai, private_window),
            settings,
            rewind: rewind_recorder::Recorder::default(),
            settings_path,
            settings_error,
            settings_view: None,
            settings_status: None,
            providers: profile_dir
                .as_deref()
                .and_then(crate::ai::providers::cached),
            provider_busy: None,
            provider_checking: false,
            #[cfg(target_os = "windows")]
            build_info: crate::updates::build_info(),
            #[cfg(not(target_os = "windows"))]
            build_info: (
                crate::settings::APP_VERSION.trim().into(),
                "Development".into(),
            ),
            #[cfg(target_os = "windows")]
            update_checking: false,
            #[cfg(target_os = "windows")]
            update_status: String::new(),
            #[cfg(target_os = "windows")]
            update_restart: crate::updates::Restart::default(),
            thread_browser: thread_browser::BrowserWork::default(),
            cleanup: cleanup::Cleanup::new(profile_dir.as_deref(), learning_profile.is_none(), cx),
            thread_view: None,
            selected_thread: None,
            thread_clock: false,
            thread_error: None,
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
            drag: Default::default(),
            selection: Default::default(),
            expected_moves: Default::default(),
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
            let _ = this
                .engine
                .set_window_paint(engine_window, &this.theme.paint);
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
        if !this.ai.threads.is_empty() {
            this.start_thread_clock(cx);
        }
        this.start_cleanup_clock(cx);
        this
    }

