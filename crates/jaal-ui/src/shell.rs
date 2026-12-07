mod bars;
mod downloads_view;
mod library_ops;
mod media_view;
mod menu_popup;
#[cfg(feature = "mock")]
mod mock_view;
mod settings_ops;
mod setup;
mod shortcuts;
mod sidebar_frame;
mod sidebar_view;
mod site_panel;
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
    menu_tab: Option<Tab>,
    menu_previous_focus: Option<gpui::FocusHandle>,
    menu_popups: [Option<menu_popup::Popup>; 2],
    menu_hover_task: Option<gpui::Task<()>>,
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
    settings: crate::settings::Settings,
    settings_path: Option<PathBuf>,
    settings_error: Option<String>,
    settings_view: Option<Hosted<crate::settings_view::SettingsView>>,
    settings_status: Option<String>,
    provider_status: (String, String),
    build_info: (String, String),
    #[cfg(target_os = "windows")]
    pub(crate) update_checking: bool,
    #[cfg(target_os = "windows")]
    pub(crate) update_status: String,
    #[cfg(target_os = "windows")]
    pub(crate) update_restart: crate::updates::Restart,
    ai: crate::ai::Ai,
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
    transparency_enabled: bool,
    bench: BenchConfig,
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
        let settings_path = profile_dir.as_deref().map(crate::settings::Settings::path);
        let (settings, settings_error) = match settings_path
            .as_deref()
            .map(crate::settings::Settings::load)
        {
            Some(Ok(settings)) => (settings, None),
            Some(Err(error)) => {
                let message = format!("Could not read settings ({error}).");
                log(&message);
                (crate::settings::Settings::default(), Some(message))
            }
            None => (crate::settings::Settings::default(), None),
        };
        let transparency_enabled = crate::look::transparency_enabled(engine.is_mock());
        let theme =
            Self::theme_with_settings(&layout.active().look, dark, &settings, transparency_enabled);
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
                if window.is_window_active() {
                    this.refresh_transparency(cx);
                } else {
                    this.close_site_panel(cx);
                    this.close_menu(cx);
                    this.close_downloads(cx);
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
                    this.on_engine_event(event, window, cx)
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        log(&format!("ui: {} test rows", config.fake_rows));
        let learning_profile = engine
            .refresh_composer(engine_window)
            .ok()
            .and(profile_dir.as_deref());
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
            layout_path,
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
            menu_tab: None,
            menu_previous_focus: None,
            menu_popups: [None, None],
            menu_hover_task: None,
            menu_focus: cx.focus_handle(),
            space_editor: None,
            space_editor_picker: false,
            menu_reach: 0,
            media: None,
            library,
            library_path,
            library_view: None,
            settings,
            settings_path,
            settings_error,
            settings_view: None,
            settings_status: None,
            provider_status: ("Checking…".into(), "Checking…".into()),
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
            ai: crate::ai::Ai::new(profile_dir.as_deref()),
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
            transparency_enabled,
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
        this
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn tabs(&self) -> &[TabRow] {
        &self.tabs
    }

    pub(crate) fn active_row(&self) -> Option<&TabRow> {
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
                    self.on_tab_inserted(state.tab, state.index, cx);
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
                let request = self.pending_tab_closes.remove(&tab);
                if !window_closing && !self.closing {
                    self.remember_tab_close(tab, request);
                }
                let keep_pin = request == Some(TabClose::Unload);
                self.journal_tab(tab, window_closing || keep_pin, cx);
                self.on_tab_removed(tab, window_closing, keep_pin);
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
            Event::Key {
                key,
                window: source,
                ..
            } if source.is_none_or(|source| source == self.engine_window) => {
                if let Some(shortcut) = shortcut_for(key) {
                    self.run_shortcut(shortcut, window, cx);
                }
            }
            Event::ComposerCatalog { window, json } if window == self.engine_window => {
                self.update_composer_catalog(json, cx);
            }
            Event::ComposerHistoryCleared(window) if window == self.engine_window => {
                self.composer_catalog_task = None;
                self.composer_catalog = Rc::default();
                self.composer_learning.clear();
                self.close_command_bar(false, cx);
            }
            Event::ComposerInput { window, text, key } if window == self.engine_window => {
                if let Some(bar) = &self.command_bar {
                    let entity = bar.entity.clone();
                    let shell = cx.entity().downgrade();
                    cx.defer(move |cx| {
                        let current = shell.upgrade().is_some_and(|shell| {
                            shell
                                .read(cx)
                                .command_bar
                                .as_ref()
                                .is_some_and(|bar| bar.entity == entity)
                        });
                        if current {
                            entity.update(cx, |bar, cx| bar.buffered_input(&text, key, cx));
                        }
                    });
                } else if let Some(queue) = &mut self.composer_input
                    && queue.len() < 256
                {
                    queue.push((text, key));
                }
            }
            Event::ExtensionsChanged => self.refresh_extensions(cx),
            Event::PrefChanged { window, .. } if window == self.engine_window => {
                self.refresh_settings(cx)
            }
            Event::PageFavicon { window, url, png } if window == self.engine_window => {
                if self.favicons.remember_history(url, &png) {
                    self.notify_favicon_views(cx);
                    cx.notify();
                }
            }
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
                self.schedule_tab_strip_sync(cx);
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
                let was_active = self.info.is_some_and(|info| info.active);
                self.info = Some(info);
                if info.active && !was_active {
                    self.refresh_transparency(cx);
                } else if was_active && !info.active {
                    self.close_menu(cx);
                }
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
        let same_page = self.tabs[index].url == state.url;
        let current = self.tabs[index].favicon.take();
        if same_page
            && state.favicon.is_none()
            && let Some((_, image)) = &current
            && self.favicons.forget_tab_icon(&state.url, image)
        {
            self.notify_favicon_views(cx);
        }
        let previous_id = current.as_ref().map(|(id, _)| *id);
        let favicon = self.favicon_for(state.tab, state.favicon, current.filter(|_| same_page));
        if let Some((id, image)) = &favicon
            && (!same_page || Some(*id) != previous_id)
        {
            self.favicons.remember_tab(&state.url, image.clone());
            log(&format!("ui: favicon tab {}", state.url));
            self.notify_favicon_views(cx);
        }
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
            self.hide_thread(false, cx);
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

    pub fn open_tab(&mut self, url: &str, cx: &mut Context<Self>) {
        if crate::settings::is_settings_url(url) {
            self.open_settings(crate::settings::Section::General, String::new(), cx);
            return;
        }
        self.close_settings(false, cx);
        if let Err(error) = self.engine.open_tab(self.engine_window, url, true) {
            log(&format!("ui: could not open {url}: {error}"));
        }
    }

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
            .child(favicons::render(row.icon.as_ref(), theme.ink_3, 16.))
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

    fn favicon_for(
        &self,
        tab: Tab,
        id: Option<ImageId>,
        current: Option<(ImageId, Arc<RenderImage>)>,
    ) -> Option<(ImageId, Arc<RenderImage>)> {
        let id = id?;
        if current.as_ref().is_some_and(|(known, _)| *known == id) {
            return current;
        }
        let image = match self.engine.copy_tab_favicon(tab, id) {
            Ok(png) => Ok(favicons::decode(&png)),
            Err(jaal_engine::Error::Unsupported) => self.engine.copy_image(id).map(render_image),
            Err(error) => Err(error),
        };
        match image {
            Ok(Some(render)) => Some((id, render)),
            Ok(None) => {
                log(&format!("ui: favicon {} could not be decoded", id.0));
                current
            }
            // The icon changed again before this event arrived; the event
            // with the newer ID is already on its way. Keep what's shown.
            Err(jaal_engine::Error::Gone) => current,
            Err(error) => {
                log(&format!("ui: could not copy favicon {}: {error}", id.0));
                current
            }
        }
    }

    fn notify_favicon_views(&self, cx: &mut Context<Self>) {
        if let Some(bar) = &self.command_bar {
            bar.entity.update(cx, |_, cx| cx.notify());
        }
        if let Some(library) = &self.library_view {
            library.entity.update(cx, |_, cx| cx.notify());
        }
        if let Some(settings) = &self.settings_view {
            settings.entity.update(cx, |_, cx| cx.notify());
        }
    }

    fn page_favicon(
        &self,
        surface: &'static str,
        url: &str,
        live: Option<&TabRow>,
    ) -> gpui::AnyElement {
        let url = live.map_or(url, |row| row.url.as_str());
        let image = match live {
            Some(row) => row
                .favicon
                .as_ref()
                .map(|(_, image)| image.clone())
                .or_else(|| self.favicons.cached(url)),
            None => self.favicons.image(url),
        };
        self.favicons
            .render_page(surface, url, image.as_ref(), self.theme.ink_3, 16.)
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

    fn theme_hues(&self) -> Look {
        self.layout.active().look.clone()
    }

    fn refresh_transparency(&mut self, cx: &mut Context<Self>) {
        let enabled = crate::look::transparency_enabled(self.engine.is_mock());
        if enabled != self.transparency_enabled {
            self.transparency_enabled = enabled;
            self.apply_space_theme();
            if let Some(editor) = &self.space_editor {
                editor.update(cx, |editor, cx| editor.set_transparency(enabled, cx));
            }
            cx.notify();
        }
    }

    fn start_color_change(&mut self, from: Look) {
        if from != self.theme_hues() {
            self.color_change = Some((from, std::time::Instant::now()));
        }
    }

    fn step_color_change(&mut self) -> bool {
        let Some((from, start)) = self.color_change.clone() else {
            return false;
        };
        let length = motion::duration(motion::ARRIVE);
        let to = self.theme_hues();
        let t = start.elapsed().as_secs_f32() / length.as_secs_f32();
        if t >= 1. {
            self.color_change = None;
            self.theme = self.settings_theme(&to);
        } else {
            // The colors, opacity and grain move together; a look of another
            // shape applies at once.
            let e = motion::ease_out(t);
            self.theme = self.settings_theme(&from.between(&to, e));
        }
        self.apply_window_style();
        self.color_change.is_some()
    }

    fn run_shortcut(&mut self, shortcut: Shortcut, window: &mut Window, cx: &mut Context<Self>) {
        log(&format!("ui: shortcut {shortcut:?}"));
        match shortcut {
            Shortcut::NewTab => self.open_command_bar(BarMode::NewTab, cx),
            Shortcut::OpenSettings => {
                self.open_settings(crate::settings::Section::General, String::new(), cx)
            }
            Shortcut::CloseTab => {
                if self.settings_view.is_some() {
                    self.close_settings(true, cx);
                } else if let Some(thread) = &self.selected_thread {
                    self.shelve_thread(&thread.id.clone(), cx);
                } else {
                    self.close_active_tab();
                }
            }
            Shortcut::ReopenClosedTab => self.reopen_closed_tab(cx),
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
                self.open_typed_url(&url, true);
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
            self.open_typed_url(&url, true);
        }
    }

    pub fn open_in_new_tab(&mut self, text: &str, foreground: bool) {
        if let Some(url) = self.resolve_address(text) {
            log(&format!("ui: new tab {url}"));
            self.open_typed_url(&url, foreground);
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
        self.resolve_search(text)
    }

    pub(crate) fn resolve_search(&self, text: &str) -> Option<String> {
        match self.engine.search_url(self.engine_window, text) {
            Ok(url) => Some(url),
            Err(jaal_engine::Error::Unsupported | jaal_engine::Error::NotInMock) => {
                let query: String = url::form_urlencoded::byte_serialize(text.as_bytes()).collect();
                Some(format!("https://duckduckgo.com/?q={query}"))
            }
            Err(error) => {
                log(&format!("ui: could not build a search URL: {error}"));
                None
            }
        }
    }

    fn open_typed_url(&self, url: &str, foreground: bool) {
        if matches!(
            self.engine
                .open_typed_tab(self.engine_window, url, foreground),
            Err(jaal_engine::Error::Unsupported | jaal_engine::Error::NotInMock)
        ) {
            let _ = self.engine.open_tab(self.engine_window, url, foreground);
        }
    }

    pub fn activate_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.engine.activate_tab(tab).is_ok() {
            self.close_settings(false, cx);
            self.hide_thread(false, cx);
            self.close_library(false, cx);
            let _ = self.engine.focus_page(self.engine_window);
        }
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

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayoutMode {
    SidebarAndPage,
    PageAlone,
    SidebarHidden,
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

#[cfg(all(test, feature = "mock-test"))]
mod mock {
    mod tests {
        use super::super::*;
        use crate::library::{self, How};
        use crate::menu::Action;
        use crate::sidebar::Node;
        use gpui::{KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};
        use jaal_engine::mock::MockEngine;
        use sidebar_view::{Dragged, Target};

        const PINNED: &str = "https://example.org/";
        const OTHER: &str = "https://example.com/";

        fn browser(cx: &mut TestAppContext) -> (MockEngine, gpui::WindowHandle<Shell>) {
            let (mock, events) = MockEngine::new();
            let window = cx.update(|cx| {
                crate::bind_keys(cx);
                crate::start_browser(
                    mock.engine(),
                    Config {
                        urls: vec![OTHER.into(), PINNED.into()],
                        restore: false,
                        startup_pages: false,
                        fake_rows: 0,
                        dark: Some(false),
                        frameless: false,
                        shared_overlay: false,
                        bench: Default::default(),
                    },
                    events,
                    Default::default(),
                    cx,
                )
                .expect("mock browser window")
            });
            cx.run_until_parked();
            (mock, window)
        }

        fn pin(window: gpui::WindowHandle<Shell>, cx: &mut TestAppContext) -> Tab {
            let tab = window
                .update(cx, |shell, _, cx| {
                    let tab = shell
                        .tabs()
                        .iter()
                        .find(|row| row.url == PINNED)
                        .unwrap()
                        .tab;
                    shell.drop_on(Target::PinnedEnd, Dragged::Tab(tab), cx);
                    shell.activate_tab(tab, cx);
                    tab
                })
                .unwrap();
            cx.run_until_parked();
            tab
        }

        #[gpui::test]
        fn keyboard_opens_later_and_snoozes_a_tab(cx: &mut TestAppContext) {
            use crate::menu::Entry;
            let (_mock, window) = browser(cx);
            let open = |cx: &mut TestAppContext| {
                window
                    .update(cx, |shell, window, cx| {
                        let tab = shell.tabs()[0].tab;
                        let entries = vec![
                            Entry::item(None, "Copy link", Action::CopyLink(OTHER.into())),
                            Entry::item(None, "Pin in Personal", Action::PinTab(tab)),
                            Entry::item(None, "Add to favorites", Action::FavoriteTab(tab)),
                            Entry::Separator,
                            Entry::submenu(
                                None,
                                "Later",
                                Shell::snooze_entries_at(
                                    tab,
                                    (library::now().div_euclid(86_400) + 1) * 86_400 + 36_000,
                                    0,
                                ),
                            ),
                        ];
                        assert!(shell.open_popup_menu(
                            &entries,
                            gpui::point(px(90.), px(160.)),
                            window,
                            cx
                        ));
                    })
                    .unwrap();
                cx.run_until_parked();
            };
            open(cx);
            cx.simulate_keystrokes(window.into(), "down down down down right escape");
            window
                .update(cx, |shell, _, _| {
                    assert!(shell.menu.as_ref().is_some_and(|menu| menu.sub.is_none()));
                })
                .unwrap();
            cx.simulate_keystrokes(window.into(), "escape");
            window
                .update(cx, |shell, _, _| assert!(shell.menu.is_none()))
                .unwrap();
            open(cx);
            cx.simulate_keystrokes(window.into(), "down down down down right down enter");
            cx.run_until_parked();
            window
                .update(cx, |shell, _, _| {
                    assert!(shell.menu.is_none());
                    let waiting = shell.library.waiting();
                    assert_eq!(waiting.len(), 1);
                    assert_eq!(waiting[0].later.as_ref().unwrap().label, "This evening");
                })
                .unwrap();
        }

        #[gpui::test]
        fn diagonal_pointer_movement_preserves_later_until_the_aim_hold_expires(
            cx: &mut TestAppContext,
        ) {
            use crate::menu::Entry;
            use gpui::{Modifiers, point};
            use std::time::Duration;

            let (_mock, window) = browser(cx);
            window
                .update(cx, |shell, window, cx| {
                    let tab = shell.tabs()[0].tab;
                    let entries = vec![
                        Entry::submenu(
                            None,
                            "Later",
                            vec![
                                Entry::item(None, "First", Action::NewTab),
                                Entry::item(None, "Second", Action::NewTab),
                                Entry::item(None, "Third", Action::NewTab),
                            ],
                        ),
                        Entry::item(None, "Mute tab", Action::MuteTab(tab, true)),
                    ];
                    assert!(shell.open_popup_menu(&entries, point(px(30.), px(60.)), window, cx));
                })
                .unwrap();
            cx.run_until_parked();
            let hovered = |cx: &mut TestAppContext, x, y| {
                VisualTestContext::from_window(window.into(), cx).simulate_mouse_move(
                    point(px(x), px(y)),
                    None,
                    Modifiers::default(),
                );
            };
            let advance = |cx: &mut TestAppContext, ms| {
                cx.executor().advance_clock(Duration::from_millis(ms));
                cx.run_until_parked();
            };
            let submenu_open = |cx: &mut TestAppContext| {
                window
                    .update(cx, |shell, _, _| {
                        shell.menu.as_ref().unwrap().sub == Some(0)
                    })
                    .unwrap()
            };
            hovered(cx, 130., 80.);
            advance(cx, 119);
            assert!(!submenu_open(cx));
            advance(cx, 1);
            assert!(submenu_open(cx));
            hovered(cx, 218., 110.);
            advance(cx, 200);
            assert!(submenu_open(cx));
            advance(cx, 60);
            assert!(!submenu_open(cx));
        }

        #[gpui::test]
        fn closing_a_pinned_tab_removes_the_pin_and_reopens_in_today(cx: &mut TestAppContext) {
            let (_mock, window) = browser(cx);
            pin(window, cx);
            cx.simulate_keystrokes(window.into(), "secondary-w");
            window
                .update(cx, |shell, _, _| {
                    assert!(shell.layout.active().pinned.is_empty());
                    assert!(shell.tabs().iter().all(|row| row.url != PINNED));
                    let [task] = shell.library.tasks.as_slice() else {
                        panic!("expected one closed task");
                    };
                    assert_eq!(task.how, How::Closed);
                    assert_eq!(task.last_page().unwrap().url, PINNED);
                })
                .unwrap();
            cx.simulate_keystrokes(window.into(), "secondary-shift-t");
            cx.simulate_keystrokes(window.into(), "secondary-shift-t");
            window
                .update(cx, |shell, _, _| {
                    assert!(shell.layout.active().pinned.is_empty());
                    let today = shell.today_tabs(shell.layout.active_space);
                    assert_eq!(
                        shell
                            .tabs()
                            .iter()
                            .filter(|row| row.url == PINNED && today.contains(&row.tab))
                            .count(),
                        1
                    );
                })
                .unwrap();
        }

        #[gpui::test]
        fn unloaded_pin_stays_until_its_close_button_is_used(cx: &mut TestAppContext) {
            let (_mock, window) = browser(cx);
            let tab = pin(window, cx);
            window
                .update(cx, |shell, window, cx| {
                    shell.run_menu_action(Action::UnloadTab(tab), window, cx);
                })
                .unwrap();
            cx.run_until_parked();
            window
                .update(cx, |shell, window, _| {
                    let [Node::Item(pin)] = shell.layout.active().pinned.as_slice() else {
                        panic!("expected the pin to stay");
                    };
                    assert_eq!(pin.url, PINNED);
                    assert!(shell.tabs().iter().all(|row| row.url != PINNED));
                    assert!(shell.library.tasks.is_empty());
                    window.focus(&shell.focus_handle);
                })
                .unwrap();
            cx.simulate_keystrokes(window.into(), "tab");
            // GPUI buttons activate on release.
            VisualTestContext::from_window(window.into(), cx).simulate_event(KeyUpEvent {
                keystroke: Keystroke::parse("enter").unwrap(),
            });
            window
                .update(cx, |shell, _, _| {
                    assert!(shell.layout.active().pinned.is_empty());
                    let [task] = shell.library.tasks.as_slice() else {
                        panic!("expected one closed task");
                    };
                    assert_eq!(task.how, How::Closed);
                    assert_eq!(task.last_page().unwrap().url, PINNED);
                })
                .unwrap();
            cx.simulate_keystrokes(window.into(), "secondary-shift-t");
            window
                .update(cx, |shell, _, _| {
                    assert!(shell.layout.active().pinned.is_empty());
                    assert!(shell.tabs().iter().any(|row| row.url == PINNED));
                })
                .unwrap();
        }
    }
}
