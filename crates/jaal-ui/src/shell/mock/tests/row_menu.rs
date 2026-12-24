use super::super::super::*;
use super::{OTHER, browser, pin};
use crate::drag::Dragged;
use crate::menu::{Action, Entry};
use crate::shell::drag_view::Mark;
use crate::sidebar::Node;
use gpui::{MouseButton, TestAppContext, VisualTestContext};

/// Right-clicks `row` where the last frame drew it. The sidebar isn't drawn
/// again first, so a menu made with the row shows what that frame knew.
fn right_click(
    window: gpui::WindowHandle<Shell>,
    row: Dragged,
    cx: &mut TestAppContext,
) -> Vec<Entry> {
    let at = window
        .update(cx, |shell, _, _| {
            shell.drag.motion.borrow().drawn(Mark::Row(row))
        })
        .unwrap()
        .expect("the row is drawn")
        .center();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_mouse_down(at, MouseButton::Right, Default::default());
    window
        .update(cx, |shell, _, _| shell.menu.take())
        .unwrap()
        .expect("a right-click opens the row's menu")
        .entries
}

fn has(entries: &[Entry], label: &str) -> bool {
    entries
        .iter()
        .any(|entry| matches!(entry, Entry::Item { label: item, .. } if item == label))
}

#[gpui::test]
fn a_today_tabs_menu_is_made_on_the_click_not_with_each_frame(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    let tab = window
        .update(cx, |shell, _, _| {
            let row = shell.tabs.iter_mut().find(|row| row.url == OTHER).unwrap();
            row.muted = true;
            row.tab
        })
        .unwrap();
    let entries = right_click(window, Dragged::Tab(tab), cx);
    assert!(has(&entries, "Unmute tab"), "{entries:?}");
}

#[gpui::test]
fn a_pinned_rows_menu_is_made_on_the_click_not_with_each_frame(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    pin(window, cx);
    let id = window
        .update(cx, |shell, _, _| {
            let Some(Node::Item(saved)) = shell.layout.spaces[0].pinned.first_mut() else {
                panic!("expected a pinned item");
            };
            saved.url = "https://moved.example/".into();
            saved.id
        })
        .unwrap();
    let entries = right_click(window, Dragged::Node(id), cx);
    assert!(
        entries.iter().any(|entry| matches!(
            entry,
            Entry::Item { action: Action::CopyLink(url), .. } if url == "https://moved.example/"
        )),
        "{entries:?}"
    );
}
