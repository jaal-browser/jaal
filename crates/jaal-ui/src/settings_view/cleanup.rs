//! Settings › Clean up: the preferences the Clean up menu in Today changes,
//! with its rules in full and the model it calls.
use gpui::{AnyElement, Context, Entity, Focusable, Subscription, Window, div, prelude::*, px};

use super::{SettingsView, controls::Kind, trace};
use crate::{
    ai::{
        model_menu::{logo, model_name},
        providers::{self, Instance},
    },
    icons,
    settings::{OptionItem, Row, Section, Setting},
    text_input::{TextInput, TextInputEvent},
    theme::{TypeScale, radius, space},
    ui,
};

#[derive(Clone, Default)]
pub(crate) struct CleanupSnapshot {
    /// The label of the Auto clean choice in [`AUTO_CLEAN`].
    pub auto: &'static str,
    pub show_first: bool,
    pub rules: Vec<CleanupRule>,
}

#[derive(Clone)]
pub(crate) struct CleanupRule {
    /// Its place in the saved rules, which also hold spaces' instructions.
    pub index: usize,
    pub words: String,
    /// Where it moves tabs: "Dev", or "Dev › Reading".
    pub place: String,
    /// Today's tabs it matches now.
    pub matches: usize,
}

pub(crate) const AUTO_CLEAN: &[OptionItem] = &[
    OptionItem("Off", "off"),
    OptionItem("Past 15 tabs", "tabs"),
    OptionItem("Each evening", "evening"),
];

/// The rule being written: a new one, or the one at that index.
pub(super) struct RuleEditor {
    index: Option<usize>,
    input: Entity<TextInput>,
    saving: bool,
    _subscription: Subscription,
}

impl SettingsView {
    pub(super) fn cleanup_section(&self, rows: &[&Row], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shows = |id: Setting| rows.iter().any(|row| row.id == id);
        let cleanup = &self.data.cleanup;
        let ai = &self.data.ai.settings;
        let mut out = Vec::new();
        if shows(Setting::CleanupAi) {
            let detail = if ai.enabled {
                "Sorts Today by what each page is about. Off, only your rules move tabs."
            } else {
                "Turn on AI in Settings › AI first. Your rules work without it."
            };
            out.push(self.ai_row(
                Setting::CleanupAi,
                None,
                div().body().child("Sort with AI").into_any_element(),
                self.caption_text(detail),
                vec![
                    self.switch(Setting::CleanupAi, ai.cleanup && ai.enabled, ai.enabled, cx)
                        .children(trace(format!("cleanup-ai-{}", ai.cleanup && ai.enabled)))
                        .into_any_element(),
                ],
            ));
        }
        if shows(Setting::CleanupModel) && ai.enabled && ai.cleanup {
            out.push(self.cleanup_model_row(cx));
        }
        if shows(Setting::CleanupAuto) {
            out.push(self.ai_row(
                Setting::CleanupAuto,
                None,
                div().body().child("Auto clean").into_any_element(),
                self.caption_text("Cleans up Today past 15 tabs, or once each evening."),
                vec![self.segmented(Setting::CleanupAuto, cleanup.auto, AUTO_CLEAN, cx)],
            ));
        }
        if shows(Setting::CleanupShowFirst) {
            out.push(self.ai_row(
                Setting::CleanupShowFirst,
                None,
                div().body().child("Show me first").into_any_element(),
                self.caption_text(
                    "See the moves and apply them yourself, instead of an Undo after.",
                ),
                vec![
                    self.switch(Setting::CleanupShowFirst, cleanup.show_first, true, cx)
                        .children(trace(format!("cleanup-show-first-{}", cleanup.show_first)))
                        .into_any_element(),
                ],
            ));
        }
        if shows(Setting::CleanupRules) {
            out.push(self.group("Rules", None));
            out.push(self.cleanup_rules(cx));
        }
        out
    }

    /// The small-jobs model Clean up calls. It is chosen in Settings › AI,
    /// where threads' titles and Rewind's search use it too.
    fn cleanup_model_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let ai = &self.data.ai;
        let usable: Vec<&Instance> = ai
            .providers
            .as_ref()
            .map(|list| list.usable(&ai.settings).collect())
            .unwrap_or_default();
        let choice = providers::small_choice(&ai.settings, ai.providers.as_ref());
        let (leading, name) = if usable.is_empty() {
            (None, "No account signed in".to_string())
        } else {
            (
                Some(logo(&choice.provider, self.data.theme.dark, 16.)),
                model_name(&usable, &choice),
            )
        };
        self.ai_row(
            Setting::CleanupModel,
            leading,
            div().body().child(name).into_any_element(),
            self.caption_text("The model for small jobs, set in Settings › AI."),
            vec![self.button(
                "cleanup-model-change".into(),
                "Change",
                Kind::Secondary,
                cx.listener(|this, _, _, cx| this.select_section(Section::Ai, cx)),
            )],
        )
    }

    fn cleanup_rules(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let rules = &self.data.cleanup.rules;
        let editing = self.rule_editor.as_ref().map(|editor| editor.index);
        let mut list = div()
            .id("setting-CleanupRules")
            .flex()
            .flex_col()
            .gap(px(2.));
        if rules.is_empty() && editing != Some(None) {
            list = list.child(
                ui::EmptyState::new(
                    icons::FOLDER,
                    "No rules yet",
                    "A rule such as \"Keep GitHub in Dev\" moves matching tabs every time Clean up runs.",
                    theme,
                )
                .into_any_element(),
            );
        }
        for rule in rules {
            let index = rule.index;
            if editing == Some(Some(index)) {
                list = list.child(self.rule_editor_row(cx));
                continue;
            }
            let meta = match rule.matches {
                0 => String::new(),
                1 => "1 open tab".into(),
                count => format!("{count} open tabs"),
            };
            list = list.child(
                ui::ListRow::new(("cleanup-rule", index), rule.words.clone(), theme)
                    .leading(
                        gpui::svg()
                            .path(icons::FOLDER)
                            .size(px(16.))
                            .text_color(theme.ink_3),
                    )
                    .detail(format!("to {}", rule.place))
                    .meta(meta)
                    .action(
                        ui::IconButton::new(
                            ("cleanup-rule-delete", index),
                            icons::TRASH,
                            "Delete rule",
                            theme,
                        )
                        .danger_on_hover(theme)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.rule_editor = None;
                            this.call(cx, move |shell, cx| shell.remove_cleanup_rule(index, cx));
                        })),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.edit_rule(Some(index), window, cx);
                    }))
                    .into_any_element(),
            );
        }
        if editing == Some(None) {
            list = list.child(self.rule_editor_row(cx));
        } else {
            list = list.child(div().pt(px(space::S2)).flex().child(self.button(
                "cleanup-rule-add".into(),
                "Add a rule",
                Kind::Secondary,
                cx.listener(|this, _, window, cx| this.edit_rule(None, window, cx)),
            )));
        }
        list.mt(px(space::S1)).into_any_element()
    }

    fn rule_editor_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let Some(editor) = &self.rule_editor else {
            return div().into_any_element();
        };
        div()
            .py(px(space::S1))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(space::S2))
                    .py(px(space::S1))
                    .rounded(px(radius::MEDIUM))
                    .border_1()
                    .border_color(theme.accent)
                    .body()
                    .child(editor.input.clone()),
            )
            .child(self.button(
                "cleanup-rule-cancel".into(),
                "Cancel",
                Kind::Ghost,
                cx.listener(|this, _, window, cx| {
                    this.rule_editor = None;
                    window.focus(&this.focus);
                    cx.notify();
                }),
            ))
            .child(self.button(
                "cleanup-rule-save".into(),
                if editor.saving { "Saving?" } else { "Save" },
                Kind::Primary,
                cx.listener(|this, _, window, cx| this.save_rule(window, cx)),
            ))
            .into_any_element()
    }

    fn edit_rule(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let theme = &self.data.theme;
        let words = index
            .and_then(|index| {
                self.data
                    .cleanup
                    .rules
                    .iter()
                    .find(|rule| rule.index == index)
            })
            .map(|rule| rule.words.clone())
            .unwrap_or_default();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(
                "Keep GitHub in Dev",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            );
            input.set_text(words, cx);
            input
        });
        window.focus(&input.focus_handle(cx));
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                TextInputEvent::Submit(_) => this.save_rule(window, cx),
                TextInputEvent::Cancel => {
                    this.rule_editor = None;
                    window.focus(&this.focus);
                    cx.notify();
                }
                TextInputEvent::Changed(_) => {}
            });
        self.rule_editor = Some(RuleEditor {
            index,
            input,
            saving: false,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn save_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.rule_editor.as_mut().filter(|editor| !editor.saving) else {
            return;
        };
        let words = editor.input.read(cx).text().to_owned();
        let index = editor.index;
        let input = editor.input.entity_id();
        editor.saving = true;
        let view = cx.entity().downgrade();
        let window = window.window_handle();
        self.call(cx, move |shell, cx| {
            shell.save_cleanup_rule(index, words, cx, move |saved, cx| {
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        let _ = view.update(cx, |this, cx| {
                            let Some(editor) = this
                                .rule_editor
                                .as_mut()
                                .filter(|editor| editor.input.entity_id() == input)
                            else {
                                return;
                            };
                            if saved {
                                this.rule_editor = None;
                                window.focus(&this.focus);
                            } else {
                                editor.saving = false;
                            }
                            cx.notify();
                        });
                    });
                });
            });
        });
        cx.notify();
    }
}
