use super::*;

impl Shell {
    pub(super) fn render_cleanup_rule_list(
        &self,
        mut body: gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        if self.cleanup.prefs.rules.is_empty() {
            body = body.child("No cleanup rules yet.");
        }
        for (index, rule) in self.cleanup.prefs.rules.iter().enumerate() {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().flex_1().min_w_0().child(rule.words.clone()))
                    .child(self.cleanup_button(
                        ("cleanup-rule-ask-first", index),
                        if rule.ask_first {
                            "Ask first"
                        } else {
                            "Move it"
                        },
                        cx,
                        move |shell, _, cx| {
                            if let Some(rule) = shell.cleanup.prefs.rules.get_mut(index) {
                                rule.ask_first = !rule.ask_first;
                                shell.cleanup.save();
                                cx.notify();
                            }
                        },
                    ))
                    .child(self.cleanup_button(
                        ("cleanup-delete", index),
                        "Remove",
                        cx,
                        move |shell, _, cx| {
                            if index < shell.cleanup.prefs.rules.len() {
                                shell.cleanup.prefs.rules.remove(index);
                                shell.cleanup.save();
                                cx.notify();
                            }
                        },
                    )),
            );
        }
        body
    }
    pub(super) fn render_cleanup_rule_edit(
        &self,
        mut body: gpui::Div,
        input: &Entity<TextInput>,
        target: &Option<(Id, Option<Id>)>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        if target.is_none() && self.settings.ai.cleanup_on() && self.ai.available() {
            body = body.child("Ask in words");
        }
        let target = *target;
        let input = input.clone();
        body = body.child(
            div()
                .bg(self.theme.fill_hover)
                .rounded(px(4.))
                .p(px(5.))
                .child(input.clone()),
        );
        if target.is_none() && (!self.settings.ai.cleanup_on() || !self.ai.available()) {
            body = body.child("Move this domain to");
            for space in self
                .layout
                .spaces
                .iter()
                .filter(|space| cleanup_space(&self.layout, space.id))
            {
                let space_id = space.id;
                let input = input.clone();
                body = body.child(self.cleanup_button(
                    ("cleanup-rule-space", space_id as usize),
                    space.name.clone(),
                    cx,
                    move |shell, _, cx| {
                        let words = input.read(cx).text().to_owned();
                        if let Some(mut rule) =
                            Rule::parse_for(&words, &shell.layout, Some((space_id, None)))
                            && rule.domain.is_some()
                        {
                            rule.instruction = false;
                            shell.cleanup.panel = Some(Panel::Confirm(rule));
                            shell.cleanup.status = None;
                        } else {
                            shell.cleanup.status =
                                Some("Enter a domain such as github.com.".into());
                        }
                        cx.notify();
                    },
                ));
            }
            body
        } else {
            body.child(self.cleanup_button(
                "cleanup-review-rule",
                "Review rule",
                cx,
                move |shell, _, cx| {
                    let words = input.read(cx).text().to_owned();
                    shell.review_cleanup_rule(&words, target, cx);
                },
            ))
        }
    }
    pub(super) fn render_cleanup_rule_confirm(
        &self,
        mut body: gpui::Div,
        rule: &Rule,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        body = body.child(rule.words.clone());
        let mut found = false;
        for row in self.tabs() {
            if matches!(self.places.get(&row.tab), Some(Place::Today(_)))
                && let Some(tab) = self.cleanup_candidate(row.tab)
                && rule.matches(&tab.title, &tab.host)
            {
                found = true;
                body = body.child(tab.title);
            }
        }
        if !found {
            body = body.child("No open tabs match this rule.");
        }
        body = body.child(self.cleanup_button(
            "cleanup-ask-first",
            if rule.ask_first {
                "Ask first: On"
            } else {
                "Ask first: Off"
            },
            cx,
            |shell, _, cx| {
                if let Some(Panel::Confirm(rule)) = &mut shell.cleanup.panel {
                    rule.ask_first = !rule.ask_first;
                }
                cx.notify();
            },
        ));
        let rule = rule.clone();
        body.child(self.cleanup_button(
            "cleanup-save-rule",
            "Save rule",
            cx,
            move |shell, _, cx| {
                if cleanup_space(&shell.layout, rule.space)
                    && rule
                        .folder
                        .is_none_or(|id| valid_folder(&shell.layout, rule.space, id))
                {
                    if rule.instruction {
                        shell.cleanup.prefs.rules.retain(|old| {
                            !(old.instruction
                                && old.space == rule.space
                                && old.folder == rule.folder)
                        });
                        if rule.folder.is_none() {
                            shell
                                .cleanup
                                .prefs
                                .instructions
                                .insert(rule.space, rule.words.clone());
                        }
                    }
                    shell.cleanup.prefs.rules.push(rule.clone());
                    shell.cleanup.save();
                }
                shell.cleanup.panel = Some(Panel::Rules);
                cx.notify();
            },
        ))
    }
}
