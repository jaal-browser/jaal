//! Settings › AI's account rows: logo, status, account and the buttons
//! that sign a provider in or out, make it the default or turn it off.
use gpui::{AnyElement, Context, SharedString, div, prelude::*, px};

use super::super::{SettingsView, controls::Kind, trace};
use crate::{
    ai::{
        model_menu::logo,
        providers::{Instance, Status},
    },
    settings::Setting,
    theme::{TypeScale, space},
};

/// Where to get a provider that isn't installed.
fn install_url(provider: &str) -> &'static str {
    match provider {
        "claude" => "https://code.claude.com/docs/en/setup",
        _ => "https://developers.openai.com/codex/cli",
    }
}

/// One provider row's facts, shared by its detail line and its buttons.
struct ProviderState<'a> {
    id: Setting,
    provider: &'a str,
    instance: Option<&'a Instance>,
    name: String,
    status: Option<Status>,
    enabled: bool,
    is_default: bool,
    busy: Option<String>,
    confirming: bool,
}

impl SettingsView {
    /// What a provider row shows, read once from the snapshot.
    fn provider_state(&self, id: Setting) -> ProviderState<'_> {
        let ai = &self.data.ai;
        let provider = id.provider().unwrap_or_default();
        let instance = ai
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
        ProviderState {
            id,
            provider,
            instance,
            name,
            status,
            enabled,
            is_default: signed_in && enabled && self.current_choice().provider == provider,
            busy: ai
                .busy
                .as_ref()
                .filter(|(busy, _)| busy == provider)
                .map(|(_, message)| message.clone()),
            confirming: self.confirm == Some(id),
        }
    }

    /// The account, a sign-out warning, or why the provider can't be used.
    fn provider_detail(row: &ProviderState<'_>) -> SharedString {
        let ProviderState {
            provider,
            instance,
            name,
            status,
            enabled,
            ..
        } = row;
        let models = instance.map_or(0, |instance| instance.models.len());
        let (provider, instance, status, enabled) = (*provider, *instance, *status, *enabled);
        if let Some(message) = &row.busy {
            message.clone().into()
        } else if row.confirming {
            format!("Signs {name} out on this computer, in your terminal too.").into()
        } else {
            match (status, instance) {
                (Some(Status::SignedIn), Some(instance)) if !enabled => instance
                    .account
                    .as_ref()
                    .map_or("Off".into(), |account| format!("Off · {account}").into()),
                (Some(Status::SignedIn), Some(instance)) => {
                    let account = instance.account.as_deref().unwrap_or("Signed in");
                    match models {
                        0 => account.to_owned().into(),
                        1 => format!("{account} · 1 model").into(),
                        count => format!("{account} · {count} models").into(),
                    }
                }
                (Some(Status::SignedOut), _) => if provider == "claude" {
                    "Signed out · uses your Claude plan through Claude Code"
                } else {
                    "Signed out · uses your ChatGPT plan through Codex"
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
        }
    }

    /// Sign in or out, Make default, Get it, and the provider's switch.
    fn provider_controls(
        &self,
        row: &ProviderState<'_>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let ProviderState {
            id,
            provider,
            status,
            enabled,
            is_default,
            ..
        } = *row;
        if row.busy.is_some() {
            return Vec::new();
        }
        let mut controls = Vec::new();
        if row.confirming {
            controls.push(self.row_button(
                format!("ai-cancel-{provider}"),
                "Cancel",
                None,
                Kind::Ghost,
                cx.listener(move |this, _, _, cx| {
                    this.confirm = None;
                    cx.notify();
                }),
            ));
            controls.push(self.row_button(
                format!("ai-signout-{provider}"),
                "Sign out",
                None,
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
                        controls.push(self.row_button(
                            format!("ai-default-{provider}"),
                            "Make default",
                            None,
                            Kind::Raised,
                            cx.listener(move |this, _, _, cx| this.set(id, "default".into(), cx)),
                        ));
                    }
                    controls.push(self.row_button(
                        format!("ai-confirm-{provider}"),
                        "Sign out",
                        None,
                        Kind::Ghost,
                        cx.listener(move |this, _, _, cx| {
                            this.confirm = Some(id);
                            cx.notify();
                        }),
                    ));
                }
                Some(Status::SignedOut | Status::Installed | Status::Error) => {
                    controls.push(self.row_button(
                        format!("ai-signin-{provider}"),
                        "Sign in",
                        None,
                        Kind::Primary,
                        cx.listener(move |this, _, _, cx| this.set(id, "sign-in".into(), cx)),
                    ));
                }
                Some(Status::Missing) => {
                    let url = install_url(provider);
                    controls.push(self.row_button(
                        format!("ai-install-{provider}"),
                        "Get it",
                        None,
                        Kind::Raised,
                        cx.listener(move |this, _, _, cx| {
                            this.call(cx, move |shell, cx| shell.open_settings_link(url, cx))
                        }),
                    ));
                }
                None => {}
            }
            controls.push(
                self.switch(id, enabled, status.is_some(), cx)
                    .children(trace(format!("ai-enable-{provider}-{enabled}"))),
            );
        }
        controls
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect()
    }

    pub(super) fn provider_row(&self, id: Setting, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let row = self.provider_state(id);
        let detail = Self::provider_detail(&row);
        let controls = self.provider_controls(&row, cx);
        // While AI is off the accounts stay usable, but a bright switch would
        // read as AI running, so the whole row is muted.
        let ai_on = self.data.ai.settings.enabled;
        let (busy, confirming) = (row.busy.is_some(), row.confirming);
        let ProviderState {
            provider,
            name,
            status,
            enabled,
            is_default,
            ..
        } = row;
        let danger = matches!(status, Some(Status::Error)) && !busy && !confirming;
        let muted = !enabled || !ai_on;
        let tile = self
            .lead(logo(provider, theme.dark, 17.))
            .when(muted, |tile| tile.opacity(0.5));
        let state = match status {
            Some(Status::SignedIn) => "signedIn",
            Some(Status::SignedOut) => "signedOut",
            Some(Status::Missing) => "missing",
            Some(Status::Installed) => "installed",
            Some(Status::Error) => "error",
            None => "unknown",
        };
        let ready = status == Some(Status::SignedIn) && enabled && !busy && !confirming;
        let label = div()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                div()
                    .when(muted, |name| name.text_color(theme.ink_3))
                    .child(self.name(name)),
            )
            .when(is_default, |label| label.child(self.tag("Default")))
            .children(trace(format!(
                "ai-provider-{provider}-{state}-{}",
                if is_default { "default" } else { "other" }
            )))
            .into_any_element();
        let detail = div()
            .caption()
            .truncate()
            .text_color(match (danger, ai_on) {
                (true, _) => theme.danger,
                (false, true) => theme.ink_3,
                (false, false) => theme.ink_4,
            })
            .child(detail)
            .into_any_element();
        let controls = if ai_on {
            controls
        } else {
            vec![
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .opacity(0.5)
                    .children(controls)
                    .into_any_element(),
            ]
        };
        let word = ready.then(|| {
            self.status(true, "Ready")
                .when(!ai_on, |word| word.opacity(0.5))
        });
        self.ai_row(id, Some(tile), label, detail, word, controls)
    }
}
