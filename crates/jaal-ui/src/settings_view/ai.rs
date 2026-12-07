//! Settings › AI: the main switch, one row per account (T3 Code's
//! instances), the default and small-jobs models, a switch per feature,
//! tools, connected agents, the sites agents never get, and what is sent.
use std::rc::Rc;

use gpui::{
    AnyElement, Context, Corner, SharedString, anchored, deferred, div, prelude::*, px, svg,
};

use super::{SettingsView, trace};
use crate::{
    ai::{
        model_menu::{Menu, logo},
        providers::{self, Instance, Status},
    },
    icons,
    settings::{Row, Setting},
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

impl SettingsView {
    /// The AI section's rows, or the ones a search matched, in the order of
    /// docs/ai.md: accounts, the two models, a switch per feature, tools,
    /// connected agents and the sites agents never get.
    pub(super) fn ai_section(&self, rows: &[&Row], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ai = &self.data.ai;
        let shows = |id: Setting| rows.iter().any(|row| row.id == id);
        let pick = |ids: &[Setting]| -> Vec<Setting> {
            ids.iter().copied().filter(|id| shows(*id)).collect()
        };
        let mut out = Vec::new();
        if shows(Setting::AiEnabled) {
            out.push(self.ai_master(cx));
        }
        let on = ai.settings.enabled;
        if !on && (rows.len() > 1 || shows(Setting::AiEnabled)) {
            out.push(self.ai_off());
        }
        // With AI off, Settings still lists the accounts: connecting one
        // turns AI on (docs/ai.md, section 9).
        let accounts = pick(&[Setting::Codex, Setting::Claude]);
        if !accounts.is_empty() {
            let note = match (on && ai.checking, &ai.providers) {
                (true, _) => Some("Checking…"),
                (false, None) => Some("Not checked yet"),
                _ => None,
            };
            out.push(self.group("Accounts", note));
            for id in accounts {
                out.push(self.provider_row(id, cx));
            }
        }
        if !on {
            return out;
        }
        let models = pick(&[Setting::DefaultModel, Setting::SmallModel]);
        if !models.is_empty() {
            out.push(self.group("Models", None));
            for id in models {
                out.push(self.model_row(id, cx));
            }
        }
        let features = pick(&[
            Setting::AiThreads,
            Setting::AiBrowser,
            Setting::AiCleanup,
            Setting::Rewind,
            Setting::AiOtherApps,
        ]);
        if !features.is_empty() {
            out.push(self.group("Use AI for", None));
            for id in features {
                out.push(self.feature_row(id, cx));
            }
        }
        if shows(Setting::AiTools) {
            out.push(self.group("Tools", None));
            out.push(self.tools_list());
        }
        if shows(Setting::AiAgents) {
            out.push(self.group("Connected agents", None));
            out.push(self.empty_list(
                Setting::AiAgents,
                "No apps connected",
                "When Claude Code, Codex or another agent pairs with jaal, it shows here \
                 with what it may do, and you can disconnect it.",
            ));
        }
        if shows(Setting::AiSites) {
            out.push(self.group("Never for agents", None));
            out.push(self.sites_list());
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

    /// One AI feature's switch, under the main switch.
    fn feature_row(&self, id: Setting, cx: &mut Context<Self>) -> AnyElement {
        let ai = &self.data.ai.settings;
        let (label, detail, on) = match id {
            Setting::AiThreads => (
                "Threads",
                "Ask from the address bar with Ctrl+Enter, on your default model.",
                ai.threads,
            ),
            Setting::AiBrowser => (
                "Browser use",
                "Threads can open and act on their tabs. Sending or buying waits for you.",
                ai.browser_use,
            ),
            Setting::AiCleanup => (
                "Clean up",
                "Sorts tabs with the small-jobs model. Off, Clean up uses your rules.",
                ai.cleanup,
            ),
            Setting::Rewind => (
                "Asking Rewind",
                "Ask about pages you've seen. Searching Rewind works without it.",
                ai.rewind_ask,
            ),
            _ => (
                "Other apps",
                "Claude Code, Codex and other agents can use jaal once you pair them.",
                ai.other_apps,
            ),
        };
        self.ai_row(
            id,
            None,
            div().body().child(label).into_any_element(),
            self.caption_text(detail),
            vec![
                self.switch(id, on, true, cx)
                    .children(trace(format!("ai-feature-{id:?}-{on}")))
                    .into_any_element(),
            ],
        )
    }

    /// A list with nothing in it yet: what will show here and why.
    fn empty_list(&self, id: Setting, title: &'static str, detail: &'static str) -> AnyElement {
        let theme = &self.data.theme;
        div()
            .id(SharedString::from(format!("setting-{id:?}")))
            .mt(px(space::S1))
            .px(px(space::S4))
            .py(px(space::S3))
            .rounded(px(radius::LARGE))
            .bg(theme.surface_2)
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().body().text_color(theme.ink_2).child(title))
            .child(div().caption().text_color(theme.ink_3).child(detail))
            .children(trace(format!("ai-empty-{id:?}")))
            .into_any_element()
    }

    /// A read-only row of a list: a name and one line under it.
    fn list_row(&self, key: String, name: String, detail: String) -> AnyElement {
        let theme = &self.data.theme;
        div()
            .id(SharedString::from(key))
            .min_h(px(size::ROW + space::S2))
            .py(px(space::S2))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(2.))
            .border_b_1()
            .border_color(theme.line)
            .child(div().body().truncate().child(name))
            .child(self.caption_text(detail))
            .into_any_element()
    }

    /// The user's MCP servers from jaal-ai's settings file.
    fn tools_list(&self) -> AnyElement {
        let servers = &self.data.ai.settings.mcp_servers;
        if servers.is_empty() {
            return self.empty_list(
                Setting::AiTools,
                "No tools yet",
                "MCP servers you add show here. Every thread can use them, and you can \
                 turn one off for a space.",
            );
        }
        div()
            .id("setting-AiTools")
            .flex()
            .flex_col()
            .children(servers.iter().map(|(name, server)| {
                let detail = server["url"]
                    .as_str()
                    .or_else(|| server["command"].as_str())
                    .unwrap_or("MCP server")
                    .to_string();
                self.list_row(format!("mcp-{name}"), name.clone(), detail)
            }))
            .into_any_element()
    }

    fn sites_list(&self) -> AnyElement {
        let sites = &self.data.ai.settings.never_for_agents;
        if sites.is_empty() {
            return self.empty_list(
                Setting::AiSites,
                "No sites blocked",
                "Agents never open jaal's own pages, extensions or your files. Sites you \
                 add here, such as your bank, are kept from them too.",
            );
        }
        div()
            .id("setting-AiSites")
            .flex()
            .flex_col()
            .children(sites.iter().map(|site| {
                self.list_row(
                    format!("site-{site}"),
                    site.clone(),
                    "Agents can't open or read it".into(),
                )
            }))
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
                        "jaal won't start its AI process, and Ask is hidden. Your threads \
                         stay in the Library. Signing in to an account turns AI back on.",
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
        providers::choice(
            &self.data.ai.settings,
            self.data.ai.providers.as_ref(),
            None,
        )
    }

    fn model_row(&self, id: Setting, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let ai = &self.data.ai;
        let small = id == Setting::SmallModel;
        let choice = if small {
            providers::small_choice(&ai.settings, ai.providers.as_ref())
        } else {
            self.current_choice()
        };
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
        let (label, detail) = if small {
            (
                "Model for small jobs",
                "Thread titles, Clean up and Rewind's search. A fast model keeps them quick.",
            )
        } else {
            (
                "Default model",
                "New threads start on it. A space can pick its own in its editor.",
            )
        };
        let open = self.model_menu == Some(id);
        let picker = if usable.is_empty() {
            self.caption_text("Sign in to an account first")
        } else {
            let button = div()
                .id(SharedString::from(format!("ai-model-{id:?}")))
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
                .child(logo(&choice.provider, theme.dark, 14.))
                .child(
                    div()
                        .max_w(px(180.))
                        .truncate()
                        .child(model_name.unwrap_or_else(|| "Provider default".into())),
                )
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
                                .child(self.model_menu(id, &usable, &choice, cx)),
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
        choice: &providers::Choice,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.data.theme;
        let view = cx.entity().downgrade();
        let prefix = format!("option-{id:?}");
        let menu = Menu {
            theme,
            usable,
            current: Some(choice),
            small: id == Setting::SmallModel,
            follow_default: false,
            prefix: &prefix,
            trace: |target| trace(target).map(IntoElement::into_any_element),
        };
        let rows = menu.rows(Rc::new(move |pick, _, cx| {
            let Some(pick) = pick else { return };
            let _ = view.update(cx, |this, cx| {
                this.model_menu = None;
                this.set(id, format!("{}\t{}", pick.provider, pick.model), cx);
            });
        }));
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
            .children(rows)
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
