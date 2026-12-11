use gpui::{Modifiers, TestAppContext, VisualTestContext};
use jaal_engine::{Download, DownloadState};

use super::super::super::*;
use super::browser;
use super::rewind::profile;
use crate::library_peek::Pane;
use crate::library_view::{RewindChange, Visit};
use crate::rewind::{self, DocumentPrivacy, RecordingPolicy, Store};

/// A finished download whose file is on disk.
fn finished(id: u32, name: &str) -> Download {
    Download {
        id,
        name: name.into(),
        host: "example.com".into(),
        state: DownloadState::Complete,
        paused: false,
        received: 10.,
        total: 10.,
        seconds_left: None,
        dangerous: false,
        can_resume: false,
        file_exists: true,
        started: f64::from(1_000 - id),
        // Never the developer's Downloads, where a file without a path is
        // looked for.
        path: "target/profiles/no-such-file".into(),
    }
}

fn open_peek(window: gpui::WindowHandle<Shell>, pane: Pane, cx: &mut TestAppContext) {
    window
        .update(cx, |shell, window, cx| {
            shell.open_peek(pane, true, window, cx)
        })
        .unwrap();
    cx.run_until_parked();
}

fn bounds(
    window: gpui::WindowHandle<Shell>,
    cx: &mut TestAppContext,
    selector: &'static str,
) -> gpui::Bounds<gpui::Pixels> {
    VisualTestContext::from_window(window.into(), cx)
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not on screen"))
}

#[gpui::test]
fn a_button_on_a_download_acts_without_opening_the_file(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    window
        .update(cx, |shell, _, _| {
            shell.downloads = vec![finished(1, "report.pdf")];
        })
        .unwrap();
    open_peek(window, Pane::Downloads, cx);
    let copy = bounds(window, cx, "peek-copy-1");
    VisualTestContext::from_window(window.into(), cx)
        .simulate_click(copy.center(), Modifiers::default());
    cx.run_until_parked();
    // Opening a file closes the peek.
    let is_open =
        |cx: &mut TestAppContext| window.update(cx, |shell, _, _| shell.peek_open()).unwrap();
    assert!(is_open(cx));
    // The keyboard is still in the search field.
    cx.simulate_keystrokes(window.into(), "escape");
    cx.run_until_parked();
    assert!(!is_open(cx));
}

#[gpui::test]
fn the_peek_keeps_the_selected_row_in_sight(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    let page = |index: i64| Visit {
        url: format!("https://example.com/{index}"),
        title: format!("Page {index}"),
        at: 1_000_000 - index,
    };
    open_peek(window, Pane::History, cx);
    // Opening reads history from the engine, so the test's comes after.
    window
        .update(cx, |shell, _, cx| {
            shell.history_visits = std::rc::Rc::new((0..40).map(page).collect());
            shell.push_peek(cx);
        })
        .unwrap();
    cx.run_until_parked();
    let in_sight = |cx: &mut TestAppContext| {
        let pane = bounds(window, cx, "library-peek-pane");
        let row = bounds(window, cx, "selected-row");
        row.top() >= pane.top() && row.bottom() <= pane.bottom()
    };
    assert!(in_sight(cx), "the first row");
    for _ in 0..30 {
        cx.simulate_keystrokes(window.into(), "down");
    }
    assert!(in_sight(cx), "a row far down the list");
    // A new search starts at its first match.
    cx.simulate_input(window.into(), "page");
    cx.run_until_parked();
    assert!(in_sight(cx), "the first match");
}

#[gpui::test]
fn a_peek_search_lists_a_page_once_however_often_it_was_read(cx: &mut TestAppContext) {
    const READ_OFTEN: &str = "https://example.com/bread";
    const READ_ONCE: &str = "https://example.com/rolls";
    let dir = profile("peek-search");
    let start = crate::library::now() * 1_000 - 600_000;
    let mut store = Store::open(&dir).unwrap();
    let policy = RecordingPolicy {
        enabled: true,
        ..RecordingPolicy::default()
    };
    // More visits than one read of the store returns, some at a heading.
    let often = (0..60).map(|visit| match visit % 2 {
        0 => READ_OFTEN.to_string(),
        _ => format!("{READ_OFTEN}#step-{visit}"),
    });
    let urls = std::iter::once(READ_ONCE.to_string()).chain(often);
    for (started_at, url) in (start..).step_by(1_000).zip(urls) {
        let visit = rewind::Visit {
            url: &url,
            title: "Sourdough",
            started_at,
            ended_at: started_at + 1_000,
            active_ms: 1_000,
            scroll: (0, 0),
            space: None,
            tab: Some("tab"),
            opener: None,
        };
        let text = Some("Sourdough needs flour, water, salt and time.");
        store
            .record_visit(&policy, DocumentPrivacy::Cleared, &visit, text, None, &[])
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
    open_peek(window, Pane::Recent, cx);
    cx.simulate_input(window.into(), "sourdough");
    cx.simulate_keystrokes(window.into(), "down enter");
    cx.run_until_parked();
    // The page read sixty times is the first match; the other is the second.
    let opened = window
        .update(cx, |shell, _, _| {
            shell.tabs().iter().any(|tab| tab.url == READ_ONCE)
        })
        .unwrap();
    assert!(opened);
    let _ = std::fs::remove_dir_all(&dir);
}
