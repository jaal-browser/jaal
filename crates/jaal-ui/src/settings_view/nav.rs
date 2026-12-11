//! The Settings nav: one row per section, with Tools and Skills under AI.
use gpui::{Context, Div, SharedString, div, prelude::*, px, svg};

use super::{SettingsView, ai_pages::AiPage, trace};
use crate::{
    settings::Section,
    theme::{TypeScale, radius, size, space},
};

impl SettingsView {
    pub(super) fn nav(&self, searching: bool, narrow: bool, cx: &mut Context<Self>) -> Div {
        let ai_on = self.data.ai.settings.enabled;
        let mut nav = div()
            .flex()
            .gap(px(2.))
            .flex_none()
            .when(narrow, |region| region.flex_wrap())
            .when(!narrow, |region| region.flex_col().w(px(160.)));
        for section in Section::ALL {
            let current = !searching && self.section == section && self.pages.page.is_none();
            nav = nav.child(
                self.nav_item(section.label().into(), Some(section.icon()), current, false)
                    .children(trace(format!("section-{section:?}")))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_section(section, cx))),
            );
            if section == Section::Ai && ai_on {
                for page in [AiPage::Tools, AiPage::Skills] {
                    let current =
                        !searching && self.section == Section::Ai && self.pages.page == Some(page);
                    let needs_you = page == AiPage::Tools && self.data.ai.server_needs_you();
                    nav = nav.child(
                        self.nav_item(page.label().into(), None, current, true)
                            .when(needs_you, |item| {
                                item.child(
                                    div()
                                        .ml_auto()
                                        .size(px(7.))
                                        .rounded(px(3.5))
                                        .bg(self.data.theme.accent),
                                )
                            })
                            .children(trace(format!("ai-page-{page:?}")))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.open_ai_page(page, cx)),
                            ),
                    );
                }
            }
        }
        nav
    }

    fn nav_item(
        &self,
        label: SharedString,
        icon: Option<&'static str>,
        current: bool,
        sub: bool,
    ) -> gpui::Stateful<Div> {
        let theme = &self.data.theme;
        div()
            .id(label.clone())
            .relative()
            .tab_index(0)
            .when(self.keyboard, |button| {
                button.focus(|style| style.border_1().border_color(theme.accent))
            })
            .px(px(space::S2))
            // A page under AI lines its label up with the section labels.
            .when(sub, |item| item.pl(px(space::S2 + size::ICON + space::S2)))
            .h(px(if sub {
                size::CONTROL - 4.
            } else {
                size::CONTROL
            }))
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
            .children(icon.map(|icon| {
                svg()
                    .path(icon)
                    .size(px(size::ICON))
                    .text_color(if current { theme.ink_2 } else { theme.ink_3 })
            }))
            .child(label)
    }
}
