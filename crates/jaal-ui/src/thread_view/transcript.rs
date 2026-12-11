//! A thread's turns: the prompt, one quiet line per step, receipts, the reply, what was sent, and approvals.

use super::{
    conversation::{sent_label, thinking_probe},
    *,
};

impl ThreadView {
    pub(super) fn favicon(&self, url: &str, size: f32) -> AnyElement {
        let favicons = &self.favicons;
        favicons.render_page(
            "thread",
            url,
            favicons.image(url).as_ref(),
            Ground::of(&self.theme),
            size,
        )
    }

    pub(super) fn prompt_bubble(
        &self,
        id: &str,
        text: &str,
        pages: &[(String, String)],
    ) -> AnyElement {
        let theme = &self.theme;
        div()
            .flex()
            .justify_end()
            .child(
                div()
                    .min_w_0()
                    .max_w(px(COLUMN * 0.75))
                    .px(px(space::S4))
                    .py(px(space::S3))
                    .flex()
                    .flex_col()
                    .gap(px(space::S2))
                    .rounded(px(radius::LARGE))
                    .bg(theme.fill)
                    .body()
                    .child(div().whitespace_normal().child(text.to_owned()))
                    .when(!pages.is_empty(), |bubble| {
                        bubble.child(div().flex().flex_wrap().gap(px(space::S1)).children(
                            pages.iter().enumerate().map(|(index, (title, url))| {
                                div()
                                    .id(SharedString::from(format!("{id}-page-{index}")))
                                    .h(px(size::CHIP + space::S1))
                                    .px(px(space::S2))
                                    .flex()
                                    .items_center()
                                    .gap(px(space::S1))
                                    .rounded(px(radius::SMALL))
                                    .bg(theme.surface)
                                    .caption()
                                    .text_color(theme.ink_2)
                                    .child(self.favicon(url, 12.))
                                    .child(div().max_w(px(220.)).truncate().child(title.clone()))
                            }),
                        ))
                    }),
            )
            .into_any_element()
    }

    /// Under a prompt, quietly: the model it went to and when, since the
    /// page has no heading to say it.
    fn prompt_caption(&self, turn: &Turn) -> Option<AnyElement> {
        let theme = &self.theme;
        let sent = turn.sent.as_ref()?;
        let model = self.model_name(self.sent_provider(sent), &sent.model);
        let when = (turn.started > 0)
            .then(|| crate::library::clock_12(turn.started / 1000, crate::library::local_offset()));
        Some(
            div()
                .flex()
                .justify_end()
                .items_center()
                .gap(px(space::S1 + 2.))
                .caption()
                .text_color(theme.ink_3)
                .child(crate::ai::model_menu::logo(
                    self.sent_provider(sent),
                    theme.dark,
                    size::ICON - 4.,
                ))
                .child(match when {
                    Some(when) => format!("{model} \u{b7} {when}"),
                    None => model,
                })
                .into_any_element(),
        )
    }

    pub(super) fn step_line(
        &self,
        id: String,
        title: &str,
        url: Option<&str>,
        status: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let hover = theme.fill_hover;
        let running = matches!(status, "running" | "waiting");
        let mark = match status {
            "running" => ui::spinner(SharedString::from(format!("{id}-spin")), theme.ink_2),
            "waiting" => div()
                .size(px(size::ICON))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(space::S2))
                        .rounded_full()
                        .bg(theme.folder(crate::sidebar::FolderColor::Amber)),
                )
                .into_any_element(),
            "failed" => ui::icon(icons::CLOSE, theme.ink_3).into_any_element(),
            _ => ui::icon(icons::CHECK, theme.ink_3).into_any_element(),
        };
        let lead = match url {
            Some(url) => self.favicon(url, size::ICON),
            None if title.starts_with("Search") => {
                ui::icon(icons::SEARCH, theme.ink_3).into_any_element()
            }
            // Thinking, commands and tools: the words say what it is, and
            // the empty slot keeps the text in line.
            None => div().size(px(size::ICON)).flex_none().into_any_element(),
        };
        let link = url.map(str::to_owned);
        let probe = (title == "Thinking").then(thinking_probe).flatten();
        div()
            .id(SharedString::from(id))
            .relative()
            .h(px(ui::MENU_ITEM))
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .body()
            .text_color(if running { theme.ink } else { theme.ink_2 })
            .child(mark)
            .child(lead)
            .child(div().min_w_0().truncate().child(title.to_owned()))
            .children(probe)
            .when_some(link, |line, url| {
                line.cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_url(&url, cx)))
            })
            .into_any_element()
    }

    pub(super) fn sent_line(&self, turn: &Turn, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sent = turn.sent.as_ref()?;
        let theme = &self.theme;
        let ink_2 = theme.ink_2;
        let model = self.model_name(self.sent_provider(sent), &sent.model);
        let open = self.sent_open.as_ref() == Some(&turn.run);
        let run = turn.run.clone();
        let text: SharedString = sent.text.clone().into();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .child(
                    div()
                        .id(SharedString::from(format!("sent-{}", turn.run)))
                        .flex()
                        .items_center()
                        .gap(px(space::S1))
                        .cursor_pointer()
                        .caption()
                        .text_color(theme.ink_3)
                        .hover(move |style| style.text_color(ink_2))
                        .child(sent_label(&model, sent.pages.len()))
                        .child(ui::icon(
                            if open {
                                icons::CHEVRON_DOWN
                            } else {
                                icons::CHEVRON
                            },
                            theme.ink_3,
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sent_open = if this.sent_open.as_ref() == Some(&run) {
                                None
                            } else {
                                Some(run.clone())
                            };
                            cx.notify();
                        })),
                )
                .when(open, |line| {
                    line.child(
                        div()
                            .flex()
                            .flex_col()
                            .rounded(px(radius::MEDIUM))
                            .bg(theme.surface_2)
                            .child(
                                div()
                                    .h(px(space::S8))
                                    .pl(px(space::S3))
                                    .pr(px(space::S1))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .caption()
                                    .text_color(theme.ink_3)
                                    .child("The prompt and pages this run sent")
                                    .child(
                                        Button::ghost(
                                            SharedString::from(format!("copy-sent-{}", turn.run)),
                                            "Copy",
                                            theme,
                                        )
                                        .on_click(
                                            move |_, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    text.to_string(),
                                                ))
                                            },
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("sent-text-{}", turn.run)))
                                    .max_h(px(240.))
                                    .overflow_y_scroll()
                                    .px(px(space::S3))
                                    .pb(px(space::S3))
                                    .font_family(crate::theme::MONO)
                                    .caption()
                                    .text_color(theme.ink_2)
                                    .whitespace_normal()
                                    .child(sent.text.clone()),
                            ),
                    )
                })
                .into_any_element(),
        )
    }

    fn reply_blocks(&self, index: usize, reply: &str) -> Rc<Vec<markdown::Block>> {
        let mut replies = self.replies.borrow_mut();
        match replies.get(&index) {
            Some((text, blocks)) if text == reply => blocks.clone(),
            _ => {
                let blocks = Rc::new(markdown::parse(reply));
                replies.insert(index, (reply.to_owned(), blocks.clone()));
                blocks
            }
        }
    }

    pub(super) fn turn(
        &self,
        index: usize,
        turn: &Turn,
        last: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let id = format!("turn-{index}");
        let pages: Vec<(String, String)> = turn
            .sent
            .iter()
            .flat_map(|sent| &sent.pages)
            .map(|page| (page.title.clone(), page.url.clone()))
            .collect();
        let running = turn.status == "running";
        let activity = if last { self.activity(turn) } else { None };
        let on_link: reply::OnLink = {
            let view = cx.entity().downgrade();
            Rc::new(move |url: &str, _: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |this, cx| this.open_url(url, cx));
            })
        };
        let mut column = div()
            .flex()
            .flex_col()
            .gap(px(space::S4))
            .child(if self.outside() {
                div()
                    .caption()
                    .text_color(theme.ink_3)
                    .child(started_by(
                        &turn.prompt,
                        turn.started,
                        crate::library::local_offset(),
                    ))
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S1 + 2.))
                    .child(self.prompt_bubble(&id, &turn.prompt, &pages))
                    .children(self.prompt_caption(turn))
                    .into_any_element()
            })
            .children(turn.steers.iter().enumerate().map(|(steer, text)| {
                self.prompt_bubble(&format!("{id}-steer-{steer}"), text, &[])
            }));
        if !turn.steps.is_empty() || activity.is_some() {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .children(turn.steps.iter().enumerate().map(|(step, line)| {
                        self.step_line(
                            format!("{id}-step-{step}"),
                            &line.title,
                            line.url.as_deref(),
                            &line.status,
                            cx,
                        )
                    }))
                    .when_some(activity, |steps, (title, status)| {
                        steps.child(self.step_line(
                            format!("{id}-activity"),
                            &title,
                            None,
                            status,
                            cx,
                        ))
                    }),
            );
        }
        column = column.children(
            turn.receipts
                .iter()
                .map(|receipt| self.receipt(receipt, cx)),
        );
        if !turn.reply.is_empty() {
            column = column.child(reply::render(
                &format!("{id}-reply"),
                &self.reply_blocks(index, &turn.reply),
                theme,
                &on_link,
            ));
        }
        column = column.children(self.failure(&id, turn, last, cx));
        if !running {
            column = column.children(self.sent_line(turn, cx));
        }
        column.into_any_element()
    }

    pub(super) fn approval(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let request = &self.transcript.approvals[index];
        let (accept, deny) = (request.id.clone(), request.id.clone());
        div()
            .flex()
            .flex_col()
            .gap(px(space::S3))
            .p(px(space::S4))
            .rounded(px(radius::LARGE))
            .border_1()
            .border_color(theme.line_strong)
            .bg(theme.surface)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(
                        div()
                            .size(px(space::S2))
                            .rounded_full()
                            .bg(theme.folder(crate::sidebar::FolderColor::Amber)),
                    )
                    .child(div().body().strong().child(request.title.clone())),
            )
            .when(!request.detail.is_empty(), |card| {
                card.child(
                    div()
                        .body()
                        .text_color(theme.ink_2)
                        .whitespace_normal()
                        .child(request.detail.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .gap(px(space::S2))
                    .child(
                        Button::primary(
                            SharedString::from(format!("allow-ai-{index}")),
                            "Approve once",
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let answer =
                                json!({ "method": "answer", "requestId": accept, "accept": true });
                            this.request(answer, cx);
                        })),
                    )
                    .child(
                        Button::secondary(
                            SharedString::from(format!("deny-ai-{index}")),
                            "Deny",
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let answer =
                                json!({ "method": "answer", "requestId": deny, "accept": false });
                            this.request(answer, cx);
                        })),
                    ),
            )
            .into_any_element()
    }

    /// What the latest turn is doing now that its steps don't show, as a
    /// step line's title and status.
    fn activity(&self, turn: &Turn) -> Option<(String, &'static str)> {
        if turn.status != "running" {
            return None;
        }
        let waiting = !self.transcript.approvals.is_empty()
            || self
                .transcript
                .browser
                .iter()
                .any(|work| !work.approvals.is_empty() || work.sign_in.is_some());
        if waiting {
            return Some(("Waiting for approval".into(), "waiting"));
        }
        if let Some(step) = &self.transcript.browser_step {
            return Some((step.clone(), "running"));
        }
        (turn.reply.is_empty() && !turn.steps.iter().any(|step| step.status == "running"))
            .then(|| ("Thinking".into(), "running"))
    }

    /// What Rewind or the browser handed the model during a turn.
    fn receipt(&self, receipt: &Receipt, cx: &mut Context<Self>) -> AnyElement {
        if receipt.role == "rewind" {
            return self
                .rewind_receipt(receipt.index, &receipt.text, cx)
                .into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .child(ui::section_header("Browser", &self.theme))
            .child(
                div()
                    .px(px(space::S2))
                    .body()
                    .text_color(self.theme.ink_2)
                    .whitespace_normal()
                    .child(receipt.text.clone()),
            )
            .into_any_element()
    }

    /// A failed or stopped turn says so; the last one offers Retry.
    fn failure(
        &self,
        id: &str,
        turn: &Turn,
        last: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !matches!(turn.status.as_str(), "failed" | "interrupted" | "cancelled") {
            return None;
        }
        let theme = &self.theme;
        let retry = turn.prompt.clone();
        // Retry gives back the tabs the turn had, while they are still open.
        let tabs: Vec<Tab> = turn
            .sent
            .iter()
            .flat_map(|sent| &sent.pages)
            .filter_map(|page| {
                self.context
                    .tabs
                    .iter()
                    .find(|open| open.url == page.url)
                    .map(|open| open.tab)
            })
            .collect();
        let words = match (turn.status.as_str(), &turn.error) {
            ("failed", Some(error)) => error.clone(),
            ("failed", None) => "The reply failed.".into(),
            _ => "Stopped.".into(),
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .body()
                .text_color(theme.ink_2)
                .child(div().min_w_0().child(words))
                .when(last && self.can_compose(), |line| {
                    line.child(
                        Button::ghost(SharedString::from(format!("{id}-retry")), "Retry", theme)
                            .icon(icons::RELOAD)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.follow_up(retry.clone(), tabs.clone(), cx)
                            })),
                    )
                })
                .into_any_element(),
        )
    }
}

/// The quiet first line of an outside session. Its prompt is the session
/// title, "{agent} session", which the agent never said to the user.
fn started_by(prompt: &str, started: i64, offset: i64) -> String {
    let agent = prompt.strip_suffix(" session").unwrap_or(prompt);
    if started > 0 {
        format!(
            "Started by {agent} · {}",
            crate::library::clock_12(started / 1000, offset)
        )
    } else {
        format!("Started by {agent}")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn outside_sessions_open_with_who_started_them_and_when() {
        let three_forty_two_pm = (15 * 3600 + 42 * 60) * 1000;
        assert_eq!(
            super::started_by("jaal CLI session", three_forty_two_pm, 0),
            "Started by jaal CLI · 3:42 PM"
        );
        assert_eq!(
            super::started_by("Claude Code session", 0, 0),
            "Started by Claude Code"
        );
    }
}
