//! A started thread's page: the turns and the tabs the agent drives in one
//! scrolling column, from the top, and the prompt box with its queue or a
//! read-only footer under it.

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// Lanes are the scroll's direct children, so a new sign-in card can be
/// scrolled to with its header in view.
fn lane() -> gpui::Div {
    div()
        .w_full()
        .max_w(px(COLUMN + 2. * space::S6))
        .flex_none()
        .px(px(space::S6))
        .flex()
        .flex_col()
        .gap(px(space::S8))
}

impl ThreadView {
    /// While a turn runs, Codex takes the words into it; Claude can't, so
    /// they wait for its turn to end and go as the next one.
    pub(super) fn during_run(
        &mut self,
        text: String,
        attachments: Vec<Attachment>,
        cx: &mut Context<Self>,
    ) {
        if self.thread.provider == "claude" {
            let (id, pick) = (self.thread.id.clone(), self.pick.clone());
            let _ = self.shell.update(cx, |shell, cx| {
                shell.queue_follow_up(&id, text, attachments, pick, cx);
            });
            cx.notify();
            return;
        }
        let text = with_page_addresses(text, &attachments);
        self.request(json!({ "method": "steer", "text": text }), cx);
    }

    /// A Claude turn ended with follow-ups still queued: the shell sends
    /// them when it finished; otherwise they go back in the box with their
    /// pages, for the user to send or drop.
    pub(super) fn settle_queue(&mut self, cx: &mut Context<Self>) {
        // The shell sends a finished turn's queue, and one "Send now"
        // stopped; only a stopped or failed turn's comes back to the box.
        if self.queued.as_ref().is_some_and(|queued| queued.now)
            || self.transcript.status == "completed"
        {
            return;
        }
        let id = self.thread.id.clone();
        let Ok(Some(queued)) = self.shell.update(cx, |shell, _| shell.take_queued(&id)) else {
            return;
        };
        self.queued = None;
        if !self.can_compose() {
            return;
        }
        let typed = self.prompt.read(cx).plain_text().trim().to_owned();
        let text = std::iter::once(queued.texts.join("\n\n"))
            .chain((!typed.is_empty()).then_some(typed))
            .collect::<Vec<_>>()
            .join("\n\n");
        self.prompt.update(cx, |input, cx| {
            input.set_text(&text, cx);
            for attachment in queued.attachments {
                input.insert_chip(attachment, cx);
            }
        });
        if let Some(pick) = queued.pick {
            self.pick = pick;
        }
    }

    /// Retry: the failed turn's prompt again, with the tabs it had that are
    /// still open.
    pub(super) fn follow_up(&mut self, text: String, tabs: Vec<Tab>, cx: &mut Context<Self>) {
        if !self.can_compose() {
            return;
        }
        let attachments = tabs
            .into_iter()
            .filter_map(|tab| self.context.tabs.iter().find(|open| open.tab == tab))
            .map(|open| Attachment {
                source: Source::Tab(open.tab),
                url: open.url.clone(),
                title: open.title.clone(),
                icon: open.icon.clone(),
            })
            .collect();
        self.request_error = None;
        THINKING_LOGGED.store(0, Ordering::Relaxed);
        self.thread.provider = self.pick.choice.provider.clone();
        let (thread, pick) = (self.thread.clone(), self.pick.clone());
        let _ = self.shell.update(cx, |shell, cx| {
            shell.send_prompt(thread, text, attachments, pick, false, cx);
        });
        cx.notify();
    }

    /// Settings › AI opens over the page, which closes it; the prompt and
    /// its tabs wait in the shell and start the thread once an account
    /// connects, as an Ask from the command bar does.
    pub(super) fn send_after_connecting(
        &self,
        text: String,
        attachments: &[Attachment],
        cx: &mut Context<Self>,
    ) {
        let tabs = attachments
            .iter()
            .filter_map(|page| match page.source {
                Source::Tab(tab) => Some(tab),
                _ => None,
            })
            .collect();
        let context = crate::command_bar::ask::AskContext {
            tabs,
            model: Some(self.pick.choice.clone()),
        };
        let _ = self
            .shell
            .update(cx, |shell, _| shell.wait_for_account(text, context));
    }

    pub(super) fn open_url(&self, url: &str, cx: &mut App) {
        let url = url.to_owned();
        let _ = self.shell.update(cx, |shell, cx| shell.open_tab(&url, cx));
    }

    pub(super) fn model_name(&self, provider: &str, model: &str) -> String {
        let instance = self.context.instances.iter().find(|i| i.id == provider);
        let models = instance
            .map(|instance| instance.models.as_slice())
            .unwrap_or_default();
        models
            .iter()
            .find(|m| m.id == model)
            .or_else(|| models.iter().find(|m| model.is_empty() && m.default))
            .map(|m| m.name.clone())
            .unwrap_or_else(|| match (provider, model) {
                ("fake", _) => "Recorded Codex".into(),
                (_, "") | (_, "default") => {
                    instance.map_or("the default model".into(), |i| i.name.clone())
                }
                (_, model) => model.into(),
            })
    }

    /// The lab one run went to, which may not be the thread's current one.
    pub(super) fn sent_provider<'a>(&'a self, sent: &'a crate::ai::Sent) -> &'a str {
        if sent.provider.is_empty() {
            &self.thread.provider
        } else {
            &sent.provider
        }
    }

    /// The scroll's children, each one lane of the reading column.
    fn lanes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme.clone();
        let count = self.transcript.turns.len();
        let turns: Vec<AnyElement> = self
            .transcript
            .turns
            .clone()
            .iter()
            .enumerate()
            .map(|(index, turn)| self.turn(index, turn, index + 1 == count, cx))
            .collect();
        let approvals: Vec<AnyElement> = if self.can_reply {
            (0..self.transcript.approvals.len())
                .map(|index| self.approval(index, cx))
                .collect()
        } else {
            Vec::new()
        };
        let has_history = !turns.is_empty() || !approvals.is_empty();
        // The tabs the agent drives, under the latest turn. A4c's live view
        // replaces these rows here.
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
                self.scroll.scroll_to_top_of_item(usize::from(has_history));
            } else {
                window.request_animation_frame();
            }
        }
        let opening = count == 0 && self.request_error.is_none();
        let error = self
            .request_error
            .clone()
            .filter(|_| self.transcript.error.is_none());
        let mut lanes = Vec::new();
        if has_history {
            lanes.push(
                lane()
                    .children(turns)
                    .children(approvals)
                    .into_any_element(),
            );
        }
        if !work.is_empty() {
            lanes.push(lane().gap(px(space::S3)).children(work).into_any_element());
        }
        if opening || error.is_some() {
            lanes.push(
                lane()
                    .when(opening, |lane| {
                        lane.child(self.step_line(
                            "opening".into(),
                            "Thinking",
                            None,
                            "running",
                            cx,
                        ))
                    })
                    .children(error.map(|error| div().text_color(theme.ink_2).child(error)))
                    .into_any_element(),
            );
        }
        lanes
    }

    /// Instead of the prompt box while AI is off, or under an outside
    /// agent's session, which the user can only stop.
    fn read_only_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let outside = self.can_reply && self.outside();
        div()
            .flex_none()
            .w_full()
            .max_w(px(COLUMN + 2. * space::S6))
            .mx_auto()
            .px(px(space::S6))
            .pb(px(space::S6))
            .child(
                div()
                    .min_h(px(space::S12))
                    .px(px(space::S4))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .rounded(px(radius::LARGE))
                    .bg(theme.fill)
                    .body()
                    .text_color(theme.ink_2)
                    .child(div().flex_1().min_w_0().child(if outside {
                        "An outside agent runs this thread"
                    } else {
                        "AI is off"
                    }))
                    .when(outside && self.running(), |footer| {
                        footer.child(
                            Button::secondary("stop-outside", "Stop", theme)
                                .icon(icons::STOP)
                                .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_footer(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if !self.can_compose() {
            return self.read_only_footer(cx);
        }
        div()
            .flex_none()
            .w_full()
            .px(px(space::S6))
            .pb(px(space::S5))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(space::S2))
            .children(self.render_queue(cx))
            .child(self.render_prompt_box(false, window, cx))
            .into_any_element()
    }

    /// Follow-ups that wait for a Claude turn, as T3 Code shows them:
    /// right-aligned outlines over the box, each sent now, edited or
    /// removed.
    fn render_queue(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let queued = self
            .queued
            .as_ref()
            .filter(|queued| !queued.texts.is_empty())?;
        let theme = &self.theme;
        let choice = queued
            .pick
            .as_ref()
            .map_or(&self.pick.choice, |pick| &pick.choice);
        let model = self.model_name(&choice.provider, &choice.model);
        let action = |id: String, icon: &'static str, label: &'static str| {
            ui::IconButton::new(SharedString::from(id), icon, label, theme)
        };
        let bubbles = queued.texts.iter().enumerate().map(|(index, text)| {
            let id = self.thread.id.clone();
            let (edit_id, remove_id) = (id.clone(), id.clone());
            div()
                .id(SharedString::from(format!("queued-{index}")))
                .relative()
                .children(super::trace(format!("queued-{index}")))
                .max_w(gpui::relative(0.8))
                .pl(px(space::S4))
                .pr(px(space::S1))
                .py(px(space::S1))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .rounded(px(radius::LARGE + 2.))
                .border_1()
                .border_color(theme.line_strong)
                .body()
                .text_color(theme.ink)
                .child(div().min_w_0().truncate().child(text.clone()))
                .when(index == 0, |bubble| {
                    bubble.child(
                        Button::secondary("queued-send-now", "Send now", theme)
                            .icon(icons::SEND)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let _ = this
                                    .shell
                                    .update(cx, |shell, cx| shell.send_queued_now(&id, cx));
                            })),
                    )
                })
                .child(
                    action(
                        format!("queued-edit-{index}"),
                        icons::EDIT,
                        "Edit in the box",
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.edit_queued(&edit_id, index, window, cx)
                    })),
                )
                .child(
                    action(
                        format!("queued-remove-{index}"),
                        icons::CLOSE,
                        "Remove from the queue",
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let _ = this
                            .shell
                            .update(cx, |shell, cx| shell.remove_queued(&remove_id, index, cx));
                    })),
                )
        });
        let count = queued.texts.len();
        Some(
            div()
                .w_full()
                .max_w(px(COLUMN))
                .flex()
                .flex_col()
                .items_end()
                .gap(px(space::S2 - 2.))
                .child(
                    div()
                        .pr(px(space::S1))
                        .caption()
                        .text_color(theme.ink_3)
                        .child(format!("Sends when {model} finishes \u{b7} {count} queued")),
                )
                .children(bubbles)
                .into_any_element(),
        )
    }

    /// A queued follow-up back in the box, with the queue's pages once it
    /// is the last.
    fn edit_queued(&mut self, id: &str, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(Some((text, attachments))) = self
            .shell
            .update(cx, |shell, cx| shell.take_queued_text(id, index, cx))
        else {
            return;
        };
        // Whatever is being typed stays, after the queued words, with its
        // chips.
        let (typed, chips): (String, Vec<Attachment>) = {
            let input = self.prompt.read(cx);
            (
                input.plain_text().trim().to_owned(),
                input.attachments().cloned().collect(),
            )
        };
        let text = if typed.is_empty() {
            text
        } else {
            format!("{text}\n\n{typed}")
        };
        self.prompt.update(cx, |input, cx| {
            input.set_text(&text, cx);
            for attachment in chips.into_iter().chain(attachments) {
                input.insert_chip(attachment, cx);
            }
        });
        window.focus(&self.prompt.focus_handle(cx));
        cx.notify();
    }

    pub(super) fn render_conversation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lanes = self.lanes(window, cx);
        div()
            .flex_1()
            .min_h_0()
            // Clear of the close button, which a narrow column runs under.
            .pt(px(space::S8 + space::S2))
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
                    .pb(px(space::S8))
                    .gap(px(space::S8))
                    .children(lanes),
            )
            .child(self.render_footer(window, cx))
            .into_any_element()
    }
}

/// A steer carries words only, so pages given with `@` go by title and
/// address for the agent to open.
fn with_page_addresses(text: String, attachments: &[Attachment]) -> String {
    let lines: Vec<String> = attachments
        .iter()
        .filter(|page| !matches!(page.source, Source::File { .. }))
        .map(|page| format!("- {} ({})", page.title, page.url))
        .collect();
    if lines.is_empty() {
        text
    } else {
        format!("{text}\n\nPages:\n{}", lines.join("\n"))
    }
}

/// "Sent to Sol: 2 pages", or just "Sent to Sol".
pub(super) fn sent_label(model: &str, pages: usize) -> String {
    match pages {
        0 => format!("Sent to {model}"),
        1 => format!("Sent to {model}: 1 page"),
        n => format!("Sent to {model}: {n} pages"),
    }
}

/// When the "Thinking" log last fired. The line's spinner repaints every
/// frame, so it logs once a second, and again at once for a new page or turn.
pub(super) static THINKING_LOGGED: AtomicU64 = AtomicU64::new(0);

/// With the fake provider, logs when a "Thinking" line first paints, which
/// the AI latency check measures.
pub(super) fn thinking_probe() -> Option<AnyElement> {
    (std::env::var("JAAL_AI_PROVIDER").as_deref() == Ok("fake")).then(|| {
        gpui::canvas(
            |_, _, _| (),
            |bounds, (), _, _| {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64;
                if bounds.size.height > px(0.)
                    && now.saturating_sub(THINKING_LOGGED.load(Ordering::Relaxed)) >= 1000
                {
                    THINKING_LOGGED.store(now, Ordering::Relaxed);
                    crate::log(&format!("ui: Thinking painted at {now}"));
                }
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steer_names_its_pages_but_not_its_files() {
        let page = |source, url: &str| Attachment {
            source,
            url: url.into(),
            title: "Pricing".into(),
            icon: None,
        };
        let text = with_page_addresses(
            "also compare these".into(),
            &[
                page(Source::Page, "https://vercel.com/pricing"),
                page(
                    Source::File {
                        text: "notes".into(),
                    },
                    "file:///notes.txt",
                ),
            ],
        );
        assert_eq!(
            text,
            "also compare these\n\nPages:\n- Pricing (https://vercel.com/pricing)"
        );
        assert_eq!(with_page_addresses("hi".into(), &[]), "hi");
    }
}
