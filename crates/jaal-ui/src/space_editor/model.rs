//! The space editor's Model row and the list it opens beside the editor.
//! With AI threads on, it picks the space's own model, so a Work space can
//! use a work account (docs/ai.md, section 1).
use std::rc::Rc;

use gpui::{AnyElement, Context, Pixels, canvas, div, prelude::*, px, svg};

use super::{PICKER_WIDTH, RADIUS, SpaceEditor};
use crate::ai::model_menu::{Menu, logo, model_name};
use crate::ai::providers::{self, Choice, Instance, ProviderList};
use crate::icons;
use crate::settings::{AiSettings, ModelRef};
use crate::theme::{TypeScale, radius, space};

/// What opens beside the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Icons,
    Model,
}

/// What the Model row needs: the app's AI choices, the checked accounts and
/// this space's own model. None while AI threads are off: the row is gone.
#[derive(Clone)]
pub struct SpaceAi {
    pub(crate) settings: AiSettings,
    pub(crate) providers: Option<ProviderList>,
    pub(crate) model: Option<ModelRef>,
}

/// Logs where a control is drawn, for the browser checks (JAAL_UI_LOG).
fn trace(target: String) -> Option<AnyElement> {
    std::env::var_os("JAAL_UI_LOG")?;
    Some(
        canvas(
            move |bounds, window, _| {
                let pixel = |px| (f32::from(px) * window.scale_factor()).round() as i32;
                crate::log(&format!(
                    "ui: space editor target {target} {} {} {} {}",
                    pixel(bounds.left()),
                    pixel(bounds.top()),
                    pixel(bounds.right()),
                    pixel(bounds.bottom()),
                ));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .size_full()
        .into_any_element(),
    )
}

impl SpaceEditor {
    /// Adds the Model row. Without it the editor has no AI in it.
    pub fn with_ai(mut self, ai: Option<SpaceAi>) -> Self {
        self.ai = ai;
        self
    }

    /// Opens `side` beside the editor, or closes it when it is open.
    pub(super) fn toggle_side(&mut self, side: Side, cx: &mut Context<Self>) {
        self.side = (self.side != Some(side)).then_some(side);
        let open = self.side.is_some();
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.space_editor_resized(open, cx));
        cx.notify();
    }

    fn pick_model(&mut self, model: Option<ModelRef>, cx: &mut Context<Self>) {
        let id = self.space.id;
        if let Some(ai) = &mut self.ai {
            ai.model = model.clone();
        }
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.set_space_model(id, model, cx));
        self.toggle_side(Side::Model, cx);
    }
}

impl SpaceEditor {
    /// The accounts a space can pick from: signed in and turned on.
    fn usable(&self) -> Vec<&Instance> {
        self.ai
            .as_ref()
            .and_then(|ai| Some(ai.providers.as_ref()?.usable(&ai.settings).collect()))
            .unwrap_or_default()
    }

    /// "Model" and the space's pick, or "Default". Gone while AI threads are
    /// off or no account is signed in, so the editor closes up.
    pub(super) fn render_model_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ai = self.ai.as_ref()?;
        let usable = self.usable();
        if usable.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let open = self.side == Some(Side::Model);
        let own = ai
            .model
            .as_ref()
            .map(|model| providers::choice(&ai.settings, ai.providers.as_ref(), Some(model)));
        let name = own.as_ref().map_or_else(
            || "Default".to_string(),
            |choice| model_name(&usable, choice),
        );
        Some(
            div()
                .mt(px(space::S3))
                .pt(px(space::S2))
                .border_t_1()
                .border_color(theme.line)
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .flex_1()
                        .px(px(2.))
                        .caption()
                        .text_color(theme.ink_3)
                        .child("Model"),
                )
                .child(
                    div()
                        .id("space-model")
                        .h(px(crate::theme::size::CONTROL - 4.))
                        .px(px(space::S2))
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .rounded(px(radius::MEDIUM))
                        .bg(if open { theme.fill_press } else { theme.fill })
                        .hover(|style| style.bg(theme.fill_press))
                        .cursor_pointer()
                        .caption()
                        .text_color(theme.ink)
                        .children(
                            own.as_ref()
                                .map(|choice| logo(&choice.provider, theme.dark, 12.)),
                        )
                        .child(div().max_w(px(150.)).truncate().child(name))
                        .child(
                            svg()
                                .path(icons::CHEVRON_DOWN)
                                .size(px(12.))
                                .text_color(theme.ink_3),
                        )
                        .children(trace(format!(
                            "space-model-{}",
                            ai.model.as_ref().map_or("default".into(), |model| format!(
                                "{}-{}",
                                model.provider, model.model
                            ))
                        )))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_side(Side::Model, cx))),
                )
                .into_any_element(),
        )
    }

    /// The model list beside the editor, where the icon picker opens, while
    /// the Model row has it open.
    pub(super) fn render_models(
        &self,
        max_height: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.side != Some(Side::Model) {
            return None;
        }
        let ai = self.ai.as_ref()?;
        let theme = &self.theme;
        let usable = self.usable();
        let current: Option<Choice> = ai.model.as_ref().map(|model| Choice {
            provider: model.provider.clone(),
            model: model.model.clone(),
        });
        let editor = cx.entity().downgrade();
        let rows = Menu {
            theme,
            usable: &usable,
            current: current.as_ref(),
            small: false,
            follow_default: true,
            prefix: "space-model-option",
            trace,
        }
        .rows(Rc::new(move |pick, _, cx| {
            let model = pick.map(|choice| ModelRef {
                provider: choice.provider,
                model: choice.model,
            });
            let _ = editor.update(cx, |this, cx| this.pick_model(model, cx));
        }));
        Some(
            div()
                .id("model-picker")
                .occlude()
                .w(px(PICKER_WIDTH))
                .max_h(max_height)
                .overflow_y_scroll()
                .p(px(space::S1))
                .flex()
                .flex_col()
                .rounded(px(RADIUS))
                .relative()
                .child(crate::overlay::body("model-picker", RADIUS, 0.))
                .bg(theme.menu)
                .border_1()
                .border_color(theme.glass_edge)
                .shadow(theme.glass_shadow.clone())
                .child(
                    div()
                        .px(px(space::S2))
                        .pt(px(space::S2))
                        .pb(px(space::S1))
                        .caption()
                        .text_color(theme.ink_2)
                        .child(format!("Threads in {} use", self.space.name)),
                )
                .children(rows)
                .into_any_element(),
        )
    }
}
