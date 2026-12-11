//! Settings › AI › Models: the default model and its reasoning, picked
//! with the thread page's picker, and whether a pick in a thread replaces
//! them.

use gpui::{
    AnyElement, Context, Corner, FocusHandle, Window, anchored, deferred, div, prelude::*, px, svg,
};

use super::super::{SettingsView, trace};
use crate::{
    ai::{
        model_menu::logo,
        picker::{Input, ModelPick, Outcome, Panel, Picker},
        providers::Instance,
    },
    icons,
    settings::Setting,
    theme::{TypeScale, radius, size, space},
};

/// The open model menu in the AI section.
pub(in crate::settings_view) enum ModelMenu {
    /// The small-jobs model's list.
    Small,
    /// Picker B for the default model, with the pick as it changes.
    Default {
        picker: Picker,
        pick: ModelPick,
        focus: FocusHandle,
    },
}

impl SettingsView {
    fn usable_instances(&self) -> Vec<Instance> {
        let ai = &self.data.ai;
        ai.providers
            .as_ref()
            .map(|list| list.usable(&ai.settings).cloned().collect())
            .unwrap_or_default()
    }

    fn default_pick(&self) -> ModelPick {
        let effort = &self.data.ai.settings.effort;
        ModelPick {
            choice: self.current_choice(),
            effort: (!effort.is_empty()).then(|| effort.clone()),
            fast: false,
        }
    }

    pub(super) fn default_model_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let instances = self.usable_instances();
        let open = matches!(self.model_menu, Some(ModelMenu::Default { .. }));
        let detail = if self.data.ai.settings.use_last_pick {
            "New threads start on it, and a pick in a thread replaces it. A space can pick its own."
        } else {
            "New threads start on it. A space can pick its own in its editor."
        };
        let control = if instances.is_empty() {
            self.caption_text("Sign in to an account first")
        } else {
            let (name, effort) = self.default_pick().label(&instances);
            let button = div()
                .id("ai-model-DefaultModel")
                .tab_index(0)
                .when(self.keyboard, |button| {
                    button.focus(|style| style.border_1().border_color(theme.accent))
                })
                .h(px(size::CONTROL))
                .px(px(space::S2))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .rounded(px(radius::MEDIUM))
                .bg(if open { theme.fill_press } else { theme.fill })
                .hover(|style| style.bg(theme.fill_hover))
                .cursor_pointer()
                .body()
                .child(logo(
                    &self.current_choice().provider,
                    theme.dark,
                    size::ICON - 2.,
                ))
                .child(div().max_w(px(180.)).truncate().child(name))
                .children(effort.map(|effort| {
                    div()
                        .text_color(theme.ink_3)
                        .child(format!("\u{b7} {effort}"))
                }))
                .child(
                    svg()
                        .path(icons::CHEVRON_DOWN)
                        .size(px(size::ICON - 4.))
                        .text_color(theme.ink_3),
                )
                .children(trace("select-DefaultModel".into()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.toggle_default_picker(open, window, cx);
                }));
            let panel = match &self.model_menu {
                Some(ModelMenu::Default {
                    picker,
                    pick,
                    focus,
                }) => Some(
                    Panel {
                        picker,
                        pick,
                        instances: &instances,
                        theme,
                        focus,
                        handler: Self::default_model_input,
                        trace: |target| trace(target).map(IntoElement::into_any_element),
                        footer: None,
                    }
                    .render(cx),
                ),
                _ => None,
            };
            div()
                .flex()
                .flex_col()
                .items_end()
                .child(button)
                .children(panel.map(|panel| {
                    deferred(
                        anchored()
                            .anchor(Corner::TopRight)
                            .snap_to_window_with_margin(px(space::S2))
                            .child(
                                div()
                                    .mt(px(space::S1))
                                    .occlude()
                                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                        this.model_menu = None;
                                        cx.notify();
                                    }))
                                    .child(panel),
                            ),
                    )
                    .with_priority(1)
                }))
                .into_any_element()
        };
        self.ai_row(
            Setting::DefaultModel,
            None,
            div().body().child("Default model").into_any_element(),
            self.caption_text(detail),
            vec![control],
        )
    }

    fn toggle_default_picker(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm = None;
        self.model_menu = if open {
            None
        } else {
            let instances = self.usable_instances();
            let pick = self.default_pick();
            let focus = cx.focus_handle();
            window.focus(&focus);
            Some(ModelMenu::Default {
                picker: Picker::open(&instances, &pick),
                pick,
                focus,
            })
        };
        cx.notify();
    }

    /// Each change saves at once, as the other Settings rows do.
    fn default_model_input(&mut self, input: Input, window: &mut Window, cx: &mut Context<Self>) {
        let instances = self.usable_instances();
        let Some(ModelMenu::Default {
            picker,
            pick,
            focus,
        }) = &mut self.model_menu
        else {
            return;
        };
        let before = pick.clone();
        let outcome = picker.input(input, &instances, pick);
        let changed = (*pick != before).then(|| pick.clone());
        if matches!(outcome, Outcome::Close) {
            self.model_menu = None;
        } else {
            window.focus(focus);
        }
        if let Some(pick) = changed {
            let value = format!(
                "{}\t{}\t{}",
                pick.choice.provider,
                pick.choice.model,
                pick.effort.unwrap_or_default()
            );
            self.set(Setting::DefaultModel, value, cx);
        }
        cx.notify();
    }

    pub(super) fn last_pick_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = self.data.ai.settings.use_last_pick;
        self.ai_row(
            Setting::AiLastPick,
            None,
            div()
                .body()
                .child("Use the last model and reasoning I picked")
                .into_any_element(),
            self.caption_text(
                "A pick in a thread's model chip becomes the default for the next one.",
            ),
            vec![
                self.switch(Setting::AiLastPick, on, true, cx)
                    .children(trace(format!("ai-last-pick-{on}")))
                    .into_any_element(),
            ],
        )
    }
}
