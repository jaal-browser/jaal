use super::*;
use crate::theme::{radius, space};

/// How many matching tabs the review lists before "and N more".
const SHOWN_MATCHES: usize = 4;

impl Shell {
    /// A rule panel's title, an optional count, and its close button.
    fn cleanup_panel_title(
        &self,
        title: impl Into<gpui::SharedString>,
        count: Option<usize>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S2))
            .child(div().min_w_0().title().strong().child(title.into()))
            .children(count.map(|count| {
                div()
                    .caption()
                    .text_color(self.theme.ink_3)
                    .child(count.to_string())
            }))
            .child(div().flex_1())
            .child(self.cleanup_icon_button(
                "cleanup-close",
                icons::CLOSE,
                "Close",
                cx,
                |shell, _, cx| {
                    shell.cleanup.panel = None;
                    shell.cleanup.status = None;
                    cx.notify();
                },
            ))
    }

    /// Where a rule sends tabs: "Dev" or "Dev / Reading".
    fn rule_destination(&self, rule: &Rule) -> String {
        let Some(space) = self.layout.space(rule.space) else {
            return String::new();
        };
        let folder = rule.folder.and_then(|id| {
            crate::sidebar::folders(&space.pinned)
                .into_iter()
                .find(|(_, folder, _)| *folder == id)
                .map(|(_, _, name)| name)
        });
        folder.map_or_else(
            || space.name.clone(),
            |folder| format!("{} / {folder}", space.name),
        )
    }

    /// A rule's mark: the site's icon for a site rule, "Aa" for words.
    fn rule_mark(&self, rule: &Rule) -> AnyElement {
        if let Some(domain) = &rule.domain {
            return self.page_favicon(
                "cleanup-rule",
                &format!("https://{domain}/"),
                None,
                crate::theme::size::ICON,
            );
        }
        div()
            .size(px(16.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .bg(self.theme.fill)
            .text_color(self.theme.ink_2)
            .caption()
            .child("Aa")
            .into_any_element()
    }

    /// "github.com → Dev", the line under a rule's words.
    fn rule_route(&self, rule: &Rule) -> gpui::Div {
        let matcher = rule.domain.clone().or_else(|| {
            rule.keyword
                .as_ref()
                .map(|keyword| format!("\u{201c}{keyword}\u{201d}"))
        });
        div()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .min_w_0()
            .caption()
            .text_color(self.theme.ink_2)
            .children(matcher.map(|matcher| div().flex_none().child(matcher)))
            .child(
                svg()
                    .path(icons::ARROW)
                    .size(px(10.))
                    .flex_none()
                    .text_color(self.theme.ink_3),
            )
            .child(div().min_w_0().truncate().child(if rule.ask_first {
                format!("{} · Ask first", self.rule_destination(rule))
            } else {
                self.rule_destination(rule)
            }))
    }

    pub(super) fn render_cleanup_rule_list(
        &self,
        mut body: gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let rules = &self.cleanup.prefs.rules;
        body = body.child(self.cleanup_panel_title(
            "Rules",
            (!rules.is_empty()).then_some(rules.len()),
            cx,
        ));
        if rules.is_empty() {
            return body
                .child(div().caption().text_color(self.theme.ink_2).child(
                    "Tell Clean up where tabs go. Without rules it groups tabs by site and archives duplicates.",
                ))
                .children(["Keep GitHub in Dev", "Recipes go to Home"].map(|example| {
                    div()
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .caption()
                        .text_color(self.theme.ink_2)
                        .child(svg().path(icons::ARROW).size(px(12.)).text_color(self.theme.ink_3))
                        .child(example)
                }))
                .child(self.cleanup_add_rule_button(CleanupButtonStyle::Primary, cx));
        }
        let mut list = div().flex().flex_col().mx(px(-6.));
        for (index, rule) in rules.iter().enumerate() {
            let words = rule.words.clone();
            let row = div()
                .id(("cleanup-rule", index))
                .group("cleanup-rule")
                .min_h(px(44.))
                .px(px(6.))
                .py(px(space::S1))
                .flex()
                .items_center()
                .gap(px(space::S3))
                .rounded(px(radius::MEDIUM))
                .hover(|row| row.bg(self.theme.fill_hover))
                .child(self.rule_mark(rule))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().child(rule.words.clone()))
                        .child(self.rule_route(rule)),
                )
                .child(
                    self.cleanup_icon_button(
                        ("cleanup-delete", index),
                        icons::TRASH,
                        "Remove",
                        cx,
                        move |shell, _, cx| {
                            if index < shell.cleanup.prefs.rules.len() {
                                shell.cleanup.prefs.rules.remove(index);
                                shell.cleanup.save();
                                cx.notify();
                            }
                        },
                    )
                    .opacity(0.)
                    .group_hover("cleanup-rule", |button| button.opacity(1.))
                    .focus(|button| button.opacity(1.)),
                );
            let row = self.cleanup_control(row, words.into(), cx, move |shell, _, cx| {
                if let Some(rule) = shell.cleanup.prefs.rules.get(index) {
                    shell.cleanup.panel = Some(Panel::Confirm(rule.clone(), Some(index)));
                    shell.cleanup.status = None;
                    cx.notify();
                }
            });
            list = list.child(row);
        }
        body.child(list)
            .child(self.cleanup_add_rule_button(CleanupButtonStyle::Secondary, cx))
    }

    fn cleanup_add_rule_button(
        &self,
        style: CleanupButtonStyle,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        div().flex().child(
            self.cleanup_button_styled(
                "cleanup-add-rule",
                "Add a rule",
                style,
                cx,
                |shell, window, cx| {
                    shell.open_cleanup_rule(None, window, cx);
                },
            )
            .flex_1(),
        )
    }

    pub(super) fn render_cleanup_rule_edit(
        &self,
        mut body: gpui::Div,
        input: &Entity<TextInput>,
        target: Option<(Id, Option<Id>)>,
        picked: Option<Id>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        body = body
            .child(self.cleanup_panel_title(
                if target.is_some() {
                    "What goes here"
                } else {
                    "New rule"
                },
                None,
                cx,
            ))
            .child(
                div()
                    .h(px(crate::theme::size::CONTROL))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(radius::MEDIUM))
                    .bg(self.theme.raised)
                    .border_1()
                    .border_color(self.theme.accent)
                    .child(div().flex_1().min_w_0().child(input.clone())),
            )
            .child(
                div()
                    .caption()
                    .text_color(self.theme.ink_3)
                    .child(if target.is_some() {
                        "Describe the tabs that belong here."
                    } else {
                        "A site, or words from a tab's title."
                    }),
            )
            .children(self.cleanup_panel_note());
        if target.is_none() {
            body = body
                .child(
                    div()
                        .caption()
                        .text_color(self.theme.ink_2)
                        .child("Move to"),
                )
                .child(self.render_cleanup_space_chips(picked, cx));
        }
        let input = input.clone();
        body.child(
            div()
                .flex()
                .justify_end()
                .gap(px(ui::GAP * 1.5))
                .child(
                    self.cleanup_button("cleanup-rule-cancel", "Cancel", cx, |shell, _, cx| {
                        shell.cleanup.panel = None;
                        shell.cleanup.status = None;
                        cx.notify();
                    }),
                )
                .child(self.cleanup_button_styled(
                    "cleanup-review-rule",
                    "Next",
                    CleanupButtonStyle::Primary,
                    cx,
                    move |shell, _, cx| {
                        // A chip click and Next can land before the next frame, so read the
                        // pick from the panel rather than from this render.
                        let picked = match &shell.cleanup.panel {
                            Some(Panel::Edit(_, _, picked)) => *picked,
                            _ => None,
                        };
                        let words = input.read(cx).text().to_owned();
                        shell.next_cleanup_rule(&words, target, picked, cx);
                    },
                )),
        )
    }

    fn render_cleanup_space_chips(&self, picked: Option<Id>, cx: &mut Context<Self>) -> gpui::Div {
        let mut chips = div().flex().flex_wrap().gap(px(6.));
        for space in self
            .layout
            .spaces
            .iter()
            .filter(|space| cleanup_space(&self.layout, space.id))
        {
            let id = space.id;
            let on = picked == Some(id);
            let chip = div()
                .id(("cleanup-rule-space", id as usize))
                .h(px(ui::BUTTON_HEIGHT))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(ui::BUTTON_RADIUS))
                .caption()
                .border_1()
                .when(on, |chip| {
                    chip.bg(self.theme.accent_fill)
                        .border_color(self.theme.accent)
                        .text_color(self.theme.accent_ink)
                })
                .when(!on, |chip| {
                    chip.bg(self.theme.fill)
                        .border_color(gpui::transparent_black())
                        .hover(|chip| chip.bg(self.theme.fill_hover))
                })
                .child(
                    svg()
                        .path(icons::space_icon(&space.icon))
                        .size(px(14.))
                        .text_color(if on {
                            self.theme.accent_ink
                        } else {
                            self.theme.ink_2
                        }),
                )
                .child(space.name.clone());
            chips = chips.child(self.cleanup_control(
                chip,
                space.name.clone().into(),
                cx,
                move |shell, window, cx| {
                    if let Some(Panel::Edit(input, _, picked)) = &mut shell.cleanup.panel {
                        *picked = (*picked != Some(id)).then_some(id);
                        crate::focus_field(&input.focus_handle(cx), window);
                    }
                    cx.notify();
                },
            ));
        }
        chips
    }

    /// The editor's Next: a picked space makes the rule here; without one
    /// the words name the space, read by the model when it is on.
    fn next_cleanup_rule(
        &mut self,
        words: &str,
        target: Option<(Id, Option<Id>)>,
        picked: Option<Id>,
        cx: &mut Context<Self>,
    ) {
        let Some(space) = picked else {
            self.review_cleanup_rule(words, target, cx);
            return;
        };
        if let Some(mut rule) = Rule::parse_for(words, &self.layout, Some((space, None))) {
            rule.instruction = false;
            self.cleanup.panel = Some(Panel::Confirm(rule, None));
            self.cleanup.status = None;
        } else {
            self.cleanup.status = Some(Status::info("Enter a site or words from a tab's title."));
        }
        cx.notify();
    }

    fn render_cleanup_rule_matches(&self, rule: &Rule) -> gpui::Div {
        let matches: Vec<Candidate> = self
            .tabs()
            .iter()
            .filter(|row| matches!(self.places.get(&row.tab), Some(Place::Today(_))))
            .filter_map(|row| self.cleanup_candidate(row.tab))
            .filter(|tab| rule.matches(&tab.title, &tab.host))
            .collect();
        let mut list = div()
            .flex()
            .flex_col()
            .px(px(space::S2))
            .py(px(space::S1))
            .rounded(px(radius::MEDIUM))
            .bg(self.theme.fill)
            .child(
                div()
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .caption()
                    .text_color(self.theme.ink_3)
                    .child(match matches.len() {
                        0 => "No open tabs match yet".to_owned(),
                        1 => "Matches 1 open tab".to_owned(),
                        count => format!("Matches {count} open tabs"),
                    }),
            );
        for tab in matches.iter().take(SHOWN_MATCHES) {
            list = list.child(
                div()
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .caption()
                    .child(self.page_favicon("cleanup-rule", &tab.url, self.row_for(tab.tab), 14.))
                    .child(div().min_w_0().flex_1().truncate().child(tab.title.clone())),
            );
        }
        if matches.len() > SHOWN_MATCHES {
            list = list.child(
                div()
                    .caption()
                    .text_color(self.theme.ink_3)
                    .child(format!("and {} more", matches.len() - SHOWN_MATCHES)),
            );
        }
        list
    }

    pub(super) fn render_cleanup_rule_confirm(
        &self,
        body: gpui::Div,
        rule: &Rule,
        index: Option<usize>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let ask_first = self.cleanup_menu_row(
            "cleanup-ask-first",
            "Ask before moving",
            icons::EYE,
            MenuAccessory::Switch(rule.ask_first),
            cx,
            |shell, _, cx| {
                if let Some(Panel::Confirm(rule, _)) = &mut shell.cleanup.panel {
                    rule.ask_first = !rule.ask_first;
                }
                cx.notify();
            },
        );
        let saved = rule.clone();
        body.child(self.cleanup_panel_title(rule.words.clone(), None, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(self.rule_mark(rule))
                    .child(self.rule_route(rule)),
            )
            .child(self.render_cleanup_rule_matches(rule))
            .child(div().mx(px(-9.)).child(ask_first))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(ui::GAP * 1.5))
                    .child(self.cleanup_button(
                        "cleanup-rule-back",
                        if index.is_some() { "Remove" } else { "Back" },
                        cx,
                        move |shell, window, cx| match index {
                            Some(index) => {
                                if index < shell.cleanup.prefs.rules.len() {
                                    shell.cleanup.prefs.rules.remove(index);
                                    shell.cleanup.save();
                                }
                                shell.cleanup.panel = Some(Panel::Rules);
                                cx.notify();
                            }
                            None => shell.open_cleanup_rule(None, window, cx),
                        },
                    ))
                    .child(self.cleanup_button_styled(
                        "cleanup-save-rule",
                        "Save rule",
                        CleanupButtonStyle::Primary,
                        cx,
                        move |shell, _, cx| shell.save_cleanup_rule(saved.clone(), index, cx),
                    )),
            )
    }

    fn save_cleanup_rule(&mut self, rule: Rule, index: Option<usize>, cx: &mut Context<Self>) {
        if cleanup_space(&self.layout, rule.space)
            && rule
                .folder
                .is_none_or(|id| valid_folder(&self.layout, rule.space, id))
        {
            let prefs = &mut self.cleanup.prefs;
            if rule.instruction {
                prefs.rules.retain(|old| {
                    !(old.instruction && old.space == rule.space && old.folder == rule.folder)
                });
                if rule.folder.is_none() {
                    prefs.instructions.insert(rule.space, rule.words.clone());
                }
            }
            match index.filter(|index| *index < prefs.rules.len() && !rule.instruction) {
                Some(index) => prefs.rules[index] = rule,
                None => prefs.rules.push(rule),
            }
            self.cleanup.save();
        }
        self.cleanup.panel = Some(Panel::Rules);
        cx.notify();
    }
}
