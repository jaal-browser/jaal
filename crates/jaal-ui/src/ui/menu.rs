//! Menus: the box, its items, and the keycap that hints a shortcut.

use gpui::{
    App, ClickEvent, Div, ElementId, IntoElement, ParentElement, RenderOnce, Rgba, SharedString,
    Styled, Window, div, prelude::*, px,
};

use super::{OnClick, icon};
use crate::theme::{Theme, TypeScale, radius, size, space};

/// A menu's box: the glass color, one hairline, the level-3 shadow. Its
/// items are [`MenuItem`]s.
pub fn menu(theme: &Theme) -> Div {
    div()
        .p(px(space::S1))
        .flex()
        .flex_col()
        .rounded(px(radius::LARGE))
        .bg(theme.menu)
        .border_1()
        .border_color(theme.glass_edge)
        .shadow(theme.glass_shadow.clone())
        .body()
        .text_color(theme.ink)
}

/// One choice in a [`menu`]: optional icon, label, and a quiet hint at the
/// right end (a shortcut, or when a snooze ends).
#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    label: SharedString,
    icon: Option<&'static str>,
    hint: Option<SharedString>,
    danger: bool,
    ink: Rgba,
    quiet: Rgba,
    danger_ink: Rgba,
    hover: Rgba,
    on_click: Option<OnClick>,
}

/// Menu items are a little shorter than buttons, as in the sidebar's menus.
pub const MENU_ITEM: f32 = 28.;

impl MenuItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, theme: &Theme) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            hint: None,
            danger: false,
            ink: theme.ink,
            quiet: theme.ink_3,
            danger_ink: theme.danger,
            hover: theme.fill,
            on_click: None,
        }
    }

    pub fn icon(mut self, path: &'static str) -> Self {
        self.icon = Some(path);
        self
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// For an action that destroys something, such as "Delete space".
    pub fn danger(mut self) -> Self {
        self.danger = true;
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

impl RenderOnce for MenuItem {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let hover = self.hover;
        let ink = if self.danger {
            self.danger_ink
        } else {
            self.ink
        };
        div()
            .id(self.id)
            .h(px(MENU_ITEM))
            .flex_none()
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .text_color(ink)
            .hover(|style| style.bg(hover))
            .children(self.icon.map(|path| icon(path, self.quiet)))
            .child(div().flex_1().min_w_0().truncate().child(self.label))
            .children(
                self.hint
                    .map(|hint| div().caption().text_color(self.quiet).child(hint)),
            )
            .when_some(self.on_click, |item, handler| item.on_click(handler))
    }
}

/// A key as a hint beside the action it runs: "Ctrl+H", "↵". Words in
/// `keys` are separate caps' labels joined the way the platform writes
/// them.
pub fn keycap(keys: &'static str, theme: &Theme) -> Div {
    div()
        .h(px(size::CHIP))
        .min_w(px(size::CHIP))
        .flex_none()
        .px(px(space::S1 + 2.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SMALL - 1.))
        .bg(theme.fill)
        .caption()
        .text_color(theme.ink_2)
        .child(crate::shortcut_label(keys).replace(' ', "+"))
}
