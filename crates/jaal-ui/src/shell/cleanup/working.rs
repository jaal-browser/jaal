//! Clean up at work: the broom sweeping on Today's line, and each tab gliding
//! from its row to the folder it goes into.

use gpui::{Animation, AnimationExt, Bounds, Pixels, Transformation, radians};

use super::*;
use crate::{drag::Dragged, motion, shell::drag_view::Mark};

const SWEEP: Duration = Duration::from_millis(640);
const BROOM: f32 = crate::theme::size::ICON_SMALL;
/// The broom swings from its handle's top, as a hand holds it; GPUI turns an
/// SVG about its center.
const GRIP: f32 = 0.08;
const SWING: f32 = 17.;
const DRIFT: f32 = 0.8;
/// One tab's way to its folder.
const GLIDE: f32 = 0.26;
/// The titles go first, all at once, so only icons cross the rows' text.
const TITLE: f32 = 0.1;

/// The broom's place at `t` through a sweep: right, left and back, leaning
/// into each stroke.
fn sweep(t: f32) -> Transformation {
    let side = (std::f32::consts::TAU * t).cos();
    let angle = (SWING * side).to_radians();
    let from_grip = BROOM * (0.5 - GRIP);
    Transformation::rotate(radians(angle)).with_translation(point(
        px(-DRIFT * side - angle.sin() * from_grip),
        px(angle.cos() * from_grip - from_grip),
    ))
}

/// How far a tab is on its way, from where it starts to 1, `index` places
/// after the first to leave.
fn glide(index: usize, t: f32) -> f32 {
    let delay = glide_delay(index);
    ((t * (GLIDE + delay) - delay) / GLIDE).clamp(0., 1.)
}

/// How much of the title still shows, at the same `t`.
fn title_left(index: usize, t: f32) -> f32 {
    (1. - t * (GLIDE + glide_delay(index)) / TITLE).max(0.)
}

fn glide_delay(index: usize) -> f32 {
    index.min(8) as f32 * 0.03
}

/// A tab that just left Today, drawn on its way.
pub(super) struct Glider {
    tab: Tab,
    title: String,
    url: String,
    from: Bounds<Pixels>,
    /// The top of the row it goes to; a tab leaving the space fades in place.
    to: Option<Pixels>,
    folder: Option<Id>,
    /// Its animation's own number: what the line says may change on the way.
    key: usize,
}

impl Shell {
    pub(super) fn render_sweeping_broom(&self) -> AnyElement {
        let broom = svg()
            .path(icons::BROOM)
            .size(px(BROOM))
            .flex_none()
            .text_color(self.theme.accent_ink);
        if motion::reduced() {
            return broom.into_any_element();
        }
        broom
            .with_animation(
                "cleanup-broom",
                Animation::new(SWEEP).repeat(),
                |broom, t| broom.with_transformation(sweep(t)),
            )
            .into_any_element()
    }

    /// Remembers where the tabs are drawn before `moves` takes them out of
    /// Today, so they can be seen going.
    pub(super) fn start_cleanup_flight(&mut self, source: Id, moves: &[Move]) {
        self.hold_rows();
        self.cleanup.flight.clear();
        if source != self.layout.active_space || motion::reduced() {
            return;
        }
        let rows = self.drag.motion.borrow();
        // A new folder goes last in the pinned list, where Today starts now.
        let new_folder = rows.drawn(Mark::TodayTop).map(|bounds| bounds.top());
        let flight = self.cleanup.receipt_run as usize * 1000;
        for item in moves {
            let tab = item.candidate.tab;
            let Some(from) = rows.drawn(Mark::Row(Dragged::Tab(tab))) else {
                continue;
            };
            let folder = match item.folder {
                Some(Folder::Existing(id)) if item.destination == source => Some(id),
                _ => None,
            };
            self.cleanup.flight.push(Glider {
                tab,
                title: item.candidate.title.clone(),
                url: item.candidate.url.clone(),
                from,
                to: match (&item.folder, item.destination == source) {
                    (Some(Folder::Existing(id)), true) => rows
                        .drawn(Mark::Row(Dragged::Node(*id)))
                        .map(|bounds| bounds.top()),
                    (Some(Folder::New(_)), true) => new_folder,
                    _ => None,
                },
                folder,
                key: flight + self.cleanup.flight.len(),
            });
        }
    }

    /// Whether tabs are on their way into this folder: it opens for them, as
    /// it does for rows held over it.
    pub(in crate::shell) fn cleanup_filling(&self, folder: Id) -> bool {
        self.cleanup
            .flight
            .iter()
            .any(|glider| glider.folder == Some(folder))
    }

    /// The tabs on their way, over the lists and cut off where the lists are:
    /// a long Today has rows out of view. The parent must be `relative` and
    /// as large as the lists.
    pub(in crate::shell) fn render_cleanup_flight(&self) -> Option<gpui::Div> {
        if self.cleanup.sweeping != Some(self.layout.active_space) {
            return None;
        }
        let origin = self.drag.motion.borrow().scroll.bounds().origin;
        let gliders = self
            .cleanup
            .flight
            .iter()
            .enumerate()
            .map(|(index, glider)| {
                let top = f32::from(glider.from.top() - origin.y);
                let to = glider.to.map_or(top, |to| f32::from(to - origin.y).max(0.));
                let length = Duration::from_secs_f32(GLIDE + glide_delay(index));
                let title: gpui::SharedString = glider.title.clone().into();
                div()
                    .absolute()
                    .left(glider.from.left() - origin.x)
                    .w(glider.from.size.width)
                    .h(glider.from.size.height)
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .body()
                    .text_color(self.theme.ink)
                    .child(self.page_favicon(
                        "cleanup-flight",
                        &glider.url,
                        self.row_for(glider.tab),
                        crate::theme::size::ICON,
                    ))
                    .with_animation(
                        ("cleanup-flight", glider.key),
                        Animation::new(length),
                        move |row, t| {
                            let way = glide(index, t);
                            row.top(px(motion::mix(top, to, motion::ease_out(way))))
                                // The icon reaches its folder before it is gone.
                                .opacity(1. - way.powi(3))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .opacity(title_left(index, t))
                                        .child(title.clone()),
                                )
                        },
                    )
                    .into_any_element()
            });
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .children(gliders),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_broom_starts_and_ends_a_sweep_in_the_same_place() {
        let (start, middle) = (sweep(0.), sweep(0.5));
        assert_eq!(format!("{start:?}"), format!("{:?}", sweep(1.)));
        assert_ne!(format!("{start:?}"), format!("{middle:?}"));
    }

    #[test]
    fn every_title_is_gone_at_the_same_moment() {
        for index in [0, 3, 12] {
            let length = GLIDE + glide_delay(index);
            assert!(title_left(index, 0.8 * TITLE / length) > 0.1);
            assert!(title_left(index, 1.01 * TITLE / length) == 0.);
        }
    }

    #[test]
    fn later_tabs_leave_later_and_all_arrive() {
        assert!(glide(0, 0.2) > 0. && glide(8, 0.2) == 0.);
        assert!((0..12).all(|index| glide(index, 0.) == 0. && glide(index, 1.) > 0.999));
    }
}
