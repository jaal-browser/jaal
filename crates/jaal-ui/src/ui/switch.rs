//! An on/off switch, drawn as Settings draws its rows' switches.

use gpui::{App, ClickEvent, ElementId, IntoElement, ParentElement, RenderOnce, Rgba, Styled};
use gpui::{Window, div, prelude::*, px};

use super::OnClick;
use crate::theme::{Theme, space};

const KNOB: f32 = 14.;

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    on: bool,
    track: Rgba,
    knob: Rgba,
    focus: Rgba,
    on_click: Option<OnClick>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, on: bool, theme: &Theme) -> Self {
        Self {
            id: id.into(),
            on,
            track: if on { theme.accent } else { theme.line_strong },
            knob: if on { theme.on_accent } else { theme.raised },
            focus: theme.accent_ink,
            on_click: None,
        }
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let focus = self.focus;
        div()
            .id(self.id)
            .flex_none()
            .w(px(space::S8 + 2.))
            .h(px(space::S5))
            .rounded(px(space::S5 / 2.))
            .px(px(3.))
            .flex()
            .items_center()
            .when(self.on, |track| track.justify_end())
            .bg(self.track)
            .tab_index(0)
            .focus(move |style| style.border_1().border_color(focus))
            .cursor_pointer()
            .child(div().size(px(KNOB)).rounded(px(KNOB / 2.)).bg(self.knob))
            .when_some(self.on_click, |track, handler| {
                track.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    handler(event, window, cx);
                })
            })
    }
}
