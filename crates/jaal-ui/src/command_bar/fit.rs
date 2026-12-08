//! How wide the bar is and where it sits. It centers over the page when it
//! fits there, otherwise over the whole window. It shrinks with a narrow
//! window (a 1366 laptop at 200% is 683 DIPs) and goes compact below
//! COMPACT_BELOW.

use jaal_engine::{Placement, ViewOptions};

use super::{
    BAR_RADIUS, BAR_TOP, BAR_WIDTH, BLUR, FOOTER_HEIGHT, INPUT_HEIGHT, LIST_PADDING, MARGIN,
    TILE_COLUMNS, TILE_GAP, TILE_ROW_PADDING,
};

/// The space kept between the bar and the window's or page's edge
/// (`theme::space::S6`).
const SIDE: i32 = 24;
const MIN_BAR_WIDTH: i32 = 440;
/// Under this width rows drop their kind words and the footer its left
/// hint, so titles keep their room.
const COMPACT_BELOW: i32 = 540;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Fit {
    /// Insets from the window's edges the bar centers between.
    pub left: i32,
    pub right: i32,
    /// The bar's own width, without the shadow's margin.
    pub width: i32,
}

impl Fit {
    pub(crate) fn new(page_left: i32, page_right: i32, client_width: i32) -> Self {
        let width = (client_width - 2 * SIDE).clamp(MIN_BAR_WIDTH, BAR_WIDTH);
        if client_width - page_left - page_right >= width + 2 * SIDE {
            Self {
                left: page_left,
                right: page_right,
                width,
            }
        } else {
            Self {
                left: 0,
                right: 0,
                width,
            }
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
}

pub(super) fn view_options(list: i32, fit: Fit) -> ViewOptions {
    ViewOptions {
        placement: Placement {
            // Both edges and a width center the bar between them.
            left: Some(fit.left),
            right: Some(fit.right),
            width: Some(fit.width + 2 * MARGIN),
            top: Some(BAR_TOP - MARGIN),
            height: Some(bar_height(list) + 2 * MARGIN),
            bottom: None,
        },
        visible: true,
        backdrop_blur: BLUR,
        backdrop_inset: MARGIN,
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
