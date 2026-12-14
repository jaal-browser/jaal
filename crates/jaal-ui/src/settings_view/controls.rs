//! The controls Settings rows share: buttons, switches, segmented choices
//! and the closed drop-down.
use gpui::{AnyElement, Context, SharedString, Stateful, div, prelude::*, px, svg};

use super::{SettingsView, trace};
use crate::{
    icons,
    settings::{OptionItem, Setting},
    theme::{TypeScale, radius, size, space},
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Primary,
    Secondary,
    /// A neutral action that lifts off the page, such as Add server.
    Raised,
    /// A choice that is on, in the accent: a Secret header.
    Tinted,
    Ghost,
    Danger,
}

impl SettingsView {
    /// A labeled button in one of the four kinds.
    pub(super) fn button(
        &self,
        id: String,
        label: &'static str,
        kind: Kind,
        on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    ) -> AnyElement {
        let theme = &self.data.theme;
        let (bg, ink, hover) = match kind {
            Kind::Primary => (Some(theme.accent), theme.on_accent, theme.accent),
            Kind::Secondary | Kind::Raised | Kind::Tinted => {
                (Some(theme.fill), theme.ink, theme.fill_hover)
            }
            Kind::Ghost => (None, theme.ink_2, theme.fill_hover),
            Kind::Danger => (Some(theme.fill), theme.danger, theme.fill_hover),
        };
        div()
            .id(SharedString::from(id.clone()))
            .tab_index(0)
            .when(self.keyboard, |button| {
                button.focus(|style| style.border_1().border_color(theme.accent))
            })
            .h(px(size::CONTROL - 4.))
            .px(px(space::S3))
            .flex()
            .items_center()
            .rounded(px(radius::MEDIUM))
            .body()
            .when(kind == Kind::Primary, |button| button.strong())
            .text_color(ink)
            .when_some(bg, |button, bg| button.bg(bg))
            .cursor_pointer()
            .hover(move |style| {
                if kind == Kind::Primary {
                    style.opacity(0.9)
                } else {
                    style.bg(hover)
                }
            })
            .active(|style| style.opacity(0.8))
            .child(label)
            .children(trace(id))
            .on_click(on_click)
            .into_any_element()
    }

    /// A switch's track with its knob at the end it is on.
    pub(super) fn switch_shape(&self, on: bool, small: bool) -> gpui::Div {
        let theme = &self.data.theme;
        let (width, height) = if small {
            (space::S6 + space::S1, space::S4)
        } else {
            (space::S8 + 2., space::S5)
        };
        let knob = height - 4.;
        div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .px(px(2.))
            .rounded(px(height / 2.))
            .flex()
            .items_center()
            .when(on, |track| track.justify_end())
            .bg(if on { theme.accent } else { theme.line_strong })
            .child(
                div()
                    .size(px(knob))
                    .rounded(px(knob / 2.))
                    .bg(theme.knob())
                    .shadow(theme.raised_shadow.clone()),
            )
    }

    /// The on/off switch used by every row.
    pub(super) fn switch(
        &self,
        id: Setting,
        on: bool,
        editable: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = &self.data.theme;
        self.switch_shape(on, false)
            .id(SharedString::from(format!("toggle-{id:?}")))
            .when(editable, |button| {
                button
                    .tab_index(0)
                    .when(self.keyboard, |button| {
                        button.focus(|s| s.border_1().border_color(theme.accent_ink))
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let value = match id.provider() {
                            Some(_) => if on { "disable" } else { "enable" }.to_string(),
                            None => (!on).to_string(),
                        };
                        this.set(id, value, cx)
                    }))
            })
            .when(!editable, |button| button.opacity(0.5))
    }

    /// Two to four short choices side by side, the current one raised.
    pub(super) fn segmented(
        &self,
        id: Setting,
        value: &str,
        items: &'static [OptionItem],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.data.theme;
        div()
            .flex()
            .flex_none()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(radius::MEDIUM))
            .bg(theme.fill)
            .children(items.iter().map(|item| {
                let (label, key) = (item.0, item.1);
                let current = value == label;
                div()
                    .id(key)
                    .tab_index(0)
                    .when(self.keyboard, |segment| {
                        segment.focus(|s| s.border_1().border_color(theme.accent))
                    })
                    .h(px(size::CONTROL - 8.))
                    .px(px(space::S3))
                    .flex()
                    .items_center()
                    .rounded(px(radius::SMALL))
                    .body()
                    .text_color(if current { theme.ink } else { theme.ink_2 })
                    .when(current, |segment| {
                        segment.bg(theme.raised).shadow(theme.raised_shadow.clone())
                    })
                    .when(!current, |segment| {
                        segment
                            .cursor_pointer()
                            .hover(|style| style.text_color(theme.ink))
                    })
                    .child(label)
                    .children(trace(format!("option-{id:?}-{key}")))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if !current {
                            this.set(id, key.into(), cx);
                        }
                        window.focus(&this.focus);
                    }))
            }))
            .into_any_element()
    }

    /// A drop-down's closed state: the value and a chevron.
    pub(super) fn select(
        &self,
        id: Setting,
        value: &str,
        editable: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.data.theme;
        let open = self.choosing == Some(id);
        div()
            .id("select")
            .h(px(size::CONTROL))
            .px(px(space::S3))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .bg(if open { theme.fill_press } else { theme.fill })
            .body()
            .child(div().max_w(px(190.)).truncate().child(value.to_owned()))
            .child(
                svg()
                    .path(icons::CHEVRON_DOWN)
                    .size(px(12.))
                    .flex_none()
                    .text_color(theme.ink_3),
            )
            .children(trace(format!("select-{id:?}")))
            .when(editable, |button| {
                button
                    .tab_index(0)
                    .when(self.keyboard, |button| {
                        button.focus(|s| s.border_1().border_color(theme.accent))
                    })
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.fill_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.editing = None;
                        this.choosing = (this.choosing != Some(id)).then_some(id);
                        cx.notify();
                    }))
            })
            .when(!editable, |button| button.opacity(0.5))
            .into_any_element()
    }
}
