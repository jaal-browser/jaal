//! The on/off switch: one drawing for Settings and the sidebar's menus.

use gpui::{AnimationExt, AnyElement, Div, ElementId, div, prelude::*, px};

use crate::motion;
use crate::theme::{Theme, space};

const WIDTH: f32 = space::S8 + 2.;
const HEIGHT: f32 = space::S5;
const KNOB: f32 = 14.;
const INSET: f32 = (HEIGHT - KNOB) / 2.;

/// A switch's track and knob.
///
/// With `moved`, the knob slides over from the other side. Pass it only for
/// the switch a click just changed, keyed by its new value: a switch that
/// animated whenever it was first drawn would flick as its page opened.
pub fn switch(on: bool, moved: Option<ElementId>, theme: &Theme) -> Div {
    let travel = WIDTH - 2. * INSET - KNOB;
    let left = move |t: f32| INSET + travel * if on { t } else { 1. - t };
    let knob = div()
        .absolute()
        .top(px(INSET))
        .size(px(KNOB))
        .rounded_full()
        .bg(match (on, theme.dark) {
            (true, _) => theme.on_accent,
            // The raised white is 12% in dark, too faint for a knob.
            (false, true) => theme.ink_2,
            (false, false) => theme.raised,
        });
    let knob: AnyElement = match moved {
        Some(id) => knob
            .with_animation(id, motion::TOGGLE.animation(), move |knob, t| {
                knob.left(px(left(motion::TOGGLE.ease(t))))
            })
            .into_any_element(),
        None => knob.left(px(left(1.))).into_any_element(),
    };
    div()
        .relative()
        .flex_none()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .rounded_full()
        .bg(if on { theme.accent } else { theme.line_strong })
        .child(knob)
}
