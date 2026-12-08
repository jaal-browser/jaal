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
    let options = view_options(120, Fit::new(236, 8, 1440, 900));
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
    let options = view_options(120, Fit::new(8, 8, 1440, 900));
    assert_eq!(options.placement.left, Some(8));
    assert_eq!(options.placement.right, Some(8));
    assert_eq!(options.placement.width, Some(876));
}

#[test]
fn the_bar_is_centered_between_the_page_edges_with_a_right_sidebar() {
    let options = view_options(120, Fit::new(8, 236, 1440, 900));
    assert_eq!(options.placement.left, Some(8));
    assert_eq!(options.placement.right, Some(236));
}

#[test]
fn six_tiles_fill_the_bars_width() {
    // Six tiles and five gaps, inside the bar's edge, its padding and
    // the row's.
    let inside = (BAR_WIDTH - 2 - 2 * LIST_PADDING) as f32;
    assert!((6. * Fit::new(236, 8, 1440, 900).tile_width() + 5. * 8. + 16. - inside).abs() < 0.01);
}

#[test]
fn a_1366_laptop_at_200_percent_gets_the_full_bar_over_the_whole_window() {
    // 683 by 384 DIPs: the page beside the sidebar is narrower than the
    // bar, so it centers over the window and keeps its width.
    let fit = Fit::new(236, 8, 683, 384);
    assert_eq!((fit.left, fit.right, fit.width), (0, 0, 620));
    assert!(!fit.compact());
    // Over the sidebar and the page at once, so one opaque surface.
    assert!(fit.over_sidebar);
    // Its window stays inside the browser's: the shadow gets what is left
    // at the sides.
    assert_eq!(fit.margin, 31);
    assert_eq!(view_options(0, fit).placement.width, Some(682));
    // Four rows, then the list scrolls; the bar ends a side's space above
    // the window's bottom.
    assert_eq!(fit.max_list, 4 * bar_model::ROW_HEIGHT);
    assert_eq!(BAR_TOP + bar_height(fit.max_list), 384 - 24);
}

#[test]
fn the_shadows_room_stops_at_the_page_so_the_sidebar_stays_in_view() {
    // A 1920 screen at 200%: the page is 716 DIPs wide, room for the bar
    // and 48 on each side, not the full 128.
    let fit = Fit::new(236, 8, 960, 540);
    assert_eq!(fit.margin, 48);
    // Over the page alone, it keeps the glass.
    assert!(!fit.over_sidebar);
    let placement = view_options(120, fit).placement;
    assert_eq!(
        (placement.left, placement.right, placement.width),
        (Some(236), Some(8), Some(716))
    );
    assert_eq!(view_options(120, fit).backdrop_inset, 48);
    // A tall window lists eight rows before it scrolls.
    assert_eq!(
        Fit::new(236, 8, 1440, 900).max_list,
        8 * bar_model::ROW_HEIGHT
    );
}

#[test]
fn a_narrower_window_shrinks_the_bar_to_its_margins_then_goes_compact() {
    assert_eq!(Fit::new(236, 8, 600, 900).width, 552);
    assert!(!Fit::new(236, 8, 600, 900).compact());
    let narrow = Fit::new(236, 8, 520, 900);
    assert_eq!(narrow.width, 472);
    assert!(narrow.compact());
    // The smallest bar; a window under it has the bar hang past its edges.
    assert_eq!(Fit::new(0, 0, 400, 900).width, 440);
    assert!(Fit::overflows(487));
    assert!(!Fit::overflows(488));
}

#[test]
fn tiles_shrink_with_the_bar() {
    let narrow = Fit::new(0, 0, 520, 900);
    let inside = (narrow.width - 2 - 2 * LIST_PADDING) as f32;
    assert!((6. * narrow.tile_width() + 5. * 8. + 16. - inside).abs() < 0.01);
}

#[test]
fn a_mention_chip_drops_the_sites_name_from_the_title() {
    use super::render::chips::short_title;
    assert_eq!(
        short_title(
            "GitHub - zed-industries/zed: Code at the speed of thought",
            "github.com"
        ),
        "zed-industries/zed: Code at the speed of thought"
    );
    assert_eq!(short_title("Pricing | Vercel", "vercel.com"), "Pricing");
    assert_eq!(
        short_title("Hacker News", "news.ycombinator.com"),
        "Hacker News"
    );
    assert_eq!(short_title("GitHub", "github.com"), "GitHub");
}
