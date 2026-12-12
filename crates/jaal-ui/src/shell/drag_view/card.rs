//! The lifted card: what it shows, the pressed row's title and icon, and
//! where and how it is drawn.

use super::{Lift, Mark, Shell, lifted_shadow};
use crate::drag::{self, Dragged};
use crate::sidebar::{Node, Place};
use crate::theme::TypeScale;
use gpui::{
    AnyElement, Bounds, Pixels, Point, RenderImage, SharedString, Size, anchored, deferred, div,
    point, prelude::*, px, size,
};
use std::sync::Arc;
use std::time::Instant;

/// What the lifted card shows.
#[derive(Clone)]
pub(in crate::shell) struct Card {
    pub(super) title: SharedString,
    pub(super) url: String,
    pub(super) image: Option<Arc<RenderImage>>,
    /// A folder's color, for a folder's icon.
    pub(super) folder: Option<crate::sidebar::FolderColor>,
    /// A favorite's tile rather than a row.
    pub(super) tile: bool,
}

impl Shell {
    pub(super) fn card_for(&self, row: Dragged) -> Option<Card> {
        let (title, url, image, folder) = match row {
            Dragged::Tab(tab) => {
                let live = self.row_for(tab)?;
                (
                    live.title.clone(),
                    live.url.clone(),
                    live.favicon.as_ref().map(|(_, image)| image.clone()),
                    None,
                )
            }
            Dragged::Node(id) | Dragged::Favorite(id) => {
                let place = match row {
                    Dragged::Node(_) => Place::Pinned(id),
                    _ => Place::Favorite(id),
                };
                let live = self.tab_for(place).and_then(|tab| self.row_for(tab));
                let image =
                    live.and_then(|row| row.favicon.as_ref().map(|(_, image)| image.clone()));
                match self.layout.node(id) {
                    Some(Node::Folder { title, color, .. }) => {
                        (title.clone().into(), String::new(), None, Some(*color))
                    }
                    _ => {
                        let saved = self.layout.saved(id)?;
                        let title = live
                            .map(|row| row.title.clone())
                            .unwrap_or_else(|| saved.title.clone().into());
                        (title, saved.url.clone(), image, None)
                    }
                }
            }
        };
        // A page that isn't open shows the icon its history has, as its
        // row does.
        let image = image.or_else(|| self.favicons.image(&url));
        Some(Card {
            title,
            url,
            image,
            folder,
            tile: matches!(row, Dragged::Favorite(_)),
        })
    }
}

/// How long a card with no row here to land in takes to fade.
const LEAVE_SECS: f32 = 0.16;

/// The card after a drop. It flies the row it shows into its place, and the
/// row shows in the frame the card goes. With no row here to land in, after
/// a drop into another space or a closed folder, it fades where it was let
/// go.
pub(super) struct Leaving {
    lift: Lift,
    since: Instant,
    row: Option<Mark>,
    /// Where it was let go and its size there.
    dropped: Size<Pixels>,
    at: Point<Pixels>,
    /// The size of its row, once the flight has started.
    into: Option<Size<Pixels>>,
}

impl Leaving {
    pub(super) fn new(
        lift: Lift,
        card: Bounds<Pixels>,
        row: Option<Dragged>,
        since: Instant,
    ) -> Leaving {
        Leaving {
            lift,
            since,
            row: row.map(Mark::Row),
            dropped: card.size,
            at: card.origin,
            into: None,
        }
    }
}

impl Shell {
    /// Once a frame, before the rows forget where they were: the card goes
    /// where its row's spring is, and once the row has landed it is gone.
    pub(super) fn fly_card(&mut self) {
        let Some(leaving) = &mut self.drag.leaving else {
            return;
        };
        let motion = self.drag.motion.borrow();
        if let Some(flight) = leaving.row.and_then(|row| motion.flight(row)) {
            leaving.at = flight.origin;
            leaving.into = Some(flight.size);
            // A tab that becomes a favorite lands as a tile.
            leaving.lift.card.tile = matches!(leaving.row, Some(Mark::Row(Dragged::Favorite(_))));
        }
        let flying = leaving.row.is_some_and(|row| motion.in_card(row));
        let faded = leaving.since.elapsed().as_secs_f32() >= LEAVE_SECS;
        let done = !flying && (leaving.into.is_some() || faded);
        drop(motion);
        if done {
            self.drag.leaving = None;
        }
    }

    /// The card after a drop, putting its lifted look down and taking its
    /// row's size on the way.
    pub(super) fn render_leaving(&self, leaving: &Leaving) -> AnyElement {
        let eased = |at: Instant, secs: f32| {
            crate::motion::ease_out((at.elapsed().as_secs_f32() / secs).clamp(0., 1.))
        };
        let t = eased(leaving.since, drag::SETTLE_SECS);
        let opacity = match leaving.row {
            Some(row) if leaving.into.is_some() || self.drag.motion.borrow().in_card(row) => 1.,
            _ => 1. - eased(leaving.since, LEAVE_SECS),
        };
        let into = leaving.into.unwrap_or(leaving.dropped);
        let mix = |from: Pixels, to: Pixels| from + (to - from) * t;
        let size = size(
            mix(leaving.dropped.width, into.width),
            mix(leaving.dropped.height, into.height),
        );
        self.render_card(
            &leaving.lift,
            1. - t,
            opacity,
            Bounds::new(leaving.at, size),
        )
    }

    /// Where the card is, and its size: under the pointer where it was picked
    /// up, risen a little to the right and up as the design's `.row.drag`
    /// does, so the row's place shows under it. `lift_t` runs 0 to 1 as it
    /// rises.
    pub(super) fn card_bounds(&self, lift: &Lift, lift_t: f32) -> Bounds<Pixels> {
        let t = lift_t.clamp(0., 1.);
        let scale = 1. + (drag::LIFT_SCALE - 1.) * t;
        let held = point(
            lift.pointer.x - lift.grab.x * scale + px(drag::LIFT_SHIFT.0 * t),
            lift.pointer.y - lift.grab.y * scale + px(drag::LIFT_SHIFT.1 * t),
        );
        let step = self.fold_step(lift.fold.as_ref());
        let origin = match self.drag.fold_place {
            Some(place) if step != 0. => held + (place - held) * step,
            _ => held,
        };
        // Stepped in under an armed row it is one indent narrower, as the
        // folder's rows will be, so it stays inside the sidebar.
        let size = size(
            lift.size.width * scale - px(drag::INDENT * step),
            lift.size.height * scale,
        );
        Bounds::new(origin, size)
    }

    /// The lifted rows: the pressed one on top of the others, with how many
    /// there are. `lift_t` runs 0 to 1 as it rises.
    pub(super) fn render_card(
        &self,
        lift: &Lift,
        lift_t: f32,
        opacity: f32,
        at: Bounds<Pixels>,
    ) -> AnyElement {
        let theme = &self.theme;
        let (width, height) = (f32::from(at.size.width), f32::from(at.size.height));
        let card = &lift.card;
        let count = lift.rows.len();
        let face = div()
            .absolute()
            .top_0()
            .left_0()
            .w(px(width))
            .h(px(height))
            .flex()
            .items_center()
            .when(card.tile, |face| {
                face.justify_center()
                    .rounded(px(crate::theme::radius::LARGE))
            })
            .when(!card.tile, |face| {
                face.px(px(9.)).gap(px(9.)).rounded(px(10.))
            })
            .bg(theme.lifted)
            .shadow(lifted_shadow(theme, lift_t))
            .font_family(crate::theme::FONT)
            .body()
            .text_color(theme.ink)
            .child(match card.folder {
                Some(color) => {
                    crate::space_icon::folder(theme.folder(color), false, 16.).into_any_element()
                }
                None => self.favicons.render_page(
                    "drag",
                    &card.url,
                    card.image.as_ref(),
                    crate::favicons::Ground::of(theme),
                    if card.tile {
                        crate::theme::size::FAVORITE_ICON
                    } else {
                        crate::theme::size::ICON
                    },
                ),
            })
            .when(!card.tile, |face| {
                face.child(div().flex_1().truncate().child(card.title.clone()))
            })
            .when(count > 1, |face| {
                face.child(
                    div()
                        .flex_none()
                        .min_w(px(18.))
                        .h(px(18.))
                        .px(px(5.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(theme.accent)
                        .text_color(theme.on_accent)
                        .caption()
                        .strong()
                        .child(count.to_string()),
                )
            });
        // Behind it, the edges of the others, as a stack.
        let behind = (1..count.min(3)).rev().map(|depth| {
            let inset = 5. * depth as f32;
            div()
                .absolute()
                .top(px(3. * depth as f32))
                .left(px(inset))
                .w(px(width - inset * 2.))
                .h(px(height))
                .rounded(px(10.))
                .bg(theme.lifted)
                .opacity(1. - 0.3 * depth as f32)
                .shadow(theme.raised_shadow.clone())
                .into_any_element()
        });
        deferred(
            anchored().position(at.origin).snap_to_window().child(
                div()
                    .debug_selector(|| "drag-card".into())
                    .relative()
                    .w(px(width))
                    .h(px(height))
                    .opacity(opacity)
                    .children(behind)
                    .child(face),
            ),
        )
        .with_priority(2)
        .into_any_element()
    }
}
