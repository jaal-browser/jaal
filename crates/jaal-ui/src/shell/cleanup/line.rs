//! Today's line while Clean up has something to say: the broom at work, what
//! it did with Undo, what it is about to do, or why nothing changed. At rest
//! the line is Today's heading with Clean up and Clear.

use gpui::{Animation, AnimationExt};

use super::*;
use crate::motion;

/// How long what a click did stays on the line, unless its list is open.
const RECEIPT: Duration = Duration::from_secs(30);
/// The same for a run the user didn't start, who may not be looking.
const AUTO_RECEIPT: Duration = Duration::from_mins(10);
const NOTE: Duration = Duration::from_secs(5);
/// Rules alone finish at once; the broom stays this long so the run shows.
const SWEEP_AT_LEAST: Duration = Duration::from_millis(900);
/// One pass of the light along the line.
const LIGHT: Duration = Duration::from_millis(1100);
const LIGHT_WIDTH: f32 = 0.4;

enum Line {
    Working,
    Asking(String),
    Done(String),
    Note(String),
}

impl Shell {
    fn cleanup_line(&self) -> Option<Line> {
        let here = |source| source == self.layout.active_space;
        let cleanup = &self.cleanup;
        match &cleanup.panel {
            Some(Panel::Loading(Working::Tabs(source))) if here(*source) => {
                return Some(Line::Working);
            }
            _ if cleanup.sweeping.is_some_and(here) => return Some(Line::Working),
            Some(Panel::Preview {
                source,
                moves,
                skip,
            }) if here(*source) => {
                let picked = moves
                    .iter()
                    .filter(|item| !skip.contains(&item.candidate.tab));
                let summary = apply::summary(&self.layout, *source, picked, false);
                return Some(Line::Asking(summary));
            }
            None
            | Some(Panel::Details | Panel::Loading(Working::Tabs(_)) | Panel::Preview { .. }) => {}
            Some(_) => return None,
        }
        if let Some(note) = &cleanup.status {
            return Some(Line::Note(note.clone()));
        }
        if cleanup.receipt
            && let Some(undo) = &cleanup.undo
            && here(undo.source)
        {
            let summary = apply::summary(&self.layout, undo.source, undo.moves.iter(), true);
            return Some(Line::Done(summary));
        }
        None
    }

    /// The line's words, for the mock's tests.
    #[cfg(all(test, feature = "mock-test"))]
    pub(crate) fn cleanup_says(&self) -> Option<String> {
        Some(match self.cleanup_line()? {
            Line::Working => "Cleaning up".to_owned(),
            Line::Asking(words) | Line::Done(words) | Line::Note(words) => words,
        })
    }

    #[cfg(all(test, feature = "mock-test"))]
    pub(crate) fn active_today(&self) -> Vec<Tab> {
        self.today_tabs(self.layout.active_space)
    }

    #[cfg(all(test, feature = "mock-test"))]
    pub(crate) fn show_space(&mut self, index: usize, cx: &mut Context<Self>) {
        while self.layout.spaces.len() <= index {
            self.layout.add_space();
        }
        self.set_active_space(self.layout.spaces[index].id, false, cx);
    }

    /// What Today's heading shows in place of "Today", Clean up and Clear.
    pub(in crate::shell) fn render_cleanup_line(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<Vec<AnyElement>> {
        let theme = &self.theme;
        let rule = || div().flex_1().h(px(1.)).bg(theme.line).into_any_element();
        Some(match self.cleanup_line()? {
            Line::Working => {
                let mut line = vec![
                    "Today".into_any_element(),
                    self.render_running_rule(),
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        // Room for the broom to swing beside its words.
                        .gap(px(crate::theme::space::S2))
                        .text_color(theme.ink_2)
                        .child(self.render_sweeping_broom())
                        .child("Cleaning up")
                        .into_any_element(),
                ];
                // Rule moves already made stay undoable while the model works.
                if self.cleanup.receipt && self.cleanup.sweeping.is_none() {
                    line.push(self.render_cleanup_undo(cx));
                }
                line
            }
            Line::Asking(summary) => vec![
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.ink_2)
                    .child(summary)
                    .into_any_element(),
                rule(),
            ],
            Line::Note(note) => vec![
                div().min_w_0().truncate().child(note).into_any_element(),
                rule(),
            ],
            Line::Done(summary) => vec![
                self.render_cleanup_receipt(summary, cx),
                rule(),
                self.render_cleanup_undo(cx),
            ],
        })
    }

    /// What Clean up did, as a button that opens the list of moves.
    fn render_cleanup_receipt(&self, summary: String, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let open = matches!(self.cleanup.panel, Some(Panel::Details));
        let button = div()
            .id("cleanup-receipt")
            .h(px(22.))
            // The words line up with the rows' icons; the hover fill reaches past.
            .ml(px(-6.))
            .px(px(6.))
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(crate::theme::space::S1))
            .rounded(px(crate::theme::radius::SMALL))
            .text_color(if open { theme.ink } else { theme.ink_2 })
            .when(open, |button| button.bg(theme.fill_hover))
            .hover(|button| button.bg(theme.fill_hover).text_color(theme.ink))
            .child(div().min_w_0().truncate().child(summary))
            .child(
                svg()
                    .path(if open { icons::UP } else { icons::CHEVRON_DOWN })
                    .size(px(10.))
                    .flex_none()
                    .text_color(theme.ink_3),
            );
        let label = if open { "Hide moves" } else { "See what moved" };
        self.cleanup_control(button, label.into(), cx, |shell, _, cx| {
            shell.toggle_cleanup_details(cx)
        })
        .into_any_element()
    }

    fn render_cleanup_undo(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let button = div()
            .id("cleanup-undo")
            .h(px(22.))
            .px(px(6.))
            .mr(px(-2.))
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(crate::theme::radius::SMALL))
            .strong()
            .text_color(theme.accent_ink)
            .hover(|button| button.bg(theme.fill_hover))
            .child("Undo");
        self.cleanup_control(button, "Undo".into(), cx, |shell, _, cx| {
            shell.undo_cleanup(cx)
        })
        .into_any_element()
    }

    /// The hairline with a light running along it while Clean up works.
    fn render_running_rule(&self) -> AnyElement {
        let rule = div()
            .relative()
            .flex_1()
            .h(px(1.))
            .overflow_hidden()
            .bg(self.theme.line);
        if motion::reduced() {
            return rule.into_any_element();
        }
        let light = gpui::Hsla::from(self.theme.accent);
        let half = |from: f32, to: f32| {
            div().flex_1().h_full().bg(gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(light.opacity(from), 0.),
                gpui::linear_color_stop(light.opacity(to), 1.),
            ))
        };
        rule.child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(gpui::relative(LIGHT_WIDTH))
                .flex()
                .child(half(0., 1.))
                .child(half(1., 0.))
                .with_animation(
                    "cleanup-light",
                    Animation::new(LIGHT).repeat(),
                    |light, t| light.left(gpui::relative(motion::mix(-LIGHT_WIDTH, 1., t))),
                ),
        )
        .into_any_element()
    }

    pub(crate) fn toggle_cleanup_details(&mut self, cx: &mut Context<Self>) {
        if matches!(self.cleanup.panel, Some(Panel::Details)) {
            self.cleanup.panel = None;
            self.expire_receipt(RECEIPT, cx);
        } else {
            if let Some(undo) = &self.cleanup.undo {
                log(&format!("ui: cleanup details {} moves", undo.moves.len()));
            }
            self.cleanup.panel = Some(Panel::Details);
            self.open_cleanup_list();
        }
        self.hold_rows();
        cx.notify();
    }

    /// Puts what the run did on the line, once the broom has had its moment.
    pub(super) fn show_receipt(&mut self, cx: &mut Context<Self>) {
        self.cleanup.receipt = true;
        self.cleanup.status = None;
        let stay = if self.cleanup.manual {
            RECEIPT
        } else {
            AUTO_RECEIPT
        };
        self.expire_receipt(stay, cx);
        if motion::reduced() {
            return;
        }
        self.cleanup.sweeping = self.cleanup.undo.as_ref().map(|undo| undo.source);
        let run = self.cleanup.receipt_run;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SWEEP_AT_LEAST).await;
            let _ = this.update(cx, |shell, cx| {
                if shell.cleanup.receipt_run == run {
                    shell.cleanup.sweeping = None;
                    shell.cleanup.flight.clear();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Gives the line back to Today after `stay`, or later if its list is open
    /// or the model is still at work then. Undo stays in the options.
    fn expire_receipt(&mut self, stay: Duration, cx: &mut Context<Self>) {
        self.cleanup.receipt_run += 1;
        let run = self.cleanup.receipt_run;
        cx.spawn(async move |this, cx| {
            let mut wait = stay;
            loop {
                cx.background_executor().timer(wait).await;
                wait = RECEIPT;
                let over = this.update(cx, |shell, cx| {
                    let newer = shell.cleanup.receipt_run != run;
                    let in_use = matches!(
                        shell.cleanup.panel,
                        Some(Panel::Details | Panel::Loading(Working::Tabs(_)))
                    );
                    if !newer && !in_use {
                        shell.cleanup.receipt = false;
                        cx.notify();
                    }
                    newer || !in_use
                });
                if over.unwrap_or(true) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Takes the last run off the line, with its broom and its moving rows.
    pub(super) fn clear_receipt(&mut self) {
        self.cleanup.receipt_run += 1;
        self.cleanup.receipt = false;
        self.cleanup.sweeping = None;
        self.cleanup.flight.clear();
    }

    /// Says why nothing changed, for a moment: on the line, or in an open panel.
    pub(super) fn note_cleanup(&mut self, note: &'static str, cx: &mut Context<Self>) {
        self.cleanup.status = Some(note.to_owned());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE).await;
            let _ = this.update(cx, |shell, cx| {
                if shell.cleanup.status.as_deref() == Some(note) {
                    shell.cleanup.status = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
}
