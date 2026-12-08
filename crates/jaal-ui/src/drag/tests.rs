use super::*;
use crate::sidebar::{FolderColor, Saved};

fn item(id: Id) -> Node {
    Node::Item(Saved {
        id,
        url: format!("https://{id}.test/"),
        title: id.to_string(),
    })
}

fn folder(id: Id, open: bool, children: Vec<Node>) -> Node {
    Node::Folder {
        id,
        title: format!("folder {id}"),
        open,
        children,
        color: FolderColor::Blue,
    }
}

fn none<T>() -> HashSet<T> {
    HashSet::new()
}

fn tab(n: u32) -> Tab {
    Tab::from_raw(jaal_engine::sys::jaal_handle {
        slot: n,
        generation: 1,
    })
}

/// Slots 36 DIPs apart, as the sidebar's 34 DIP rows with 2 between.
fn stack(kinds: Vec<SlotKind>) -> Vec<Slot> {
    kinds
        .into_iter()
        .enumerate()
        .map(|(index, kind)| Slot {
            kind,
            top: index as f32 * 36.,
            bottom: index as f32 * 36. + 34.,
        })
        .collect()
}

const ANY: Allowed = Allowed {
    today: true,
    pinned: true,
};

#[test]
fn a_press_on_a_selected_row_picks_up_the_selection_in_order() {
    let order = [
        Dragged::Node(1),
        Dragged::Tab(tab(10)),
        Dragged::Tab(tab(11)),
        Dragged::Tab(tab(12)),
    ];
    let mut selection = Selection::default();
    selection.toggle(Dragged::Tab(tab(12)));
    selection.toggle(Dragged::Node(1));
    assert_eq!(
        picked_up(Dragged::Tab(tab(12)), &selection, &order, |_| vec![]),
        vec![Dragged::Node(1), Dragged::Tab(tab(12))]
    );
    assert_eq!(
        picked_up(Dragged::Tab(tab(11)), &selection, &order, |_| vec![]),
        vec![Dragged::Tab(tab(11))]
    );
}

#[test]
fn rows_inside_a_selected_folder_go_with_the_folder() {
    let order = [Dragged::Node(1), Dragged::Node(2), Dragged::Node(3)];
    let mut selection = Selection::default();
    selection.extend(Dragged::Node(1), &order, None);
    selection.extend(Dragged::Node(3), &order, None);
    let inside = |id| if id == 1 { vec![2] } else { vec![] };
    assert_eq!(
        picked_up(Dragged::Node(3), &selection, &order, inside),
        vec![Dragged::Node(1), Dragged::Node(3)]
    );
}

#[test]
fn ctrl_toggles_rows_across_sections() {
    let mut selection = Selection::default();
    selection.toggle(Dragged::Tab(tab(1)));
    selection.toggle(Dragged::Node(5));
    selection.toggle(Dragged::Tab(tab(2)));
    selection.toggle(Dragged::Tab(tab(1)));
    let order = [Dragged::Node(5), Dragged::Tab(tab(1)), Dragged::Tab(tab(2))];
    assert_eq!(
        selection.ordered(&order),
        vec![Dragged::Node(5), Dragged::Tab(tab(2))]
    );
    selection.toggle(Dragged::Favorite(9));
    assert_eq!(selection.len(), 2, "favorites aren't selected");
}

#[test]
fn shift_selects_a_range_from_the_last_click_within_its_section() {
    let order = [
        Dragged::Node(1),
        Dragged::Node(2),
        Dragged::Tab(tab(10)),
        Dragged::Tab(tab(11)),
        Dragged::Tab(tab(12)),
    ];
    let mut selection = Selection::default();
    selection.click(Dragged::Tab(tab(12)));
    selection.extend(Dragged::Tab(tab(10)), &order, None);
    assert_eq!(
        selection.ordered(&order),
        vec![
            Dragged::Tab(tab(10)),
            Dragged::Tab(tab(11)),
            Dragged::Tab(tab(12))
        ]
    );
    // From Today, a Shift+click on a pinned row starts a range there.
    selection.extend(Dragged::Node(2), &order, None);
    assert_eq!(selection.ordered(&order), vec![Dragged::Node(2)]);
    selection.extend(Dragged::Node(1), &order, None);
    assert_eq!(
        selection.ordered(&order),
        vec![Dragged::Node(1), Dragged::Node(2)]
    );
}

#[test]
fn shift_click_with_nothing_clicked_starts_at_the_active_row() {
    let order = [
        Dragged::Tab(tab(10)),
        Dragged::Tab(tab(11)),
        Dragged::Tab(tab(12)),
    ];
    let mut selection = Selection::default();
    selection.extend(Dragged::Tab(tab(12)), &order, Some(Dragged::Tab(tab(11))));
    assert_eq!(
        selection.ordered(&order),
        vec![Dragged::Tab(tab(11)), Dragged::Tab(tab(12))]
    );
}

#[test]
fn shift_arrows_grow_and_shrink_the_range_and_stop_at_the_section_edge() {
    let order = [
        Dragged::Node(1),
        Dragged::Tab(tab(10)),
        Dragged::Tab(tab(11)),
        Dragged::Tab(tab(12)),
    ];
    let active = Some(Dragged::Tab(tab(11)));
    let mut selection = Selection::default();
    selection.step(true, &order, active);
    assert_eq!(
        selection.ordered(&order),
        vec![Dragged::Tab(tab(11)), Dragged::Tab(tab(12))]
    );
    selection.step(true, &order, active);
    assert_eq!(selection.len(), 2, "the end of Today stops it");
    selection.step(false, &order, active);
    selection.step(false, &order, active);
    assert_eq!(
        selection.ordered(&order),
        vec![Dragged::Tab(tab(10)), Dragged::Tab(tab(11))]
    );
    selection.step(false, &order, active);
    assert_eq!(
        selection.ordered(&order),
        vec![Dragged::Tab(tab(10)), Dragged::Tab(tab(11))],
        "the range doesn't cross into the pinned list"
    );
}

#[test]
fn a_plain_click_or_esc_clears_and_closed_rows_drop_out() {
    let order = [Dragged::Tab(tab(1)), Dragged::Tab(tab(2))];
    let mut selection = Selection::default();
    selection.toggle(Dragged::Tab(tab(1)));
    selection.toggle(Dragged::Tab(tab(2)));
    selection.retain(&[Dragged::Tab(tab(2))]);
    assert_eq!(selection.ordered(&order), vec![Dragged::Tab(tab(2))]);
    selection.click(Dragged::Tab(tab(1)));
    assert!(selection.is_empty());
    selection.toggle(Dragged::Tab(tab(1)));
    selection.clear();
    assert!(selection.is_empty());
}

#[test]
fn the_gap_opens_where_the_rows_would_land_in_today() {
    let tabs = [tab(1), tab(2), tab(3), tab(4)];
    let dragged: HashSet<Tab> = [tab(2)].into();
    assert_eq!(
        today_rows(&tabs, &dragged, Some(Target::TodayTab(tab(4)))),
        vec![Some(tab(1)), Some(tab(3)), None, Some(tab(4))]
    );
    assert_eq!(
        today_rows(&tabs, &dragged, Some(Target::TodayEnd)),
        vec![Some(tab(1)), Some(tab(3)), Some(tab(4)), None]
    );
    assert_eq!(
        today_rows(&tabs, &dragged, Some(Target::Space(7))),
        vec![Some(tab(1)), Some(tab(3)), Some(tab(4))]
    );
}

#[test]
fn the_gap_opens_inside_a_folder_at_its_depth() {
    let pinned = vec![item(1), folder(2, true, vec![item(3), item(4)]), item(5)];
    let shape = |rows: Vec<PinRow>| -> Vec<(usize, Option<Id>)> {
        rows.into_iter()
            .map(|row| match row {
                PinRow::Node { depth, node, .. } => (depth, Some(node.id())),
                PinRow::Gap { depth } => (depth, None),
            })
            .collect()
    };
    let dragged: HashSet<Id> = [1].into();
    assert_eq!(
        shape(pinned_rows(
            &pinned,
            &dragged,
            Some(Target::Pinned {
                parent: Some(2),
                before: Some(4)
            })
        )),
        vec![
            (0, Some(2)),
            (1, Some(3)),
            (1, None),
            (1, Some(4)),
            (0, Some(5))
        ]
    );
    assert_eq!(
        shape(pinned_rows(
            &pinned,
            &dragged,
            Some(Target::Pinned {
                parent: Some(2),
                before: None
            })
        )),
        vec![
            (0, Some(2)),
            (1, Some(3)),
            (1, Some(4)),
            (1, None),
            (0, Some(5))
        ]
    );
    assert_eq!(
        shape(pinned_rows(&pinned, &none(), Some(Target::PINNED_END))),
        vec![
            (0, Some(1)),
            (0, Some(2)),
            (1, Some(3)),
            (1, Some(4)),
            (0, Some(5)),
            (0, None)
        ]
    );
    // A dragged folder takes what it holds with it.
    let dragged: HashSet<Id> = [2].into();
    assert_eq!(
        shape(pinned_rows(&pinned, &dragged, Some(Target::Into(9)))),
        vec![(0, Some(1)), (0, Some(5))]
    );
}

#[test]
fn below_a_folders_last_row_the_pointer_picks_how_far_out() {
    let pinned = vec![folder(2, true, vec![item(3), item(4)])];
    let rows = pinned_rows(&pinned, &none(), None);
    let PinRow::Node { facts, .. } = &rows[2] else {
        panic!("item 4");
    };
    assert_eq!(
        facts.after,
        vec![
            Target::Pinned {
                parent: Some(2),
                before: None
            },
            Target::PINNED_END
        ]
    );
    assert_eq!(level(1, 40., 2), 0, "over the row: inside the folder");
    assert_eq!(level(1, 6., 2), 1, "left of its indent: out of it");
    // An open folder's own lower half leads into it, before its first row.
    let PinRow::Node { facts, .. } = &rows[0] else {
        panic!("folder 2");
    };
    assert_eq!(
        facts.after[0],
        Target::Pinned {
            parent: Some(2),
            before: Some(3)
        }
    );
}

#[test]
fn moving_down_the_gap_passes_a_row_when_the_middles_meet() {
    // Tab 1 picked up from the top: the gap is first, then 2 and 3.
    let slots = stack(vec![
        SlotKind::Gap,
        SlotKind::Tab {
            tab: tab(2),
            next: Some(tab(3)),
        },
        SlotKind::Tab {
            tab: tab(3),
            next: None,
        },
    ]);
    let home = Some(Target::TodayTab(tab(2)));
    // The dragged row's middle at the gap's middle: nothing moves.
    assert_eq!(list_target(&slots, 17., 50., home, ANY), home);
    // Short of tab 2's middle (53): still home.
    assert_eq!(list_target(&slots, 50., 50., home, ANY), home);
    // At its middle: the gap goes below it.
    assert_eq!(
        list_target(&slots, 53., 50., home, ANY),
        Some(Target::TodayTab(tab(3)))
    );
    // Past the last row's middle: the end.
    assert_eq!(
        list_target(&slots, 95., 50., home, ANY),
        Some(Target::TodayEnd)
    );
}

#[test]
fn moving_up_the_gap_passes_a_row_when_the_middles_meet() {
    let slots = stack(vec![
        SlotKind::Tab {
            tab: tab(1),
            next: Some(tab(2)),
        },
        SlotKind::Tab {
            tab: tab(2),
            next: None,
        },
        SlotKind::Gap,
    ]);
    let home = Some(Target::TodayEnd);
    assert_eq!(list_target(&slots, 60., 50., home, ANY), home);
    assert_eq!(
        list_target(&slots, 53., 50., home, ANY),
        Some(Target::TodayTab(tab(2)))
    );
    assert_eq!(
        list_target(&slots, 17., 50., home, ANY),
        Some(Target::TodayTab(tab(1)))
    );
}

#[test]
fn once_passed_the_gap_holds_still_under_the_row() {
    // After the swap above, tab 2 slid up and the gap is where it was:
    // the same pointer is now over the gap, so nothing flickers.
    let slots = stack(vec![
        SlotKind::Tab {
            tab: tab(2),
            next: Some(tab(3)),
        },
        SlotKind::Gap,
        SlotKind::Tab {
            tab: tab(3),
            next: None,
        },
    ]);
    let now = Some(Target::TodayTab(tab(3)));
    assert_eq!(list_target(&slots, 53., 50., now, ANY), now);
}

#[test]
fn a_folders_middle_takes_rows_into_it_and_its_edges_go_beside() {
    let pinned = [item(1), folder(2, false, vec![]), item(3)];
    let rows = pinned_rows(&pinned, &none(), None);
    let slots = stack(
        rows.into_iter()
            .map(|row| match row {
                PinRow::Node { depth, node, facts } => SlotKind::Node {
                    id: node.id(),
                    depth,
                    facts,
                },
                PinRow::Gap { .. } => SlotKind::Gap,
            })
            .collect(),
    );
    // Folder 2 spans 36 to 70.
    assert_eq!(
        list_target(&slots, 53., 50., None, ANY),
        Some(Target::Into(2))
    );
    assert_eq!(
        list_target(&slots, 39., 50., None, ANY),
        Some(Target::Pinned {
            parent: None,
            before: Some(2)
        })
    );
    assert_eq!(
        list_target(&slots, 68., 50., None, ANY),
        Some(Target::Pinned {
            parent: None,
            before: Some(3)
        })
    );
}

#[test]
fn folders_never_land_in_today() {
    let slots = stack(vec![
        SlotKind::TodayTop {
            first: Some(tab(1)),
        },
        SlotKind::Tab {
            tab: tab(1),
            next: None,
        },
    ]);
    let folders = Allowed {
        today: false,
        pinned: true,
    };
    assert_eq!(list_target(&slots, 40., 50., None, folders), None);
    assert_eq!(
        list_target(&slots, 10., 50., None, ANY),
        Some(Target::TodayTab(tab(1)))
    );
}

#[test]
fn the_spaces_name_takes_rows_to_the_top_of_its_pinned_list() {
    let slots = stack(vec![SlotKind::Label { first: Some(4) }]);
    assert_eq!(
        list_target(&slots, 17., 50., None, ANY),
        Some(Target::Pinned {
            parent: None,
            before: Some(4)
        })
    );
    let empty = stack(vec![SlotKind::Label { first: None }]);
    assert_eq!(
        list_target(&empty, 17., 50., None, ANY),
        Some(Target::PINNED_END)
    );
}

#[test]
fn home_is_where_the_rows_came_from() {
    let today = [tab(1), tab(2), tab(3)];
    let pinned = vec![folder(2, true, vec![item(3), item(4)]), item(5)];
    let dragged: HashSet<Dragged> = [Dragged::Tab(tab(2)), Dragged::Tab(tab(3))].into();
    assert_eq!(
        home(Dragged::Tab(tab(2)), &today, &pinned, &[], &dragged),
        Some(Target::TodayEnd)
    );
    let dragged: HashSet<Dragged> = [Dragged::Node(3)].into();
    assert_eq!(
        home(Dragged::Node(3), &today, &pinned, &[], &dragged),
        Some(Target::Pinned {
            parent: Some(2),
            before: Some(4)
        })
    );
    let dragged: HashSet<Dragged> = [Dragged::Favorite(8)].into();
    assert_eq!(
        home(Dragged::Favorite(8), &today, &pinned, &[7, 8, 9], &dragged),
        Some(Target::Favorite(9))
    );
}

#[test]
fn pinned_targets_become_spots() {
    assert_eq!(Target::PINNED_END.spot(), Spot::End);
    assert_eq!(Target::Into(4).spot(), Spot::Into(4));
    assert_eq!(
        Target::Pinned {
            parent: Some(4),
            before: None
        }
        .spot(),
        Spot::Into(4)
    );
    assert_eq!(
        Target::Pinned {
            parent: Some(4),
            before: Some(6)
        }
        .spot(),
        Spot::Before(6)
    );
}

#[test]
fn favorites_go_before_the_tile_under_the_left_half_of_the_pointer() {
    let tiles = [
        Tile {
            id: Some(1),
            left: 0.,
            top: 0.,
            right: 70.,
            bottom: 44.,
        },
        Tile {
            id: Some(2),
            left: 77.,
            top: 0.,
            right: 147.,
            bottom: 44.,
        },
        Tile {
            id: Some(3),
            left: 0.,
            top: 51.,
            right: 70.,
            bottom: 95.,
        },
    ];
    assert_eq!(favorite_target(&tiles, 20., 20., None), Target::Favorite(1));
    assert_eq!(favorite_target(&tiles, 60., 20., None), Target::Favorite(2));
    assert_eq!(
        favorite_target(&tiles, 140., 20., None),
        Target::Favorite(3)
    );
    assert_eq!(
        favorite_target(&tiles, 200., 70., None),
        Target::FavoritesEnd
    );
}

#[test]
fn the_lists_scroll_faster_nearer_their_edges() {
    assert_eq!(scroll_speed(300., 100., 600.), 0.);
    let slow = scroll_speed(580., 100., 600.);
    let fast = scroll_speed(598., 100., 600.);
    assert!(slow > 0. && fast > slow, "{slow} {fast}");
    assert!(scroll_speed(105., 100., 600.) < 0.);
    assert_eq!(scroll_speed(700., 100., 600.), 900.);
}

#[test]
fn the_spring_settles_in_about_180_ms_with_little_overshoot() {
    let mut spring = Spring::at(100.);
    let mut peak = f32::MAX;
    let mut settled_at = None;
    for frame in 1..=60 {
        spring.step(0., 1. / 60.);
        peak = peak.min(spring.position);
        if settled_at.is_none() && spring.settled(0.) {
            settled_at = Some(frame as f32 / 60.);
        }
    }
    let settled_at = settled_at.expect("settles");
    assert!(
        (0.15..=0.26).contains(&settled_at),
        "settled after {settled_at} s"
    );
    assert!(peak > -2.5, "overshoot {peak}");
    // Halfway through, it has covered most of the way, without a jump
    // in the first frame.
    let mut early = Spring::at(100.);
    early.step(0., 1. / 60.);
    assert!(early.position > 80., "first frame {}", early.position);
}

#[test]
fn a_long_frame_doesnt_throw_the_spring() {
    let mut spring = Spring::at(100.);
    spring.step(0., 0.5);
    assert!(spring.position.abs() < 100. && spring.position.is_finite());
}
