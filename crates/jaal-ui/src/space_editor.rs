//! The box that makes or edits a space (docs/design/jaal.html, the "new
//! space" view): a name, one of 12 icons and one of 8 colors. "The window
//! previews the icon and the color as you pick them": the shell makes the
//! space as soon as the box opens and applies every change at once, and
//! Cancel takes the new space away again.
//!
//! Like the menus, it is drawn inside the sidebar's window, above the space
//! switcher (menu.rs says why), so it is the sidebar's width less a margin
//! rather than the design's 272 DIPs.

use crate::icons;
use crate::shell::Shell;
use crate::sidebar::{SPACE_HUES, SPACE_ICONS, Space};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{SIDEBAR_WIDTH, Theme, oklch};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, FontWeight, KeyBinding, Subscription, WeakEntity,
    Window, actions, div, prelude::*, px, svg,
};

/// The sidebar's width less 8 DIPs on each side.
pub const WIDTH: f32 = SIDEBAR_WIDTH as f32 - 16.;
const RADIUS: f32 = 14.;
const PADDING: f32 = 12.;
const TITLE_HEIGHT: f32 = 27.;
const LABEL_HEIGHT: f32 = 21.;
/// The gap above every label but the first.
const LABEL_GAP: f32 = 12.;
const FIELD_HEIGHT: f32 = 30.;
const ICON_HEIGHT: f32 = 28.;
const ICON_GAP: f32 = 4.;
const HUE_SIZE: f32 = 20.;
const HUES_HEIGHT: f32 = 26.;
const FOOTER_HEIGHT: f32 = 40.;

/// The box's height.
pub const HEIGHT: f32 = 2. * PADDING
    + TITLE_HEIGHT
    + LABEL_HEIGHT
    + FIELD_HEIGHT
    + 2. * (LABEL_GAP + LABEL_HEIGHT)
    + 2. * ICON_HEIGHT
    + ICON_GAP
    + HUES_HEIGHT
    + FOOTER_HEIGHT;

actions!(space_editor, [Dismiss]);

const CONTEXT: &str = "SpaceEditor";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Dismiss, Some(CONTEXT))]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The space was made when the box opened; Cancel removes it.
    New,
    Edit,
}

pub struct SpaceEditor {
    shell: WeakEntity<Shell>,
    space: Space,
    mode: Mode,
    name: Entity<TextInput>,
    theme: Theme,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl SpaceEditor {
    /// A new editor for `space`, with the keyboard in its name.
    pub fn new(
        shell: WeakEntity<Shell>,
        space: Space,
        mode: Mode,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| {
            let mut input = TextInput::new(
                "Name",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            );
            input.set_text(space.name.clone(), cx);
            input.select_all_text(cx);
            input
        });
        window.focus(&name.focus_handle(cx));
        let subscriptions = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut Self, _, event, _, cx| match event {
                TextInputEvent::Changed(text) => {
                    let text = text.trim().to_string();
                    if !text.is_empty() {
                        this.edit(cx, |space| space.name = text);
                    }
                }
                TextInputEvent::Submit(_) => this.finish(false, cx),
                TextInputEvent::Cancel => this.finish(this.mode == Mode::New, cx),
            },
        )];
        SpaceEditor {
            shell,
            space,
            mode,
            name,
            theme,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Changes the space here and in the sidebar at once.
    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Space)) {
        change(&mut self.space);
        let space = self.space.clone();
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.update_space(space, cx));
        // The box follows the space's colors, as the window does.
        self.theme = Theme::new(self.space.hue, self.space.accent_hue, self.theme.dark);
        cx.notify();
    }

    /// Closes the editor. `cancel` takes a new space away again.
    fn finish(&mut self, cancel: bool, cx: &mut Context<Self>) {
        let id = self.space.id;
        let remove = cancel && self.mode == Mode::New;
        let _ = self.shell.update(cx, |shell, cx| {
            shell.close_space_editor(cx);
            if remove {
                shell.delete_space(id, cx);
            }
        });
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        let id = self.space.id;
        let _ = self.shell.update(cx, |shell, cx| {
            shell.close_space_editor(cx);
            shell.delete_space(id, cx);
        });
    }
}

impl Focusable for SpaceEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn label(text: &'static str, top_gap: bool, theme: &Theme) -> impl IntoElement {
    div()
        .when(top_gap, |label| label.mt(px(LABEL_GAP)))
        .h(px(LABEL_HEIGHT))
        .flex_none()
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.ink_2)
        .child(text)
}

impl Render for SpaceEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let icon_rows: Vec<_> = SPACE_ICONS
            .chunks(6)
            .enumerate()
            .map(|(row, names)| {
                div()
                    .when(row > 0, |line| line.mt(px(ICON_GAP)))
                    .h(px(ICON_HEIGHT))
                    .flex_none()
                    .flex()
                    .gap(px(ICON_GAP))
                    .children(names.iter().map(|name| {
                        let on = self.space.icon == *name;
                        let name = (*name).to_string();
                        div()
                            .id(gpui::SharedString::from(format!("space-icon-{name}")))
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(7.))
                            .when(on, |button| button.bg(theme.accent_fill))
                            .when(!on, |button| button.hover(|style| style.bg(theme.fill)))
                            .child(
                                svg()
                                    .path(icons::space_icon(&name))
                                    .size(px(16.))
                                    .text_color(if on { theme.accent_ink } else { theme.ink_2 }),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let name = name.clone();
                                this.edit(cx, |space| space.icon = name);
                            }))
                    }))
            })
            .collect();
        let hues = SPACE_HUES
            .iter()
            .enumerate()
            .map(|(index, &(hue, accent_hue))| {
                let on = self.space.accent_hue == accent_hue && self.space.hue == hue;
                let swatch = oklch(0.64, 0.15, accent_hue, 1.);
                div()
                    .id(("space-hue", index))
                    .size(px(HUE_SIZE))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .when(on, |ring| ring.border_2().border_color(swatch))
                    .child(
                        div()
                            .size(px(if on { 12. } else { HUE_SIZE - 4. }))
                            .rounded_full()
                            .bg(swatch),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |space| {
                            space.hue = hue;
                            space.accent_hue = accent_hue;
                        });
                    }))
            });
        let button = |id: &'static str, text: &'static str| {
            div()
                .id(id)
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(7.))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .child(text)
        };
        let (title, primary) = match self.mode {
            Mode::New => ("New space", "Create space"),
            Mode::Edit => ("Edit space", "Done"),
        };

        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(
                cx.listener(|this, _: &Dismiss, _, cx| this.finish(this.mode == Mode::New, cx)),
            )
            // A click elsewhere keeps what was picked.
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.finish(false, cx)))
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .flex()
            .flex_col()
            .p(px(PADDING))
            .rounded(px(RADIUS))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.glass_edge)
            .shadow(theme.glass_shadow.clone())
            .font_family(crate::theme::FONT)
            .text_size(px(13.))
            .line_height(px(17.))
            .text_color(theme.ink)
            .child(
                div()
                    .h(px(TITLE_HEIGHT))
                    .flex_none()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(label("Name", false, &theme))
            .child(
                div()
                    .h(px(FIELD_HEIGHT))
                    .flex_none()
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .bg(theme.raised)
                    .border_2()
                    .border_color(theme.accent)
                    .child(self.name.clone()),
            )
            .child(label("Icon", true, &theme))
            .children(icon_rows)
            .child(label("Color", true, &theme))
            .child(
                div()
                    .h(px(HUES_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .children(hues),
            )
            .child(
                div()
                    .mt(px(12.))
                    .h(px(28.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .when(self.mode == Mode::Edit, |footer| {
                        footer.child(
                            button("space-delete", "Delete")
                                .text_color(theme.danger)
                                .hover(|style| style.bg(theme.fill))
                                .on_click(cx.listener(|this, _, _, cx| this.delete(cx))),
                        )
                    })
                    .child(div().flex_1())
                    .when(self.mode == Mode::New, |footer| {
                        footer.child(
                            button("space-cancel", "Cancel")
                                .bg(theme.fill)
                                .hover(|style| style.bg(theme.line))
                                .on_click(cx.listener(|this, _, _, cx| this.finish(true, cx))),
                        )
                    })
                    .child(
                        button("space-done", primary)
                            .bg(theme.accent)
                            .text_color(theme.on_accent)
                            .on_click(cx.listener(|this, _, _, cx| this.finish(false, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_colors_and_six_icons_a_row_fit_the_sidebar() {
        let inner = WIDTH - 2. * PADDING;
        assert!(SPACE_HUES.len() as f32 * HUE_SIZE <= inner);
        assert!(6. * 24. + 5. * ICON_GAP <= inner);
        assert_eq!(
            HEIGHT,
            24. + 27. + 21. + 30. + 2. * (12. + 21.) + 2. * 28. + 4. + 26. + 40.
        );
    }
}
