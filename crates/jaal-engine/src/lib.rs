//! Safe Rust API over `jaal_engine.h`, the engine's C API.
//!
//! The UI library gets an [`Engine`] from the `get_api` function the engine
//! passes to `jaal_ui_main`. Every call runs on the engine's UI thread (the
//! main thread), and events arrive later from the top of the loop, never from
//! inside a call. See docs/engine.md › The C API.

use std::ffi::{CStr, CString, c_char, c_void};
use std::fmt;
use std::marker::PhantomData;

pub use jaal_engine_sys as sys;

mod browser_service;
pub use browser_service::BrowserLease;

#[cfg(feature = "mock")]
pub mod mock;

pub const ABI_MAJOR: u32 = sys::JAAL_ENGINE_ABI_MAJOR;
const OVERLAY_ABI_MINOR: u32 = 15;
const AUTOPLAY_ABI_MINOR: u32 = 20;
const FAVICON_ABI_MINOR: u32 = 17;
const PREF_ABI_MINOR: u32 = 18;

/// Why a call failed. The engine never reports an unfinished feature as an
/// empty success; it answers [`Error::Unsupported`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    /// The window or tab is gone.
    Gone,
    Cancelled,
    Unsupported,
    /// This operation requires Chromium.
    NotInMock,
    Denied,
    Internal,
    /// A status this build doesn't know, from a newer engine.
    Unknown(i32),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInMock => f.write_str("not available in the mock engine"),
            _ => fmt::Debug::fmt(self, f),
        }
    }
}

impl std::error::Error for Error {}

fn check(status: sys::jaal_status) -> Result<(), Error> {
    match status {
        sys::jaal_status::JAAL_OK => Ok(()),
        sys::jaal_status::JAAL_ERR_INVALID => Err(Error::Invalid),
        sys::jaal_status::JAAL_ERR_GONE => Err(Error::Gone),
        sys::jaal_status::JAAL_ERR_CANCELLED => Err(Error::Cancelled),
        sys::jaal_status::JAAL_ERR_UNSUPPORTED => Err(Error::Unsupported),
        sys::jaal_status::JAAL_ERR_DENIED => Err(Error::Denied),
        sys::jaal_status::JAAL_ERR_INTERNAL => Err(Error::Internal),
        other => Err(Error::Unknown(other.0)),
    }
}

/// A browser window. Stale after its [`Event::WindowClosed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Window(sys::jaal_handle);

/// A tab. Stale after its [`Event::TabRemoved`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tab(sys::jaal_handle);

impl Tab {
    /// A tab from the engine's handle for it. A handle the engine never gave
    /// out names nothing: calls with it answer [`Error::Gone`].
    pub fn from_raw(handle: sys::jaal_handle) -> Self {
        Self(handle)
    }

    pub fn raw(self) -> sys::jaal_handle {
        self.0
    }
}

/// Rectangle in a window's client area, in DIPs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Where something sits in a window's client area, in DIPs, like CSS absolute
/// positioning. Each edge is a distance from that edge of the client area.
/// On each axis:
/// - two edges: the box stretches between them;
/// - one edge and a size: the box keeps that size at that edge;
/// - both edges and a size: the box keeps that size, centered between them;
/// - a size alone: centered in the client area.
///
/// The engine applies it again on every resize, in the same layout pass as
/// the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Placement {
    pub left: Option<i32>,
    pub top: Option<i32>,
    pub right: Option<i32>,
    pub bottom: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

impl Placement {
    /// The whole client area, shrunk by these distances from each edge.
    pub fn inset(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left: Some(left),
            top: Some(top),
            right: Some(right),
            bottom: Some(bottom),
            ..Self::default()
        }
    }

    fn to_raw(self) -> sys::jaal_placement {
        // JAAL_AUTO in jaal_engine.h, which bindgen can't evaluate.
        let raw = |value: Option<i32>| value.unwrap_or(i32::MIN);
        sys::jaal_placement {
            left: raw(self.left),
            top: raw(self.top),
            right: raw(self.right),
            bottom: raw(self.bottom),
            width: raw(self.width),
            height: raw(self.height),
        }
    }
}

/// One of the app's own native views: an HWND on Windows, an NSView on the
/// Mac. The engine checks that it is a live view of the UI thread before it
/// uses it, so a wrong handle is refused, not followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NativeView(*mut c_void);

/// One overlay backdrop filter, in the child window's client DIPs.
pub type OverlayBlur = sys::jaal_overlay_blur;

impl NativeView {
    pub fn from_raw(handle: *mut c_void) -> Self {
        Self(handle)
    }

    pub fn as_ptr(self) -> *mut c_void {
        self.0
    }
}

/// How one of the app's native views sits in an engine window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewOptions {
    pub placement: Placement,
    pub visible: bool,
    /// For a see-through view over the page: the engine blurs what is under
    /// it with this Gaussian sigma, in DIPs. 0 is no blur.
    pub backdrop_blur: f32,
    /// The blurred area is the view's rectangle shrunk by this many DIPs on
    /// every side, so the view can draw its own shadow around it.
    pub backdrop_inset: i32,
    pub backdrop_corner_radius: f32,
}

impl ViewOptions {
    /// An opaque view: shown, no blur under it.
    pub fn opaque(placement: Placement) -> Self {
        Self {
            placement,
            visible: true,
            backdrop_blur: 0.,
            backdrop_inset: 0,
            backdrop_corner_radius: 0.,
        }
    }

    fn to_raw(self) -> sys::jaal_view_options {
        sys::jaal_view_options {
            struct_size: std::mem::size_of::<sys::jaal_view_options>() as u32,
            placement: self.placement.to_raw(),
            visible: self.visible as u8,
            backdrop_blur: self.backdrop_blur,
            backdrop_inset: self.backdrop_inset,
            backdrop_corner_radius: self.backdrop_corner_radius,
        }
    }
}

/// How a new window is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowOptions {
    /// No system title bar: the app draws its own minimize, maximize and
    /// close buttons and starts window drags with
    /// [`Engine::begin_window_drag`]. The window keeps the system's resize
    /// borders, shadow, rounded corners and snapping.
    pub frameless: bool,
}

/// What the engine paints in a window's client area around the page. Colors
/// are `0xAARRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowStyle {
    /// Behind the page and the app's views: a top-to-bottom gradient.
    pub background_top: u32,
    pub background_bottom: u32,
    /// The page's corners, in DIPs.
    pub page_corner_radius: f32,
    /// A soft shadow under the page. Zero alpha draws none.
    pub page_shadow_color: u32,
    pub page_shadow_blur: f32,
    pub page_shadow_offset_y: f32,
    /// A hairline around the page. Zero alpha draws none.
    pub page_outline_color: u32,
}

/// One gradient in a [`WindowPaint`]. Colors are `0xAARRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PaintLayer {
    /// From `from` to `to` across the window along `angle`, in CSS degrees:
    /// 0 runs up, 90 right, 180 down.
    Linear { angle: f32, from: u32, to: u32 },
    /// An ellipse centered at `center` with radii `radius`, both fractions
    /// of the window's size: `from` at the center, `to` at `to_at` of the
    /// way out and beyond.
    Radial {
        center: (f32, f32),
        radius: (f32, f32),
        from: u32,
        to: u32,
        to_at: f32,
    },
}

/// The window's own look behind the page and the app's views, in place of
/// [`WindowStyle`]'s gradient. Colors are `0xAARRGGBB`.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowPaint {
    /// A solid color under the layers.
    pub base: u32,
    /// At most four, painted in order.
    pub layers: Vec<PaintLayer>,
    /// How much of the paint covers what is behind the window, 0 to 1.
    pub opacity: f32,
    /// Blur what is behind the window, as Windows' acrylic does.
    pub blur_behind: bool,
    /// The paint is dark: the blur behind it is darkened to match.
    pub dark: bool,
    /// Small stars scattered at fixed places; 0 for none.
    pub stars: u32,
    /// Film grain, 0 to 1.
    pub grain: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowState {
    Normal,
    Minimized,
    Maximized,
    Fullscreen,
}

impl WindowState {
    fn to_raw(self) -> sys::jaal_window_state {
        match self {
            WindowState::Normal => sys::jaal_window_state::JAAL_WINDOW_NORMAL,
            WindowState::Minimized => sys::jaal_window_state::JAAL_WINDOW_MINIMIZED,
            WindowState::Maximized => sys::jaal_window_state::JAAL_WINDOW_MAXIMIZED,
            WindowState::Fullscreen => sys::jaal_window_state::JAAL_WINDOW_FULLSCREEN,
        }
    }

    fn from_raw(state: sys::jaal_window_state) -> Self {
        match state {
            sys::jaal_window_state::JAAL_WINDOW_MINIMIZED => WindowState::Minimized,
            sys::jaal_window_state::JAAL_WINDOW_MAXIMIZED => WindowState::Maximized,
            sys::jaal_window_state::JAAL_WINDOW_FULLSCREEN => WindowState::Fullscreen,
            _ => WindowState::Normal,
        }
    }
}

/// A key: a Windows virtual-key code and which modifiers were down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub code: u32,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

impl Key {
    fn from_raw(code: u32, modifiers: u32) -> Self {
        Self {
            code,
            shift: modifiers & sys::JAAL_MOD_SHIFT != 0,
            ctrl: modifiers & sys::JAAL_MOD_CTRL != 0,
            alt: modifiers & sys::JAAL_MOD_ALT != 0,
            meta: modifiers & sys::JAAL_MOD_META != 0,
        }
    }
}

/// A window's size and state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowInfo {
    pub window: Window,
    pub state: WindowState,
    /// Whether it is the active window.
    pub active: bool,
    /// The client area, in DIPs.
    pub client_width: i32,
    pub client_height: i32,
    /// Physical pixels per DIP.
    pub scale: f32,
}

/// What a tab shows now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabState {
    pub window: Option<Window>,
    pub tab: Tab,
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub active: bool,
    /// Whether the tab has history to go back or forward to.
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// The tab's favicon, for [`Engine::copy_image`], or `None` while the
    /// page has none. A new icon comes with a new ID.
    pub favicon: Option<ImageId>,
    /// The tab's place in its window's list of tabs, from 0, on
    /// [`Event::TabInserted`] from an engine of ABI 1.5 or later.
    pub index: Option<usize>,
    /// Whether the tab plays sound, and whether it is muted (ABI 1.9).
    pub audible: bool,
    pub muted: bool,
    /// The page's zoom in percent, 100 when not zoomed (ABI 1.10).
    pub zoom_percent: u32,
    /// Whether the tab's page is gone, and why (ABI 1.10). A reload brings
    /// it back, and the next state says [`Crash::None`].
    pub crash: Crash,
}

/// Why a tab's page is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Crash {
    #[default]
    None,
    /// The page's process crashed.
    Crashed,
    /// Something killed it: the task manager, the OS, a debugger.
    Killed,
    OutOfMemory,
}

impl Crash {
    fn from_raw(raw: i32) -> Self {
        match sys::jaal_crash_status(raw) {
            sys::jaal_crash_status::JAAL_CRASH_NONE => Crash::None,
            sys::jaal_crash_status::JAAL_CRASH_KILLED => Crash::Killed,
            sys::jaal_crash_status::JAAL_CRASH_OUT_OF_MEMORY => Crash::OutOfMemory,
            _ => Crash::Crashed,
        }
    }
}

/// One of Chrome's own commands, for [`Engine::tab_command`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabCommand {
    /// Reload without the cache (Ctrl+Shift+R, Ctrl+F5).
    ReloadHard,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    /// Chrome's print preview.
    Print,
    /// Opens DevTools, or closes them (F12).
    DevTools,
    /// DevTools on the console (Ctrl+Shift+J).
    DevToolsConsole,
    /// DevTools picking an element on the page (Ctrl+Shift+C).
    DevToolsInspect,
    /// The page's source in a new tab (Ctrl+U).
    ViewSource,
    /// Chrome's "Save page as" dialog.
    SavePage,
    /// Chrome's task manager (Shift+Esc).
    TaskManager,
}

/// What [`Engine::tab_media`] does to a tab's sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    Pause,
    Play,
    /// The next track, when the page offers one.
    Next,
    Mute,
    Unmute,
}

/// An image the engine holds, such as a tab's favicon. Copy it with
/// [`Engine::copy_image`] while it is current.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageId(pub u32);

/// An extension with a toolbar action, as it stands on one tab.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Extension {
    pub id: String,
    pub name: String,
    /// The action's title on the tab, Chrome's tooltip for the button.
    pub title: String,
    /// Badge text, such as an ad blocker's count. Empty for none.
    pub badge: String,
    /// The badge's background, as `#rrggbb`.
    pub badge_color: String,
    pub pinned: bool,
    /// Whether the action is on for this tab.
    pub enabled: bool,
    /// The action's icon for [`Engine::copy_image`].
    #[serde(deserialize_with = "image_id_or_none")]
    pub icon: Option<ImageId>,
}

/// Chrome's address-bar suggestions for what was typed in a window, as
/// [`Engine::suggestions`] reports them (ABI 1.11).
#[derive(Debug, Clone, PartialEq, Default, serde::Deserialize, serde::Serialize)]
pub struct Suggestions {
    /// The text they are for.
    pub text: String,
    /// Whether every provider has answered.
    pub done: bool,
    /// Best first.
    pub matches: Vec<Suggestion>,
}

/// One suggestion.
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Suggestion {
    /// What the app draws it as: "address", "history", "bookmark",
    /// "open_tab", "search", "answer" or "other".
    pub kind: String,
    /// Chrome's own match type, such as "search-suggest".
    #[serde(rename = "type")]
    pub match_type: String,
    pub contents: String,
    pub description: String,
    /// Where Enter on it goes: for a search, its results page.
    pub url: String,
    /// What the field shows while it is selected.
    pub fill: String,
    /// The completion to show after the typed text, when it is first and
    /// `default`.
    pub inline: String,
    pub default: bool,
    pub relevance: i32,
    /// The page is already open in a tab.
    pub open_tab: bool,
}

/// Other browsers' data on this computer, as [`Engine::import_sources`]
/// reports it after [`Engine::scan_imports`] (ABI 1.12).
#[derive(Debug, Clone, PartialEq, Default, serde::Deserialize, serde::Serialize)]
pub struct ImportSources {
    /// The id of the browser Windows opens links in, or "" when it isn't
    /// one jaal can import from.
    pub default_browser: String,
    /// The id of the browser whose profile was active last.
    pub last_used_browser: String,
    pub browsers: Vec<ImportBrowser>,
}

/// One browser with data to import.
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ImportBrowser {
    /// "chrome", "edge", "brave", "arc", "firefox", "zen" and so on.
    pub id: String,
    /// What to call it: "Chrome", "Arc".
    pub name: String,
    pub data_dir: String,
    /// It is the default browser.
    pub default: bool,
    /// Seconds since 1970 when one of its profiles was last active.
    pub last_active: f64,
    /// What [`Engine::start_import`] can bring from it.
    pub items: Vec<ImportWhat>,
    pub profiles: Vec<ImportProfile>,
}

/// One profile of a browser.
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ImportProfile {
    /// What [`Engine::start_import`] names it by: "Default", "Profile 1",
    /// or Firefox's "Profiles/abcd.default-release".
    pub dir: String,
    /// Its folder.
    pub path: String,
    pub name: String,
    /// The account it is signed in to, or "".
    pub email: String,
    /// A picture of the account, or "".
    pub avatar_file: String,
    /// Chrome's built-in avatar number, or -1.
    pub avatar_index: i32,
    /// The browser opens this profile first.
    pub last_used: bool,
    /// Seconds since 1970.
    pub last_active: f64,
    /// Rough counts, -1 when unknown.
    pub bookmarks: i64,
    pub history: i64,
    /// "none", "readable", "locked" (only a CSV export brings them over),
    /// "primary_password" (Firefox or Zen with a Primary Password: a CSV
    /// too) or "unknown". A readable Firefox or Zen profile brings them
    /// with [`ImportWhat::Passwords`].
    pub passwords: String,
    /// Number of saved passwords and number using app-bound encryption,
    /// or -1 if the scan could not count them.
    #[serde(default)]
    pub password_count: Option<i64>,
    #[serde(default)]
    pub app_bound_password_count: Option<i64>,
    /// "locked" while the browser runs and holds its files shut, else "".
    #[serde(default)]
    pub problem: String,
    #[serde(default)]
    pub has_sidebar: bool,
    #[serde(default)]
    pub spaces: Option<i64>,
    #[serde(default)]
    pub webstore_extensions: Vec<ImportExtension>,
    /// Firefox and Zen: the install folder whose NSS library reads the
    /// saved passwords, or "".
    #[serde(default)]
    pub nss_dir: String,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ImportExtension {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub state: String,
    /// Chrome's message when the install failed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

/// What an import brings over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportWhat {
    /// Into Chrome's bookmarks, under "Imported from <name>".
    Bookmarks,
    History,
    /// Makes the browser's search engine the default.
    SearchEngine,
    /// Arc or Zen's spaces and tabs, handed to the app
    /// in [`ImportStatus::sidebar`].
    Sidebar,
    /// Install the scanned Web Store list after the user has approved it.
    Extensions,
    /// Firefox or Zen's saved passwords, into the profile's password store,
    /// from a profile whose `passwords` is "readable".
    Passwords,
}

impl ImportWhat {
    pub fn as_str(self) -> &'static str {
        match self {
            ImportWhat::Bookmarks => "bookmarks",
            ImportWhat::History => "history",
            ImportWhat::SearchEngine => "search_engine",
            ImportWhat::Sidebar => "sidebar",
            ImportWhat::Extensions => "extensions",
            ImportWhat::Passwords => "passwords",
        }
    }
}

/// The last import, running or done, as [`Engine::import_status`] reports
/// it.
#[derive(Debug, Clone, PartialEq, Default, serde::Deserialize, serde::Serialize)]
pub struct ImportStatus {
    /// "idle" before any import, then "running" or "done".
    pub state: String,
    /// Why the whole import failed, or "".
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub browser: String,
    #[serde(default)]
    pub profile: String,
    #[serde(default)]
    pub items: Vec<ImportItem>,
    /// The search engine made default, once it is.
    #[serde(default)]
    pub search_engine: String,
    /// After an Arc or Zen import with [`ImportWhat::Sidebar`].
    #[serde(default)]
    pub sidebar: Option<ArcSidebar>,
    #[serde(default)]
    pub extensions: Vec<ImportExtension>,
    /// Set for a password CSV import.
    #[serde(default)]
    pub passwords_csv: Option<String>,
    #[serde(default)]
    pub passwords: Option<PasswordImport>,
}

impl ImportStatus {
    pub fn running(&self) -> bool {
        self.state == "running"
    }
}

/// How one item of an import is going.
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ImportItem {
    pub item: ImportWhat,
    /// "waiting", "running", "done" or "failed".
    pub state: String,
    pub done: u32,
    /// -1 while unknown.
    pub total: i64,
    /// Already brought by an earlier import, so not added again.
    #[serde(default)]
    pub skipped: u32,
    /// Why it failed: "missing", "locked", "unreadable", "managed",
    /// "not_added" or "profile_closed"; "" otherwise.
    pub error: String,
}

/// Arc's sidebar, for the app to turn into its own spaces.
#[derive(Debug, Clone, PartialEq, Default, serde::Deserialize, serde::Serialize)]
pub struct ArcSidebar {
    pub favorites: Vec<ArcFavorite>,
    pub spaces: Vec<ArcSpace>,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ArcFavorite {
    pub title: String,
    pub url: String,
    /// The Arc profile it belongs to: "Default", "Profile 1".
    pub profile: String,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ArcSpace {
    pub id: String,
    pub title: String,
    /// "" when the space has none.
    pub emoji: String,
    pub profile: String,
    /// Up to three "#rrggbb" colors, the first the main one.
    pub colors: Vec<String>,
    /// Arc's intensity and noise, 0 to 1, and its grain style ("grain",
    /// "sand", "denim" or "tweed").
    pub intensity: Option<f64>,
    pub noise: Option<f64>,
    pub overlay: Option<String>,
    /// The pinned tabs and folders, in Arc's order.
    pub items: Vec<ArcItem>,
    /// The open pages in a Zen space.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub today: Vec<ImportPage>,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ImportPage {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ArcItem {
    Tab {
        title: String,
        url: String,
        /// The user renamed it in Arc.
        renamed: bool,
    },
    Folder {
        title: String,
        items: Vec<ArcItem>,
    },
}

/// What a password CSV import did.
#[derive(Debug, Clone, PartialEq, Default, serde::Deserialize, serde::Serialize)]
pub struct PasswordImport {
    /// Rows Chrome now has, counting ones it already had with the same
    /// password, as Chrome's importer counts them.
    pub added: u32,
    /// Rows whose site and username were saved with another password,
    /// which stays.
    pub kept: u32,
    pub errors: Vec<PasswordImportError>,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct PasswordImportError {
    pub url: String,
    pub username: String,
    /// "missing_password", "missing_url", "invalid_url", "long_url",
    /// "long_password", "long_username", "long_note" or "unknown".
    pub reason: String,
}

/// One download, as [`Engine::downloads`] lists it.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Download {
    pub id: u32,
    /// The file's name.
    pub name: String,
    /// The site it came from.
    pub host: String,
    pub state: DownloadState,
    pub paused: bool,
    /// Bytes so far, and in all; `total` is 0 when the size is unknown.
    pub received: f64,
    pub total: f64,
    /// `None` when Chrome can't tell yet.
    #[serde(deserialize_with = "seconds_or_none")]
    pub seconds_left: Option<u32>,
    /// Chrome holds the file until [`DownloadAction::Keep`] or
    /// [`DownloadAction::Discard`].
    pub dangerous: bool,
    pub can_resume: bool,
    pub file_exists: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadState {
    InProgress,
    Complete,
    Cancelled,
    Interrupted,
}

/// What [`Engine::act_on_download`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadAction {
    Open,
    ShowInFolder,
    Cancel,
    Pause,
    Resume,
    Keep,
    Discard,
    Remove,
}

fn seconds_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u32>, D::Error> {
    let seconds: i64 = serde::Deserialize::deserialize(deserializer)?;
    Ok(u32::try_from(seconds).ok())
}

fn image_id_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ImageId>, D::Error> {
    let id: u32 = serde::Deserialize::deserialize(deserializer)?;
    Ok((id != 0).then_some(ImageId(id)))
}

/// An image's pixels: 8-bit BGRA with straight (not premultiplied) alpha,
/// `width * 4` bytes a row, top row first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// What [`Engine::navigate`] does to a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavAction {
    Back,
    Forward,
    Reload,
    Stop,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    PrefChanged {
        window: Window,
        name: String,
    },
    Started,
    /// Every window passed its beforeunload checks; the process is ending.
    WillQuit,
    /// A page's beforeunload cancelled the quit.
    QuitCancelled,
    WindowClosed(Window),
    TabInserted(TabState),
    /// A tab left its window. `window_closing` is true when the window is
    /// closing all its tabs: it closed, or the app is quitting.
    TabRemoved {
        tab: Tab,
        window_closing: bool,
        closed_before_commit: bool,
    },
    TabState(TabState),
    /// A local history lookup completed. Empty bytes mean no icon is stored.
    PageFavicon {
        window: Window,
        url: String,
        png: Vec<u8>,
    },
    /// A key went down while a page had focus. `reserved` keys are the ones
    /// the shortcut filter claimed, which the page never saw; the others are
    /// keys the page left unhandled.
    Key {
        window: Option<Window>,
        key: Key,
        reserved: bool,
    },
    /// The window's size, state or activation changed. Also arrives once
    /// after `create_window`.
    WindowState(WindowInfo),
    /// What [`Engine::extensions`] reports may have changed. Changes close
    /// together arrive as one event.
    ExtensionsChanged,
    /// The restore [`Engine::restore_session`] started for this window is
    /// done. The restored tabs' [`Event::TabInserted`] came first; it also
    /// comes when there was nothing to restore.
    SessionRestored(Window),
    /// A tab moved within its window, to `index`.
    TabMoved {
        tab: Tab,
        index: usize,
    },
    /// New numbers for a search [`Engine::find`] started in `tab`. Several
    /// arrive per search while the page is counted; `last` marks the final
    /// count.
    FindResult {
        tab: Tab,
        matches: u32,
        /// Which match is selected, from 1; 0 while none is.
        active: u32,
        last: bool,
    },
    /// What [`Engine::downloads`] reports may have changed. Changes close
    /// together arrive as one event.
    DownloadsChanged,
    /// A download started in this window's profile, where Chrome would open
    /// its download bubble.
    DownloadStarted(Window),
    /// What [`Engine::suggestions`] reports for the window changed (ABI
    /// 1.11). Changes close together arrive as one event.
    SuggestionsChanged(Window),
    /// Local history, bookmarks and site search engines for the composer.
    ComposerCatalog {
        window: Window,
        json: String,
    },
    ComposerHistoryCleared(Window),
    /// Input received by Chromium before Ctrl+T handed focus to the UI.
    ComposerInput {
        window: Window,
        text: String,
        key: Key,
    },
    /// Closing `window` would cancel `downloads` running downloads (ABI
    /// 1.10). Chrome waits for [`Engine::confirm_close`].
    CloseWithDownloads {
        window: Window,
        downloads: u32,
    },
    /// The scan [`Engine::scan_imports`] started is done (ABI 1.12).
    ImportSourcesReady,
    /// What [`Engine::import_status`] reports changed (ABI 1.12). Changes
    /// close together arrive as one event.
    ImportProgress,
    /// Chromium's tab-modal dialog took or released the active page.
    NativeModal {
        window: Window,
        active: bool,
    },
    /// The user took control of a leased tab (ABI 1.16).
    BrowserLeasePaused(BrowserLease),
    /// A leased tab lost or released its lease (ABI 1.16).
    BrowserLeaseEnded(BrowserLease),
    /// Chromium is holding an effect until the user resolves it (ABI 1.21).
    BrowserApproval {
        lease: BrowserLease,
        json: String,
    },
    /// A kind this build doesn't know, from a newer engine.
    Unknown(i32),
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Pref {
    pub value: serde_json::Value,
    pub editable: bool,
}

fn raw_window(window: Option<Window>) -> sys::jaal_handle {
    window.map_or(
        sys::jaal_handle {
            slot: 0,
            generation: 0,
        },
        |window| window.0,
    )
}

/// Reads JSON from an engine-wide call that sizes and copies it as
/// extensions_list does.
fn read_json<T: serde::de::DeserializeOwned>(
    list: impl Fn(*mut c_char, u32, *mut u32) -> sys::jaal_status,
) -> Result<T, Error> {
    // The answer can change between asking for its size and copying it;
    // then ask again.
    for _ in 0..3 {
        let mut size = 0u32;
        check(list(std::ptr::null_mut(), 0, &mut size))?;
        let mut json = vec![0u8; size as usize];
        let mut copied = 0u32;
        match check(list(json.as_mut_ptr() as *mut c_char, size, &mut copied)) {
            Err(Error::Invalid) => continue,
            other => other?,
        }
        json.truncate(copied as usize);
        return serde_json::from_slice(&json).map_err(|_| Error::Internal);
    }
    Err(Error::Internal)
}

fn handle_or_none(handle: sys::jaal_handle) -> Option<sys::jaal_handle> {
    (handle.slot != 0).then_some(handle)
}

/// Copies an event out of the engine's borrowed strings.
///
/// # Safety
/// `event` must come from the current engine ABI and have null or valid
/// NUL-terminated strings for the duration of the call.
pub unsafe fn event_from_raw(event: *const sys::jaal_event) -> Event {
    // SAFETY: the caller guarantees the ABI and event are valid.
    unsafe { event_from_raw_for_abi(event, sys::JAAL_ENGINE_ABI_MINOR) }
}

// The caller supplies the producer's ABI minor and a valid event for it.
unsafe fn event_from_raw_for_abi(event: *const sys::jaal_event, abi_minor: u32) -> Event {
    macro_rules! field {
        ($name:ident) => {
            // SAFETY: base fields are always present. Reads of later fields
            // are guarded below, so we never borrow a full, newer struct.
            unsafe { (&raw const (*event).$name).read() }
        };
    }
    let text = |ptr: *const c_char| -> String {
        if ptr.is_null() {
            String::new()
        } else {
            // SAFETY: non-null strings are NUL-terminated per the header.
            unsafe { CStr::from_ptr(ptr) }
                .to_string_lossy()
                .into_owned()
        }
    };
    // Check the extent of optional fields. The 1.9 audio flags also need
    // the producer's version: they occupy padding in the 1.8 layout.
    let size = field!(struct_size) as usize;
    let has_1_1_fields = size >= std::mem::offset_of!(sys::jaal_event, favicon);
    let has_1_2_fields = size >= std::mem::offset_of!(sys::jaal_event, index);
    let has_1_5_fields = size >= std::mem::offset_of!(sys::jaal_event, find_matches);
    let has_1_6_fields = size >= std::mem::offset_of!(sys::jaal_event, audible);
    // The header pads the 1.9 struct out to its full size, so 1.10's fields
    // start past an older engine's struct and its padding.
    let has_1_9_fields =
        abi_minor >= 9 && size >= std::mem::offset_of!(sys::jaal_event, reserved_1_10);
    let before_lease_epoch = std::mem::offset_of!(sys::jaal_event, lease_epoch);
    let has_1_10_fields = abi_minor >= 10 && size >= before_lease_epoch;
    let has_lease_epoch = abi_minor >= browser_service::ABI_MINOR
        && size >= before_lease_epoch + std::mem::size_of::<u64>();
    let has_favicon_data = abi_minor >= FAVICON_ABI_MINOR
        && size
            >= std::mem::offset_of!(sys::jaal_event, favicon_png_size) + std::mem::size_of::<u32>();
    // Only these two kinds carry an index; the field is 0 on the others.
    let carries_index = matches!(
        field!(kind),
        sys::jaal_event_kind::JAAL_EVENT_TAB_INSERTED | sys::jaal_event_kind::JAAL_EVENT_TAB_MOVED
    );
    let index = (has_1_5_fields && carries_index)
        .then(|| usize::try_from(field!(index)).ok())
        .flatten();
    let state = || TabState {
        window: handle_or_none(field!(window)).map(Window),
        tab: Tab(field!(tab)),
        url: text(field!(url)),
        title: text(field!(title)),
        loading: field!(loading) != 0,
        active: field!(active) != 0,
        can_go_back: has_1_1_fields && field!(can_go_back) != 0,
        can_go_forward: has_1_1_fields && field!(can_go_forward) != 0,
        favicon: (has_1_2_fields && field!(favicon) != 0).then(|| ImageId(field!(favicon))),
        index,
        audible: has_1_9_fields && field!(audible) != 0,
        muted: has_1_9_fields && field!(muted) != 0,
        zoom_percent: if has_1_10_fields && field!(zoom_percent) > 0 {
            field!(zoom_percent) as u32
        } else {
            100
        },
        crash: if has_1_10_fields {
            Crash::from_raw(field!(crash_status))
        } else {
            Crash::None
        },
    };
    match field!(kind) {
        sys::jaal_event_kind::JAAL_EVENT_STARTED => Event::Started,
        sys::jaal_event_kind::JAAL_EVENT_PREF_CHANGED if abi_minor >= PREF_ABI_MINOR => {
            Event::PrefChanged {
                window: Window(field!(window)),
                name: text(field!(title)),
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_WILL_QUIT => Event::WillQuit,
        sys::jaal_event_kind::JAAL_EVENT_QUIT_CANCELLED => Event::QuitCancelled,
        sys::jaal_event_kind::JAAL_EVENT_WINDOW_CLOSED => {
            Event::WindowClosed(Window(field!(window)))
        }
        sys::jaal_event_kind::JAAL_EVENT_TAB_INSERTED => Event::TabInserted(state()),
        sys::jaal_event_kind::JAAL_EVENT_TAB_REMOVED => Event::TabRemoved {
            tab: Tab(field!(tab)),
            window_closing: has_1_5_fields && field!(window_closing) != 0,
            closed_before_commit: !field!(url).is_null() && text(field!(url)).is_empty(),
        },
        sys::jaal_event_kind::JAAL_EVENT_TAB_STATE => Event::TabState(state()),
        // The fields these two read were added in 1.1; an event from an
        // older engine is too short to hold them.
        sys::jaal_event_kind::JAAL_EVENT_KEY if has_1_1_fields => Event::Key {
            window: handle_or_none(field!(window)).map(Window),
            key: Key::from_raw(field!(key_code), field!(modifiers)),
            reserved: field!(key_reserved) != 0,
        },
        sys::jaal_event_kind::JAAL_EVENT_EXTENSIONS_CHANGED => Event::ExtensionsChanged,
        sys::jaal_event_kind::JAAL_EVENT_DOWNLOADS_CHANGED => Event::DownloadsChanged,
        sys::jaal_event_kind::JAAL_EVENT_DOWNLOAD_STARTED => {
            Event::DownloadStarted(Window(field!(window)))
        }
        sys::jaal_event_kind::JAAL_EVENT_CLOSE_WITH_DOWNLOADS if has_1_10_fields => {
            Event::CloseWithDownloads {
                window: Window(field!(window)),
                downloads: field!(download_count).max(0) as u32,
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_IMPORT_SOURCES => Event::ImportSourcesReady,
        sys::jaal_event_kind::JAAL_EVENT_IMPORT_PROGRESS => Event::ImportProgress,
        sys::jaal_event_kind::JAAL_EVENT_NATIVE_MODAL if abi_minor >= OVERLAY_ABI_MINOR => {
            Event::NativeModal {
                window: Window(field!(window)),
                active: field!(active) != 0,
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_PAGE_FAVICON if has_favicon_data => {
            let data = field!(favicon_png);
            let len = field!(favicon_png_size) as usize;
            let png = if data.is_null() || len == 0 {
                Vec::new()
            } else {
                // SAFETY: the engine lends these bytes for the event callback.
                unsafe { std::slice::from_raw_parts(data, len) }.to_vec()
            };
            Event::PageFavicon {
                window: Window(field!(window)),
                url: text(field!(url)),
                png,
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_BROWSER_LEASE_PAUSED if has_lease_epoch => {
            Event::BrowserLeasePaused(BrowserLease {
                tab: Tab(field!(tab)),
                epoch: field!(lease_epoch),
            })
        }
        sys::jaal_event_kind::JAAL_EVENT_BROWSER_LEASE_ENDED if has_lease_epoch => {
            Event::BrowserLeaseEnded(BrowserLease {
                tab: Tab(field!(tab)),
                epoch: field!(lease_epoch),
            })
        }
        sys::jaal_event_kind::JAAL_EVENT_BROWSER_APPROVAL
            if has_lease_epoch && abi_minor >= browser_service::GUARDED_ABI_MINOR =>
        {
            Event::BrowserApproval {
                lease: BrowserLease {
                    tab: Tab(field!(tab)),
                    epoch: field!(lease_epoch),
                },
                json: text(field!(url)),
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_SUGGESTIONS => {
            Event::SuggestionsChanged(Window(field!(window)))
        }
        sys::jaal_event_kind::JAAL_EVENT_COMPOSER_CATALOG if abi_minor >= 19 => {
            Event::ComposerCatalog {
                window: Window(field!(window)),
                json: text(field!(url)),
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_COMPOSER_HISTORY_CLEARED if abi_minor >= 19 => {
            Event::ComposerHistoryCleared(Window(field!(window)))
        }
        sys::jaal_event_kind::JAAL_EVENT_COMPOSER_INPUT if abi_minor >= 19 && has_1_1_fields => {
            Event::ComposerInput {
                window: Window(field!(window)),
                text: text(field!(url)),
                key: Key::from_raw(field!(key_code), field!(modifiers)),
            }
        }
        sys::jaal_event_kind::JAAL_EVENT_TAB_MOVED if index.is_some() => Event::TabMoved {
            tab: Tab(field!(tab)),
            index: index.unwrap_or_default(),
        },
        sys::jaal_event_kind::JAAL_EVENT_FIND_RESULT if has_1_6_fields => Event::FindResult {
            tab: Tab(field!(tab)),
            matches: field!(find_matches).max(0) as u32,
            active: field!(find_active).max(0) as u32,
            last: field!(find_final) != 0,
        },
        sys::jaal_event_kind::JAAL_EVENT_SESSION_RESTORED => {
            Event::SessionRestored(Window(field!(window)))
        }
        sys::jaal_event_kind::JAAL_EVENT_WINDOW_STATE if has_1_1_fields => {
            Event::WindowState(WindowInfo {
                window: Window(field!(window)),
                state: WindowState::from_raw(field!(window_state)),
                active: field!(window_active) != 0,
                client_width: field!(client_width),
                client_height: field!(client_height),
                scale: field!(scale),
            })
        }
        other => Event::Unknown(other.0),
    }
}

/// The engine, as seen from the UI library. Cheap to copy; all copies talk to
/// the same engine.
///
/// Every call must run on the engine's UI thread, so an `Engine` can't be
/// moved to another thread or shared with one:
///
/// ```compile_fail,E0277
/// fn call_from_a_worker(engine: jaal_engine::Engine) {
///     std::thread::spawn(move || engine.quit());
/// }
/// ```
///
/// ```compile_fail,E0277
/// fn share_with_a_worker(engine: &'static jaal_engine::Engine) {
///     std::thread::spawn(move || engine.quit());
/// }
/// ```
#[derive(Clone, Copy)]
pub struct Engine {
    backend: Backend,
    // A raw pointer is neither Send nor Sync, and so is anything holding one.
    // Without it Engine could be both, and safe code
    // could call the engine from a worker thread.
    ui_thread_only: PhantomData<*const ()>,
}

#[derive(Clone, Copy)]
enum Backend {
    Real(&'static sys::jaal_engine_api),
    #[cfg(feature = "mock")]
    Mock(mock::Id),
}

macro_rules! mock_call {
    ($engine:expr, $method:ident($($arg:expr),* $(,)?)) => {
        #[cfg(feature = "mock")]
        if let Backend::Mock(id) = $engine.backend {
            return mock::with_state(id, |state| state.$method($($arg),*));
        }
    };
}

impl Engine {
    #[inline]
    fn api(&self) -> Result<&'static sys::jaal_engine_api, Error> {
        match self.backend {
            Backend::Real(api) => Ok(api),
            #[cfg(feature = "mock")]
            Backend::Mock(_) => Err(Error::NotInMock),
        }
    }

    #[inline]
    pub fn is_mock(&self) -> bool {
        match self.backend {
            Backend::Real(_) => false,
            #[cfg(feature = "mock")]
            Backend::Mock(_) => true,
        }
    }

    #[cfg(feature = "mock")]
    pub fn finish_mock_loads(&self) -> Result<(), Error> {
        mock_call!(self, finish_loads());
        Err(Error::Unsupported)
    }

    /// Asks the engine for its call table.
    ///
    /// Returns [`Error::Unsupported`] when the engine's ABI major differs from
    /// [`ABI_MAJOR`].
    ///
    /// # Safety
    /// `get_api` must be the function the engine passed to `jaal_ui_main`, and
    /// this must run on the engine's UI thread.
    pub unsafe fn from_get_api(get_api: sys::jaal_engine_get_api_fn) -> Result<Self, Error> {
        let get_api = get_api.ok_or(Error::Invalid)?;
        let size = std::mem::size_of::<sys::jaal_engine_api>() as u32;
        // SAFETY: the engine guarantees get_api is callable on this thread.
        let api = unsafe { get_api(ABI_MAJOR, size) };
        if api.is_null() {
            return Err(Error::Unsupported);
        }
        // SAFETY: every ABI 1 table starts with the version header.
        let (table_size, major) = unsafe {
            (
                std::ptr::addr_of!((*api).struct_size).read() as usize,
                std::ptr::addr_of!((*api).abi_major).read(),
            )
        };
        let before_imports = std::mem::offset_of!(sys::jaal_engine_api, import_scan);
        let before_defaults = std::mem::offset_of!(sys::jaal_engine_api, set_default_search);
        let before_restored_tab = std::mem::offset_of!(sys::jaal_engine_api, tab_open_restored);
        let before_overlays = std::mem::offset_of!(sys::jaal_engine_api, window_attach_overlay);
        let before_browser_service =
            std::mem::offset_of!(sys::jaal_engine_api, browser_lease_start);
        let before_favicons = std::mem::offset_of!(sys::jaal_engine_api, tab_favicon_copy);
        let before_prefs = std::mem::offset_of!(sys::jaal_engine_api, get_pref);
        let before_composer = std::mem::offset_of!(sys::jaal_engine_api, window_refresh_composer);
        let before_autoplay = std::mem::offset_of!(sys::jaal_engine_api, get_site_autoplay);
        let before_screenshot = std::mem::offset_of!(sys::jaal_engine_api, browser_screenshot);
        if major != ABI_MAJOR || table_size < before_imports {
            return Err(Error::Unsupported);
        }
        let api = if table_size >= size as usize {
            // SAFETY: all known fields are present and the table lives for the process.
            unsafe { &*api }
        } else {
            // Preserve the complete older prefix and leave new calls absent. Engine
            // handles share the resulting table for the lifetime of the process.
            let mut old = Box::<sys::jaal_engine_api>::default();
            let prefix = if table_size >= before_screenshot {
                before_screenshot
            } else if table_size >= before_autoplay {
                before_autoplay
            } else if table_size >= before_composer {
                before_composer
            } else if table_size >= before_prefs {
                before_prefs
            } else if table_size >= before_favicons {
                before_favicons
            } else if table_size >= before_browser_service {
                before_browser_service
            } else if table_size >= before_overlays {
                before_overlays
            } else if table_size >= before_restored_tab {
                before_restored_tab
            } else if table_size >= before_defaults {
                before_defaults
            } else {
                before_imports
            };
            // SAFETY: both allocations contain the selected complete prefix.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    api.cast::<u8>(),
                    (&mut *old as *mut sys::jaal_engine_api).cast::<u8>(),
                    prefix,
                );
            }
            Box::leak(old)
        };
        Ok(Self {
            backend: Backend::Real(api),
            ui_thread_only: PhantomData,
        })
    }

    /// Routes every engine event to `on_event`, replacing any earlier handler.
    /// The handler lives until the process ends.
    pub fn on_event(&self, on_event: impl FnMut(Event) + 'static) -> Result<(), Error> {
        let api = self.api()?;
        type Handler = (u32, Box<dyn FnMut(Event)>);
        unsafe extern "C" fn trampoline(user_data: *mut c_void, event: *const sys::jaal_event) {
            // SAFETY: user_data is the leaked Handler below; the engine calls
            // this on the UI thread only, never re-entrantly.
            let (abi_minor, handler) = unsafe { &mut *(user_data as *mut Handler) };
            // SAFETY: the engine passes a valid event for its ABI minor.
            handler(unsafe { event_from_raw_for_abi(event, *abi_minor) });
        }
        // Leaked on purpose: the engine may deliver events until the process
        // ends, and a later on_event() replaces the sink but not the memory.
        let handler: Handler = (api.abi_minor, Box::new(on_event));
        let user_data = Box::into_raw(Box::new(handler)).cast();
        let set = api.set_event_sink.ok_or(Error::Unsupported)?;
        // SAFETY: trampoline matches jaal_event_sink and user_data outlives it.
        check(unsafe { set(Some(trampoline), user_data) })
    }

    /// Starts quitting. Ends in [`Event::WillQuit`] or [`Event::QuitCancelled`].
    pub fn quit(&self) -> Result<(), Error> {
        mock_call!(self, quit());
        let quit = self.api()?.quit.ok_or(Error::Unsupported)?;
        // SAFETY: no arguments.
        check(unsafe { quit() })
    }

    pub fn create_window(&self) -> Result<Window, Error> {
        mock_call!(self, create_window());
        let create = self.api()?.window_create.ok_or(Error::Unsupported)?;
        let mut out = sys::jaal_handle::default();
        // SAFETY: out is a valid pointer for the call.
        check(unsafe { create(&mut out) })?;
        Ok(Window(out))
    }

    pub fn create_window_with(&self, options: WindowOptions) -> Result<Window, Error> {
        mock_call!(self, create_window());
        let create = self.api()?.window_create_with.ok_or(Error::Unsupported)?;
        let options = sys::jaal_window_options {
            struct_size: std::mem::size_of::<sys::jaal_window_options>() as u32,
            frameless: options.frameless as u8,
        };
        let mut out = sys::jaal_handle::default();
        // SAFETY: both pointers are valid for the call.
        check(unsafe { create(&options, &mut out) })?;
        Ok(Window(out))
    }

    pub fn set_window_style(&self, window: Window, style: WindowStyle) -> Result<(), Error> {
        let set = self.api()?.window_set_style.ok_or(Error::Unsupported)?;
        let style = sys::jaal_window_style {
            struct_size: std::mem::size_of::<sys::jaal_window_style>() as u32,
            background_top: style.background_top,
            background_bottom: style.background_bottom,
            page_corner_radius: style.page_corner_radius,
            page_shadow_color: style.page_shadow_color,
            page_shadow_blur: style.page_shadow_blur,
            page_shadow_offset_y: style.page_shadow_offset_y,
            page_outline_color: style.page_outline_color,
        };
        // SAFETY: style is valid for the call.
        check(unsafe { set(window.0, &style) })
    }

    /// Pauses, plays, skips or mutes what `tab` plays (ABI 1.9).
    pub fn tab_media(&self, tab: Tab, action: MediaAction) -> Result<(), Error> {
        let media = self.api()?.tab_media.ok_or(Error::Unsupported)?;
        let action = match action {
            MediaAction::Pause => sys::jaal_media_action::JAAL_MEDIA_PAUSE,
            MediaAction::Play => sys::jaal_media_action::JAAL_MEDIA_PLAY,
            MediaAction::Next => sys::jaal_media_action::JAAL_MEDIA_NEXT,
            MediaAction::Mute => sys::jaal_media_action::JAAL_MEDIA_MUTE,
            MediaAction::Unmute => sys::jaal_media_action::JAAL_MEDIA_UNMUTE,
        };
        // SAFETY: plain values.
        check(unsafe { media(tab.0, action) })
    }

    /// Runs one of Chrome's commands on `tab`, which must be its window's
    /// active tab (ABI 1.10). [`Error::Unsupported`] when Chrome has it
    /// turned off for the page, such as zooming in past 500%.
    pub fn tab_command(&self, tab: Tab, command: TabCommand) -> Result<(), Error> {
        mock_call!(self, tab_command(tab, command));
        let run = self.api()?.tab_command.ok_or(Error::Unsupported)?;
        use sys::jaal_tab_command as C;
        let command = match command {
            TabCommand::ReloadHard => C::JAAL_TAB_RELOAD_HARD,
            TabCommand::ZoomIn => C::JAAL_TAB_ZOOM_IN,
            TabCommand::ZoomOut => C::JAAL_TAB_ZOOM_OUT,
            TabCommand::ZoomReset => C::JAAL_TAB_ZOOM_RESET,
            TabCommand::Print => C::JAAL_TAB_PRINT,
            TabCommand::DevTools => C::JAAL_TAB_DEVTOOLS,
            TabCommand::DevToolsConsole => C::JAAL_TAB_DEVTOOLS_CONSOLE,
            TabCommand::DevToolsInspect => C::JAAL_TAB_DEVTOOLS_INSPECT,
            TabCommand::ViewSource => C::JAAL_TAB_VIEW_SOURCE,
            TabCommand::SavePage => C::JAAL_TAB_SAVE_PAGE,
            TabCommand::TaskManager => C::JAAL_TAB_TASK_MANAGER,
        };
        // SAFETY: plain values.
        check(unsafe { run(tab.0, command) })
    }

    /// Answers [`Event::CloseWithDownloads`]: `close` cancels the downloads
    /// and goes on closing or quitting; otherwise the window and its
    /// downloads stay (ABI 1.10).
    pub fn confirm_close(&self, window: Window, close: bool) -> Result<(), Error> {
        let confirm = self.api()?.window_confirm_close.ok_or(Error::Unsupported)?;
        // SAFETY: plain values.
        check(unsafe { confirm(window.0, close as u8) })
    }

    pub fn set_window_paint(&self, window: Window, paint: &WindowPaint) -> Result<(), Error> {
        let set = self.api()?.window_set_paint.ok_or(Error::Unsupported)?;
        if paint.layers.len() > sys::JAAL_PAINT_MAX_LAYERS as usize {
            return Err(Error::Invalid);
        }
        let mut layers = [sys::jaal_paint_layer::default(); sys::JAAL_PAINT_MAX_LAYERS as usize];
        for (out, layer) in layers.iter_mut().zip(&paint.layers) {
            *out = match *layer {
                PaintLayer::Linear { angle, from, to } => sys::jaal_paint_layer {
                    kind: sys::jaal_paint_layer_kind::JAAL_PAINT_LINEAR.0 as u32,
                    from,
                    to,
                    angle,
                    ..Default::default()
                },
                PaintLayer::Radial {
                    center,
                    radius,
                    from,
                    to,
                    to_at,
                } => sys::jaal_paint_layer {
                    kind: sys::jaal_paint_layer_kind::JAAL_PAINT_RADIAL.0 as u32,
                    from,
                    to,
                    center_x: center.0,
                    center_y: center.1,
                    radius_x: radius.0,
                    radius_y: radius.1,
                    to_at,
                    ..Default::default()
                },
            };
        }
        let paint = sys::jaal_window_paint {
            struct_size: std::mem::size_of::<sys::jaal_window_paint>() as u32,
            base: paint.base,
            layers,
            layer_count: paint.layers.len() as u32,
            opacity: paint.opacity,
            blur_behind: paint.blur_behind as u8,
            dark: paint.dark as u8,
            stars: paint.stars,
            grain: paint.grain,
        };
        // SAFETY: paint is valid for the call.
        check(unsafe { set(window.0, &paint) })
    }

    /// Starts moving the window with the mouse, as a drag on a title bar
    /// does. Call it from a mouse-down in one of the app's views, while the
    /// button is still down.
    pub fn begin_window_drag(&self, window: Window) -> Result<(), Error> {
        let begin = self.api()?.window_begin_drag.ok_or(Error::Unsupported)?;
        // SAFETY: plain values.
        check(unsafe { begin(window.0) })
    }

    /// Asks the window to close; a page's beforeunload may refuse.
    pub fn close_window(&self, window: Window) -> Result<(), Error> {
        mock_call!(self, close_window(window));
        let close = self.api()?.window_close.ok_or(Error::Unsupported)?;
        // SAFETY: plain values.
        check(unsafe { close(window.0) })
    }

    /// The window's HWND on Windows or NSWindow pointer on the Mac.
    pub fn native_handle(&self, window: Window) -> Result<*mut c_void, Error> {
        let get = self.api()?.window_native_handle.ok_or(Error::Unsupported)?;
        let mut out = std::ptr::null_mut();
        // SAFETY: out is a valid pointer for the call.
        check(unsafe { get(window.0, &mut out) })?;
        Ok(out)
    }

    pub fn set_page_rect(&self, window: Window, rect: Rect) -> Result<(), Error> {
        let set = self.api()?.window_set_page_rect.ok_or(Error::Unsupported)?;
        let rect = sys::jaal_rect {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        };
        // SAFETY: plain values.
        check(unsafe { set(window.0, rect) })
    }

    pub fn open_tab(&self, window: Window, url: &str, foreground: bool) -> Result<Tab, Error> {
        mock_call!(self, open_tab(window, url, foreground));
        let open = self.api()?.tab_open.ok_or(Error::Unsupported)?;
        Self::open_tab_with(open, window, url, foreground)
    }

    /// Opens an address-bar URL and counts the visit as typed.
    pub fn open_typed_tab(
        &self,
        window: Window,
        url: &str,
        foreground: bool,
    ) -> Result<Tab, Error> {
        let api = self.api()?;
        if api.abi_minor < 13 {
            return Err(Error::Unsupported);
        }
        let open = api.tab_open_typed.ok_or(Error::Unsupported)?;
        Self::open_tab_with(open, window, url, foreground)
    }

    fn open_tab_with(
        open: unsafe extern "C" fn(
            sys::jaal_handle,
            *const c_char,
            u8,
            *mut sys::jaal_handle,
        ) -> sys::jaal_status,
        window: Window,
        url: &str,
        foreground: bool,
    ) -> Result<Tab, Error> {
        let url = CString::new(url).map_err(|_| Error::Invalid)?;
        let mut out = sys::jaal_handle::default();
        // SAFETY: url is NUL-terminated and borrowed for the call only.
        check(unsafe { open(window.0, url.as_ptr(), foreground as u8, &mut out) })?;
        Ok(Tab(out))
    }

    /// Reads a setting from the engine's allow-list.
    pub fn pref(&self, window: Window, name: &str) -> Result<Pref, Error> {
        let api = self.api()?;
        let get = api.get_pref.ok_or(Error::Unsupported)?;
        let name = CString::new(name).map_err(|_| Error::Invalid)?;
        read_json(|out, size, written| unsafe { get(window.0, name.as_ptr(), out, size, written) })
    }

    /// Writes a setting through Chromium's profile services.
    pub fn set_pref(
        &self,
        window: Window,
        name: &str,
        value: &serde_json::Value,
    ) -> Result<(), Error> {
        let api = self.api()?;
        let set = api.set_pref.ok_or(Error::Unsupported)?;
        let name = CString::new(name).map_err(|_| Error::Invalid)?;
        let value = CString::new(value.to_string()).map_err(|_| Error::Invalid)?;
        check(unsafe { set(window.0, name.as_ptr(), value.as_ptr()) })
    }

    /// Selects a built-in search engine for the window's profile.
    pub fn set_default_search(&self, window: Window, engine_id: &str) -> Result<(), Error> {
        let api = self.api()?;
        if api.abi_minor < 13 {
            return Err(Error::Unsupported);
        }
        let set = api.set_default_search.ok_or(Error::Unsupported)?;
        let engine_id = CString::new(engine_id).map_err(|_| Error::Invalid)?;
        // SAFETY: engine_id is NUL-terminated and borrowed for the call.
        check(unsafe { set(window.0, engine_id.as_ptr()) })
    }

    pub fn supports_overlay(&self) -> bool {
        self.overlay_api().is_ok_and(|api| {
            api.window_attach_overlay.is_some()
                && api.window_set_overlay_blurs.is_some()
                && api.window_attach_overlay_popup.is_some()
        })
    }

    fn autoplay_api(&self) -> Result<&'static sys::jaal_engine_api, Error> {
        let api = self.api()?;
        if api.abi_minor < AUTOPLAY_ABI_MINOR {
            return Err(Error::Unsupported);
        }
        Ok(api)
    }

    /// Reads the explicit autoplay exception for an HTTP(S) origin (ABI 1.20).
    pub fn site_autoplay(&self, window: Window, url: &str) -> Result<bool, Error> {
        let get = self
            .autoplay_api()?
            .get_site_autoplay
            .ok_or(Error::Unsupported)?;
        let url = CString::new(url).map_err(|_| Error::Invalid)?;
        let mut allowed = 0;
        // SAFETY: url and allowed are valid for the duration of the call.
        check(unsafe { get(window.0, url.as_ptr(), &mut allowed) })?;
        Ok(allowed != 0)
    }

    /// Sets or removes the autoplay exception for an HTTP(S) origin (ABI 1.20).
    pub fn set_site_autoplay(&self, window: Window, url: &str, allowed: bool) -> Result<(), Error> {
        let set = self
            .autoplay_api()?
            .set_site_autoplay
            .ok_or(Error::Unsupported)?;
        let url = CString::new(url).map_err(|_| Error::Invalid)?;
        // SAFETY: url is NUL-terminated and borrowed for the call.
        check(unsafe { set(window.0, url.as_ptr(), allowed.into()) })
    }

    fn overlay_api(&self) -> Result<&'static sys::jaal_engine_api, Error> {
        let api = self.api()?;
        if api.abi_minor < OVERLAY_ABI_MINOR {
            return Err(Error::Unsupported);
        }
        Ok(api)
    }

    pub fn attach_overlay(&self, window: Window, view: NativeView) -> Result<(), Error> {
        let attach = self
            .overlay_api()?
            .window_attach_overlay
            .ok_or(Error::Unsupported)?;
        check(unsafe { attach(window.0, view.0) })
    }

    pub fn attach_overlay_popup(
        &self,
        window: Window,
        view: NativeView,
        options: ViewOptions,
        passive: bool,
    ) -> Result<(), Error> {
        let attach = self
            .overlay_api()?
            .window_attach_overlay_popup
            .ok_or(Error::Unsupported)?;
        check(unsafe { attach(window.0, view.0, &options.to_raw(), passive.into()) })
    }

    pub fn set_overlay_blurs(
        &self,
        window: Window,
        width: u32,
        height: u32,
        scale: f32,
        blurs: &[OverlayBlur],
    ) -> Result<(), Error> {
        let set = self
            .overlay_api()?
            .window_set_overlay_blurs
            .ok_or(Error::Unsupported)?;
        let count = u32::try_from(blurs.len()).map_err(|_| Error::Invalid)?;
        check(unsafe { set(window.0, width, height, scale, blurs.as_ptr(), count) })
    }

    /// Builds a URL with the profile's current default search engine.
    pub fn search_url(&self, window: Window, query: &str) -> Result<String, Error> {
        let api = self.api()?;
        if api.abi_minor < 13 {
            return Err(Error::Unsupported);
        }
        let search = api.search_url.ok_or(Error::Unsupported)?;
        let query = CString::new(query).map_err(|_| Error::Invalid)?;
        read_json(|out, size, written| {
            // SAFETY: query is NUL-terminated and read_json supplies the output buffer.
            unsafe { search(window.0, query.as_ptr(), out, size, written) }
        })
    }

    /// Adds a restored HTTP(S) page in the background. It stays unloaded
    /// until selected. This call is available starting with ABI 1.14.
    pub fn open_restored_tab(&self, window: Window, url: &str, title: &str) -> Result<Tab, Error> {
        let restore = self.api()?.tab_open_restored.ok_or(Error::Unsupported)?;
        let url = CString::new(url).map_err(|_| Error::Invalid)?;
        let title = CString::new(title).map_err(|_| Error::Invalid)?;
        let mut out = sys::jaal_handle::default();
        // SAFETY: both strings are NUL-terminated and out is writable.
        check(unsafe { restore(window.0, url.as_ptr(), title.as_ptr(), &mut out) })?;
        Ok(Tab(out))
    }

    pub fn close_tab(&self, tab: Tab) -> Result<(), Error> {
        mock_call!(self, close_tab(tab));
        let close = self.api()?.tab_close.ok_or(Error::Unsupported)?;
        // SAFETY: plain values.
        check(unsafe { close(tab.0) })
    }

    /// Closes a tab whose restore entry is managed by the caller.
    pub fn close_tab_without_history(&self, tab: Tab) -> Result<(), Error> {
        mock_call!(self, close_tab_without_history(tab));
        self.close_tab(tab)
    }

    pub fn activate_tab(&self, tab: Tab) -> Result<(), Error> {
        mock_call!(self, activate_tab(tab));
        let activate = self.api()?.tab_activate.ok_or(Error::Unsupported)?;
        // SAFETY: plain values.
        check(unsafe { activate(tab.0) })
    }

    pub fn load(&self, tab: Tab, url: &str) -> Result<(), Error> {
        mock_call!(self, load(tab, url));
        let load = self.api()?.tab_load.ok_or(Error::Unsupported)?;
        let url = CString::new(url).map_err(|_| Error::Invalid)?;
        // SAFETY: url is NUL-terminated and borrowed for the call only.
        check(unsafe { load(tab.0, url.as_ptr()) })
    }

    /// Goes back or forward in the tab's history, reloads it, or stops its
    /// load. Back and forward answer [`Error::Invalid`] when the tab has
    /// nowhere to go.
    pub fn navigate(&self, tab: Tab, action: NavAction) -> Result<(), Error> {
        mock_call!(self, navigate(tab, action));
        let navigate = self.api()?.tab_navigate.ok_or(Error::Unsupported)?;
        let action = match action {
            NavAction::Back => sys::jaal_nav_action::JAAL_NAV_BACK,
            NavAction::Forward => sys::jaal_nav_action::JAAL_NAV_FORWARD,
            NavAction::Reload => sys::jaal_nav_action::JAAL_NAV_RELOAD,
            NavAction::Stop => sys::jaal_nav_action::JAAL_NAV_STOP,
        };
        // SAFETY: plain values.
        check(unsafe { navigate(tab.0, action) })
    }

    /// Names the app's reserved shortcuts: keys the page must never get,
    /// such as Ctrl+T. The engine calls `is_reserved` from the middle of
    /// Chrome's key handling, so it is a plain function that can only look
    /// the key up. A reserved key then arrives as an [`Event::Key`].
    pub fn set_shortcut_filter(&self, is_reserved: fn(Key) -> bool) -> Result<(), Error> {
        unsafe extern "C" fn trampoline(
            user_data: *mut c_void,
            key_code: u32,
            modifiers: u32,
        ) -> u8 {
            // SAFETY: user_data is the fn pointer passed below.
            let is_reserved: fn(Key) -> bool = unsafe { std::mem::transmute(user_data) };
            is_reserved(Key::from_raw(key_code, modifiers)) as u8
        }
        let set = self.api()?.set_shortcut_filter.ok_or(Error::Unsupported)?;
        // SAFETY: trampoline matches jaal_shortcut_filter, and a fn pointer
        // is valid for the whole process.
        check(unsafe { set(Some(trampoline), is_reserved as *mut c_void) })
    }

    /// Where the page goes, kept as the window resizes.
    pub fn set_page_placement(&self, window: Window, placement: Placement) -> Result<(), Error> {
        let set = self
            .api()?
            .window_set_page_placement
            .ok_or(Error::Unsupported)?;
        // SAFETY: plain values.
        check(unsafe { set(window.0, placement.to_raw()) })
    }

    /// Shows one of the app's native views (an HWND on Windows) inside the
    /// window, above the page. The engine makes it a child of the window and
    /// keeps it placed; later views sit above earlier ones. The app still
    /// owns the view. The engine moves it from a later task, never from
    /// inside this call.
    pub fn attach_view(
        &self,
        window: Window,
        native_view: NativeView,
        options: ViewOptions,
    ) -> Result<(), Error> {
        let attach = self.api()?.window_attach_view.ok_or(Error::Unsupported)?;
        let options = options.to_raw();
        // SAFETY: options is valid for the call; the engine checks that
        // native_view is a live window of this thread before using it.
        check(unsafe { attach(window.0, native_view.0, &options) })
    }

    pub fn update_view(
        &self,
        window: Window,
        native_view: NativeView,
        options: ViewOptions,
    ) -> Result<(), Error> {
        let update = self.api()?.window_update_view.ok_or(Error::Unsupported)?;
        let options = options.to_raw();
        // SAFETY: as in attach_view.
        check(unsafe { update(window.0, native_view.0, &options) })
    }

    pub fn detach_view(&self, window: Window, native_view: NativeView) -> Result<(), Error> {
        let detach = self.api()?.window_detach_view.ok_or(Error::Unsupported)?;
        // SAFETY: the engine only compares native_view with views it holds.
        check(unsafe { detach(window.0, native_view.0) })
    }

    /// Gives keyboard focus back to the page, after one of the app's views
    /// had it.
    pub fn focus_page(&self, window: Window) -> Result<(), Error> {
        let focus = self.api()?.window_focus_page.ok_or(Error::Unsupported)?;
        // SAFETY: plain values.
        check(unsafe { focus(window.0) })
    }

    /// Minimizes, maximizes, restores or fullscreens the window. The change
    /// arrives as an [`Event::WindowState`].
    pub fn set_window_state(&self, window: Window, state: WindowState) -> Result<(), Error> {
        let set = self.api()?.window_set_state.ok_or(Error::Unsupported)?;
        // SAFETY: plain values.
        check(unsafe { set(window.0, state.to_raw()) })
    }

    /// The extensions of the tab's profile that have a toolbar action, sorted
    /// by name, with their state on that tab. Empty until the profile's
    /// extensions have loaded; an [`Event::ExtensionsChanged`] follows.
    pub fn extensions(&self, tab: Tab) -> Result<Vec<Extension>, Error> {
        let list = self.api()?.extensions_list.ok_or(Error::Unsupported)?;
        // The list can grow between asking for its size and copying it, when
        // an extension installs in between; then ask again.
        for _ in 0..3 {
            let mut size = 0u32;
            // SAFETY: a null buffer asks only for the size.
            check(unsafe { list(tab.0, std::ptr::null_mut(), 0, &mut size) })?;
            let mut json = vec![0u8; size as usize];
            let mut copied = 0u32;
            // SAFETY: json holds `size` writable bytes for the call.
            match check(unsafe { list(tab.0, json.as_mut_ptr() as *mut c_char, size, &mut copied) })
            {
                Err(Error::Invalid) => continue,
                other => other?,
            }
            json.truncate(copied as usize);
            return serde_json::from_slice(&json).map_err(|_| Error::Internal);
        }
        Err(Error::Internal)
    }

    /// Asks Chrome's address bar for suggestions for `text` typed in
    /// `window`, with the cursor at byte `cursor` (ABI 1.11). Each call
    /// replaces the last; [`Event::SuggestionsChanged`] says when to read
    /// [`Engine::suggestions`]. `prevent_inline` asks for no inline
    /// completion, as after the user deleted text.
    pub fn suggest(
        &self,
        window: Window,
        text: &str,
        cursor: usize,
        prevent_inline: bool,
    ) -> Result<(), Error> {
        mock_call!(self, suggest(window, text, cursor, prevent_inline));
        let start = self.api()?.suggest_start.ok_or(Error::Unsupported)?;
        let text = CString::new(text).map_err(|_| Error::Invalid)?;
        let cursor = u32::try_from(cursor).map_err(|_| Error::Invalid)?;
        // SAFETY: text is NUL-terminated and lives for the call.
        check(unsafe { start(window.0, text.as_ptr(), cursor, prevent_inline as u8) })
    }

    /// Ends the window's suggestion query, as when the address bar closes.
    pub fn stop_suggesting(&self, window: Window) -> Result<(), Error> {
        mock_call!(self, stop_suggesting(window));
        let stop = self.api()?.suggest_stop.ok_or(Error::Unsupported)?;
        // SAFETY: plain values.
        check(unsafe { stop(window.0) })
    }

    /// Requests a fresh composer catalog using the local profile services.
    pub fn refresh_composer(&self, window: Window) -> Result<(), Error> {
        mock_call!(self, refresh_composer(window));
        let api = self.api()?;
        if api.abi_minor < 19 {
            return Err(Error::Unsupported);
        }
        let refresh = api.window_refresh_composer.ok_or(Error::Unsupported)?;
        // SAFETY: the handle is passed by value on the UI thread.
        check(unsafe { refresh(window.0) })
    }

    /// The window's suggestions for the last [`Engine::suggest`].
    pub fn suggestions(&self, window: Window) -> Result<Suggestions, Error> {
        mock_call!(self, suggestions(window));
        let list = self.api()?.suggestions_list.ok_or(Error::Unsupported)?;
        // The list can change between asking for its size and copying it;
        // then ask again.
        for _ in 0..3 {
            let mut size = 0u32;
            // SAFETY: a null buffer asks only for the size.
            check(unsafe { list(window.0, std::ptr::null_mut(), 0, &mut size) })?;
            let mut json = vec![0u8; size as usize];
            let mut copied = 0u32;
            // SAFETY: json holds `size` writable bytes for the call.
            match check(unsafe {
                list(
                    window.0,
                    json.as_mut_ptr() as *mut c_char,
                    size,
                    &mut copied,
                )
            }) {
                Err(Error::Invalid) => continue,
                other => other?,
            }
            json.truncate(copied as usize);
            return serde_json::from_slice(&json).map_err(|_| Error::Internal);
        }
        Err(Error::Internal)
    }

    /// Whether the engine has the browser import calls added in ABI 1.12.
    pub fn supports_import(&self) -> bool {
        self.api()
            .is_ok_and(|api| api.abi_minor >= 12 && api.import_scan.is_some())
    }

    /// Starts looking for other browsers' data on this computer (ABI
    /// 1.12). [`Event::ImportSourcesReady`] says when
    /// [`Engine::import_sources`] has the answer. With the environment
    /// variable `JAAL_IMPORT_ROOTS` set, the engine looks only in that
    /// folder (`Local` and `Roaming` under it), never at the user's own.
    pub fn scan_imports(&self) -> Result<(), Error> {
        let scan = self.api()?.import_scan.ok_or(Error::Unsupported)?;
        // SAFETY: no arguments.
        check(unsafe { scan() })
    }

    /// What the last [`Engine::scan_imports`] found. [`Error::Cancelled`]
    /// before a scan has finished.
    pub fn import_sources(&self) -> Result<ImportSources, Error> {
        let list = self.api()?.import_sources.ok_or(Error::Unsupported)?;
        // SAFETY: read_json supplies the size pointer and output buffer.
        read_json(|out, size, written| unsafe { list(out, size, written) })
    }

    /// Imports `what` from one browser profile the scan listed into the
    /// profile of `window`, or of new windows for `None`. Progress arrives
    /// as [`Event::ImportProgress`]; read it with [`Engine::import_status`].
    /// [`Error::Invalid`] for a browser, profile or item the scan didn't
    /// list, [`Error::Denied`] while another import runs.
    pub fn start_import(
        &self,
        window: Option<Window>,
        browser: &str,
        profile: &str,
        what: &[ImportWhat],
    ) -> Result<(), Error> {
        let start = self.api()?.import_start.ok_or(Error::Unsupported)?;
        let request = serde_json::json!({
            "browser": browser,
            "profile": profile,
            "items": what.iter().map(|item| item.as_str()).collect::<Vec<_>>(),
        });
        let request = CString::new(request.to_string()).map_err(|_| Error::Invalid)?;
        // SAFETY: request is NUL-terminated and lives for the call.
        check(unsafe { start(raw_window(window), request.as_ptr()) })
    }

    /// Imports a password CSV the user exported from another browser,
    /// through Chrome's own importer, into the profile of `window` (or new
    /// windows'). The file stays; deleting it is the app's job.
    pub fn import_passwords_csv(
        &self,
        window: Option<Window>,
        path: &std::path::Path,
    ) -> Result<(), Error> {
        let import = self.api()?.import_passwords_csv.ok_or(Error::Unsupported)?;
        let path = path.to_str().ok_or(Error::Invalid)?;
        let path = CString::new(path).map_err(|_| Error::Invalid)?;
        // SAFETY: path is NUL-terminated and lives for the call.
        check(unsafe { import(raw_window(window), path.as_ptr()) })
    }

    /// The last import, running or done.
    pub fn import_status(&self) -> Result<ImportStatus, Error> {
        let status = self.api()?.import_status.ok_or(Error::Unsupported)?;
        // SAFETY: read_json supplies the size pointer and output buffer.
        read_json(|out, size, written| unsafe { status(out, size, written) })
    }

    /// The recent downloads of the window's profile, newest first.
    pub fn downloads(&self, window: Window) -> Result<Vec<Download>, Error> {
        let list = self.api()?.downloads_list.ok_or(Error::Unsupported)?;
        // The list can change between asking for its size and copying it;
        // then ask again.
        for _ in 0..3 {
            let mut size = 0u32;
            // SAFETY: a null buffer asks only for the size.
            check(unsafe { list(window.0, std::ptr::null_mut(), 0, &mut size) })?;
            let mut json = vec![0u8; size as usize];
            let mut copied = 0u32;
            // SAFETY: json holds `size` writable bytes for the call.
            match check(unsafe {
                list(
                    window.0,
                    json.as_mut_ptr() as *mut c_char,
                    size,
                    &mut copied,
                )
            }) {
                Err(Error::Invalid) => continue,
                other => other?,
            }
            json.truncate(copied as usize);
            return serde_json::from_slice(&json).map_err(|_| Error::Internal);
        }
        Err(Error::Internal)
    }

    /// Does `action` to a download from [`Engine::downloads`].
    /// [`Error::Invalid`] when it doesn't apply now, such as opening an
    /// unfinished file.
    pub fn act_on_download(
        &self,
        window: Window,
        id: u32,
        action: DownloadAction,
    ) -> Result<(), Error> {
        let act = self.api()?.download_act.ok_or(Error::Unsupported)?;
        let action = match action {
            DownloadAction::Open => sys::jaal_download_action::JAAL_DOWNLOAD_OPEN,
            DownloadAction::ShowInFolder => sys::jaal_download_action::JAAL_DOWNLOAD_SHOW_IN_FOLDER,
            DownloadAction::Cancel => sys::jaal_download_action::JAAL_DOWNLOAD_CANCEL,
            DownloadAction::Pause => sys::jaal_download_action::JAAL_DOWNLOAD_PAUSE,
            DownloadAction::Resume => sys::jaal_download_action::JAAL_DOWNLOAD_RESUME,
            DownloadAction::Keep => sys::jaal_download_action::JAAL_DOWNLOAD_KEEP,
            DownloadAction::Discard => sys::jaal_download_action::JAAL_DOWNLOAD_DISCARD,
            DownloadAction::Remove => sys::jaal_download_action::JAAL_DOWNLOAD_REMOVE,
        };
        // SAFETY: plain values only.
        check(unsafe { act(window.0, id, action) })
    }

    /// Pins the extension's button for the window's profile, or unpins it.
    pub fn set_extension_pinned(
        &self,
        window: Window,
        extension: &str,
        pinned: bool,
    ) -> Result<(), Error> {
        let set = self.api()?.extension_set_pinned.ok_or(Error::Unsupported)?;
        let extension = CString::new(extension).map_err(|_| Error::Invalid)?;
        // SAFETY: the ID is NUL-terminated and borrowed for the call only.
        check(unsafe { set(window.0, extension.as_ptr(), pinned as u8) })
    }

    /// Does what a click on the extension's button does in Chrome, on the
    /// window's active tab: runs its click handler, or opens its popup below
    /// `anchor`, the button's rectangle in window DIPs.
    /// [`Error::Unsupported`] for an extension whose button opens a side panel.
    pub fn run_extension_action(
        &self,
        tab: Tab,
        extension: &str,
        anchor: Rect,
    ) -> Result<(), Error> {
        let run = self.api()?.extension_run_action.ok_or(Error::Unsupported)?;
        let extension = CString::new(extension).map_err(|_| Error::Invalid)?;
        let anchor = sys::jaal_rect {
            x: anchor.x,
            y: anchor.y,
            width: anchor.width,
            height: anchor.height,
        };
        // SAFETY: the ID is NUL-terminated and borrowed for the call only.
        check(unsafe { run(tab.0, extension.as_ptr(), anchor) })
    }

    /// Reopens what the user closed last in the window's profile, like
    /// Chrome's Ctrl+Shift+T, into this window: a tab, or every tab of a
    /// closed window. The tabs arrive as [`Event::TabInserted`].
    /// [`Error::Cancelled`] when there is nothing to reopen.
    pub fn restore_closed_tab(&self, window: Window) -> Result<(), Error> {
        mock_call!(self, restore_closed_tab(window));
        let restore = self.api()?.tab_restore_closed.ok_or(Error::Unsupported)?;
        // SAFETY: plain values only.
        check(unsafe { restore(window.0) })
    }

    /// Brings the profile's last session back into a window that has no
    /// tabs yet. [`Event::SessionRestored`] follows, after the restored tabs.
    /// [`Error::Cancelled`] when the last session was already restored.
    pub fn restore_session(&self, window: Window) -> Result<(), Error> {
        mock_call!(self, restore_session(window));
        let restore = self
            .api()?
            .window_restore_session
            .ok_or(Error::Unsupported)?;
        // SAFETY: plain values only.
        check(unsafe { restore(window.0) })
    }

    /// Moves a tab to `index` in its window's list of tabs; past the end
    /// means the end. [`Event::TabMoved`] follows when its place changed.
    pub fn move_tab(&self, tab: Tab, index: usize) -> Result<(), Error> {
        mock_call!(self, move_tab(tab, index));
        let move_tab = self.api()?.tab_move.ok_or(Error::Unsupported)?;
        let index = i32::try_from(index).unwrap_or(i32::MAX);
        // SAFETY: plain values only.
        check(unsafe { move_tab(tab.0, index) })
    }

    /// Finds `text` in the tab's page, as Chrome's find bar does: the
    /// matches are highlighted and the next one (the previous one, when
    /// `forward` is false) is selected. The same text again moves on.
    /// Results arrive as [`Event::FindResult`]. Empty text clears the
    /// highlights.
    pub fn find(&self, tab: Tab, text: &str, forward: bool, match_case: bool) -> Result<(), Error> {
        mock_call!(self, find(tab, text, forward, match_case));
        let find = self.api()?.tab_find.ok_or(Error::Unsupported)?;
        let text = CString::new(text).map_err(|_| Error::Invalid)?;
        // SAFETY: text is NUL-terminated and borrowed for the call only.
        check(unsafe { find(tab.0, text.as_ptr(), forward as u8, match_case as u8) })
    }

    /// Ends finding in the tab: the highlights go and the selected match
    /// stays selected.
    pub fn stop_finding(&self, tab: Tab) -> Result<(), Error> {
        mock_call!(self, stop_finding(tab));
        let stop = self.api()?.tab_find_stop.ok_or(Error::Unsupported)?;
        // SAFETY: plain values only.
        check(unsafe { stop(tab.0) })
    }

    /// Where Chrome's own prompts hang from ("Save password?", a site asking
    /// for notifications), in client DIPs: the app's address field.
    pub fn set_prompt_anchor(&self, window: Window, anchor: Rect) -> Result<(), Error> {
        let set = self
            .api()?
            .window_set_prompt_anchor
            .ok_or(Error::Unsupported)?;
        let anchor = sys::jaal_rect {
            x: anchor.x,
            y: anchor.y,
            width: anchor.width,
            height: anchor.height,
        };
        // SAFETY: plain values only.
        check(unsafe { set(window.0, anchor) })
    }

    /// The folder of the window's profile, where the app keeps its own files.
    pub fn profile_dir(&self, window: Window) -> Result<std::path::PathBuf, Error> {
        let get = self.api()?.window_profile_dir.ok_or(Error::Unsupported)?;
        let mut size = 0u32;
        // SAFETY: a null buffer asks only for the size.
        check(unsafe { get(window.0, std::ptr::null_mut(), 0, &mut size) })?;
        let mut path = vec![0u8; size as usize];
        let mut copied = 0u32;
        // SAFETY: path holds `size` writable bytes for the call.
        check(unsafe {
            get(
                window.0,
                path.as_mut_ptr() as *mut c_char,
                size,
                &mut copied,
            )
        })?;
        path.truncate(copied as usize);
        String::from_utf8(path)
            .map(std::path::PathBuf::from)
            .map_err(|_| Error::Internal)
    }

    /// Copies an image's pixels out of the engine. [`Error::Gone`] means the
    /// image is no longer current: the tab's icon changed again, or the tab
    /// closed. A later event carries the ID that replaced it.
    pub fn copy_image(&self, id: ImageId) -> Result<Image, Error> {
        let copy = self.api()?.image_copy.ok_or(Error::Unsupported)?;
        let (mut width, mut height) = (0i32, 0i32);
        // SAFETY: both out pointers are valid; a null buffer asks only for
        // the size.
        check(unsafe { copy(id.0, &mut width, &mut height, std::ptr::null_mut(), 0) })?;
        let (width, height) = (
            u32::try_from(width).map_err(|_| Error::Internal)?,
            u32::try_from(height).map_err(|_| Error::Internal)?,
        );
        let mut bgra = vec![0u8; width as usize * height as usize * 4];
        let size = u32::try_from(bgra.len()).map_err(|_| Error::Internal)?;
        let (mut copied_width, mut copied_height) = (0i32, 0i32);
        // SAFETY: bgra holds `size` writable bytes for the call.
        check(unsafe {
            copy(
                id.0,
                &mut copied_width,
                &mut copied_height,
                bgra.as_mut_ptr(),
                size,
            )
        })?;
        // The image can't change under one ID, so a mismatch is an engine bug.
        if (copied_width, copied_height) != (width as i32, height as i32) {
            return Err(Error::Internal);
        }
        Ok(Image {
            width,
            height,
            bgra,
        })
    }

    fn favicon_api(&self) -> Result<&'static sys::jaal_engine_api, Error> {
        let api = self.api()?;
        if api.abi_minor < FAVICON_ABI_MINOR {
            return Err(Error::Unsupported);
        }
        Ok(api)
    }

    /// Copies PNG bytes for the tab's current favicon at 2x scale. A stale
    /// tab handle or image ID returns [`Error::Gone`].
    pub fn copy_tab_favicon(&self, tab: Tab, id: ImageId) -> Result<Vec<u8>, Error> {
        let copy = self
            .favicon_api()?
            .tab_favicon_copy
            .ok_or(Error::Unsupported)?;
        let mut size = 0;
        // SAFETY: the null buffer asks for the byte count only.
        check(unsafe { copy(tab.0, id.0, std::ptr::null_mut(), 0, &mut size) })?;
        let mut png = vec![0; size as usize];
        let mut copied = 0;
        // SAFETY: png has room for size writable bytes.
        check(unsafe { copy(tab.0, id.0, png.as_mut_ptr(), size, &mut copied) })?;
        png.truncate(copied as usize);
        Ok(png)
    }

    /// Starts a local favicon lookup for a page. The result arrives as
    /// [`Event::PageFavicon`].
    pub fn request_page_favicon(&self, window: Window, url: &str) -> Result<(), Error> {
        let request = self
            .favicon_api()?
            .request_page_favicon
            .ok_or(Error::Unsupported)?;
        let url = CString::new(url).map_err(|_| Error::Invalid)?;
        // SAFETY: url is NUL-terminated and valid for the call.
        check(unsafe { request(window.0, url.as_ptr()) })
    }
}

#[cfg(test)]
mod tests;
