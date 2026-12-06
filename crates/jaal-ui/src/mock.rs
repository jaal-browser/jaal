use gpui::{
    App, Application, Bounds, Global, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use jaal_engine::mock::{MockEngine, START_PAGES};

struct EngineLifetime {
    _engine: MockEngine,
}

impl Global for EngineLifetime {}

/// Starts the same shell as the Chromium host in a regular GPUI application.
pub fn run() {
    let mut config = crate::launch_config(&[]);
    if config.urls.is_empty() {
        config.urls = START_PAGES.iter().map(|url| (*url).to_owned()).collect();
    }
    config.restore = false;
    Application::new()
        .with_assets(crate::icons::Icons)
        .run(move |cx| match start(config, cx) {
            #[cfg(target_os = "windows")]
            Some(handle) if background() => {
                let _ = handle.update(cx, |_, window, _| show_behind(window));
            }
            Some(_) => {}
            None => {
                eprintln!("Could not open the mock browser window");
                cx.quit();
            }
        });
}

fn start(
    config: crate::shell::Config,
    cx: &mut App,
) -> Option<gpui::WindowHandle<crate::shell::Shell>> {
    crate::bind_keys(cx);
    #[cfg(target_os = "macos")]
    {
        use crate::shell::{CloseTab, FocusAddress, NewTab, ReopenClosedTab, ToggleCommandBar};
        use gpui::KeyBinding;
        cx.bind_keys([
            KeyBinding::new("cmd-t", NewTab, None),
            KeyBinding::new("cmd-w", CloseTab, None),
            KeyBinding::new("cmd-l", FocusAddress, None),
            KeyBinding::new("cmd-shift-t", ReopenClosedTab, None),
            KeyBinding::new("cmd-k", ToggleCommandBar, None),
        ]);
    }
    let (mock, events) = MockEngine::new();
    let engine = mock.engine();
    cx.set_global(EngineLifetime { _engine: mock });
    crate::start_browser(engine, config, events, Default::default(), cx)
}

pub(crate) fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1120.), px(720.)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("jaal (mock engine)".into()),
            ..Default::default()
        }),
        focus: !background(),
        show: !cfg!(target_os = "windows") || !background(),
        ..Default::default()
    }
}

fn background() -> bool {
    std::env::args().any(|arg| arg == "--jaal-background")
}

#[cfg(target_os = "windows")]
fn show_behind(window: &gpui::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos,
    };

    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(handle) = handle.as_raw()
    {
        // GPUI's initial placement can activate a top-level Windows window.
        // Show this one at the bottom without changing the keyboard focus.
        unsafe {
            SetWindowPos(
                handle.hwnd.get() as _,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
        }
    }
}

#[cfg(all(test, feature = "mock-test"))]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn a_history_suggestion_opens_a_tab(cx: &mut TestAppContext) {
        let window = cx.update(|cx| {
            start(
                crate::shell::Config {
                    urls: START_PAGES.iter().map(|url| (*url).to_owned()).collect(),
                    restore: false,
                    fake_rows: 0,
                    dark: Some(false),
                    frameless: false,
                    shared_overlay: false,
                    bench: Default::default(),
                },
                cx,
            )
            .expect("mock browser window")
        });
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
        assert_eq!(tabs(cx), START_PAGES);
        cx.simulate_keystrokes(window.into(), "ctrl-t");
        cx.simulate_keystrokes(window.into(), "e x a m p l e . o");
        cx.simulate_keystrokes(window.into(), "enter");
        let mut expected = START_PAGES.to_vec();
        expected.push("https://example.org/");
        assert_eq!(tabs(cx), expected);
        cx.simulate_keystrokes(window.into(), "ctrl-w");
        assert_eq!(tabs(cx), START_PAGES);
        cx.simulate_keystrokes(window.into(), "ctrl-shift-t");
        assert_eq!(tabs(cx), expected);
    }
}
