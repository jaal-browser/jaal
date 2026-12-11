mod rewind;

use super::super::*;
use crate::drag::{Dragged, Target};
use crate::library::How;
use crate::menu::Action;
use crate::sidebar::Node;
use gpui::{KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};
use jaal_engine::mock::MockEngine;

const PINNED: &str = "https://example.org/";
const OTHER: &str = "https://example.com/";

#[gpui::test]
fn ask_reads_the_browser_use_switch_for_each_request(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    window
        .update(cx, |shell, _, cx| {
            shell.ai.requests = Some(Default::default());
            for enabled in [false, true] {
                shell.change_setting(
                    crate::settings::Setting::AiBrowser,
                    &enabled.to_string(),
                    cx,
                );
                let context = crate::command_bar::ask::AskContext {
                    tabs: Vec::new(),
                    model: None,
                };
                shell.ask("What is on this page?".into(), context, cx);
                let requests = shell.ai.requests.as_ref().unwrap().borrow();
                let request = requests.last().unwrap();
                assert_eq!(request["method"], "ask");
                assert_eq!(request["browserTools"], enabled);
            }
        })
        .unwrap();
}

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
            shell.drop_on(Target::PINNED_END, Dragged::Tab(tab), cx);
            shell.activate_tab(tab, cx);
            tab
        })
        .unwrap();
    cx.run_until_parked();
    tab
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

#[gpui::test]
fn a_narrow_window_holds_the_sidebar_back_so_the_page_keeps_400_dips(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    let resize = |width: f32, cx: &mut TestAppContext| {
        VisualTestContext::from_window(window.into(), cx)
            .simulate_resize(gpui::size(gpui::px(width), gpui::px(800.)));
        cx.run_until_parked();
    };
    let width = |cx: &mut TestAppContext| {
        window
            .update(cx, |shell, _, _| {
                (shell.sidebar_width(), shell.layout.sidebar_width)
            })
            .unwrap()
    };
    resize(1300., cx);
    window
        .update(cx, |shell, _, cx| {
            shell.resizing = Some((0., shell.sidebar_width()));
            shell.resize_sidebar_to(1000., cx);
            shell.resizing = None;
        })
        .unwrap();
    assert_eq!(width(cx), (480, 480));
    resize(700., cx);
    assert_eq!(width(cx), (292, 480));
    window
        .update(cx, |shell, _, cx| {
            shell.resizing = Some((0., shell.sidebar_width()));
            shell.resize_sidebar_to(100., cx);
            shell.resizing = None;
        })
        .unwrap();
    assert_eq!(width(cx), (292, 480));
    resize(1300., cx);
    assert_eq!(width(cx), (480, 480));
}

fn ai_requests(
    window: gpui::WindowHandle<Shell>,
    cx: &mut TestAppContext,
) -> Vec<serde_json::Value> {
    window
        .update(cx, |shell, _, _| {
            shell
                .ai
                .requests
                .get_or_insert_with(Default::default)
                .borrow()
                .clone()
        })
        .unwrap()
}

fn active_url(window: gpui::WindowHandle<Shell>, cx: &mut TestAppContext) -> String {
    window
        .update(cx, |shell, _, _| shell.active_row().unwrap().url.clone())
        .unwrap()
}

#[gpui::test]
fn ctrl_enter_twice_from_the_composer_starts_a_thread_with_the_typed_words(
    cx: &mut TestAppContext,
) {
    let (_mock, window) = browser(cx);
    ai_requests(window, cx);
    cx.simulate_keystrokes(window.into(), "secondary-t h e l l o secondary-enter");
    let opened = window
        .update(cx, |shell, _, _| {
            (shell.command_bar.is_some(), shell.selected_thread.clone())
        })
        .unwrap();
    assert!(!opened.0, "the composer closed");
    assert_eq!(
        opened.1.map(|thread| thread.title).as_deref(),
        Some("New thread")
    );
    assert!(
        ai_requests(window, cx).is_empty(),
        "the thread waits for its prompt"
    );
    cx.simulate_keystrokes(window.into(), "secondary-enter");
    let requests = ai_requests(window, cx);
    let [ask] = requests.as_slice() else {
        panic!("expected one request, got {requests:?}");
    };
    assert_eq!(ask["method"], "ask");
    assert_eq!(ask["text"], "hello");
    let title = window
        .update(cx, |shell, _, _| {
            shell.selected_thread.clone().map(|thread| thread.title)
        })
        .unwrap();
    assert_eq!(title.as_deref(), Some("hello"));
}

#[gpui::test]
fn typing_new_thread_and_enter_opens_an_empty_thread_page(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    ai_requests(window, cx);
    cx.simulate_keystrokes(window.into(), "secondary-t n e w space t h r e a d enter");
    let thread = window
        .update(cx, |shell, _, _| shell.selected_thread.clone())
        .unwrap();
    assert_eq!(
        thread.map(|thread| thread.title).as_deref(),
        Some("New thread")
    );
    assert!(ai_requests(window, cx).is_empty());
    cx.simulate_keystrokes(window.into(), "h i enter");
    let requests = ai_requests(window, cx);
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0]["text"], "hi");
}

#[gpui::test]
fn esc_clears_the_words_before_it_closes_the_composer(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    let open = |cx: &mut TestAppContext| {
        window
            .update(cx, |shell, _, _| shell.command_bar.is_some())
            .unwrap()
    };
    cx.simulate_keystrokes(window.into(), "secondary-t g i t escape");
    assert!(open(cx), "the first Esc only clears");
    cx.simulate_keystrokes(window.into(), "escape");
    assert!(!open(cx));
    // Nothing was left typed, so the next composer opens empty and one Esc
    // closes it.
    cx.simulate_keystrokes(window.into(), "secondary-t escape");
    assert!(!open(cx));
    // Ctrl+L edits this tab's address, and one Esc leaves it as it was.
    cx.simulate_keystrokes(window.into(), "secondary-l g i t");
    assert!(open(cx));
    cx.simulate_keystrokes(window.into(), "escape");
    assert!(!open(cx));
}

#[gpui::test]
fn reopening_the_composer_soon_brings_back_its_words_selected(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    cx.simulate_keystrokes(window.into(), "secondary-t z e b r a secondary-k");
    cx.simulate_keystrokes(window.into(), "secondary-t enter");
    assert!(
        active_url(window, cx).contains("zebra"),
        "{}",
        active_url(window, cx)
    );
    // Taken once: typing replaces the words that came back.
    cx.simulate_keystrokes(window.into(), "secondary-t o k a p i secondary-k");
    cx.simulate_keystrokes(window.into(), "secondary-t q u a g g a enter");
    let url = active_url(window, cx);
    assert!(url.contains("quagga") && !url.contains("okapi"), "{url}");
}

/// Where `row` was drawn in a fresh frame, its spring included.
fn drawn_row(
    window: gpui::WindowHandle<Shell>,
    row: Dragged,
    cx: &mut TestAppContext,
) -> gpui::Bounds<gpui::Pixels> {
    window
        .update(cx, |_, window, _| window.refresh())
        .expect("the window is open");
    cx.run_until_parked();
    window
        .update(cx, |shell, _, _| {
            shell
                .drag
                .motion
                .borrow()
                .drawn(crate::shell::drag_view::Mark::Row(row))
        })
        .expect("the window is open")
        .expect("the row is drawn")
}

#[gpui::test]
fn a_dropped_tab_flies_in_from_the_card_and_is_clickable_at_once(cx: &mut TestAppContext) {
    if crate::motion::reduced() {
        return;
    }
    let (_mock, window) = browser(cx);
    let [top_tab, bottom_tab] = window
        .update(cx, |shell, _, _| {
            shell.today_tabs(shell.layout.active_space)
        })
        .unwrap()[..]
    else {
        panic!("expected two Today tabs");
    };
    window
        .update(cx, |shell, _, cx| shell.activate_tab(top_tab, cx))
        .unwrap();
    let (top, bottom) = (Dragged::Tab(top_tab), Dragged::Tab(bottom_tab));
    // The rows slide in as the window opens; measure them once they're in.
    drawn_row(window, top, cx);
    std::thread::sleep(std::time::Duration::from_millis(700));
    let place = drawn_row(window, top, cx);
    let press = drawn_row(window, bottom, cx).center();
    // Up past the top tab's middle and far to the right, past the row's
    // width: the card is there when the button goes up.
    let over = gpui::point(press.x + gpui::px(300.), place.center().y - gpui::px(4.));
    let left = Some(gpui::MouseButton::Left);
    let nudge = press - gpui::point(gpui::px(0.), gpui::px(10.));
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_mouse_down(press, gpui::MouseButton::Left, Default::default());
    visual.simulate_mouse_move(nudge, left, Default::default());
    drawn_row(window, top, cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_mouse_move(over, left, Default::default());
    drawn_row(window, top, cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_mouse_up(over, gpui::MouseButton::Left, Default::default());
    let order = window
        .update(cx, |shell, _, _| {
            shell.today_tabs(shell.layout.active_space)
        })
        .unwrap();
    assert_eq!(order.first(), Some(&bottom_tab));

    // It is drawn on its way in from the card, part of the way already...
    let flying = drawn_row(window, bottom, cx);
    let from_place = f32::from(flying.origin.x - place.origin.x);
    assert!(
        (100. ..=310.).contains(&from_place),
        "the dropped row starts {from_place} DIPs right of its place, under the card"
    );
    // ...but a click on its place right away already finds it there.
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_click(place.center(), Default::default());
    cx.run_until_parked();
    let active = window.update(cx, |shell, _, _| shell.active).unwrap();
    assert_eq!(active, Some(bottom_tab));

    std::thread::sleep(std::time::Duration::from_millis(700));
    let landed = drawn_row(window, bottom, cx);
    assert_eq!(landed.origin, place.origin);
}

/// One fresh frame's sidebar rows, top to bottom, as they are drawn; a row
/// the card is still carrying in is the card's, so it is left out.
fn drawn_rows(
    window: gpui::WindowHandle<Shell>,
    cx: &mut TestAppContext,
) -> Vec<(Dragged, gpui::Bounds<gpui::Pixels>)> {
    use crate::shell::drag_view::Mark;
    window
        .update(cx, |_, window, _| window.refresh())
        .expect("the window is open");
    cx.run_until_parked();
    window
        .update(cx, |shell, _, _| {
            let space = shell.layout.active();
            let rows: Vec<Dragged> = crate::sidebar::visible(&space.pinned)
                .into_iter()
                .map(|(_, node)| Dragged::Node(node.id()))
                .chain(shell.today_tabs(space.id).into_iter().map(Dragged::Tab))
                .collect();
            let motion = shell.drag.motion.borrow();
            let mut drawn: Vec<_> = rows
                .into_iter()
                .filter(|row| !motion.in_card(Mark::Row(*row)))
                .filter_map(|row| Some((row, motion.drawn(Mark::Row(row))?)))
                .collect();
            drawn.sort_by(|a, b| f32::from(a.1.top()).total_cmp(&f32::from(b.1.top())));
            drawn
        })
        .expect("the window is open")
}

#[gpui::test]
fn a_folder_opens_its_room_as_it_lands_without_rows_overlapping(cx: &mut TestAppContext) {
    if crate::motion::reduced() {
        return;
    }
    let (_mock, window) = browser(cx);
    let [top_tab, bottom_tab] = window
        .update(cx, |shell, _, _| {
            shell.today_tabs(shell.layout.active_space)
        })
        .unwrap()[..]
    else {
        panic!("expected two Today tabs");
    };
    let (top, bottom) = (Dragged::Tab(top_tab), Dragged::Tab(bottom_tab));
    drawn_row(window, top, cx);
    std::thread::sleep(std::time::Duration::from_millis(700));
    let held_on = drawn_row(window, top, cx);
    let press = drawn_row(window, bottom, cx).center();
    let left = Some(gpui::MouseButton::Left);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_mouse_down(press, gpui::MouseButton::Left, Default::default());
    visual.simulate_mouse_move(
        press - gpui::point(gpui::px(0.), gpui::px(10.)),
        left,
        Default::default(),
    );
    drawn_row(window, top, cx);
    // The carried row's middle on the top tab's middle, held past the hold.
    let rest = gpui::point(press.x, held_on.center().y);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_mouse_move(rest, left, Default::default());
    for _ in 0..12 {
        std::thread::sleep(std::time::Duration::from_millis(60));
        drawn_rows(window, cx);
    }
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let held = visual.debug_bounds("drag-card").expect("the card is drawn");
    visual.simulate_mouse_up(rest, gpui::MouseButton::Left, Default::default());
    // The first frame after the drop has the card where it was let go, one
    // indent in under the armed row, not back under the pointer.
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let dropped = visual
        .debug_bounds("drag-card")
        .expect("the card is still drawn");
    let jump = dropped.origin - held.origin;
    assert!(
        f32::from(jump.x).abs() < 1. && f32::from(jump.y).abs() < 1.,
        "the card jumped by {jump:?} as it was dropped"
    );

    let folder = window
        .update(cx, |shell, _, _| {
            match shell.layout.active().pinned.last() {
                Some(Node::Folder { children, .. }) => children.len(),
                _ => 0,
            }
        })
        .unwrap();
    assert_eq!(folder, 2, "the drop made a folder holding both tabs");
    for frame in 0..20 {
        let rows = drawn_rows(window, cx);
        for pair in rows.windows(2) {
            let (above, below) = (&pair[0], &pair[1]);
            assert!(
                f32::from(below.1.top()) >= f32::from(above.1.bottom()) - 0.5,
                "frame {frame}: {:?} at {:?} is drawn over {:?} at {:?}",
                below.0,
                below.1,
                above.0,
                above.1
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
}
