#[test]
fn favorites_fill_each_row_with_as_many_tiles_as_fit() {
    // The sidebar's lists are its width less 20 DIPs of padding:
    // 216 at the narrowest sidebar, 460 at the widest.
    for (width, columns) in [
        (216., 3),
        (287., 3),
        (288., 4),
        (361., 4),
        (362., 5),
        (435., 5),
        (436., 6),
        (460., 6),
    ] {
        assert_eq!(favorite_columns(width, 99), columns, "at {width}");
    }
    for width in 216..=460 {
        let width = width as f32;
        let columns = favorite_columns(width, 99) as f32;
        let tile = (width - FAVORITE_GAP * (columns - 1.)) / columns;
        assert!(tile >= FAVORITE_MIN_WIDTH, "{tile} DIP tiles at {width}");
        let more = (width - FAVORITE_GAP * columns) / (columns + 1.);
        assert!(more < FAVORITE_MIN_WIDTH, "one more column fits at {width}");
    }
}

#[test]
fn favorites_spread_evenly_over_the_rows_they_need() {
    let rows = |count: usize| {
        let columns = favorite_columns(300., count);
        (0..count)
            .collect::<Vec<_>>()
            .chunks(columns)
            .map(<[usize]>::len)
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(1), [1]);
    assert_eq!(rows(4), [4], "four fill one row");
    assert_eq!(rows(5), [3, 2]);
    assert_eq!(rows(7), [4, 3]);
    assert_eq!(rows(8), [4, 4]);
    assert_eq!(rows(9), [3, 3, 3]);
    assert_eq!(favorite_columns(300., 0), 1);
}

use super::*;

fn item(id: Id) -> Node {
    Node::Item(Saved {
        id,
        url: format!("https://example.com/{id}"),
        title: format!("Page {id}"),
    })
}

fn folder(id: Id, open: bool, children: Vec<Node>) -> Node {
    Node::Folder {
        id,
        title: format!("Folder {id}"),
        open,
        children,
        color: FolderColor::default(),
    }
}

fn ids(nodes: &[(usize, &Node)]) -> Vec<(usize, Id)> {
    nodes
        .iter()
        .map(|(depth, node)| (*depth, node.id()))
        .collect()
}

fn layout_with(pinned: Vec<Node>) -> Layout {
    let mut layout = Layout {
        next_id: 100,
        ..Layout::default()
    };
    layout.spaces[0].pinned = pinned;
    layout
}

#[test]
fn an_open_folder_shows_what_it_holds_one_level_deeper_and_a_closed_one_hides_it() {
    let pinned = vec![
        item(2),
        folder(3, true, vec![item(4), folder(5, false, vec![item(6)])]),
        item(7),
    ];
    assert_eq!(
        ids(&visible(&pinned)),
        vec![(0, 2), (0, 3), (1, 4), (1, 5), (0, 7)]
    );
    assert_eq!(item_count(&pinned), 4);
}

#[test]
fn a_node_moves_before_another_at_any_depth_and_into_a_folder_which_opens() {
    let mut layout = layout_with(vec![
        item(2),
        folder(3, true, vec![item(4)]),
        folder(5, false, Vec::new()),
    ]);
    let space = layout.active_space;

    let node = layout.take_node(2).unwrap();
    layout.put_node(space, node, Spot::Before(4));
    let node = layout.take_node(3).unwrap();
    layout.put_node(space, node, Spot::Into(5));

    assert_eq!(
        layout.spaces[0].pinned,
        vec![folder(
            5,
            true,
            vec![folder(3, true, vec![item(2), item(4)])]
        )]
    );
}

#[test]
fn a_spot_that_names_nothing_puts_the_node_at_the_end() {
    let mut layout = layout_with(vec![item(2)]);
    let space = layout.active_space;
    layout.put_node(space, item(9), Spot::Before(404));
    assert_eq!(layout.spaces[0].pinned, vec![item(2), item(9)]);
}

#[test]
fn folders_lists_every_folder_open_or_closed_with_its_depth() {
    let nodes = vec![
        item(2),
        folder(3, false, vec![item(4), folder(5, false, vec![])]),
        folder(6, true, vec![]),
    ];
    let found: Vec<(usize, Id)> = folders(&nodes)
        .into_iter()
        .map(|(depth, id, _)| (depth, id))
        .collect();
    assert_eq!(found, vec![(0, 3), (1, 5), (0, 6)]);
}

#[test]
fn dissolving_a_folder_leaves_its_contents_in_its_place() {
    let mut layout = layout_with(vec![
        item(2),
        folder(3, false, vec![item(4), item(5)]),
        item(6),
    ]);
    layout.dissolve_folder(3);
    assert_eq!(
        layout.spaces[0].pinned,
        vec![item(2), item(4), item(5), item(6)]
    );
}

#[test]
fn a_new_space_takes_an_unused_icon_and_color_and_the_last_space_stays() {
    let mut layout = Layout::default();
    let first = layout.active_space;
    assert_eq!(layout.remove_space(first), None);

    let second = layout.add_space();
    let space = layout.space(second).unwrap();
    assert_eq!(space.name, "Space 2");
    assert_eq!(space.icon, "planet:plain");
    assert_eq!(space.look.colors, vec![NEW_SPACE_COLORS[1]]);

    layout.active_space = second;
    assert!(layout.remove_space(second).is_some());
    assert_eq!(layout.active_space, first);
}

#[test]
fn a_space_saved_before_looks_keeps_its_color() {
    let text = r#"{"id":1,"name":"Work","icon":"code","hue":255.0,"accent_hue":255.0,
        "gradient_hue":300.0,"strength":2.5,"pinned":[]}"#;
    let space: Space = serde_json::from_str(text).unwrap();
    assert!((space.look.hue() - 255.).abs() < 0.01);
    assert_eq!(space.look.colors.len(), 2);
    let again: Space = serde_json::from_str(&serde_json::to_string(&space).unwrap()).unwrap();
    assert_eq!(again, space);
}

#[test]
fn saved_finds_favorites_and_pinned_items_but_not_folders() {
    let mut layout = layout_with(vec![folder(3, false, vec![item(4)])]);
    layout.favorites.push(Saved {
        id: 8,
        url: "https://mail.example.com/".into(),
        title: "Mail".into(),
    });
    assert_eq!(layout.saved(8).unwrap().title, "Mail");
    assert_eq!(layout.saved(4).unwrap().title, "Page 4");
    assert!(layout.saved(3).is_none());
    assert_eq!(layout.space_of_node(4), Some(layout.active_space));
}

#[test]
fn a_layout_survives_saving_and_loading_and_a_bad_file_gives_a_first_start() {
    let dir = std::env::temp_dir().join(format!("jaal-sidebar-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = Layout::path(&dir);

    let mut layout = layout_with(vec![item(2), folder(3, true, vec![item(4)])]);
    layout.tabs = vec![Place::Today(1), Place::Pinned(2)];
    layout.save(&path).unwrap();
    assert_eq!(Layout::load(&path), layout);

    std::fs::write(&path, "{ not json").unwrap();
    assert_eq!(Layout::load(&path), Layout::default());
    std::fs::remove_dir_all(&dir).unwrap();
}
