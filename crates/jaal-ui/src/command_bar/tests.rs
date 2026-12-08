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
    let options = view_options(120, Fit::new(236, 8, 1440));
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
    let options = view_options(120, Fit::new(8, 8, 1440));
    assert_eq!(options.placement.left, Some(8));
    assert_eq!(options.placement.right, Some(8));
    assert_eq!(options.placement.width, Some(876));
}

#[test]
fn the_bar_is_centered_between_the_page_edges_with_a_right_sidebar() {
    let options = view_options(120, Fit::new(8, 236, 1440));
    assert_eq!(options.placement.left, Some(8));
    assert_eq!(options.placement.right, Some(236));
}

#[test]
fn six_tiles_fill_the_bars_width() {
    // Six tiles and five gaps, inside the bar's edge, its padding and
    // the row's.
    let inside = (BAR_WIDTH - 2 - 2 * LIST_PADDING) as f32;
    assert!((6. * Fit::new(236, 8, 1440).tile_width() + 5. * 8. + 16. - inside).abs() < 0.01);
}

#[test]
fn a_683_dip_window_centers_the_full_bar_over_the_whole_window() {
    // A 1366 laptop at 200%: the page beside the sidebar is narrower than
    // the bar, so it centers over the window and keeps its width.
    let fit = Fit::new(236, 8, 683);
    assert_eq!(
        fit,
        Fit {
            left: 0,
            right: 0,
            width: 620
        }
    );
    assert!(!fit.compact());
    assert_eq!(view_options(0, fit).placement.width, Some(876));
}

#[test]
fn a_narrower_window_shrinks_the_bar_to_its_margins_then_goes_compact() {
    assert_eq!(Fit::new(236, 8, 600).width, 552);
    assert!(!Fit::new(236, 8, 600).compact());
    let narrow = Fit::new(236, 8, 520);
    assert_eq!(narrow.width, 472);
    assert!(narrow.compact());
    // The smallest bar; a window under it has the bar hang past its edges.
    assert_eq!(Fit::new(0, 0, 400).width, 440);
    assert!(Fit::overflows(487));
    assert!(!Fit::overflows(488));
}

#[test]
fn tiles_shrink_with_the_bar() {
    let narrow = Fit::new(0, 0, 520);
    let inside = (narrow.width - 2 - 2 * LIST_PADDING) as f32;
    assert!((6. * narrow.tile_width() + 5. * 8. + 16. - inside).abs() < 0.01);
}
