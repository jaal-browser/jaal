//! Marks that say what a thread is doing.

use super::*;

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
