//! Clean up's cards in the sidebar: its options, its rules, and the rule it
//! offers to remember.

use super::*;
use crate::theme::space;

impl Shell {
    pub(in crate::shell) fn render_cleanup_panel(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if matches!(self.cleanup.panel, Some(Panel::Menu | Panel::Schedule)) {
            return Some(self.render_cleanup_menu(cx));
        }
        let body = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(space::S2))
            .body();
        let body = match &self.cleanup.panel {
            Some(Panel::Rules) => self.render_cleanup_rule_list(body, cx),
            Some(Panel::Edit(input, target, picked)) => {
                self.render_cleanup_rule_edit(body, input, *target, *picked, cx)
            }
            Some(Panel::Confirm(rule, index)) => {
                self.render_cleanup_rule_confirm(body, rule, *index, cx)
            }
            Some(Panel::Loading(Working::Rule)) => body.child(self.cleanup_head(
                self.render_sweeping_broom(),
                "Reading your rule".to_owned(),
                "Finding the sites it means".to_owned(),
            )),
            None => {
                let (rule, examples) = self.cleanup.learned.as_ref()?;
                self.render_cleanup_learning(body, rule, examples, cx)
            }
            Some(_) => return None,
        };
        let narrow = self.sidebar_width() <= 200;
        Some(
            body.mx(px(if narrow { ui::GAP } else { ui::GAP * 2. }))
                .mb(px(ui::GAP))
                .p(px(if narrow { ui::GAP * 2. } else { ui::PADDING }))
                .rounded(px(crate::theme::radius::LARGE))
                .bg(self.theme.menu)
                .border_1()
                .border_color(self.theme.glass_edge)
                .shadow(self.theme.pop_shadow.clone())
                .text_color(self.theme.ink)
                .into_any_element(),
        )
    }

    /// The status line inside a rule panel: why the last step stopped.
    pub(super) fn cleanup_panel_note(&self) -> Option<gpui::Div> {
        self.cleanup.status.as_ref().map(|status| {
            div()
                .caption()
                .text_color(self.theme.danger)
                .child(status.clone())
        })
    }

    /// A card's head: a mark, what it is about, and a line under it.
    fn cleanup_head(&self, mark: AnyElement, title: String, detail: String) -> gpui::Div {
        let theme = &self.theme;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S3))
            .child(
                div()
                    .size(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(crate::theme::radius::MEDIUM))
                    .bg(theme.fill)
                    .child(mark),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().strong().child(title))
                    .child(div().caption().text_color(theme.ink_2).child(detail)),
            )
    }

    /// Offers to keep a move the user made three times as a rule.
    fn render_cleanup_learning(
        &self,
        mut body: gpui::Div,
        rule: &Rule,
        examples: &[String],
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mark = svg()
            .path(icons::BROOM)
            .size(px(18.))
            .text_color(self.theme.ink_2)
            .into_any_element();
        body = body.child(self.cleanup_head(mark, "Remember this?".into(), rule.words.clone()));
        for example in examples {
            body = body.child(
                div()
                    .caption()
                    .text_color(self.theme.ink_2)
                    .truncate()
                    .child(example.clone()),
            );
        }
        body.child(
            div()
                .flex()
                .justify_end()
                .gap(px(ui::GAP * 1.5))
                .child(self.cleanup_button(
                    "cleanup-learn-dismiss",
                    "Not now",
                    cx,
                    |shell, _, cx| {
                        shell.cleanup.learned = None;
                        cx.notify();
                    },
                ))
                .child(self.cleanup_button_styled(
                    "cleanup-learn",
                    "Review rule",
                    CleanupButtonStyle::Secondary,
                    cx,
                    |shell, _, cx| {
                        if let Some((rule, _)) = shell.cleanup.learned.take() {
                            shell.cleanup.panel = Some(Panel::Confirm(rule, None));
                            cx.notify();
                        }
                    },
                )),
        )
    }
}
