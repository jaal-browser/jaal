//! Settings › AI: the main switch, one row per account (T3 Code's
//! instances), the default and small-jobs models, what threads can use, a
//! switch per feature, the sites agents never get, and what is sent.
use std::rc::Rc;

use gpui::{AnyElement, Context, Div, SharedString, div, prelude::*, px, svg};

mod accounts;
mod models;

pub(super) use models::ModelMenu;

use super::{SettingsView, trace};
use crate::{
    ai::{
        model_menu::{Menu, logo, model_name},
        providers::{self, Instance},
    },
    icons,
    settings::{Row, Setting},
    settings_vault::ago,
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

impl SettingsView {
    /// The AI section's rows, or the ones a search matched, in the order of
    /// docs/design/2026-12-11/ai-tools.html: the switch, accounts, the two
    /// models, what threads can use, a switch per feature, the sites agents
    /// never get and what is sent.
    pub(super) fn ai_section(&self, rows: &[&Row], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ai = &self.data.ai;
        let shows = |id: Setting| rows.iter().any(|row| row.id == id);
        let pick = |ids: &[Setting]| -> Vec<Setting> {
            ids.iter().copied().filter(|id| shows(*id)).collect()
        };
        let mut out = Vec::new();
        if shows(Setting::AiEnabled) {
            let switch = self
                .switch(Setting::AiEnabled, ai.settings.enabled, true, cx)
                .children(trace(format!("ai-master-{}", ai.settings.enabled)))
                .into_any_element();
            out.push(
                self.page_head(
                    None,
                    "Threads, Clean up and Rewind's search run on your own ChatGPT or Claude plan. Nothing runs until you sign in.",
                    vec![switch],
                    cx,
                )
                .into_any_element(),
            );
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
                (true, _) => "Checking…".into(),
                (false, None) => "Not checked yet".into(),
                (false, Some(list)) => format!(
                    "Checked {}",
                    ago((list.checked_at / 1_000) as i64, crate::library::now())
                ),
            };
            let note = div().child(note).into_any_element();
            let rows = accounts
                .iter()
                .map(|id| self.provider_row(*id, cx))
                .collect();
            out.push(self.group("Accounts", Some(note), "ai-accounts", rows));
        }
        if !on {
            return out;
        }
        let models = pick(&[
            Setting::DefaultModel,
            Setting::AiLastPick,
            Setting::SmallModel,
        ]);
        if !models.is_empty() {
            let rows = models
                .iter()
                .map(|id| match id {
                    Setting::DefaultModel => self.default_model_row(cx),
                    Setting::AiLastPick => self.last_pick_row(cx),
                    _ => self.small_model_row(cx),
                })
                .collect();
            out.push(self.group("Models", None, "ai-models", rows));
        }
        let links = pick(&[Setting::AiTools, Setting::AiSkills, Setting::AiAgents]);
        if !links.is_empty() {
            out.push(
                self.group_head("What threads can use", None)
                    .into_any_element(),
            );
            out.push(self.ai_links(&links, cx));
        }
        let features = pick(&[
            Setting::AiThreads,
            Setting::AiBrowser,
            Setting::AiCleanup,
            Setting::AiOtherApps,
        ]);
        if !features.is_empty() {
            let rows = features
                .iter()
                .map(|id| self.feature_row(*id, cx))
                .collect();
            out.push(self.group("Use AI for", None, "ai-features", rows));
        }
        if shows(Setting::AiSites) {
            out.push(self.group("Never for agents", None, "ai-sites", self.sites_rows()));
        }
        if shows(Setting::AiData) {
            out.push(self.group("Privacy", None, "ai-privacy", vec![self.data_row(cx)]));
        }
        out
    }

    /// A labeled box of rows.
    fn group(
        &self,
        label: &'static str,
        note: Option<AnyElement>,
        id: &'static str,
        rows: Vec<AnyElement>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .child(self.group_head(label, note))
            .child(self.boxed(id, rows))
            .into_any_element()
    }

    /// One AI feature's switch, under the main switch.
    fn feature_row(&self, id: Setting, cx: &mut Context<Self>) -> AnyElement {
        let ai = &self.data.ai.settings;
        let (label, detail, on) = match id {
            Setting::AiThreads => (
                "Threads",
                "Ask from the address bar with Ctrl+Enter.",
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
            _ => (
                "Other apps",
                "Claude Code, Codex and other agents can use jaal once you pair them.",
                ai.other_apps,
            ),
        };
        self.ai_row(
            id,
            None,
            self.plain_name(label),
            self.caption_line(detail),
            None,
            vec![
                self.switch(id, on, true, cx)
                    .children(trace(format!("ai-feature-{id:?}-{on}")))
                    .into_any_element(),
            ],
        )
    }

    fn sites_rows(&self) -> Vec<AnyElement> {
        let sites = &self.data.ai.settings.never_for_agents;
        if sites.is_empty() {
            let empty = self
                .page_row(
                    None,
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(div().body().child("No sites blocked"))
                        .child(div().caption().text_color(self.data.theme.ink_3).child(
                            "Agents never open jaal's own pages, extensions or your files. \
                             Sites you add here, such as your bank, are kept from them too.",
                        )),
                    None,
                    Vec::new(),
                )
                .children(trace("ai-empty-AiSites".into()));
            return vec![empty.into_any_element()];
        }
        sites
            .iter()
            .map(|site| {
                self.ai_row(
                    Setting::AiSites,
                    Some(self.lead(self.site_icon(&format!("https://{site}/"), size::ICON))),
                    self.plain_name(site.clone()),
                    self.caption_line("Agents can't open or read it"),
                    None,
                    Vec::new(),
                )
            })
            .collect()
    }

    /// A setting's name, at the body weight the rest of Settings uses.
    pub(super) fn plain_name(&self, text: impl Into<SharedString>) -> AnyElement {
        div()
            .body()
            .truncate()
            .child(text.into())
            .into_any_element()
    }

    /// One setting as a box row.
    fn ai_row(
        &self,
        id: Setting,
        lead: Option<Div>,
        name: AnyElement,
        detail: AnyElement,
        status: Option<Div>,
        controls: Vec<AnyElement>,
    ) -> AnyElement {
        let label = self.label_lines(name, Vec::new(), detail);
        self.page_row(lead, label, status, controls)
            .id(SharedString::from(format!("setting-{id:?}")))
            .into_any_element()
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
                // Without flex_1 and min_w_0 the text column sizes to its
                // longest line and runs past the card instead of wrapping.
                div()
                    .flex_1()
                    .min_w_0()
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

    fn current_choice(&self) -> providers::Choice {
        providers::choice(
            &self.data.ai.settings,
            self.data.ai.providers.as_ref(),
            None,
        )
    }

    fn small_model_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let ai = &self.data.ai;
        let id = Setting::SmallModel;
        let choice = providers::small_choice(&ai.settings, ai.providers.as_ref());
        let usable: Vec<&Instance> = ai
            .providers
            .as_ref()
            .map(|list| list.usable(&ai.settings).collect())
            .unwrap_or_default();
        let open = matches!(self.model_menu, Some(ModelMenu::Small));
        let picker = if usable.is_empty() {
            self.caption_line("Sign in to an account first")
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
                        .child(model_name(&usable, &choice)),
                )
                .child(
                    svg()
                        .path(icons::CHEVRON_DOWN)
                        .size(px(12.))
                        .text_color(theme.ink_3),
                )
                .children(trace(format!("select-{id:?}")))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model_menu = (!open).then_some(ModelMenu::Small);
                    this.confirm = None;
                    cx.notify();
                }));
            let menu = open.then(|| self.model_menu(id, &usable, &choice, cx));
            self.dropdown(button, menu)
        };
        self.ai_row(
            id,
            None,
            self.plain_name("Model for small jobs"),
            self.caption_line("Titles, Clean up and Rewind's search."),
            None,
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
        crate::ui::menu(theme)
            .id("ai-model-menu")
            .occlude()
            .mt(px(space::S1))
            .w(px(272.))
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
            .px(px(space::S4 - 2.))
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
