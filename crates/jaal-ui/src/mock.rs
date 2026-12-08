use gpui::{
    App, Application, Bounds, Global, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use jaal_engine::mock::{MockEngine, START_PAGES};

struct EngineLifetime {
    _engine: MockEngine,
}

impl Global for EngineLifetime {}

#[cfg(target_os = "macos")]
gpui::actions!(mock, [Quit]);

/// Starts the same shell as the Chromium host in a regular GPUI application.
pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    let mut config = crate::launch_config(&args);
    if config.urls.is_empty() {
        config.urls = START_PAGES.iter().map(|url| (*url).to_owned()).collect();
    }
    config.restore = false;
    Application::new()
        .with_assets(crate::icons::Icons)
        .run(move |cx| {
            crate::bind_keys(cx);
            #[cfg(target_os = "macos")]
            bind_menu(cx);
            let (engine, events) = mock_engine(cx);
            let profile = crate::onboarding::first_run::profile_dir(&args);
            let opened = if crate::onboarding::first_run::shows_setup(&args, profile.as_deref()) {
                crate::onboarding::open(
                    crate::onboarding::steps::Mode::FirstRun,
                    crate::onboarding::importer(engine, None),
                    move |outcome, cx| {
                        if let Some(shell) = open_browser(engine, config, events, cx) {
                            let _ = shell.update(cx, |shell, _, cx| shell.apply_setup(outcome, cx));
                            if let Some(profile) = &profile
                                && let Err(error) = crate::onboarding::first_run::mark_done(profile)
                            {
                                crate::log(&format!("ui: could not mark setup done: {error}"));
                            }
                        } else {
                            cx.quit();
                        }
                    },
                    Some(Box::new(|cx| cx.quit())),
                    cx,
                )
                .is_some()
            } else {
                open_browser(engine, config, events, cx).is_some()
            };
            if !opened {
                eprintln!("Could not open the mock window");
                cx.quit();
            } else if cfg!(target_os = "macos") && !background() {
                cx.activate(true);
            }
        });
}

#[cfg(target_os = "macos")]
fn bind_menu(cx: &mut App) {
    use gpui::{KeyBinding, Menu, MenuItem};
    cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus(vec![Menu {
        name: "jaal".into(),
        items: vec![MenuItem::action("Quit jaal", Quit)],
    }]);
}

fn mock_engine(
    cx: &mut App,
) -> (
    jaal_engine::Engine,
    futures::channel::mpsc::UnboundedReceiver<jaal_engine::Event>,
) {
    let (mock, events) = MockEngine::new();
    let engine = mock.engine();
    cx.set_global(EngineLifetime { _engine: mock });
    (engine, events)
}

fn open_browser(
    engine: jaal_engine::Engine,
    config: crate::shell::Config,
    events: futures::channel::mpsc::UnboundedReceiver<jaal_engine::Event>,
    cx: &mut App,
) -> Option<gpui::WindowHandle<crate::shell::Shell>> {
    let handle = crate::start_browser(engine, config, events, Default::default(), cx)?;
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    if background() {
        #[cfg(target_os = "macos")]
        use crate::show_behind;
        let _ = handle.update(cx, |_, window, _| show_behind(window));
    }
    Some(handle)
}

pub(crate) fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            mock_size(),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("jaal (mock engine)".into()),
            ..Default::default()
        }),
        focus: !background(),
        show: !cfg!(any(target_os = "windows", target_os = "macos")) || !background(),
        ..Default::default()
    }
}

/// `JAAL_UI_MOCK_SIZE=1366x768` sizes the window for screenshots that sit
/// next to a design's; 1120 by 720 otherwise.
fn mock_size() -> gpui::Size<gpui::Pixels> {
    let parsed = std::env::var("JAAL_UI_MOCK_SIZE").ok().and_then(|text| {
        let (width, height) = text.split_once('x')?;
        Some((width.parse::<f32>().ok()?, height.parse::<f32>().ok()?))
    });
    let (width, height) = parsed.unwrap_or((1120., 720.));
    size(px(width), px(height))
}

fn background() -> bool {
    std::env::args().any(|arg| arg == "--jaal-background")
}

#[cfg(target_os = "windows")]
fn show_behind(window: &gpui::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowRect, HWND_BOTTOM, PostMessageW, SIZE_RESTORED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_SHOWWINDOW, SetWindowPos, WM_SIZE,
    };

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = handle.hwnd.get() as _;
    let empty = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let (mut outer, mut client) = (empty, empty);
    let content = mock_size();
    let scale = window.scale_factor();
    // GPUI's initial placement, which also sets the size, can activate a
    // top-level Windows window. Size and show this one at the bottom without
    // changing the keyboard focus.
    unsafe {
        GetWindowRect(hwnd, &mut outer);
        GetClientRect(hwnd, &mut client);
        let frame_x = (outer.right - outer.left) - client.right;
        let frame_y = (outer.bottom - outer.top) - client.bottom;
        SetWindowPos(
            hwnd,
            HWND_BOTTOM,
            0,
            0,
            (f32::from(content.width) * scale).round() as i32 + frame_x,
            (f32::from(content.height) * scale).round() as i32 + frame_y,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_SHOWWINDOW,
        );
        // GPUI sizes its swap chain and lays out on WM_SIZE. This runs while
        // GPUI holds the window for an update, so the WM_SIZE SetWindowPos
        // sends only resizes the swap chain: the layout callback can't reach
        // the window and the frame stays black. A posted one arrives after.
        GetClientRect(hwnd, &mut client);
        let size = ((client.bottom as u32 & 0xffff) << 16) | (client.right as u32 & 0xffff);
        PostMessageW(hwnd, WM_SIZE, SIZE_RESTORED as usize, size as isize);
    }
}

#[cfg(all(test, feature = "mock-test"))]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    fn browser(cx: &mut TestAppContext) -> gpui::WindowHandle<crate::shell::Shell> {
        cx.update(|cx| {
            crate::bind_keys(cx);
            let (engine, events) = mock_engine(cx);
            open_browser(
                engine,
                crate::shell::Config {
                    urls: START_PAGES.iter().map(|url| (*url).to_owned()).collect(),
                    restore: false,
                    startup_pages: false,
                    fake_rows: 0,
                    dark: Some(false),
                    frameless: false,
                    shared_overlay: false,
                    bench: Default::default(),
                },
                events,
                cx,
            )
            .expect("mock browser window")
        })
    }

    #[gpui::test]
    fn ctrl_enter_opens_the_selected_suggestion_when_ai_is_off(cx: &mut TestAppContext) {
        let window = browser(cx);
        window
            .update(cx, |shell, _, cx| {
                shell.change_setting(crate::settings::Setting::AiEnabled, "false", cx);
            })
            .unwrap();
        cx.run_until_parked();
        cx.simulate_keystrokes(window.into(), "secondary-t");
        cx.simulate_keystrokes(window.into(), "e x a m p l e . o");
        cx.simulate_keystrokes(window.into(), "secondary-enter");
        let active = window
            .update(cx, |shell, _, _| {
                shell.active_row().map(|tab| tab.url.clone())
            })
            .unwrap();
        assert_eq!(active.as_deref(), Some("https://example.org/"));
    }

    #[gpui::test]
    fn a_history_suggestion_opens_a_tab(cx: &mut TestAppContext) {
        let window = browser(cx);
        cx.run_until_parked();
        let tabs = |cx: &mut TestAppContext| {
            window
                .update(cx, |shell, _, _| {
                    shell
                        .tabs()
                        .iter()
                        .map(|tab| tab.url.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap()
        };
        let order = |cx: &mut TestAppContext| {
            window
                .update(cx, |shell, _, _| {
                    shell
                        .tab_order()
                        .into_iter()
                        .map(|tab| {
                            shell
                                .tabs()
                                .iter()
                                .find(|row| row.tab == tab)
                                .unwrap()
                                .url
                                .clone()
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap()
        };
        let active = |cx: &mut TestAppContext| {
            window
                .update(cx, |shell, _, _| shell.active_row().unwrap().url.clone())
                .unwrap()
        };
        assert_eq!(tabs(cx), START_PAGES);
        assert_eq!(order(cx), START_PAGES);
        cx.simulate_keystrokes(window.into(), "secondary-t");
        cx.simulate_keystrokes(window.into(), "e x a m p l e . o");
        cx.simulate_keystrokes(window.into(), "enter");
        let mut expected = START_PAGES.to_vec();
        expected.push("https://example.org/");
        assert_eq!(tabs(cx), expected);
        let newest_first = [&["https://example.org/"], START_PAGES].concat();
        assert_eq!(order(cx), newest_first);
        cx.simulate_keystrokes(window.into(), "ctrl-tab");
        assert_eq!(active(cx), START_PAGES[0]);
        cx.simulate_keystrokes(window.into(), "ctrl-shift-tab");
        assert_eq!(active(cx), "https://example.org/");
        cx.simulate_keystrokes(window.into(), "secondary-2");
        assert_eq!(active(cx), START_PAGES[0]);
        cx.simulate_keystrokes(window.into(), "secondary-1");
        assert_eq!(active(cx), "https://example.org/");
        cx.simulate_keystrokes(window.into(), "secondary-w");
        assert_eq!(tabs(cx), START_PAGES);
        cx.simulate_keystrokes(window.into(), "secondary-shift-t");
        assert_eq!(tabs(cx), expected);
    }
}
