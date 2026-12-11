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
    if let Ok(which) = std::env::var("JAAL_UI_VAULT_DEMO") {
        // The mock's tabs arrive as events after the window opens.
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(800))
                .await;
            let _ = handle.update(cx, |shell, _, cx| shell.vault_demo(&which, cx));
        })
        .detach();
    }
    if let Ok(which) = std::env::var("JAAL_UI_THREAD_DEMO") {
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(800))
                .await;
            let _ = handle.update(cx, |shell, _, cx| shell.thread_demo(&which, cx));
        })
        .detach();
    }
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
            size(px(1120.), px(720.)),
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

    /// The Library's trash button and Delete key both call this. The
    /// Library itself needs a real window, so check-library.ts drives them.
    /// The Rust book is in the mock's history but not open in a tab, so
    /// only its history entry can match "programming".
    #[gpui::test]
    fn deleting_a_history_page_takes_it_out_of_the_address_bar(cx: &mut TestAppContext) {
        let window = browser(cx);
        cx.run_until_parked();
        let open_typed = |text: &str, cx: &mut TestAppContext| {
            cx.simulate_keystrokes(window.into(), "secondary-t");
            cx.simulate_keystrokes(window.into(), text);
            cx.simulate_keystrokes(window.into(), "enter");
            cx.run_until_parked();
            window
                .update(cx, |shell, _, _| {
                    shell.active_row().map(|tab| tab.url.clone())
                })
                .unwrap()
        };
        let deleted = window
            .update(cx, |shell, _, cx| {
                shell.delete_history_page("https://doc.rust-lang.org/book/", cx)
            })
            .unwrap();
        cx.run_until_parked();
        assert!(deleted);
        assert_eq!(
            open_typed("e x a m p l e . o", cx).as_deref(),
            Some("https://example.org/")
        );
        assert_eq!(
            open_typed("p r o g r a m m i n g", cx).as_deref(),
            Some("https://duckduckgo.com/?q=programming")
        );
    }

    #[gpui::test]
    fn clean_up_asks_first_when_told_to_and_undo_brings_every_tab_back(cx: &mut TestAppContext) {
        let window = browser(cx);
        cx.run_until_parked();
        let with = |cx: &mut TestAppContext,
                    act: fn(&mut crate::shell::Shell, &mut gpui::Context<crate::shell::Shell>)| {
            window.update(cx, |shell, _, cx| act(shell, cx)).unwrap();
            cx.run_until_parked();
        };
        let line = |cx: &mut TestAppContext| {
            window
                .update(cx, |shell, _, _| shell.cleanup_says())
                .unwrap()
        };
        let today = |cx: &mut TestAppContext| {
            window
                .update(cx, |shell, _, _| shell.active_today().len())
                .unwrap()
        };
        let all = START_PAGES.len();
        assert_eq!((line(cx), today(cx)), (None, all));

        with(cx, |shell, cx| shell.click_clean_up(cx));
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(line(cx).as_deref(), Some("Moved 3"));
        assert_eq!(today(cx), 0);
        with(cx, |shell, cx| shell.undo_cleanup(cx));
        assert_eq!((line(cx), today(cx)), (None, all));

        with(cx, |shell, cx| shell.toggle_cleanup_ask_first(cx));
        with(cx, |shell, cx| shell.click_clean_up(cx));
        assert_eq!(line(cx).as_deref(), Some("Move 3"));
        assert_eq!(today(cx), all, "nothing moves before the go");
        with(cx, |shell, cx| shell.apply_cleanup(cx));
        assert_eq!(today(cx), 0);

        // The result leaves the line; Undo still works from the options.
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(31));
        cx.run_until_parked();
        assert_eq!(line(cx), None);
        with(cx, |shell, cx| shell.undo_cleanup(cx));
        assert_eq!(today(cx), all);
    }

    #[gpui::test]
    fn clean_ups_result_stays_in_its_space_and_always_leaves_the_line(cx: &mut TestAppContext) {
        let window = browser(cx);
        cx.run_until_parked();
        let with = |cx: &mut TestAppContext,
                    act: fn(&mut crate::shell::Shell, &mut gpui::Context<crate::shell::Shell>)| {
            window.update(cx, |shell, _, cx| act(shell, cx)).unwrap();
            cx.run_until_parked();
        };
        let says_after = |cx: &mut TestAppContext, seconds: u64| {
            cx.executor()
                .advance_clock(std::time::Duration::from_secs(seconds));
            cx.run_until_parked();
            window
                .update(cx, |shell, _, _| shell.cleanup_says())
                .unwrap()
        };

        with(cx, |shell, cx| shell.click_clean_up(cx));
        with(cx, |shell, cx| shell.show_space(1, cx));
        assert_eq!(says_after(cx, 0), None, "the run is another space's");
        with(cx, |shell, cx| shell.show_space(0, cx));
        assert_eq!(says_after(cx, 2).as_deref(), Some("Moved 3"));

        with(cx, |shell, cx| shell.review_cleanup_rule("hello", None, cx));
        let hint = says_after(cx, 0);
        assert!(hint.is_some_and(|words| words.starts_with("Try ")));
        assert_eq!(says_after(cx, 6).as_deref(), Some("Moved 3"));

        with(cx, |shell, cx| shell.toggle_cleanup_details(cx));
        assert_eq!(says_after(cx, 40).as_deref(), Some("Moved 3"));
        with(cx, |shell, _| shell.dismiss_cleanup_panel());
        assert_eq!(says_after(cx, 31), None);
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
