//! The list of sections beside the settings: a column, or a wrapping row
//! in a narrow window.
use gpui::{Context, div, prelude::*, px, svg};

use super::{SettingsView, trace};
use crate::{
    settings::Section,
    theme::{TypeScale, radius, size, space},
};

impl SettingsView {
    pub(super) fn nav(&self, searching: bool, narrow: bool, cx: &mut Context<Self>) -> gpui::Div {
        let theme = &self.data.theme;
        div()
            .flex()
            .gap(px(2.))
            .flex_none()
            .when(narrow, |region| region.flex_wrap())
            .when(!narrow, |region| region.flex_col().w(px(160.)))
            .children(Section::ALL.map(|section| {
                let current = !searching && self.section == section;
                div()
                    .id(section.label())
                    .relative()
                    .tab_index(0)
                    .when(self.keyboard, |button| {
                        button.focus(|style| style.border_1().border_color(theme.accent))
                    })
                    .px(px(space::S2))
                    .h(px(size::CONTROL))
                    .flex()
                    .gap(px(space::S2))
                    .items_center()
                    .rounded(px(radius::MEDIUM))
                    .cursor_pointer()
                    .body()
                    .text_color(if current { theme.ink } else { theme.ink_2 })
                    .when(current, |button| button.bg(theme.selected))
                    .when(!current, |button| {
                        button.hover(|style| style.bg(theme.fill_hover))
                    })
                    .child(
                        svg()
                            .path(section.icon())
                            .size(px(size::ICON))
                            .text_color(if current { theme.ink_2 } else { theme.ink_3 }),
                    )
                    .child(section.label())
                    .children(trace(format!("section-{section:?}")))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_section(section, cx)))
            }))
    }
}
