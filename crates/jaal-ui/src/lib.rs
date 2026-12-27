//! jaal's UI library. The engine loads it in the browser process and calls
//! `jaal_ui_main` on Chromium's UI thread. GPUI then runs inside Chromium's
//! message loop (docs/engine.md). The engine owns each
//! window and its page, and GPUI draws the sidebar and the command bar in
//! child windows the engine keeps placed.
//!
//! Windows passes a link or file to open as the single argument after `--`.
//!
//! What a launch can ask for, through the environment:
//! - `JAAL_UI_URL`: the tabs to open, separated by `|`. Without it, the
//!   profile's last session comes back, or about:blank on a first start.
//! - `JAAL_UI_FAKE_ROWS`: how many fixture rows to show in the sidebar
//!   for the scroll benchmark (default none).
//! - `JAAL_UI_THEME`: `light` or `dark` (default: the system's).
//! - `JAAL_UI_MOCK_PROFILE`: a folder the mock reads and saves its sidebar
//!   layout and Library in, as a profile folder (default: memory only).
//! - `JAAL_UI_FRAME=system`: keep the system title bar.
//! - `JAAL_UI_OVERLAYS=gpui` or `--jaal-overlays=gpui`: use the shared client overlay.
//! - `JAAL_UI_LOG`: a file that gets one line per engine event and UI action.
//! - `JAAL_UI_VAULT_DEMO` (mock only): `picker`, `card`, `access` or
//!   `activity` shows that vault surface with sample data
//!   (shell/vault_ops.rs).
//! - `JAAL_UI_THREAD_DEMO` (mock only): `run` or `collapsed` puts threads
//!   and their agents' tabs in the sidebar (shell/thread_ops/demo.rs).
//! - Setup (onboarding/), which a fresh profile shows before the browser
//!   window unless `--jaal-skip-setup` is passed: `JAAL_UI_FAKE_IMPORT=1`
//!   lists the design's fake browsers (`JAAL_UI_FAKE_IMPORT_MS`, how long
//!   one takes), `JAAL_UI_DOWNLOADS` is the folder watched for a password
//!   file, `JAAL_UI_SETUP_SHUFFLE=0` keeps the search engines in the
//!   design's order, and `JAAL_UI_SOUND=off` silences it.
//! - `JAAL_UI_IMPORT`, with `JAAL_IMPORT_ROOTS`: import steps to run at
//!   start, for engine/scripts/check-import.ts (import_hook.rs).
//! - `JAAL_BENCH_LOG`, `JAAL_BENCH_FRAMES`, `JAAL_BENCH_SCROLL`: the
//!   UI settings used by `engine/scripts/bench.ts`.

mod agent_bar;
#[cfg(target_os = "windows")]
mod agent_guard_check;
mod ai;
mod ask;
mod bar_model;
#[cfg(target_os = "windows")]
mod browser_service_check;
mod close_prompt;
pub mod command_bar;
mod composer;
mod crash_view;
pub mod downloads;
mod drag;
mod favicons;
mod file_drag;
mod find_bar;
pub mod icons;
#[cfg(any(target_os = "windows", test))]
mod import_hook;
pub mod library;
mod library_peek;
pub mod library_view;
pub mod look;
mod markdown;
mod menu;
#[cfg(feature = "mock")]
pub mod mock;
pub mod motion;
pub mod onboarding;
mod overlay;
mod prompt_input;
pub mod rewind;
mod search_bangs;
mod settings;
mod settings_vault;
mod settings_view;
pub mod shell;
pub mod sidebar;
pub mod site_controls;
pub mod space_editor;
pub mod space_icon;
#[cfg(target_os = "windows")]
mod sub_profile_check;
mod swipe;
mod tab_ask;
#[cfg(windows)]
mod taskbar;
pub mod text_input;
pub mod theme;
mod thread_browser_view;
mod thread_view;
pub mod ui;
#[cfg(windows)]
mod updates;
mod vault;

#[cfg(target_os = "windows")]
use jaal_engine::{ABI_MAJOR, sys};
use std::ffi::c_void;
use std::io::Write;

#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
pub extern "C" fn jaal_ui_abi_major() -> u32 {
    ABI_MAJOR
}

pub(crate) fn log(line: &str) {
    if let Some(path) = std::env::var_os("JAAL_UI_LOG")
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = writeln!(file, "{line}");
    }
}

/// Brings one of the app's windows to the front with keyboard focus, as a
/// click or a shortcut that opens it does. Not when the browser was started
/// with --jaal-background (jaal's checks, while someone uses the machine):
/// then the engine never activates its windows, and neither does the app.
/// GPUI's own focus still moves, and posted keys still reach the window.
/// A view inside a browser window that is already active still takes the
/// keyboard then, since that activates nothing.
pub(crate) fn activate(window: &mut gpui::Window) {
    static BACKGROUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*BACKGROUND.get_or_init(|| std::env::args().any(|arg| arg == "--jaal-background"))
        || inside_active_window(window)
    {
        window.activate_window();
    }
}

/// Gives a text field GPUI's focus and its window the keyboard.
pub(crate) fn focus_field(handle: &gpui::FocusHandle, window: &mut gpui::Window) {
    window.focus(handle);
    take_keyboard(window);
}

/// Gives a view inside a browser window the keyboard. The view is a child
/// window, and Windows leaves the keyboard where it was when a child is
/// clicked: without this, keys typed into its fields go to the page. A
/// top-level window (the mock) already has it, and activating one again
/// would press Alt for GPUI's foreground workaround.
pub(crate) fn take_keyboard(window: &mut gpui::Window) {
    if is_child_window(window) {
        activate(window);
    }
}

#[cfg(target_os = "windows")]
fn root_window(window: &gpui::Window) -> (*mut c_void, *mut c_void) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor};
    let hwnd = native_view(window).as_ptr();
    // SAFETY: a Win32 query on the GPUI window's own handle, on its thread.
    (hwnd, unsafe { GetAncestor(hwnd, GA_ROOT) })
}

// Unit tests draw into GPUI's test windows, which have no HWND to ask.
#[cfg(all(target_os = "windows", not(test)))]
fn is_child_window(window: &gpui::Window) -> bool {
    let (hwnd, root) = root_window(window);
    !root.is_null() && root != hwnd
}

#[cfg(target_os = "windows")]
fn inside_active_window(window: &gpui::Window) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    // SAFETY: GPUI runs on the browser's UI thread, whose active window this
    // reads.
    is_child_window(window) && root_window(window).1 == unsafe { GetActiveWindow() }
}

/// Whether keys typed now go to this window.
#[cfg(all(target_os = "windows", not(test)))]
pub(crate) fn has_keyboard(window: &gpui::Window) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
    // SAFETY: reads the keyboard focus of this thread, GPUI's and the
    // browser's UI thread.
    native_view(window).as_ptr() == unsafe { GetFocus() }
}

#[cfg(any(not(target_os = "windows"), test))]
fn is_child_window(_: &gpui::Window) -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
fn inside_active_window(_: &gpui::Window) -> bool {
    false
}

#[cfg(any(not(target_os = "windows"), test))]
pub(crate) fn has_keyboard(_: &gpui::Window) -> bool {
    false
}

fn shortcut_label(label: &'static str) -> gpui::SharedString {
    if cfg!(target_os = "macos")
        && let Some(keys) = label.strip_prefix("Ctrl")
    {
        return format!("Cmd{keys}").into();
    }
    label.into()
}

/// Presents a mock or setup window without making it key.
#[cfg(target_os = "macos")]
fn show_behind(window: &gpui::Window) {
    use objc2_app_kit::NSView;
    // SAFETY: the GPUI window owns this AppKit view and this runs on its thread.
    let view = unsafe { &*native_view(window).as_ptr().cast::<NSView>() };
    if let Some(window) = view.window() {
        window.orderBack(None);
    }
}

/// The HWND or NSView the engine takes in `attach_view`.
pub(crate) fn native_view(window: &gpui::Window) -> jaal_engine::NativeView {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    jaal_engine::NativeView::from_raw(
        match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get() as *mut c_void,
            Ok(RawWindowHandle::AppKit(handle)) => handle.ns_view.as_ptr(),
            other => panic!("unexpected GPUI window handle: {other:?}"),
        },
    )
}

#[cfg(any(target_os = "windows", feature = "mock"))]
fn shell_launch_url(args: &[String]) -> Option<String> {
    let separator = args.iter().position(|arg| arg == "--")?;
    let [target] = &args[separator + 1..] else {
        return None;
    };
    if settings::is_settings_url(target) {
        return Some(target.clone());
    }
    if let Ok(url) = url::Url::parse(target)
        && matches!(url.scheme(), "http" | "https" | "file")
    {
        return Some(url.into());
    }
    url::Url::from_file_path(target).ok().map(Into::into)
}

#[cfg(any(target_os = "windows", feature = "mock"))]
fn launch_config(args: &[String]) -> shell::Config {
    let urls = match shell_launch_url(args) {
        Some(url) => vec![url],
        None => std::env::var("JAAL_UI_URL")
            .unwrap_or_default()
            .split('|')
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(String::from)
            .collect(),
    };
    shell::Config {
        restore: urls.is_empty(),
        startup_pages: false,
        urls,
        fake_rows: std::env::var("JAAL_UI_FAKE_ROWS")
            .ok()
            .and_then(|rows| rows.parse().ok())
            .unwrap_or(0),
        dark: match std::env::var("JAAL_UI_THEME").as_deref() {
            Ok("dark") => Some(true),
            Ok("light") => Some(false),
            _ => None,
        },
        frameless: std::env::var("JAAL_UI_FRAME").as_deref() != Ok("system"),
        shared_overlay: overlay::enabled(args),
        bench: jaal_shared::bench_modes::BenchConfig::from_env(),
    }
}

/// Creates the browser window, opens the launch's tabs (or the last
/// session), and starts the sidebar in it.
#[cfg(any(target_os = "windows", feature = "mock"))]
fn start_browser(
    engine: jaal_engine::Engine,
    mut config: shell::Config,
    receiver: futures::channel::mpsc::UnboundedReceiver<jaal_engine::Event>,
    browser_window: std::rc::Rc<std::cell::Cell<Option<jaal_engine::Window>>>,
    cx: &mut gpui::App,
) -> Option<gpui::WindowHandle<shell::Shell>> {
    use gpui::AppContext as _;
    let window = match engine.create_window_with(jaal_engine::WindowOptions {
        frameless: config.frameless,
    }) {
        Ok(window) => window,
        Err(error) => {
            log(&format!("could not create a window: {error}"));
            return None;
        }
    };
    #[cfg(windows)]
    if let Ok(hwnd) = engine.native_handle(window)
        && !hwnd.is_null()
    {
        taskbar::set_identity(windows::Win32::Foundation::HWND(hwnd));
    }
    browser_window.set(Some(window));
    let launch_settings = config.urls.iter().any(|url| settings::is_settings_url(url));
    config.urls.retain(|url| !settings::is_settings_url(url));
    if launch_settings && config.urls.is_empty() {
        config.restore = true;
    }
    let launch_urls = !config.urls.is_empty();
    let mut first = true;
    config
        .urls
        .retain(|url| match engine.open_tab(window, url, first) {
            Ok(_) => {
                first = false;
                true
            }
            Err(error) => {
                log(&format!("could not open {url}: {error}"));
                false
            }
        });
    // Tabs asked for at launch replace the last session, as in Chrome.
    // Otherwise the sidebar opens about:blank if the session brings nothing.
    if !launch_urls
        && engine
            .pref(window, "startup")
            .is_ok_and(|pref| pref.value == 4)
    {
        // Explicit startup pages have no saved sidebar placements.
        config.restore = false;
        config.startup_pages = true;
    }
    if !launch_urls && let Err(error) = engine.restore_session(window) {
        if error != jaal_engine::Error::Cancelled {
            log(&format!("could not restore the last session: {error}"));
        }
        config.restore = false;
        config.startup_pages = false;
        let _ = engine.open_tab(window, "about:blank", true);
    }
    let options = command_bar::child_window_options(theme::SIDEBAR_WIDTH, 600);
    #[cfg(feature = "mock")]
    let options = if engine.is_mock() {
        mock::window_options(cx)
    } else {
        options
    };
    cx.open_window(options, |gpui_window, cx| {
        cx.new(|cx: &mut gpui::Context<shell::Shell>| {
            if launch_settings {
                let shell = cx.entity().downgrade();
                cx.defer(move |cx| {
                    let _ = shell.update(cx, |shell, cx| {
                        shell.open_settings(settings::Section::General, String::new(), cx);
                    });
                });
            }
            shell::Shell::new(engine, window, &config, receiver, gpui_window, cx)
        })
    })
    .map_err(|error| log(&format!("could not open the sidebar: {error}")))
    .ok()
}

/// # Safety
/// Called once by the engine on its UI thread, with its own `get_api`.
#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jaal_ui_main(get_api: sys::jaal_engine_get_api_fn) {
    use jaal_engine::Engine;

    jaal_shared::bench::mark("ui_main");

    // SAFETY: the engine passes its own get_api, on its UI thread.
    let engine = match unsafe { Engine::from_get_api(get_api) } {
        Ok(engine) => engine,
        Err(error) => return log(&format!("no engine: {error}")),
    };
    // The browser checks read which engine they run on from this line.
    log(&format!("engine ABI 1.{}", engine.abi_minor()));
    let args: Vec<String> = std::env::args().collect();
    let config = launch_config(&args);
    let profile = onboarding::first_run::profile_dir(&args);
    let first_run = onboarding::first_run::shows_setup(&args, profile.as_deref());
    #[cfg(windows)]
    let restart = updates::Restart::default();
    #[cfg(windows)]
    let restart_on_quit = restart.clone();

    // Engine events arrive from Chromium's loop, outside any GPUI update.
    // The sidebar reads them from this channel. On a first run the browser
    // window doesn't exist until setup hands over to it.
    let (sender, receiver) = futures::channel::mpsc::unbounded();
    let browser_window = std::rc::Rc::new(std::cell::Cell::new(None));
    let closed_window = browser_window.clone();
    let mut import_hook = import_hook::ImportHook::from_env(engine, browser_window.clone());
    let mut browser_service_check = browser_service_check::Check::from_env(engine, &args);
    engine
        .on_event(move |event| {
            match &event {
                jaal_engine::Event::PageFavicon { .. }
                | jaal_engine::Event::ComposerCatalog { .. }
                | jaal_engine::Event::ComposerInput { .. } => {}
                jaal_engine::Event::BrowserApproval { lease, json } => {
                    log(&vault::submit::log_line(lease, json));
                }
                _ => log(&format!("{event:?}")),
            }
            #[cfg(windows)]
            restart_on_quit.on_event(&event);
            if let Some(hook) = import_hook.as_mut() {
                hook.on_event(&event);
            }
            if let Some(check) = browser_service_check.as_mut() {
                check.on_event(&event);
            }
            // Handled here, not in the sidebar: the sidebar is a child of
            // the window and is gone by the time the window has closed.
            if let Some(window) = closed_window.get()
                && event == jaal_engine::Event::WindowClosed(window)
            {
                let _ = engine.quit();
            }
            let _ = sender.unbounded_send(event);
        })
        .expect("set the event handler");
    engine
        .set_shortcut_filter(shell::is_reserved_shortcut)
        .expect("set the shortcut filter");

    gpui::Application::new()
        .with_assets(icons::Icons)
        .run_embedded(move |cx| {
            bind_keys(cx);
            taskbar::label_every_window();
            if !first_run {
                if let Some(_shell) = start_browser(engine, config, receiver, browser_window, cx) {
                    #[cfg(windows)]
                    updates::watch(_shell, &args, first_run, restart, cx);
                } else {
                    let _ = engine.quit();
                }
                return;
            }
            let opened = onboarding::open(
                onboarding::steps::Mode::FirstRun,
                onboarding::importer(engine, None),
                move |outcome, cx| {
                    if let Some(profile) = &profile
                        && let Err(error) = onboarding::first_run::mark_done(profile)
                    {
                        log(&format!("ui: could not mark setup done: {error}"));
                    }
                    match start_browser(engine, config, receiver, browser_window, cx) {
                        Some(shell) => {
                            let _ = shell.update(cx, |shell, _, cx| shell.apply_setup(outcome, cx));
                        }
                        None => {
                            let _ = engine.quit();
                        }
                    }
                },
                Some(Box::new(move |_| {
                    log("ui: setup closed before the browser opened; quitting");
                    let _ = engine.quit();
                })),
                cx,
            );
            if opened.is_none() {
                let _ = engine.quit();
            }
        });
    log("gpui started in embedded mode");
}

#[cfg(any(target_os = "windows", feature = "mock"))]
fn bind_keys(cx: &mut gpui::App) {
    text_input::bind_keys(cx);
    prompt_input::bind_keys(cx);
    shell::bind_keys(cx);
    command_bar::bind_keys(cx);
    library_view::bind_keys(cx);
    library_peek::bind_keys(cx);
    space_editor::bind_keys(cx);
    find_bar::bind_keys(cx);
    close_prompt::bind_keys(cx);
    onboarding::bind_keys(cx);
}
