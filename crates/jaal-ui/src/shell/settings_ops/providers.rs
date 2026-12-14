//! Signing in to the AI providers and listing their models.

use gpui::Context;

use crate::{ai::providers, log, shell::Shell};

impl Shell {
    /// Asks jaal-ai for each provider's status and models. Settings shows
    /// the cached list until the answer arrives.
    pub(in crate::shell) fn check_providers(&mut self, cx: &mut Context<Self>) {
        if !self.settings.ai.enabled || self.checks.provider_checking {
            return;
        }
        let Some(profile) = self.ai.profile().map(std::path::Path::to_owned) else {
            return;
        };
        self.checks.provider_checking = true;
        let task = cx
            .background_executor()
            .spawn(async move { providers::probe(&profile) });
        cx.spawn(async move |shell, cx| {
            let result = task.await;
            let _ = shell.update(cx, |this, cx| {
                this.checks.provider_checking = false;
                match result {
                    Ok(list) => {
                        log("ui: AI providers checked");
                        this.providers = Some(list);
                    }
                    Err(error) => this.settings_status = Some(error),
                }
                this.refresh_settings(cx);
                this.update_thread(cx);
            });
        })
        .detach();
    }

    /// Runs the provider's own sign-in (it opens the browser) or sign-out,
    /// then checks again.
    pub(super) fn sign_provider(&mut self, provider: &str, sign_in: bool, cx: &mut Context<Self>) {
        let Some(profile) = self.ai.profile().map(std::path::Path::to_owned) else {
            return;
        };
        if self.checks.provider_busy.is_some() {
            return;
        }
        let message = if sign_in {
            "Finish signing in in your browser…"
        } else {
            "Signing out…"
        };
        self.checks.provider_busy = Some((provider.into(), message.into()));
        let id = provider.to_owned();
        let task = cx
            .background_executor()
            .spawn(async move { providers::sign(&profile, &id, sign_in) });
        cx.spawn(async move |shell, cx| {
            let result = task.await;
            let _ = shell.update(cx, |this, cx| {
                this.checks.provider_busy = None;
                if let Err(error) = result {
                    this.settings_status = Some(error);
                }
                log(&format!(
                    "ui: AI provider {} finished",
                    if sign_in { "sign-in" } else { "sign-out" }
                ));
                this.check_providers(cx);
                this.refresh_settings(cx);
            });
        })
        .detach();
    }
}
