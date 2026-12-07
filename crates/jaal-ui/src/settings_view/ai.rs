//! Settings → AI: the master switch, one row per provider (T3 Code's
//! instances), the default and small-jobs models, and what is sent.
use std::sync::Arc;

use gpui::{
    AnyElement, Context, Corner, Image, SharedString, anchored, deferred, div, img, prelude::*, px,
    svg,
};

use super::{SettingsView, trace};
use crate::{
    ai::providers::{self, Instance, Status},
    icons,
    settings::{Row, Setting},
    space_icon::colored_svg,
    theme::{TypeScale, radius, size, space},
};

const PRIVACY_LINKS: [(&str, &str); 3] = [
    (
        "OpenAI privacy",
        "https://openai.com/policies/privacy-policy/",
    ),
    (
        "Anthropic privacy",
        "https://www.anthropic.com/legal/privacy",
    ),
    (
        "How jaal's AI works",
        "https://github.com/jaal-browser/jaal/blob/main/docs/ai.md",
    ),
];

/// Where to get a provider that isn't installed.
fn install_url(provider: &str) -> &'static str {
    match provider {
        "claude" => "https://code.claude.com/docs/en/setup",
        _ => "https://developers.openai.com/codex/cli",
    }
}

/// The provider's own mark, from T3 Code (third_party/t3code). Codex's is
/// one color, drawn for each theme; Claude's keeps its color in both.
fn logo(provider: &str, dark: bool, size: f32) -> AnyElement {
    let svg: &str = match (provider, dark) {
        ("claude", _) => include_str!("../ai/logos/claude.svg"),
        (_, true) => include_str!("../ai/logos/codex-dark.svg"),
        _ => include_str!("../ai/logos/codex-light.svg"),
    };
    let image: Arc<Image> = colored_svg(svg.to_owned());
    img(image).size(px(size)).flex_none().into_any_element()
}

impl SettingsView {
    /// The AI section's rows, or the ones a search matched.
    pub(super) fn ai_section(&self, rows: &[&Row], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ai = &self.data.ai;
        let shows = |id: Setting| rows.iter().any(|row| row.id == id);
        let mut out = Vec::new();
        if shows(Setting::AiEnabled) {
            out.push(self.ai_master(cx));
        }
        if !ai.settings.enabled {
            if rows.len() > 1 || shows(Setting::AiEnabled) {
                out.push(self.ai_off());
            }
            return out;
        }
        let providers: Vec<_> = [Setting::Codex, Setting::Claude]
            .into_iter()
            .filter(|id| shows(*id))
            .collect();
        if !providers.is_empty() {
            out.push(
                self.group(
                    "Providers",
                    ai.checking
                        .then_some("Checking…")
                        .or(ai.providers.is_none().then_some("Not checked yet")),
                ),
            );
            for id in providers {
                out.push(self.provider_row(id, cx));
            }
        }
        let models: Vec<_> = [Setting::DefaultModel, Setting::SpaceModel, Setting::SmallModel]
            .into_iter()
            .filter(|id| shows(*id))
            .collect();
        if !models.is_empty() {
            out.push(self.group("Models", None));
            for id in models {
                out.push(self.model_row(id, cx));
            }
        }
        if shows(Setting::AiData) {
            out.push(self.group("Privacy", None));
            out.push(self.data_row(cx));
        }
        out
    }

    fn group(&self, label: &'static str, note: Option<&'static str>) -> AnyElement {
        let theme = &self.data.theme;
        div()
            .pt(px(space::S6))
            .pb(px(space::S1))
            .flex()
            .items_center()
            .justify_between()
            .caption()
            .strong()
            .text_color(theme.ink_3)
            .child(label)
            .children(note.map(|note| div().regular().child(note)))
            .into_any_element()
    }

    /// A row on the Settings grid: a label with one line under it, and the
    /// controls on the right.
    fn ai_row(
        &self,
        id: Setting,
        leading: Option<AnyElement>,
        label: AnyElement,
        detail: AnyElement,
        controls: Vec<AnyElement>,
    ) -> AnyElement {
        let theme = &self.data.theme;
        div()
            .id(SharedString::from(format!("setting-{id:?}")))
            .min_h(px(space::S12 + space::S2))
            .py(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .border_b_1()
            .border_color(theme.line)
            .children(leading)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(label)
                    .child(detail),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .children(controls),
            )
            .into_any_element()
    }

    fn caption_text(&self, text: impl Into<SharedString>) -> AnyElement {
        div()
            .caption()
            .text_color(self.data.theme.ink_3)
            .truncate()
            .child(text.into())
            .into_any_element()
    }

    fn ai_master(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = self.data.ai.settings.enabled;
        self.ai_row(
            Setting::AiEnabled,
            None,
            div().body().child("Use AI").into_any_element(),
            self.caption_text("Ask and Clean up run on your own ChatGPT or Claude plan."),
            vec![
                self.switch(Setting::AiEnabled, on, true, cx)
                    .children(trace(format!("ai-master-{on}")))
                    .into_any_element(),
            ],
        )
    }

    fn ai_off(&self) -> AnyElement {
        let theme = &self.data.theme;
        div()
            .mt(px(space::S4))
            .p(px(space::S5))
            .rounded(px(radius::LARGE))
            .bg(theme.surface_2)
            .flex()
            .gap(px(space::S3))
            .child(
                svg()
                    .path(icons::SPARKLE)
                    .size(px(size::ICON))
                    .mt(px(2.))
                    .flex_none()
                    .text_color(theme.ink_3),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .child(div().body().strong().child("AI is off"))
                    .child(div().caption().text_color(theme.ink_2).child(
                        "jaal won't start its AI process. Ask and Clean up are hidden \
                                 until you turn AI back on. Your threads stay in the Library.",
                    )),
            )
            .children(trace("ai-off".into()))
            .into_any_element()
    }

    fn provider_row(&self, id: Setting, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let ai = &self.data.ai;
        let provider = id.provider().unwrap_or_default();
        let instance: Option<&Instance> = ai
            .providers
            .as_ref()
            .and_then(|list| list.instance(provider));
        let name = instance.map_or_else(
            || {
                if provider == "claude" {
                    "Claude Code".to_string()
                } else {
                    "Codex".to_string()
                }
            },
            |instance| instance.name.clone(),
        );
        let status = instance.map(|instance| instance.status);
        let enabled = ai.settings.is_enabled(provider);
        let signed_in = status == Some(Status::SignedIn);
        let is_default = signed_in && enabled && self.current_choice().provider == provider;
        let busy = ai
            .busy
            .as_ref()
            .filter(|(busy, _)| busy == provider)
            .map(|(_, message)| message.clone());
        let confirming = self.confirm == Some(id);
        let detail: SharedString = if let Some(message) = &busy {
            message.clone().into()
        } else if confirming {
            format!("Signs {name} out on this computer, in your terminal too.").into()
        } else {
            match (status, instance) {
                (Some(Status::SignedIn), Some(instance)) if !enabled => instance
                    .account
                    .as_ref()
                    .map_or("Off".into(), |account| format!("Off · {account}").into()),
                (Some(Status::SignedIn), Some(instance)) => instance
                    .account
                    .clone()
                    .unwrap_or_else(|| "Signed in".into())
                    .into(),
                (Some(Status::SignedOut), _) => if provider == "claude" {
                    "Signed out · Uses your Claude plan through Claude Code"
                } else {
                    "Signed out · Uses your ChatGPT plan through Codex"
                }
                .into(),
                (Some(Status::Missing), Some(instance)) => instance
                    .detail
                    .clone()
                    .unwrap_or_else(|| "Not installed".into())
                    .into(),
                (Some(Status::Error), Some(instance)) => instance
                    .detail
                    .clone()
                    .unwrap_or_else(|| "Couldn't check".into())
                    .into(),
                _ => "Checking…".into(),
            }
        };
        let danger = matches!(status, Some(Status::Error)) && busy.is_none() && !confirming;
        let mut controls = Vec::new();
        if busy.is_some() {
        } else if confirming {
            controls.push(self.button(
                format!("ai-cancel-{provider}"),
                "Cancel",
                Kind::Ghost,
                cx.listener(move |this, _, _, cx| {
                    this.confirm = None;
                    cx.notify();
                }),
            ));
            controls.push(self.button(
                format!("ai-signout-{provider}"),
                "Sign out",
                Kind::Danger,
                cx.listener(move |this, _, _, cx| {
                    this.confirm = None;
                    this.set(id, "sign-out".into(), cx);
                }),
            ));
        } else {
            match status {
                Some(Status::SignedIn) => {
                    if enabled && !is_default {
                        controls.push(self.button(
                            format!("ai-default-{provider}"),
                            "Make default",
                            Kind::Secondary,
                            cx.listener(move |this, _, _, cx| this.set(id, "default".into(), cx)),
                        ));
                    }
                    controls.push(self.button(
                        format!("ai-confirm-{provider}"),
                        "Sign out",
                        Kind::Ghost,
                        cx.listener(move |this, _, _, cx| {
                            this.confirm = Some(id);
                            cx.notify();
                        }),
                    ));
                }
                Some(Status::SignedOut | Status::Installed | Status::Error) => {
                    controls.push(self.button(
                        format!("ai-signin-{provider}"),
                        "Sign in",
                        Kind::Primary,
                        cx.listener(move |this, _, _, cx| this.set(id, "sign-in".into(), cx)),
                    ));
                }
                Some(Status::Missing) => {
                    let url = install_url(provider);
                    controls.push(self.button(
                        format!("ai-install-{provider}"),
                        "Get it",
                        Kind::Secondary,
                        cx.listener(move |this, _, _, cx| {
                            this.call(cx, move |shell, cx| shell.open_settings_link(url, cx))
                        }),
                    ));
                }
                None => {}
            }
            controls.push(
                self.switch(id, enabled, status.is_some(), cx)
                    .children(trace(format!("ai-enable-{provider}-{enabled}")))
                    .into_any_element(),
            );
        }
        let tile = div()
            .size(px(size::CONTROL))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::MEDIUM))
            .bg(theme.fill)
            .when(!enabled, |tile| tile.opacity(0.5))
            .child(logo(provider, theme.dark, 18.))
            .into_any_element();
        let state = match status {
            Some(Status::SignedIn) => "signedIn",
            Some(Status::SignedOut) => "signedOut",
            Some(Status::Missing) => "missing",
            Some(Status::Installed) => "installed",
            Some(Status::Error) => "error",
            None => "unknown",
        };
        let label = div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                div()
                    .body()
                    .when(!enabled, |label| label.text_color(theme.ink_3))
                    .child(name),
            )
            .when(is_default, |label| {
                label.child(
                    div()
                        .h(px(size::CHIP))
                        .px(px(6.))
                        .flex()
                        .items_center()
                        .rounded(px(radius::SMALL))
                        .bg(theme.selected)
                        .caption()
                        .text_color(theme.ink_2)
                        .child("Default"),
                )
            })
            .children(trace(format!(
                "ai-provider-{provider}-{state}-{}",
                if is_default { "default" } else { "other" }
            )))
            .into_any_element();
        let detail = div()
            .caption()
            .truncate()
            .text_color(if danger { theme.danger } else { theme.ink_3 })
            .child(detail)
            .into_any_element();
        self.ai_row(id, Some(tile), label, detail, controls)
    }

    fn current_choice(&self) -> providers::Choice {
        providers::choice(&self.data.ai.settings, self.data.ai.providers.as_ref(), None)
    }

    fn model_row(&self, id: Setting, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let ai = &self.data.ai;
        let small = id == Setting::SmallModel;
        let choice = match id {
            Setting::SmallModel => providers::small_choice(&ai.settings, ai.providers.as_ref()),
            Setting::SpaceModel => providers::choice(
                &ai.settings,
                ai.providers.as_ref(),
                ai.space_model.as_ref(),
            ),
            _ => self.current_choice(),
        };
        // A space without its own model says so instead of naming the default.
        let follows_default = id == Setting::SpaceModel && ai.space_model.is_none();
        let usable: Vec<&Instance> = ai
            .providers
            .as_ref()
            .map(|list| list.usable(&ai.settings).collect())
            .unwrap_or_default();
        let model_name = usable
            .iter()
            .find(|instance| instance.id == choice.provider)
            .and_then(|instance| {
                instance
                    .models
                    .iter()
                    .find(|model| model.id == choice.model)
            })
            .map(|model| model.name.clone());
        let (label, detail): (SharedString, &str) = match id {
            Setting::SmallModel => (
                "Model for small jobs".into(),
                "Thread titles and tab Clean up. A fast model keeps them quick.",
            ),
            Setting::SpaceModel => (
                format!("Model for {}", ai.space).into(),
                "Threads in this space use it, such as a work account in Work.",
            ),
            _ => (
                "Default model".into(),
                "New threads start on this. You can switch for one thread as you ask.",
            ),
        };
        let open = self.model_menu == Some(id);
        let picker = if usable.is_empty() {
            self.caption_text("Sign in to a provider first")
        } else {
            let button = div()
                .id(SharedString::from(format!("ai-model-{id:?}")))
                .tab_index(0)
                .when(self.keyboard, |button| {
                    button.focus(|style| style.border_1().border_color(theme.accent))
                })
                .h(px(size::CONTROL))
                .pl(px(space::S2))
                .pr(px(space::S2))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .rounded(px(radius::MEDIUM))
                .bg(if open { theme.fill_press } else { theme.fill })
                .hover(|style| style.bg(theme.fill_hover))
                .cursor_pointer()
                .body()
                .when(!follows_default, |button| {
                    button.child(logo(&choice.provider, theme.dark, 14.))
                })
                .child(div().max_w(px(180.)).truncate().child(if follows_default {
                    "Same as default".into()
                } else {
                    model_name.unwrap_or_else(|| "Provider default".into())
                }))
                .child(
                    svg()
                        .path(icons::CHEVRON_DOWN)
                        .size(px(12.))
                        .text_color(theme.ink_3),
                )
                .children(trace(format!("select-{id:?}")))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model_menu = (!open).then_some(id);
                    this.confirm = None;
                    cx.notify();
                }));
            div()
                .flex()
                .flex_col()
                .items_end()
                .child(button)
                .when(open, |anchor| {
                    anchor.child(
                        deferred(
                            anchored()
                                .anchor(Corner::TopRight)
                                .snap_to_window_with_margin(px(space::S2))
                                                .child(self.model_menu(
                                    id,
                                    &usable,
                                    (!follows_default).then_some(&choice),
                                    cx,
                                )),
                        )
                        .with_priority(1),
                    )
                })
                .into_any_element()
        };
        self.ai_row(
            id,
            None,
            div().body().child(label).into_any_element(),
            self.caption_text(detail),
            vec![picker],
        )
    }

    fn model_menu(
        &self,
        id: Setting,
        usable: &[&Instance],
        choice: Option<&providers::Choice>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.data.theme;
        let small = id == Setting::SmallModel;
        let same = (id == Setting::SpaceModel).then(|| {
            let current = choice.is_none();
            div()
                .id("same-as-default")
                .h(px(size::CONTROL))
                .px(px(space::S2))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .rounded(px(radius::MEDIUM))
                .cursor_pointer()
                .body()
                .when(current, |item| item.bg(theme.selected))
                .hover(|style| style.bg(theme.fill_hover))
                .child(div().flex_1().child("Same as default"))
                .child(div().size(px(size::ICON)).flex_none().when(current, |slot| {
                    slot.child(
                        svg()
                            .path(icons::CHECK)
                            .size(px(size::ICON))
                            .text_color(theme.accent_ink),
                    )
                }))
                .children(trace(format!("option-{id:?}-default")))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model_menu = None;
                    this.set(id, String::new(), cx);
                }))
        });
        div()
            .id("ai-model-menu")
            .occlude()
            .mt(px(space::S1))
            .w(px(272.))
            .p(px(space::S1))
            .flex()
            .flex_col()
            .rounded(px(radius::LARGE))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.glass_edge)
            .shadow(theme.glass_shadow.clone())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.model_menu = None;
                cx.notify();
            }))
            .children(same)
            .children(usable.iter().map(|instance| {
                let provider = instance.id.clone();
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(space::S2))
                            .pt(px(space::S2))
                            .pb(px(space::S1))
                            .flex()
                            .items_center()
                            .gap(px(space::S2))
                            .caption()
                            .strong()
                            .text_color(theme.ink_3)
                            .child(logo(&provider, theme.dark, 12.))
                            .child(instance.name.clone()),
                    )
                    .children(instance.models.iter().map(|model| {
                        let current = choice.is_some_and(|choice| {
                            choice.provider == provider && choice.model == model.id
                        });
                        let value = format!("{provider}\t{}", model.id);
                        let note = if small && model.small {
                            Some("Fast")
                        } else if !small && model.default {
                            Some("Recommended")
                        } else {
                            None
                        };
                        div()
                            .id(SharedString::from(format!("{provider}-{}", model.id)))
                            .h(px(size::CONTROL))
                            .px(px(space::S2))
                            .flex()
                            .items_center()
                            .gap(px(space::S2))
                            .rounded(px(radius::MEDIUM))
                            .cursor_pointer()
                            .body()
                            .when(current, |item| item.bg(theme.selected))
                            .hover(|style| style.bg(theme.fill_hover))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(model.name.clone()),
                            )
                            .children(
                                note.map(|note| {
                                    div().caption().text_color(theme.ink_3).child(note)
                                }),
                            )
                            .child(
                                div()
                                    .size(px(size::ICON))
                                    .flex_none()
                                    .when(current, |slot| {
                                        slot.child(
                                            svg()
                                                .path(icons::CHECK)
                                                .size(px(size::ICON))
                                                .text_color(theme.accent_ink),
                                        )
                                    }),
                            )
                            .children(trace(format!("option-{id:?}-{provider}-{}", model.id)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.model_menu = None;
                                this.set(id, value.clone(), cx);
                            }))
                    }))
            }))
            .into_any_element()
    }

    fn data_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        div()
            .id("setting-AiData")
            .py(px(space::S3))
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .child(div().body().child("What jaal sends"))
            .child(div().caption().text_color(theme.ink_2).child(
                "Your message and any tab you attach go to the provider you pick, under \
                     your own account. jaal never sees your password or token, and keeps \
                     threads on this computer.",
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(space::S4))
                    .children(PRIVACY_LINKS.map(|(label, url)| {
                        div()
                            .id(label)
                            .tab_index(0)
                            .caption()
                            .text_color(theme.ink_2)
                            .cursor_pointer()
                            .hover(|style| style.text_color(theme.accent_ink))
                            .child(format!("{label} ›"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.call(cx, move |shell, cx| shell.open_settings_link(url, cx));
                            }))
                    })),
            )
            .into_any_element()
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

impl SettingsView {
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
            Kind::Secondary => (Some(theme.fill), theme.ink, theme.fill_hover),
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
}
