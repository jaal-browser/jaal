//! Marks that say what a thread is doing.

use gpui::AnimationExt;

use super::*;
use crate::motion;

/// The accent dot in a ring: something waits for the user.
pub(crate) fn needs_you(theme: &Theme) -> Div {
    let dot = |size: f32, color: Rgba| {
        div()
            .size(px(size))
            .rounded_full()
            .bg(color)
            .flex()
            .items_center()
            .justify_center()
    };
    dot(18., theme.accent_fill)
        .flex_none()
        .child(dot(12., theme.raised).child(dot(8., theme.accent)))
}

/// A 16 px ring turning once every 900 ms: something is running. It
/// holds still when the system asks for less motion.
pub(crate) fn spinner(id: impl Into<ElementId>, color: Rgba) -> AnyElement {
    let ring = icon(icons::SPINNER, color);
    if motion::reduced() {
        return ring.into_any_element();
    }
    ring.with_animation(
        id,
        gpui::Animation::new(std::time::Duration::from_millis(900)).repeat(),
        |ring, turn| {
            ring.with_transformation(gpui::Transformation::rotate(gpui::radians(
                turn * std::f32::consts::TAU,
            )))
        },
    )
    .into_any_element()
}
