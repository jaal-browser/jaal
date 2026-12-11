//! A button that is only an icon, named by a tooltip: the actions at the end
//! of a list row.

use gpui::{
    AnyView, App, BoxShadow, ClickEvent, Context, ElementId, IntoElement, ParentElement, Render,
    RenderOnce, Rgba, SharedString, Styled, Window, div, prelude::*, px,
};

use super::{OnClick, icon};
use crate::theme::{FONT, Theme, TypeScale, radius, size, space};

/// The square an icon button fills: a row's height less its inset, so the
/// button's hover sits inside the row's.
const SQUARE: f32 = size::CONTROL - space::S1;

#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: &'static str,
    label: SharedString,
    ink: Rgba,
    hover: Rgba,
    /// Ink and fill under the pointer, for a destructive action.
    danger: Option<(Rgba, Rgba)>,
    tip: TipColors,
    on_click: Option<OnClick>,
}

impl IconButton {
    /// `label` names the action in the tooltip, such as "Open in new tab".
    pub fn new(
        id: impl Into<ElementId>,
        icon: &'static str,
        label: impl Into<SharedString>,
        theme: &Theme,
    ) -> Self {
        Self {
            id: id.into(),
            icon,
            label: label.into(),
            ink: theme.ink_2,
            hover: theme.fill_press,
            danger: None,
            tip: TipColors::of(theme),
            on_click: None,
        }
    }

    /// Turns the danger color only under the pointer, like Forget.
    pub fn danger_on_hover(mut self, theme: &Theme) -> Self {
        let fill = Rgba {
            a: 0.1,
            ..theme.danger
        };
        self.danger = Some((theme.danger, fill));
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (hover, danger) = (self.hover, self.danger);
        let (label, tip) = (self.label, self.tip);
        div()
            .id(self.id)
            .group("jaal-icon-button")
            .size(px(SQUARE))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::MEDIUM))
            .child(
                icon(self.icon, self.ink).when_some(danger, |icon, (ink, _)| {
                    icon.group_hover("jaal-icon-button", move |style| style.text_color(ink))
                }),
            )
            .hover(move |style| match danger {
                Some((_, fill)) => style.bg(fill),
                None => style.bg(hover),
            })
            .active(|style| style.opacity(0.8))
            .tooltip(move |_, cx| tip.view(label.clone(), cx))
            .when_some(self.on_click, |button, handler| {
                // The row under the button opens on a click of its own;
                // this click is the button's alone.
                button.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    handler(event, window, cx);
                })
            })
    }
}

/// A tooltip's colors, for any element's `.tooltip`.
#[derive(Clone)]
pub(crate) struct TipColors {
    ink: Rgba,
    fill: Rgba,
    edge: Rgba,
    shadow: Vec<BoxShadow>,
}

impl TipColors {
    pub(crate) fn of(theme: &Theme) -> Self {
        Self {
            ink: theme.ink,
            fill: theme.menu,
            edge: theme.glass_edge,
            shadow: theme.pop_shadow.clone(),
        }
    }

    pub(crate) fn view(&self, label: SharedString, cx: &mut App) -> AnyView {
        let colors = self.clone();
        cx.new(|_| Tooltip { label, colors }).into()
    }
}

/// The small label GPUI shows beside the pointer after a hover pause.
struct Tooltip {
    label: SharedString,
    colors: TipColors,
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(space::S2))
            .py(px(space::S1))
            .rounded(px(radius::SMALL))
            .bg(self.colors.fill)
            .border_1()
            .border_color(self.colors.edge)
            .shadow(self.colors.shadow.clone())
            .font_family(FONT)
            .caption()
            .text_color(self.colors.ink)
            .child(self.label.clone())
    }
}
