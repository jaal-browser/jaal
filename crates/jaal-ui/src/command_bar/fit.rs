//! How wide the bar is and where it sits. It centers over the page when it
//! fits there, otherwise over the whole window. It shrinks with a narrow
//! window (a 1366 laptop at 200% is 683 by 384 DIPs) and goes compact below
//! COMPACT_BELOW.

use jaal_engine::{Placement, ViewOptions};

use super::{
    BAR_RADIUS, BAR_TOP, BAR_WIDTH, BLUR, FOOTER_HEIGHT, INPUT_HEIGHT, LIST_PADDING, TILE_COLUMNS,
    TILE_GAP, TILE_ROW_PADDING,
};

/// Room around the bar for its shadow, which fades out about 84 DIPs below
/// it.
const MARGIN: i32 = 128;
/// The space kept between the bar and the window's or page's edge
/// (`theme::space::S6`).
const SIDE: i32 = 24;
const MIN_BAR_WIDTH: i32 = 440;
/// Under this width rows drop their kind words and the footer its left
/// hint, so titles keep their room.
const COMPACT_BELOW: i32 = 540;
/// Eight rows show before the list scrolls; a window too short for them
/// still lists two.
const MAX_LIST_HEIGHT: i32 = 8 * crate::bar_model::ROW_HEIGHT;
const MIN_LIST: i32 = 2 * crate::bar_model::ROW_HEIGHT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Fit {
    /// Insets from the window's edges the bar centers between.
    pub left: i32,
    pub right: i32,
    /// The bar's own width, without the shadow's margin.
    pub width: i32,
    /// The shadow's room on each side. The bar's window hides the sidebar
    /// wherever it reaches (child windows clip their siblings), so it stays
    /// within the page, or within the window when the bar covers both.
    pub margin: i32,
    /// The tallest list that keeps the bar inside a short window.
    pub max_list: i32,
    /// The bar spans the sidebar and the page. Glass over both would be
    /// two panels, light over the sidebar and dark over a dark page, so it
    /// takes the menus' nearly opaque fill.
    pub over_sidebar: bool,
}

impl Fit {
    pub(crate) fn new(
        page_left: i32,
        page_right: i32,
        client_width: i32,
        client_height: i32,
    ) -> Self {
        let width = (client_width - 2 * SIDE).clamp(MIN_BAR_WIDTH, BAR_WIDTH);
        let fits_page = client_width - page_left - page_right >= width + 2 * SIDE;
        let (left, right) = if fits_page {
            (page_left, page_right)
        } else {
            (0, 0)
        };
        let room = client_width - left - right;
        let chrome = bar_height(0) + 1 + 2 * LIST_PADDING;
        Self {
            left,
            right,
            width,
            margin: ((room - width) / 2).clamp(0, MARGIN),
            max_list: (client_height - BAR_TOP - chrome - SIDE).clamp(MIN_LIST, MAX_LIST_HEIGHT),
            // A hidden sidebar leaves only the page's 8 DIP frame beside it.
            over_sidebar: !fits_page && page_left.max(page_right) > SIDE,
        }
    }

    /// A window too narrow even for the smallest bar.
    pub(crate) fn overflows(client_width: i32) -> bool {
        client_width < MIN_BAR_WIDTH + 2 * SIDE
    }

    pub(crate) fn compact(self) -> bool {
        self.width < COMPACT_BELOW
    }

    /// One of the empty bar's tiles: they share the row inside the bar's
    /// edge, its padding and the row's.
    pub(crate) fn tile_width(self) -> f32 {
        let row = self.width - 2 * (1 + LIST_PADDING + TILE_ROW_PADDING);
        (row - (TILE_COLUMNS - 1) * TILE_GAP) as f32 / TILE_COLUMNS as f32
    }

    /// The bar's window: the bar and its shadow's margin.
    pub(crate) fn window_size(self, list: i32) -> (i32, i32) {
        (
            self.width + 2 * self.margin,
            bar_height(list) + 2 * self.margin,
        )
    }
}

pub(super) fn view_options(list: i32, fit: Fit) -> ViewOptions {
    let (width, height) = fit.window_size(list);
    ViewOptions {
        placement: Placement {
            // Both edges and a width center the bar between them.
            left: Some(fit.left),
            right: Some(fit.right),
            width: Some(width),
            top: Some(BAR_TOP - fit.margin),
            height: Some(height),
            bottom: None,
        },
        visible: true,
        backdrop_blur: BLUR,
        backdrop_inset: fit.margin,
        backdrop_corner_radius: BAR_RADIUS,
    }
}

/// The field, then under a hairline the list in its padding, then under
/// another the footer, inside the glass's 1 DIP edge.
pub(crate) fn bar_height(list: i32) -> i32 {
    let list = if list == 0 {
        0
    } else {
        1 + 2 * LIST_PADDING + list
    };
    2 + INPUT_HEIGHT + list + 1 + FOOTER_HEIGHT
}
