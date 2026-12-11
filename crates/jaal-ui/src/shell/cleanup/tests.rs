use super::*;

use super::apply::{summary, undo_moves};
use jaal_engine::sys::jaal_handle;

fn tab(slot: u32) -> Tab {
    Tab::from_raw(jaal_handle {
        slot,
        generation: 1,
    })
}

#[test]
fn offline_matching_uses_domains_and_unambiguous_space_names() {
    let mut layout = Layout::default();
    let school = layout.add_space();
    layout.space_mut(school).unwrap().name = "School".into();
    let agents = layout.add_space();
    layout.space_mut(agents).unwrap().name = "Agents".into();
    assert!(cleanup_space(&layout, agents));
    layout.agent_space = Some(agents);
    let candidate = Candidate {
        tab: tab(1),
        title: "School assignments".into(),
        host: "example.org".into(),
        origin: "https://example.org".into(),
        url: "https://example.org/assignments".into(),
    };
    let rules = [
        Rule::parse("Keep assignments in School", &layout).unwrap(),
        Rule::parse("Keep example.org in Agents", &layout).unwrap(),
    ];
    assert!(match_rule(&candidate, &layout, &rules, true).is_none());
    assert_eq!(
        space_name_move(&candidate, layout.active_space, &layout, &rules)
            .unwrap()
            .destination,
        school
    );
    assert!(!cleanup_space(&layout, agents));
}

#[test]
fn first_valid_rule_wins_and_same_space_stays() {
    let mut layout = Layout::default();
    let dev = layout.add_space();
    layout.space_mut(dev).unwrap().name = "Dev".into();
    let candidate = Candidate {
        tab: tab(1),
        title: "Issue".into(),
        origin: "https://github.com".into(),
        host: "github.com".into(),
        url: "https://github.com/example".into(),
    };
    let rules = [
        Rule::parse("Keep GitHub in Personal", &layout).unwrap(),
        Rule::parse("Keep GitHub in Dev", &layout).unwrap(),
    ];
    let source = layout.active_space;
    let rule = match_rule(&candidate, &layout, &rules, false).unwrap();
    assert!(rule_move(&candidate, source, rule).is_none());
    let rule = match_rule(&candidate, &layout, &rules[1..], false).unwrap();
    assert_eq!(
        rule_move(&candidate, source, rule).unwrap().destination,
        dev
    );
}

#[test]
fn one_undo_restores_places_and_folders_without_touching_other_tabs() {
    let mut layout = Layout::default();
    let source = layout.active_space;
    let dev = layout.add_space();
    let before = layout.clone();
    let folder = layout.new_id();
    let item = layout.new_id();
    layout.put_node(
        dev,
        Node::Folder {
            id: folder,
            title: "Work".into(),
            open: true,
            color: FolderColor::default(),
            children: vec![Node::Item(crate::sidebar::Saved {
                id: item,
                title: "Notes".into(),
                url: "https://example.org".into(),
            })],
        },
        Spot::End,
    );
    let mut places = std::collections::HashMap::from([
        (tab(1), Place::Today(dev)),
        (tab(2), Place::Pinned(item)),
        (tab(3), Place::Favorite(77)),
        (tab(4), Place::Pinned(78)),
    ]);
    let undo = Undo {
        source,
        moves: Vec::new(),
        applied: vec![(tab(1), Place::Today(dev)), (tab(2), Place::Pinned(item))],
        folders: vec![folder],
        next_id: before.next_id..layout.next_id,
        archived: Vec::new(),
    };
    undo_moves(&mut layout, &mut places, &undo);
    assert_eq!(layout, before);
    assert_eq!(
        places,
        std::collections::HashMap::from([
            (tab(1), Place::Today(source)),
            (tab(2), Place::Today(source)),
            (tab(3), Place::Favorite(77)),
            (tab(4), Place::Pinned(78)),
        ])
    );
}

fn moved(slot: u32, destination: Id, folder: Option<&str>, archive: bool) -> Move {
    Move {
        candidate: Candidate {
            tab: tab(slot),
            title: format!("Page {slot}"),
            origin: "https://example.org".into(),
            host: "example.org".into(),
            url: format!("https://example.org/{slot}"),
        },
        destination,
        reason: if archive {
            tidy::DUPLICATE
        } else {
            "From the same site"
        }
        .into(),
        ask_first: false,
        folder: folder.map(|name| Folder::New(name.into())),
        archive,
    }
}

#[test]
fn the_line_says_what_moved_and_where() {
    let mut layout = Layout::default();
    let source = layout.active_space;
    let dev = layout.add_space();
    layout.space_mut(dev).unwrap().name = "Dev".into();
    let said = |moves: &[Move], done| summary(&layout, source, moves.iter(), done);
    let here = [
        moved(1, source, Some("Notes"), false),
        moved(2, source, Some("Docs"), false),
        moved(3, source, None, true),
    ];
    assert_eq!(said(&here, true), "Moved 2, archived 1");
    assert_eq!(said(&here, false), "Move 2, archive 1");
    assert_eq!(said(&here[2..], true), "Archived 1");
    let away = [
        moved(1, dev, None, false),
        moved(2, dev, Some("Notes"), false),
    ];
    assert_eq!(said(&away, true), "Moved 2 to Dev");
    let both = [
        moved(1, dev, None, false),
        moved(3, source, Some("Dec 9"), false),
    ];
    assert_eq!(said(&both, true), "Moved 2");
    assert_eq!(said(&[], false), "Nothing ticked");
}

#[test]
fn putting_one_tab_back_leaves_the_others_and_their_folder() {
    let mut layout = Layout::default();
    let source = layout.active_space;
    let first_id = layout.next_id;
    let folder = layout.new_id();
    let items = [layout.new_id(), layout.new_id()];
    let page = |id| {
        Node::Item(crate::sidebar::Saved {
            id,
            title: "Page".into(),
            url: "https://example.org".into(),
        })
    };
    layout.put_node(
        source,
        Node::Folder {
            id: folder,
            title: "Docs".into(),
            open: true,
            color: FolderColor::default(),
            children: items.map(page).into(),
        },
        Spot::End,
    );
    let applied = [
        (tab(1), Place::Pinned(items[0])),
        (tab(2), Place::Pinned(items[1])),
    ];
    let mut places = std::collections::HashMap::from(applied);
    let mut undo = Undo {
        source,
        moves: vec![
            moved(1, source, Some("Docs"), false),
            moved(2, source, Some("Docs"), false),
        ],
        applied: applied.into(),
        folders: vec![folder],
        next_id: first_id..layout.next_id,
        archived: Vec::new(),
    };
    let one = undo.split_off(tab(1), layout.next_id);
    undo_moves(&mut layout, &mut places, &one);
    assert_eq!(places[&tab(1)], Place::Today(source));
    assert_eq!(places[&tab(2)], Place::Pinned(items[1]));
    assert!(valid_folder(&layout, source, folder));
    assert_eq!(undo.moves.len(), 1);

    let last = undo.split_off(tab(2), layout.next_id);
    undo_moves(&mut layout, &mut places, &last);
    assert_eq!(places[&tab(2)], Place::Today(source));
    assert!(!valid_folder(&layout, source, folder));
}
