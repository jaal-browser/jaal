//! The on/off track Settings and the thread picker share.

use gpui::{Div, div, prelude::*, px};

use crate::theme::{Theme, space};

/// The track and its knob, accent when on. The caller adds the id, focus
/// and click.
pub fn switch_track(on: bool, theme: &Theme) -> Div {
    div()
        .relative()
        .flex_none()
        .w(px(space::S8 + 2.))
        .h(px(space::S5))
        .rounded(px(space::S5 / 2.))
        .px(px(3.))
        .flex()
        .items_center()
        .when(on, |style| style.justify_end())
        .bg(if on { theme.accent } else { theme.line_strong })
        .child(div().size(px(14.)).rounded(px(7.)).bg(if on {
            theme.on_accent
        } else {
            theme.raised
        }))
}
