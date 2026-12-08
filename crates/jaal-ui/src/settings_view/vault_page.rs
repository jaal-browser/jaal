//! Settings › Passwords › Agent access and Agent activity inside the view.

use gpui::{AnyElement, App, Context, IntoElement, ParentElement, point, px};

use super::{SettingsView, trace};
use crate::settings::Section;
use crate::settings_vault::VaultPage;

impl SettingsView {
    pub(crate) fn open_vault(&mut self, page: VaultPage, cx: &mut Context<Self>) {
        self.section = Section::Passwords;
        self.vault_page = Some(page);
        self.choosing = None;
        self.editing = None;
        self.search.update(cx, |input, cx| input.set_text("", cx));
        self.scroll.set_offset(point(px(0.), px(0.)));
        crate::log(&format!("ui: settings vault {page:?}"));
        cx.notify();
    }

    pub(super) fn render_vault(
        &self,
        page: VaultPage,
        window_width: f32,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The page column is the window less the nav and padding: about
        // 370 px beside the nav, 70 px under it.
        let column = window_width - if narrow { 70. } else { 370. };
        let stack_rules = column < crate::settings_vault::RULES_ON_ONE_LINE;
        let view = cx.entity().downgrade();
        let back = std::rc::Rc::new(move |cx: &mut App| {
            let _ = view.update(cx, |this, cx| {
                this.vault_page = None;
                cx.notify();
            });
        });
        let actions = crate::settings_vault::Actions::new(self.shell.clone(), back);
        crate::settings_vault::page(
            page,
            &self.data.vault,
            &self.data.theme,
            &actions,
            stack_rules,
        )
        .children(trace(format!("vault-{page:?}")))
        .into_any_element()
    }
}
