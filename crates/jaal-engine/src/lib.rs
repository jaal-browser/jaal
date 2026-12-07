//! Safe Rust API over `jaal_engine.h`, the engine's C API.
//!
//! The UI library gets an [`Engine`] from the `get_api` function the engine
//! passes to `jaal_ui_main`. Every call runs on the engine's UI thread (the
//! main thread), and events arrive later from the top of the loop, never from
//! inside a call. See docs/engine.md › The C API.

pub use jaal_engine_sys as sys;
use std::ffi::{CStr, CString, c_char, c_void};
use std::fmt;
use std::marker::PhantomData;

mod browser_service;
pub use browser_service::BrowserLease;
mod downloads;
mod events;
pub use downloads::{Download, DownloadAction, DownloadState};
#[cfg(test)]
use events::event_from_raw;
use events::event_from_raw_for_abi;
#[cfg(feature = "mock")]
pub mod mock;
#[cfg(windows)]
mod windows;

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

