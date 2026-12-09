use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use serde_json::json;

use super::ThreadView;
use crate::{
    theme::{Theme, TypeScale, radius, size, space},
    ui,
};

/// Lanes are the scroll's direct children, so a new sign-in card can be
/// scrolled to with its header in view.
fn lane() -> gpui::Div {
    div()
        .w_full()
        .max_w(px(760.))
        .flex_none()
        .px(px(space::S6))
        .flex()
        .flex_col()
        .gap(px(space::S4 + 2.))
}

impl ThreadView {
    fn status(&self) -> &str {
        let transcript = &self.transcript;
        let waiting = !transcript.approvals.is_empty()
            || transcript
                .browser
                .iter()
                .any(|work| !work.approvals.is_empty() || work.sign_in.is_some());
        match transcript.status.as_str() {
            "" if self.request_error.is_none() => "Thinking…",
            "running" if waiting => "Waiting for approval",
            "running" if transcript.browser_step.is_some() => {
                transcript.browser_step.as_deref().unwrap_or_default()
            }
            "running"
                if transcript
                    .messages
                    .last()
                    .is_some_and(|(role, _)| role == "assistant") =>
            {
                "Responding…"
            }
            "running" => "Thinking…",
            "cancelled" | "interrupted" => "Stopped",
            "failed" => "Reply failed",
            _ => "",
        }
    }

    /// Who wrote a reply: an outside session's messages come from the
    /// agent, which its title names.
    fn author(&self) -> String {
        match self.thread.provider.as_str() {
            "outside" => "Outside agent".into(),
            "fake" => "Recorded Codex".into(),
            _ => self.pick.label(&self.instances).0,
        }
    }

    fn render_heading(&self) -> impl IntoElement {
        let theme = &self.theme;
        let (model, effort) = self.pick.label(&self.instances);
        let outside = self.thread.provider == "outside";
        lane().pt(px(space::S2)).child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .child(
                    div()
                        .heading()
                        .text_color(theme.ink)
                        .child(self.thread.title.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S2 - 2.))
                        .caption()
                        .text_color(theme.ink_3)
                        .when(!outside, |meta| {
                            meta.child(crate::ai::model_menu::logo(
                                &self.thread.provider,
                                theme.dark,
                                size::ICON - 2.,
                            ))
                        })
                        .child(if outside { self.author() } else { model })
                        .children(
                            effort
                                .filter(|_| !outside)
                                .map(|effort| format!("\u{b7} {effort}")),
                        ),
                ),
        )
    }

    fn render_messages(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let outside = self.thread.provider == "outside";
        let author = self.author();
        let mut rows: Vec<AnyElement> = self
            .transcript
            .messages
            .iter()
            .enumerate()
            .map(|(index, (role, text))| {
                if role == "rewind" {
                    return self.rewind_receipt(index, text, cx).into_any_element();
                }
                let user = role == "user";
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(space::S1))
                    .px(px(space::S4))
                    .py(px(space::S3))
                    .when(user, |view| view.rounded(px(radius::LARGE)).bg(theme.fill))
                    .child(
                        div()
                            .caption()
                            .text_color(theme.ink_3)
                            .child(if user && !outside {
                                "You".into()
                            } else if role == "browser" {
                                "Browser".into()
                            } else {
                                author.clone()
                            }),
                    )
                    .child(div().min_w_0().whitespace_normal().child(text.clone()))
                    .into_any_element()
            })
            .collect();
        rows.extend(self.render_approvals(cx));
        rows
    }

    fn render_approvals(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        self.transcript
            .approvals
            .iter()
            .filter(|_| self.can_reply)
            .enumerate()
            .map(|(index, request)| {
                let accept_id = request.id.clone();
                let decline_id = request.id.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S2))
                    .rounded(px(radius::LARGE))
                    .border_1()
                    .border_color(theme.line)
                    .p(px(space::S3 + 2.))
                    .child(div().strong().child(request.title.clone()))
                    .child(request.detail.clone())
                    .child(
                        div()
                            .flex()
                            .gap(px(space::S2))
                            .child(ui::Button::secondary(("deny-ai", index), "Decline", theme).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.request(json!({ "method": "answer", "requestId": decline_id, "accept": false }), cx);
                                }),
                            ))
                            .child(ui::Button::primary(("allow-ai", index), "Approve once", theme).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.request(json!({ "method": "answer", "requestId": accept_id, "accept": true }), cx);
                                }),
                            )),
                    )
                    .into_any_element()
            })
            .collect()
    }

    fn render_footer(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        if !self.can_reply {
            return div()
                .px(px(space::S6))
                .py(px(space::S3 + 2.))
                .border_t_1()
                .border_color(theme.line)
                .text_color(theme.ink_3)
                .child("AI is off")
                .into_any_element();
        }
        if self.thread.provider == "outside" {
            return div()
                .p(px(space::S4))
                .when(self.running(), |footer| {
                    footer.child(
                        ui::Button::secondary("stop-outside", "Stop", theme)
                            .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                    )
                })
                .into_any_element();
        }
        div()
            .flex_none()
            .w_full()
            .px(px(space::S6))
            .pb(px(space::S5))
            .flex()
            .justify_center()
            .child(self.render_prompt_box(false, window, cx))
            .into_any_element()
    }

    pub(super) fn render_conversation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let status = self.status().to_owned();
        let has_history =
            !self.transcript.messages.is_empty() || !self.transcript.approvals.is_empty();
        let work = crate::thread_browser_view::work_rows(
            &self.transcript.browser,
            &self.thread.id,
            &self.shell,
            &theme,
        );
        // GPUI measures "top of item" against the scroll's bounds from the
        // last frame, which are empty on the thread's first frame; scrolling
        // then would land at the bottom. Wait a frame for real bounds.
        if self.reveal_sign_in && !work.is_empty() {
            if self.scroll.bounds().size.height > px(0.) {
                self.reveal_sign_in = false;
                self.scroll
                    .scroll_to_top_of_item(1 + usize::from(has_history));
            } else {
                window.request_animation_frame();
            }
        }
        let error = self
            .request_error
            .clone()
            .or_else(|| self.transcript.error.clone());
        let messages = self.render_messages(cx);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("ai-transcript")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .pt(px(space::S4))
                    .pb(px(space::S8))
                    .gap(px(space::S4 + 2.))
                    .child(self.render_heading())
                    .when(has_history, |view| view.child(lane().children(messages)))
                    .when(!work.is_empty(), |view| view.child(lane().children(work)))
                    .when(!status.is_empty() || error.is_some(), |view| {
                        view.child(
                            lane()
                                .when(!status.is_empty(), |view| {
                                    view.child(status_line(&status, &theme))
                                })
                                .children(error.map(|error| {
                                    div().px(px(space::S4)).text_color(theme.ink_2).child(error)
                                })),
                        )
                    }),
            )
            .child(self.render_footer(window, cx))
            .into_any_element()
    }
}

/// The thread's status. With the fake provider it logs when "Thinking…"
/// first paints, which the AI latency check measures.
fn status_line(status: &str, theme: &Theme) -> impl IntoElement {
    div()
        .relative()
        .px(px(space::S4))
        .text_color(theme.ink_3)
        .child(status.to_owned())
        .when(
            status == "Thinking…" && std::env::var("JAAL_AI_PROVIDER").as_deref() == Ok("fake"),
            |line| {
                line.child(
                    gpui::canvas(
                        |_, _, _| (),
                        |bounds, (), _, _| {
                            if bounds.size.height > px(0.) {
                                let now = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_millis();
                                crate::log(&format!("ui: Thinking painted at {now}"));
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            },
        )
}
