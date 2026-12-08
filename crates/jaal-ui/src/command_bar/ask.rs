//! The Ask side of the bar: models, the providers behind them, and the tabs an Ask carries.

use super::*;

/// What an Ask takes from the bar besides its words.
pub(crate) struct AskContext {
    /// The This tab chip, then each `@` tab, in order.
    pub tabs: Vec<jaal_engine::Tab>,
    /// The chip's pick for this thread; None runs on the default.
    pub model: Option<Choice>,
}

impl CommandBar {
    /// Every model the chip offers, in the menu's order.
    pub(crate) fn choices(&self) -> Vec<Choice> {
        self.context
            .providers
            .iter()
            .flat_map(|instance| {
                instance.models.iter().map(|model| Choice {
                    provider: instance.id.clone(),
                    model: model.id.clone(),
                })
            })
            .collect()
    }

    /// The models under their providers' names, as `ai::model_menu` draws
    /// them; a pick is for this thread only, and the last row makes it the
    /// default.
    pub(super) fn model_list(&self) -> Results {
        let row = |pick: Pick, title: String| bar_model::Row {
            pick,
            lead: bar_model::Lead::Glyph(crate::icons::SPARKLE),
            title,
            detail: String::new(),
            kind: String::new(),
            keys: "",
            fill: String::new(),
        };
        let mut blocks = Vec::new();
        let mut at = 0;
        for instance in &self.context.providers {
            blocks.push(Block::Group(instance.name.clone()));
            for model in &instance.models {
                blocks.push(Block::Choice(row(Pick::Model(at), model.name.clone())));
                at += 1;
            }
        }
        let current = self.current_model();
        if current != self.context.default_model {
            let mut make = row(Pick::MakeDefault(current.clone()), "Make default".into());
            make.lead = bar_model::Lead::Glyph(crate::icons::STAR);
            make.detail = format!("New threads use {}", self.model_name(&current));
            blocks.push(Block::Library(make));
        }
        Results { blocks }
    }

    /// The model's own name, such as "Sol", or its provider's for the
    /// provider's default.
    pub(crate) fn model_name(&self, choice: &Choice) -> String {
        let Some(instance) = self
            .context
            .providers
            .iter()
            .find(|instance| instance.id == choice.provider)
        else {
            return if choice.model.is_empty() {
                choice.provider.clone()
            } else {
                choice.model.clone()
            };
        };
        instance
            .models
            .iter()
            .find(|model| model.id == choice.model)
            .or_else(|| {
                choice
                    .model
                    .is_empty()
                    .then(|| instance.models.iter().find(|model| model.default))
                    .flatten()
            })
            .map_or_else(|| instance.name.clone(), |model| model.name.clone())
    }

    /// Ctrl+Enter has nothing to run on: the list says none is signed in.
    pub(super) fn no_provider(&self) -> bool {
        self.context.providers_known && self.context.providers.is_empty()
    }

    /// The tabs this Ask takes: the This tab chip, then each `@` tab.
    pub(super) fn mentioned(&self) -> Vec<jaal_engine::Tab> {
        self.context
            .ask_tab
            .into_iter()
            .chain(self.mentions.iter().map(|open| open.tab))
            .collect()
    }

    /// The Ask route shows the model chip and the context chips.
    pub(crate) fn on_ask_route(&self) -> bool {
        !self.mentions.is_empty()
            || self.mention.is_some()
            || self
                .selected
                .and_then(|index| self.results.kind_at(index))
                .is_some_and(|kind| kind == "Ask")
    }

    pub(crate) fn current_model(&self) -> Choice {
        self.model
            .clone()
            .unwrap_or_else(|| self.context.default_model.clone())
    }

    pub(super) fn choose_model(&mut self, cx: &mut Context<Self>) {
        let choices = self.choices();
        if choices.len() < 2 {
            return;
        }
        self.choosing_model = !self.choosing_model;
        // Selected only once the list is rebuilt: show_results would look
        // for the old list's row at the model's index.
        self.selected = None;
        self.show_results(cx);
        let current = self.current_model();
        self.selected = if self.choosing_model {
            choices.iter().position(|choice| *choice == current)
        } else {
            self.selected
        }
        .or(Some(0));
        self.reveal_selected();
        cx.notify();
        log(&format!("ui: bar model list {}", self.choosing_model));
    }

    /// A model picked from the list, by key or by click.
    pub(crate) fn pick_model(&mut self, choice: Choice, cx: &mut Context<Self>) {
        log(&format!(
            "ui: bar model {}\t{}",
            choice.provider, choice.model
        ));
        self.model = (choice != self.context.default_model).then_some(choice);
        self.choosing_model = false;
        self.draft_route = Some("Ask");
        self.show_results(cx);
    }

    /// Picked `@` tabs: they become chips, and the list stays open for
    /// more until Esc or a send.
    pub(super) fn add_mention(&mut self, tabs: &[jaal_engine::Tab], cx: &mut Context<Self>) {
        for &tab in tabs {
            if self.mentioned().len() >= composer::MAX_TABS {
                log("ui: bar mention skipped, the thread has all the tabs it takes");
                break;
            }
            let Some(open) = self
                .context
                .close_targets
                .iter()
                .find(|open| open.tab == tab)
                .cloned()
            else {
                continue;
            };
            log(&format!("ui: bar mentioned {:?}", open.title));
            if self.context.this_tab.as_ref().map(|this_tab| this_tab.tab) == Some(tab) {
                // "This tab" again, after its chip was taken away.
                self.context.ask_tab = Some(tab);
            } else if Some(tab) != self.context.ask_tab
                && !self.mentions.iter().any(|m| m.tab == tab)
            {
                self.mentions.push(open);
            }
        }
        let rest = composer::without_mention(&self.typed);
        let text = match (tabs.len(), rest.is_empty()) {
            (1, true) => "@".to_owned(),
            (1, false) => format!("{rest} @"),
            _ => rest,
        };
        self.input
            .update(cx, |input, cx| input.set_text(text.clone(), cx));
        self.on_typed(&text, true, cx);
        // A thread with tabs is an Ask: Enter on it starts the thread.
        self.draft_route = Some("Ask");
        self.show_results(cx);
    }

    pub(crate) fn remove_context(&mut self, tab: jaal_engine::Tab, cx: &mut Context<Self>) {
        if self.context.ask_tab == Some(tab) {
            self.context.ask_tab = None;
        }
        self.mentions.retain(|open| open.tab != tab);
        cx.notify();
    }

    pub(super) fn ask_context(&self) -> AskContext {
        AskContext {
            tabs: self.mentioned(),
            model: self.model.clone(),
        }
    }

    /// The model list's last row: this model for new threads too.
    pub(super) fn make_default(&mut self, choice: Choice, cx: &mut Context<Self>) {
        let value = format!("{}\t{}", choice.provider, choice.model);
        if let Ok(default) = self.shell.update(cx, |shell, cx| {
            shell.change_setting(crate::settings::Setting::DefaultModel, &value, cx);
            shell.ai_choice()
        }) {
            self.context.default_model = default;
            self.model = (choice != self.context.default_model).then_some(choice);
        }
        log(&format!("ui: bar default model {value}"));
        self.choosing_model = false;
        self.draft_route = Some("Ask");
        self.show_results(cx);
    }
}
