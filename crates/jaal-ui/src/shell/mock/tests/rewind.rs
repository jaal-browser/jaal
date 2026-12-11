use std::path::PathBuf;

use gpui::{TestAppContext, VisualTestContext};

use super::super::super::*;
use super::browser;
use crate::library_view::RewindChange;
use crate::rewind::{DocumentPrivacy, RecordingPolicy, Store, Visit};
use crate::settings::Setting;

/// A profile folder under target/profiles, empty, for one test.
pub(super) fn profile(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/profiles")
        .join(format!("mock-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn shows(
    window: gpui::WindowHandle<Shell>,
    cx: &mut TestAppContext,
    selector: &'static str,
) -> bool {
    VisualTestContext::from_window(window.into(), cx)
        .debug_bounds(selector)
        .is_some()
}

#[gpui::test]
fn rewind_turns_on_from_the_library_and_off_from_settings(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    cx.simulate_keystrokes(window.into(), "secondary-shift-h");
    cx.run_until_parked();
    assert!(shows(window, cx, "rewind-off"));
    assert!(
        !window
            .update(cx, |shell, _, _| shell.settings.rewind.enabled)
            .unwrap()
    );

    cx.simulate_keystrokes(window.into(), "enter");
    cx.run_until_parked();
    let policy = window
        .update(cx, |shell, _, _| shell.settings.rewind.clone())
        .unwrap();
    assert!(policy.enabled && policy.enabled_at.is_some());
    assert!(shows(window, cx, "rewind-track"));
    assert!(!shows(window, cx, "rewind-off"));

    window
        .update(cx, |shell, _, cx| {
            shell.change_setting(Setting::RewindRecord, "false", cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(
        !window
            .update(cx, |shell, _, _| shell.settings.rewind.enabled)
            .unwrap()
    );
    assert!(shows(window, cx, "rewind-off"));
}

#[gpui::test]
fn rewind_finds_a_page_by_its_words_and_enter_goes_to_that_moment(cx: &mut TestAppContext) {
    let dir = profile("rewind-search");
    let at = crate::library::now() * 1_000 - 60_000;
    let mut store = Store::open(&dir).unwrap();
    for (url, title, text) in [
        (
            "https://en.wikipedia.org/wiki/TLB",
            "Translation lookaside buffer",
            "A translation lookaside buffer caches recent page table walks.",
        ),
        (
            "https://example.com/recipes",
            "Recipes",
            "Bread needs flour, water, salt and time.",
        ),
    ] {
        store
            .record_visit(
                &RecordingPolicy {
                    enabled: true,
                    ..RecordingPolicy::default()
                },
                DocumentPrivacy::Cleared,
                &Visit {
                    url,
                    title,
                    started_at: at,
                    ended_at: at + 20_000,
                    active_ms: 20_000,
                    scroll: (0, 0),
                    space: None,
                    tab: Some("tab"),
                    opener: None,
                },
                Some(text),
                None,
                &[],
            )
            .unwrap();
    }
    drop(store);

    let (_mock, window) = browser(cx);
    window
        .update(cx, |shell, _, cx| {
            shell.settings_path = Some(crate::settings::Settings::path(&dir));
            shell.set_rewind(RewindChange::On, cx);
        })
        .unwrap();
    cx.simulate_keystrokes(window.into(), "secondary-shift-h");
    cx.run_until_parked();
    assert!(shows(window, cx, "rewind-moment"));

    cx.simulate_keystrokes(window.into(), "/");
    cx.simulate_input(window.into(), "lookaside");
    cx.run_until_parked();
    assert!(shows(window, cx, "rewind-hit-0"));
    assert!(!shows(window, cx, "rewind-hit-1"));

    cx.simulate_keystrokes(window.into(), "enter");
    cx.run_until_parked();
    assert!(!shows(window, cx, "rewind-hit-0"));
    assert!(shows(window, cx, "rewind-moment"));
    let _ = std::fs::remove_dir_all(&dir);
}
