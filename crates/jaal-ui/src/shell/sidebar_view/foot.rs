//! The foot of the sidebar: the Library's button, the space switcher and
//! the + that makes a space.

use super::*;

/// A space's icon in the switcher: a size up from a row's.
const SPACE_ICON: f32 = 18.;

impl Shell {
    /// The space switcher and the + that makes a space.
    pub(in crate::shell) fn render_foot(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let target = self.drop_target();
        let spaces: Vec<AnyElement> = self
            .layout
            .spaces
            .iter()
            .map(|space| {
                let id = space.id;
                let on = id == self.layout.active_space;
                // Rows held over another space's button go to that space.
                let drop = target == Some(Target::Space(id));
                div()
                    .id(("space", id as usize))
                    .relative()
                    .w(px(28.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(radius::SMALL))
                    .when(on && !drop, |button| {
                        button.bg(theme.raised).shadow(theme.raised_shadow.clone())
                    })
                    .when(drop, |button| button.bg(theme.accent_fill))
                    .when(!on && !drop, |button| {
                        button
                            .hover(|style| style.bg(theme.fill_hover))
                            .active(|style| style.bg(theme.fill_press))
                    })
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_active_space(id, true, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            let entries = this.space_menu(id);
                            this.open_menu(entries, event, window, cx)
                        }),
                    )
                    .child(crate::space_icon::render(
                        &space.icon,
                        space.look.accent_hue(),
                        SPACE_ICON,
                        if on || drop {
                            theme.accent_ink
                        } else {
                            theme.ink_3
                        },
                    ))
                    // A tab came back from Later in this space.
                    .when(
                        !on && self
                            .woke
                            .iter()
                            .any(|tab| self.places.get(tab) == Some(&Place::Today(id))),
                        |button| {
                            button.child(
                                div()
                                    .absolute()
                                    .top(px(2.))
                                    .right(px(3.))
                                    .size(px(6.))
                                    .rounded_full()
                                    .bg(theme.accent),
                            )
                        },
                    )
                    .child(self.measure(Mark::Space(id)))
                    .into_any_element()
            })
            .collect();
        div()
            .h(px(42.))
            .flex_none()
            .px(px(6.))
            .flex()
            .items_center()
            .text_color(theme.ink_2)
            .child(self.render_library_button(cx))
            .child(self.window_grab("foot-gap-left", cx))
            .child(div().flex().items_center().gap(px(2.)).children(spaces))
            .child(self.window_grab("foot-gap-right", cx))
            .child(
                div()
                    .id("new-space")
                    .relative()
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(radius::SMALL))
                    .hover(|style| style.bg(theme.fill_hover))
                    .active(|style| style.bg(theme.fill_press))
                    .on_click(cx.listener(|this, _, window, cx| this.new_space(window, cx)))
                    .child(
                        svg()
                            .path(icons::PLUS)
                            .size(px(size::ICON))
                            .text_color(theme.ink_3),
                    ),
            )
    }
}
