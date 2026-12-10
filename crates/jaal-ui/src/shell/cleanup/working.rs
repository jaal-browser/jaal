//! The Clean up card's head: a broom sweeping in its tile while Clean up
//! works, then a check and what moved.

use gpui::{Animation, AnimationExt, Transformation, radians};

use super::*;
use crate::motion;

const SWEEP: Duration = Duration::from_millis(1100);
const TILE: f32 = 32.;
const BROOM: f32 = 18.;
/// The broom swings from its handle's top, 70% across and 20% down, as a
/// hand holds it; GPUI turns an SVG about its center.
const GRIP: (f32, f32) = (0.7, 0.2);
/// Dust the bristles lift: left and top in the tile, size, and where in
/// the sweep each puff starts.
const DUST: [(f32, f32, f32, f32); 4] = [
    (8., 24., 3., 0.),
    (12., 25., 2., 0.16),
    (20., 24., 3., 0.5),
    (23., 25., 2., 0.65),
];

/// The broom's place at `t` through a sweep: across from right to left and
/// back, leaning into each stroke.
fn sweep(t: f32) -> Transformation {
    let swing = (1. - (std::f32::consts::TAU * t).cos()) / 2.;
    let angle = (-12. + 26. * swing).to_radians();
    let (sin, cos) = angle.sin_cos();
    let from_grip = (BROOM * (0.5 - GRIP.0), BROOM * (0.5 - GRIP.1));
    let turned = (
        cos * from_grip.0 - sin * from_grip.1,
        sin * from_grip.0 + cos * from_grip.1,
    );
    Transformation::rotate(radians(angle)).with_translation(point(
        px(3. - 6. * swing + turned.0 - from_grip.0),
        px(turned.1 - from_grip.1),
    ))
}

/// A puff's opacity and drift at `phase` of its own cycle: it appears fast
/// and fades as it rises behind the stroke.
fn puff(phase: f32) -> (f32, f32, f32) {
    let opacity = if phase < 0.2 {
        0.55 * phase / 0.2
    } else {
        0.55 * (1. - (phase - 0.2) / 0.8)
    };
    (opacity, -4. * phase, -7. * phase)
}

impl Shell {
    pub(super) fn cleanup_tile(&self) -> gpui::Div {
        div()
            .relative()
            .size(px(TILE))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(crate::theme::radius::MEDIUM))
            .overflow_hidden()
    }

    fn render_sweeping_broom(&self) -> gpui::Div {
        let theme = &self.theme;
        let broom = svg()
            .path(icons::BROOM)
            .absolute()
            .left(px(7.))
            .top(px(6.))
            .size(px(BROOM))
            .text_color(theme.ink_2);
        let mut tile = self
            .cleanup_tile()
            .bg(theme.fill)
            .child(
                div()
                    .absolute()
                    .left(px(6.))
                    .right(px(6.))
                    .bottom(px(5.))
                    .h(px(1.))
                    .bg(theme.line_strong),
            );
        if motion::reduced() {
            return tile.child(broom);
        }
        tile = tile.child(broom.with_animation(
            "cleanup-broom",
            Animation::new(SWEEP).repeat(),
            |broom, t| broom.with_transformation(sweep(t)),
        ));
        for (index, (left, top, size, start)) in DUST.into_iter().enumerate() {
            tile = tile.child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .size(px(size))
                    .rounded_full()
                    .bg(theme.ink_2)
                    .with_animation(
                        ("cleanup-dust", index),
                        Animation::new(SWEEP).repeat(),
                        move |dot, t| {
                            let (opacity, x, y) = puff((t + 1. - start) % 1.);
                            dot.opacity(opacity)
                                .left(px(left + x))
                                .top(px(top + y))
                        },
                    ),
            );
        }
        tile
    }

    pub(super) fn render_cleanup_working(&self, working: Working) -> gpui::Div {
        let (title, detail) = match working {
            Working::Tabs(count) => (
                format!(
                    "Cleaning up {count} {}",
                    if count == 1 { "tab" } else { "tabs" }
                ),
                "Grouping related tabs",
            ),
            Working::Rule => ("Reading your rule".to_owned(), "Finding the sites it means"),
        };
        self.cleanup_head(self.render_sweeping_broom(), title, Some(detail.to_owned()))
    }

    /// What Clean up did or why it stopped, with a check once it is done.
    pub(super) fn render_cleanup_status(
        &self,
        status: &Status,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = &self.theme;
        let tile = if status.done {
            self.cleanup_tile().bg(theme.done_fill).child(
                svg()
                    .path(icons::CHECK)
                    .size(px(BROOM))
                    .text_color(theme.done)
                    .with_animation(
                        "cleanup-done",
                        motion::OPEN.animation(),
                        |check, t| {
                            let grow = motion::mix(0.6, 1., motion::OPEN.ease(t));
                            check.with_transformation(Transformation::scale(gpui::size(grow, grow)))
                        },
                    ),
            )
        } else {
            self.cleanup_tile().bg(theme.fill).child(
                svg()
                    .path(icons::BROOM)
                    .size(px(BROOM))
                    .text_color(theme.ink_2),
            )
        };
        self.cleanup_head(tile, status.title.clone(), status.detail.clone())
            .child(
                self.cleanup_icon_button("cleanup-dismiss", icons::CLOSE, "Dismiss", cx, |shell, _, cx| {
                    shell.cleanup.status = None;
                    shell.cleanup.undo = None;
                    shell.cleanup.hint = false;
                    shell.cleanup.panel = None;
                    cx.notify();
                })
                .self_start(),
            )
    }

    pub(super) fn cleanup_head(
        &self,
        tile: gpui::Div,
        title: String,
        detail: Option<String>,
    ) -> gpui::Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(crate::theme::space::S3))
            .child(tile)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().strong().child(title))
                    .children(detail.map(|detail| {
                        div()
                            .caption()
                            .text_color(self.theme.ink_2)
                            .truncate()
                            .child(detail)
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_broom_starts_and_ends_a_sweep_in_the_same_place() {
        let (start, end) = (sweep(0.), sweep(1.));
        assert_eq!(format!("{start:?}"), format!("{end:?}"));
        assert!(puff(0.).0 == 0. && puff(0.2).0 > 0.5 && puff(0.999).0 < 0.01);
    }
}
