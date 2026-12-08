//! The A4c live view against the mock engine, through jaal-mock's scripted
//! run: what the bar says in each state, where the page goes, and the keys.

use super::super::*;
use crate::live_view::Phase;
use gpui::TestAppContext;
use jaal_engine::mock::MockEngine;
use std::time::Duration;

fn browser(
    cx: &mut TestAppContext,
    shared_overlay: bool,
) -> (MockEngine, gpui::WindowHandle<Shell>) {
    let (mock, events) = MockEngine::new();
    let window = cx.update(|cx| {
        crate::bind_keys(cx);
        crate::start_browser(
            mock.engine(),
            Config {
                urls: vec!["https://example.org/".into()],
                restore: false,
                startup_pages: false,
                fake_rows: 0,
                dark: Some(false),
                frameless: false,
                shared_overlay,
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

fn play(window: gpui::WindowHandle<Shell>, state: &'static str, cx: &mut TestAppContext) {
    window
        .update(cx, |shell, _, cx| shell.play_live_mock(state, false, cx))
        .unwrap();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
}

/// The active tab's bar as drawn: its phase, step text and count, and the
/// page's top edge.
fn shown(
    window: gpui::WindowHandle<Shell>,
    cx: &mut TestAppContext,
) -> Option<(Phase, String, Option<String>, i32)> {
    window
        .update(cx, |shell, _, _| {
            let (_, tab) = shell.live.bar.as_ref()?;
            let bar = shell.live_bar(*tab)?;
            assert_eq!(Some(*tab), shell.active, "the bar is the front tab's");
            Some((
                bar.phase,
                bar.step_text(),
                bar.count_text(),
                shell.page_top(),
            ))
        })
        .unwrap()
}

#[gpui::test]
fn the_bar_says_what_the_agent_is_doing_in_every_state(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, true);
    let docked = theme::PAGE_FRAME + theme::live::BAR_STRIP;
    let expected = [
        (
            "working",
            Phase::Working,
            "Filling in the title",
            Some("Step 4"),
        ),
        (
            "approval",
            Phase::Waiting,
            "Needs you: approve",
            Some("Step 6"),
        ),
        ("paused", Phase::Driving, "Sol paused before step 5", None),
        (
            "finished",
            Phase::Finished,
            "Done · GitHub created issue #131",
            Some("7 steps"),
        ),
        ("failed", Phase::Failed, "Stopped at step 6", None),
    ];
    for (state, phase, step, count) in expected {
        play(window, state, cx);
        assert_eq!(
            shown(window, cx),
            Some((phase, step.to_owned(), count.map(str::to_owned), docked)),
            "{state}"
        );
    }
}

#[gpui::test]
fn the_approval_card_opens_by_itself_and_the_change_list_on_request(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, true);
    play(window, "approval", cx);
    let open = |cx: &mut TestAppContext| {
        window
            .update(cx, |shell, _, cx| {
                shell.live.popover.as_ref().map(|(popover, _)| {
                    matches!(
                        popover.entity.read(cx).content(),
                        crate::live_popover::Content::Approval { .. }
                    )
                })
            })
            .unwrap()
    };
    assert_eq!(
        open(cx),
        Some(true),
        "the card opens while the request waits"
    );
    play(window, "giveback", cx);
    assert_eq!(open(cx), Some(false), "the change list replaces it");
    assert_eq!(
        window
            .update(cx, |shell, _, _| shell
                .live_bar(shell.active.unwrap())
                .and_then(|bar| bar.change_chip()))
            .unwrap(),
        Some("2 changes".into())
    );
}

#[gpui::test]
fn a_background_run_shows_only_in_the_sidebar(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, true);
    play(window, "background", cx);
    assert_eq!(shown(window, cx), None, "no bar over someone else's page");
    window
        .update(cx, |shell, _, _| {
            assert_eq!(
                shell.page_top(),
                theme::PAGE_FRAME,
                "the page keeps its place"
            );
            let waiting: Vec<_> = shell
                .ai
                .threads
                .iter()
                .filter_map(|thread| shell.thread_live_bar(&thread.id))
                .map(|bar| (bar.phase, bar.sidebar_line()))
                .collect();
            assert!(waiting.contains(&(Phase::Working, "Adding the labels · step 5".into())));
            assert!(
                waiting.contains(&(Phase::Waiting, "Waiting for you to approve Redeploy".into()))
            );
        })
        .unwrap();
}

#[gpui::test]
fn with_ai_off_nothing_renders_and_the_page_keeps_its_place(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, true);
    play(window, "working", cx);
    assert!(shown(window, cx).is_some());
    window
        .update(cx, |shell, _, cx| {
            shell.settings.ai.enabled = false;
            shell.sync_live_view(cx);
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |shell, _, _| {
            assert!(shell.live.bar.is_none());
            assert!(shell.live.popover.is_none());
            assert_eq!(shell.page_top(), theme::PAGE_FRAME);
            assert!(
                shell
                    .ai
                    .threads
                    .iter()
                    .all(|thread| shell.thread_live_bar(&thread.id).is_none())
            );
        })
        .unwrap();
}

#[gpui::test]
fn escape_leaves_the_agent_running(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, true);
    play(window, "working", cx);
    cx.simulate_keystrokes(window.into(), "escape");
    assert_eq!(
        shown(window, cx).map(|(phase, ..)| phase),
        Some(Phase::Working)
    );
    window
        .update(cx, |shell, _, _| assert!(shell.live.stopped.is_empty()))
        .unwrap();
}

#[gpui::test]
fn ctrl_shift_enter_gives_a_paused_tab_back(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, true);
    play(window, "working", cx);
    cx.simulate_keystrokes(window.into(), "secondary-shift-enter");
    assert_eq!(
        shown(window, cx).map(|(phase, ..)| phase),
        Some(Phase::Working),
        "nothing to give back while the agent works"
    );
    play(window, "paused", cx);
    assert_eq!(
        shown(window, cx).map(|(phase, ..)| phase),
        Some(Phase::Driving)
    );
    cx.simulate_keystrokes(window.into(), "secondary-shift-enter");
    assert_eq!(
        shown(window, cx).map(|(phase, ..)| phase),
        Some(Phase::Working)
    );
}

#[gpui::test]
fn the_bar_and_the_card_are_drawn_in_the_strip_and_over_the_page(cx: &mut TestAppContext) {
    for shared_overlay in [false, true] {
        let (_mock, window) = browser(cx, shared_overlay);
        play(window, "approval", cx);
        let left = window.update(cx, |shell, _, _| shell.page_left()).unwrap();
        let cx = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let bar = cx.debug_bounds("agent-bar").expect("the bar is drawn");
        assert_eq!(
            (f32::from(bar.origin.x), f32::from(bar.origin.y)),
            (left as f32, theme::PAGE_FRAME as f32),
            "shared overlay {shared_overlay}"
        );
        assert_eq!(f32::from(bar.size.height), theme::live::BAR_HEIGHT);
        let title = cx
            .debug_bounds("agent-bar-title")
            .expect("the title is drawn");
        assert!(bar.contains(&title.origin) && f32::from(title.size.width) > 40.);
        let card = cx.debug_bounds("live-popover").expect("the card is drawn");
        assert!(
            f32::from(card.top()) > f32::from(bar.bottom()),
            "over the page"
        );
    }
}

#[gpui::test]
fn the_bar_opens_in_its_own_child_window_over_the_page(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, false);
    play(window, "working", cx);
    let docked = theme::PAGE_FRAME + theme::live::BAR_STRIP;
    assert_eq!(shown(window, cx).map(|(.., top)| top), Some(docked));
}
