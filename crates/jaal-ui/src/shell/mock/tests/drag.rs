//! Dragging sidebar rows: what each frame draws from the press to the rows
//! at rest. The springs run on the real clock, so these sleep between frames.

use super::super::super::*;
use super::{browser, pin};
use crate::drag::{Dragged, Target};
use crate::shell::drag_view::Mark;
use crate::sidebar::Node;
use gpui::{Bounds, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px};
use jaal_engine::mock::MockEngine;
use std::time::Duration;

type Sidebar = gpui::WindowHandle<Shell>;

const LEFT: Option<MouseButton> = Some(MouseButton::Left);

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// A browser with `count` Today tabs at rest, top to bottom.
fn today(count: usize, cx: &mut TestAppContext) -> (MockEngine, Sidebar, Vec<Dragged>) {
    let (mock, window) = browser(cx);
    for n in 2..count {
        window
            .update(cx, |shell, _, cx| {
                shell.open_tab(&format!("https://tab{n}.example/"), cx)
            })
            .unwrap();
        cx.run_until_parked();
    }
    let rows = today_rows(window, cx);
    assert_eq!(rows.len(), count);
    rest(window, cx);
    (mock, window, rows)
}

fn today_rows(window: Sidebar, cx: &mut TestAppContext) -> Vec<Dragged> {
    window
        .update(cx, |shell, _, _| {
            let tabs = shell.today_tabs(shell.layout.active_space);
            tabs.into_iter().map(Dragged::Tab).collect()
        })
        .unwrap()
}

/// Draws a frame.
fn draw(window: Sidebar, cx: &mut TestAppContext) {
    window.update(cx, |_, window, _| window.refresh()).unwrap();
    cx.run_until_parked();
}

/// Lets every row finish moving.
fn rest(window: Sidebar, cx: &mut TestAppContext) {
    draw(window, cx);
    sleep(700);
    draw(window, cx);
}

/// Where `row` was drawn in the last frame, its spring included.
fn drawn(window: Sidebar, row: Dragged, cx: &mut TestAppContext) -> Bounds<Pixels> {
    window
        .update(cx, |shell, _, _| {
            shell.drag.motion.borrow().drawn(Mark::Row(row))
        })
        .unwrap()
        .expect("the row is drawn")
}

/// The last frame's list rows, top to bottom, as they are drawn; a row the
/// card is still carrying in is the card's, so it is left out.
fn list(window: Sidebar, cx: &mut TestAppContext) -> Vec<(Dragged, Bounds<Pixels>)> {
    window
        .update(cx, |shell, _, _| {
            let motion = shell.drag.motion.borrow();
            let mut rows: Vec<_> = shell
                .row_order()
                .into_iter()
                .filter(|row| !motion.in_card(Mark::Row(*row)))
                .filter_map(|row| Some((row, motion.drawn(Mark::Row(row))?)))
                .collect();
            rows.sort_by(|a, b| f32::from(a.1.top()).total_cmp(&f32::from(b.1.top())));
            rows
        })
        .unwrap()
}

/// Where the last frame drew the carried card.
fn card(window: Sidebar, cx: &mut TestAppContext) -> Option<Bounds<Pixels>> {
    VisualTestContext::from_window(window.into(), cx).debug_bounds("drag-card")
}

/// Presses at `from` and carries what is there to `to`, button held.
fn carry(window: Sidebar, from: Point<Pixels>, to: Point<Pixels>, cx: &mut TestAppContext) {
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_mouse_down(from, MouseButton::Left, Default::default());
    visual.simulate_mouse_move(from - point(px(0.), px(10.)), LEFT, Default::default());
    draw(window, cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_mouse_move(to, LEFT, Default::default());
    draw(window, cx);
}

fn release(window: Sidebar, at: Point<Pixels>, cx: &mut TestAppContext) {
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_mouse_up(at, MouseButton::Left, Default::default());
}

/// Draws the frames of a landing and checks each: no row is drawn over
/// another, and the rows that were in the list before the drop go from where
/// they were to their places without passing either.
fn check_landing(window: Sidebar, before: &[(Dragged, Bounds<Pixels>)], cx: &mut TestAppContext) {
    let mut frames = Vec::new();
    for _ in 0..24 {
        draw(window, cx);
        frames.push(list(window, cx));
        sleep(16);
    }
    rest(window, cx);
    let after = list(window, cx);
    for (frame, rows) in frames.iter().enumerate() {
        for pair in rows.windows(2) {
            let ((above, over), (below, under)) = (&pair[0], &pair[1]);
            assert!(
                under.top() >= over.bottom() - px(0.5),
                "frame {frame}: {below:?} at {under:?} is drawn over {above:?} at {over:?}"
            );
        }
        for (row, at) in rows {
            let top = |rows: &[(Dragged, Bounds<Pixels>)]| {
                let found = rows.iter().find(|(other, _)| other == row);
                found.map(|(_, bounds)| bounds.top())
            };
            let (Some(start), Some(end)) = (top(before), top(&after)) else {
                continue;
            };
            let (high, low) = (start.min(end) - px(1.), start.max(end) + px(1.));
            assert!(
                at.top() >= high && at.top() <= low,
                "frame {frame}: {row:?} is at {:?}, not between {start:?} and {end:?}",
                at.top()
            );
        }
    }
}

#[gpui::test]
fn a_dropped_tab_flies_in_from_the_card_and_is_clickable_at_once(cx: &mut TestAppContext) {
    if crate::motion::reduced() {
        return;
    }
    let (_mock, window, rows) = today(2, cx);
    let (top, bottom) = (rows[0], rows[1]);
    if let Dragged::Tab(tab) = top {
        window
            .update(cx, |shell, _, cx| shell.activate_tab(tab, cx))
            .unwrap();
    }
    let place = drawn(window, top, cx);
    let press = drawn(window, bottom, cx).center();
    // Up past the top tab's middle and far to the right, past the row's
    // width: the card is there when the button goes up.
    let over = point(press.x + px(300.), place.center().y - px(4.));
    carry(window, press, over, cx);
    release(window, over, cx);
    assert_eq!(today_rows(window, cx).first(), Some(&bottom));

    // The release drew the drop's first two frames. The springs step at most
    // 20 ms a frame, so however slow the frames, it is drawn on its way in
    // from the card, part of the way already...
    let from_place = drawn(window, bottom, cx).left() - place.left();
    assert!(
        from_place >= px(100.) && from_place <= px(310.),
        "the dropped row starts {from_place:?} right of its place, under the card"
    );
    // ...but a click on its place right away already finds it there.
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_click(place.center(), Default::default());
    cx.run_until_parked();
    let active = window.update(cx, |shell, _, _| shell.active).unwrap();
    assert_eq!(active.map(Dragged::Tab), Some(bottom));

    rest(window, cx);
    assert_eq!(drawn(window, bottom, cx).origin, place.origin);
}

#[gpui::test]
fn the_card_is_gone_in_the_frame_its_row_shows(cx: &mut TestAppContext) {
    if crate::motion::reduced() {
        return;
    }
    let (_mock, window, rows) = today(3, cx);
    let press = drawn(window, rows[2], cx).center();
    let to = point(press.x, drawn(window, rows[0], cx).center().y - px(4.));
    carry(window, press, to, cx);
    release(window, to, cx);
    let flying = |cx: &mut TestAppContext| {
        let in_card = |shell: &Shell| shell.drag.motion.borrow().in_card(Mark::Row(rows[2]));
        window.update(cx, |shell, _, _| in_card(shell)).unwrap()
    };
    let mut frames = 0;
    while flying(cx) {
        assert!(card(window, cx).is_some(), "nothing draws the dropped tab");
        assert!(frames < 120, "the card never lands");
        sleep(16);
        draw(window, cx);
        frames += 1;
    }
    // The flight settled in that frame, so the next one draws the row.
    draw(window, cx);
    assert!(card(window, cx).is_none(), "the card is drawn over its row");
}

#[gpui::test]
fn a_new_folder_opens_its_room_without_rows_jumping_or_overlapping(cx: &mut TestAppContext) {
    if crate::motion::reduced() {
        return;
    }
    let (_mock, window, rows) = today(5, cx);
    // The fourth tab held on the second, so there are rows below them both.
    let press = drawn(window, rows[3], cx).center();
    let held_on = point(press.x, drawn(window, rows[1], cx).center().y);
    carry(window, press, held_on, cx);
    for _ in 0..12 {
        sleep(60);
        draw(window, cx);
    }
    let before = list(window, cx);
    let held = card(window, cx).expect("the card is drawn");
    release(window, held_on, cx);
    // The card starts for its place from where it was let go, one indent in
    // under the armed row, not from back under the pointer.
    let start = card(window, cx).expect("the card is still drawn");
    assert!(
        (start.left() - held.left()).abs() < px(1.) && start.top() <= held.top() + px(1.),
        "the card went from {held:?} to {start:?} as it was dropped"
    );
    let holds = window
        .update(cx, |shell, _, _| {
            match shell.layout.active().pinned.last() {
                Some(Node::Folder { children, .. }) => children.len(),
                _ => 0,
            }
        })
        .unwrap();
    assert_eq!(holds, 2, "the drop made a folder holding both tabs");
    check_landing(window, &before, cx);
}

#[gpui::test]
fn several_tabs_dropped_together_open_their_room(cx: &mut TestAppContext) {
    if crate::motion::reduced() {
        return;
    }
    let (_mock, window, rows) = today(6, cx);
    window
        .update(cx, |shell, _, _| shell.selection.set(rows[3..6].to_vec()))
        .unwrap();
    // Grabbed by the middle one of the three and carried above the first tab.
    let press = drawn(window, rows[4], cx).center();
    let to = point(press.x, drawn(window, rows[0], cx).center().y - px(6.));
    carry(window, press, to, cx);
    for _ in 0..6 {
        sleep(60);
        draw(window, cx);
    }
    let before = list(window, cx);
    release(window, to, cx);
    let order = [rows[3], rows[4], rows[5], rows[0], rows[1], rows[2]];
    assert_eq!(today_rows(window, cx), order);
    draw(window, cx);
    // The card lands as the row it shows, the one that was grabbed.
    let carried: Vec<Dragged> = window
        .update(cx, |shell, _, _| {
            let motion = shell.drag.motion.borrow();
            let flying = |row: &Dragged| motion.in_card(Mark::Row(*row));
            order.into_iter().filter(flying).collect()
        })
        .unwrap();
    assert_eq!(carried, [rows[4]]);
    check_landing(window, &before, cx);
}

#[gpui::test]
fn a_tab_grabbed_again_while_it_lands_is_carried_under_the_pointer(cx: &mut TestAppContext) {
    if crate::motion::reduced() {
        return;
    }
    let (_mock, window, rows) = today(3, cx);
    let place = drawn(window, rows[0], cx);
    let press = drawn(window, rows[2], cx).center();
    // Carried by its middle to between two rows, the card rests on no row's
    // middle, so holding it there never arms a folder that would pull it in
    // under a row.
    let between = (drawn(window, rows[1], cx).bottom() + drawn(window, rows[2], cx).top()) * 0.5;
    let over = point(press.x + px(300.), place.center().y - px(4.));
    carry(window, press, over, cx);
    release(window, over, cx);
    draw(window, cx);
    // Still flying in, and pressed at its place.
    let to = point(place.center().x, between);
    carry(window, place.center(), to, cx);
    // Held longer than a rest takes to arm a folder (`FOLD_HOLD_SECS`).
    for _ in 0..6 {
        sleep(60);
        draw(window, cx);
        let card = card(window, cx).expect("the card is drawn");
        assert!(
            card.contains(&to),
            "the card is at {card:?}, away from the pointer at {to:?}"
        );
    }
    release(window, to, cx);
}

#[gpui::test]
fn a_tab_dropped_on_the_favorites_lands_as_a_tile(cx: &mut TestAppContext) {
    if crate::motion::reduced() {
        return;
    }
    let (card, place) = land_on_a_tile(16, cx);
    assert!(
        (card.size.width - place.size.width).abs() < px(2.)
            && (card.left() - place.left()).abs() < px(2.),
        "the card landed at {card:?}, not on its tile at {place:?}"
    );
}

/// Frames closer than the springs' 20 ms step run them on the real clock,
/// where a short flight settles before the card's size has eased in.
#[gpui::test]
fn the_card_is_its_tiles_size_when_it_lands_at_a_fast_frame_rate(cx: &mut TestAppContext) {
    if crate::motion::reduced() {
        return;
    }
    let (card, place) = land_on_a_tile(1, cx);
    assert!(
        (card.size.width - place.size.width).abs() < px(0.5)
            && (card.size.height - place.size.height).abs() < px(0.5),
        "the card's last frame was {card:?}, then its tile showed at {place:?}"
    );
}

/// Drops a Today tab on the favorites' only tile, drawing a frame every
/// `frame_ms` as it lands: the card's last frame, and the new tile at rest.
fn land_on_a_tile(frame_ms: u64, cx: &mut TestAppContext) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let (_mock, window) = browser(cx);
    pin(window, cx);
    let favorite = window
        .update(cx, |shell, _, cx| {
            let node = shell.layout.active().pinned[0].id();
            shell.drop_on(Target::FavoritesEnd, Dragged::Node(node), cx)
        })
        .unwrap()
        .expect("a favorite");
    rest(window, cx);
    let tab = today_rows(window, cx)[0];
    let press = drawn(window, tab, cx).center();
    let tile = drawn(window, favorite, cx);
    let to = tile.center() + point(tile.size.width / 4., px(0.));
    carry(window, press, to, cx);
    release(window, to, cx);
    let new = window
        .update(cx, |shell, _, _| {
            let mut ids = shell.layout.favorites.iter().map(|saved| saved.id);
            ids.find(|id| Dragged::Favorite(*id) != favorite)
        })
        .unwrap()
        .expect("the tab became a favorite");
    let mut last = None;
    for _ in 0..600 {
        draw(window, cx);
        let Some(card) = card(window, cx) else { break };
        last = Some(card);
        sleep(frame_ms);
    }
    rest(window, cx);
    let place = drawn(window, Dragged::Favorite(new), cx);
    (last.expect("the card flew in"), place)
}
