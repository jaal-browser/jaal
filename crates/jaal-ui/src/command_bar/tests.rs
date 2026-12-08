use super::*;

#[test]
fn the_bar_grows_with_its_list() {
    // Just the field and the footer. The 2026-12-07 design made the
    // field 52 and the footer 32, each under a hairline.
    assert_eq!(bar_height(0), 87);
    // A top hit and two rows, under a hairline, in the list's padding.
    assert_eq!(
        bar_height(bar_model::TOP_HIT_HEIGHT + 2 * bar_model::ROW_HEIGHT),
        232
    );
}

#[test]
fn the_bars_window_is_centered_over_the_page_with_room_for_its_shadow() {
    let options = view_options(120, (236, 8));
    assert_eq!(
        options.placement,
        Placement {
            left: Some(236),
            right: Some(8),
            width: Some(876),
            top: Some(-24),
            height: Some(472),
            bottom: None,
        }
    );
    // The blurred area is the bar itself, inside the shadow's margin.
    assert_eq!(options.backdrop_inset, 128);
    assert_eq!(options.backdrop_blur, 28.);
}

#[test]
fn with_the_sidebar_hidden_the_bar_centers_over_the_wider_page() {
    let options = view_options(120, (8, 8));
    assert_eq!(options.placement.left, Some(8));
    assert_eq!(options.placement.right, Some(8));
    assert_eq!(options.placement.width, Some(876));
}

#[test]
fn the_bar_is_centered_between_the_page_edges_with_a_right_sidebar() {
    let options = view_options(120, (8, 236));
    assert_eq!(options.placement.left, Some(8));
    assert_eq!(options.placement.right, Some(236));
}

#[test]
fn six_tiles_fill_the_bars_width() {
    // Six tiles and five gaps, inside the bar's edge, its padding and
    // the row's.
    let inside = (BAR_WIDTH - 2 - 2 * LIST_PADDING) as f32;
    assert!((6. * TILE_WIDTH + 5. * 8. + 16. - inside).abs() < 0.01);
}
