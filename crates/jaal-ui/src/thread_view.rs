use std::collections::HashSet;

use gpui::{
    App, Context, Entity, Focusable, FontWeight, ScrollHandle, Subscription, WeakEntity, Window,
    WindowHandle, actions, div, prelude::*, px,
};

mod rewind;
use jaal_engine::{Engine, NativeView, Placement, ViewOptions};
use serde_json::{Value, json};

use crate::{
    ai::{Thread, Transcript},
    shell::Shell,
    text_input::{TextInput, TextInputEvent},
    theme::{FONT, PAGE_RADIUS, Theme, oklch},
};

actions!(thread_page, [SendPrompt]);

const CONTEXT: &str = "ThreadPage";

/// Ctrl+Enter sends too, so Ctrl+Enter twice from the composer starts a
/// thread with the typed words.
#[cfg(any(target_os = "windows", feature = "mock"))]
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([gpui::KeyBinding::new(
        "secondary-enter",
        SendPrompt,
        Some(CONTEXT),
    )]);
}

pub(crate) struct ThreadView {
    shell: WeakEntity<Shell>,
    thread: Thread,
    theme: Theme,
    transcript: Transcript,
    prompt: Entity<TextInput>,
    scroll: ScrollHandle,
    /// A sign-in card just arrived; scroll its header into view.
    reveal_sign_in: bool,
    request_error: Option<String>,
    can_reply: bool,
    /// Opened by New thread: the first send starts the thread.
    unstarted: bool,
    expanded_rewind: HashSet<usize>,
    _prompt_events: Subscription,
}

impl ThreadView {
    pub fn open(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        thread: Thread,
        theme: Theme,
        placement: Placement,
        cx: &mut App,
    ) -> Option<(WindowHandle<Self>, NativeView)> {
        let window = cx
            .open_window(
                crate::command_bar::child_window_options(1000, 700),
                |window, cx| cx.new(|cx| Self::new(shell, thread, theme, window, cx)),
            )
            .ok()?;
        let native = window
            .update(cx, |_, window, _| crate::native_view(window))
            .ok()?;
        if engine
            .attach_view(engine_window, native, ViewOptions::opaque(placement))
            .is_err()
        {
            let _ = window.update(cx, |_, window, _| window.remove_window());
            return None;
        }
        Some((window, native))
    }

    pub fn new(
        shell: WeakEntity<Shell>,
        thread: Thread,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let prompt = cx.new(|cx| {
            TextInput::new(
                "Ask a follow-up",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            )
        });
        window.focus(&prompt.focus_handle(cx));
        let _prompt_events = cx.subscribe(&prompt, |this: &mut Self, _, event, cx| match event {
            TextInputEvent::Submit(text) => this.submit(text, cx),
            TextInputEvent::Cancel => {
                let _ = this
                    .shell
                    .update(cx, |shell, cx| shell.hide_thread(true, cx));
            }
            TextInputEvent::Changed(_) => {}
        });
        Self {
            shell,
            thread,
            theme,
            prompt,
            scroll: ScrollHandle::new(),
            reveal_sign_in: false,
            _prompt_events,
            transcript: Transcript::default(),
            request_error: None,
            can_reply: false,
            unstarted: false,
            expanded_rewind: HashSet::new(),
        }
    }

    pub fn update(
        &mut self,
        transcript: Transcript,
        theme: Theme,
        can_reply: bool,
        cx: &mut Context<Self>,
    ) {
        let signing_in =
            |transcript: &Transcript| transcript.browser.iter().any(|work| work.sign_in.is_some());
        // A waiting sign-in holds the scroll at its card instead of
        // following new output to the bottom.
        if signing_in(&transcript) {
            self.reveal_sign_in |= !signing_in(&self.transcript);
        } else if self.scroll.max_offset().height + self.scroll.offset().y <= px(32.) {
            self.scroll.scroll_to_bottom();
        }
        self.transcript = transcript;
        self.theme = theme;
        self.can_reply = can_reply;
        cx.notify();
    }

    /// A thread New thread opened: `draft` waits in the prompt, and the
    /// first send starts the thread.
    pub fn unstarted(&mut self, draft: String, cx: &mut Context<Self>) {
        self.unstarted = true;
        self.prompt.update(cx, |input, cx| {
            input.set_placeholder("Ask anything", cx);
            input.set_text(draft, cx);
        });
        crate::log("ui: new thread page, not started");
        cx.notify();
    }

    pub fn error(&mut self, error: String, cx: &mut Context<Self>) {
        self.request_error = Some(error);
        cx.notify();
    }

    fn request(&mut self, mut request: Value, cx: &mut Context<Self>) {
        request["threadId"] = json!(self.thread.id);
        self.request_error = None;
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.send_ai(request, cx));
        cx.notify();
    }

    fn submit(&mut self, text: &str, cx: &mut Context<Self>) {
        if !self.can_reply || self.thread.provider == "outside" || text.trim().is_empty() {
            return;
        }
        if self.unstarted {
            self.unstarted = false;
            let prompt = text.trim().to_owned();
            self.thread.title = prompt.chars().take(88).collect();
            self.prompt.update(cx, |input, cx| input.set_text("", cx));
            let thread = self.thread.clone();
            let _ = self
                .shell
                .update(cx, |shell, cx| shell.start_thread(&thread, prompt, cx));
            cx.notify();
            return;
        }
        let request = if self.transcript.status == "running" {
            json!({ "method": "steer", "text": text })
        } else {
            json!({ "method": "ask", "text": text, "space": self.thread.space, "runId": crate::ai::id() })
        };
        self.prompt.update(cx, |input, cx| input.set_text("", cx));
        self.request(request, cx);
    }
}

impl Render for ThreadView {
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let page_bg = if theme.dark {
            oklch(0.17, 0.006, theme.hue, 1.)
        } else {
            oklch(1., 0., 0., 1.)
        };
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .cursor_pointer()
                .px(px(11.))
                .py(px(6.))
                .rounded(px(8.))
                .bg(theme.fill)
                .hover(|style| style.bg(theme.fill_hover))
                .child(label)
        };
        let outside = self.thread.provider == "outside";
        let running = self.transcript.status == "running";
        let status = match self.transcript.status.as_str() {
            "" if self.unstarted => "",
            "" if self.request_error.is_none() => "Thinking…",
            "running"
                if !self.transcript.approvals.is_empty()
                    || self
                        .transcript
                        .browser
                        .iter()
                        .any(|work| !work.approvals.is_empty() || work.sign_in.is_some()) =>
            {
                "Waiting for approval"
            }
            "running" if self.transcript.browser_step.is_some() => {
                self.transcript.browser_step.as_deref().unwrap_or_default()
            }
            "running"
                if self
                    .transcript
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
        };
        // Lanes are the scroll's direct children, so a new sign-in card
        // can be scrolled to with its header in view.
        let lane = || {
            div()
                .w_full()
                .max_w(px(760.))
                .flex_none()
                .px(px(24.))
                .flex()
                .flex_col()
                .gap(px(18.))
        };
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
                self.scroll.scroll_to_top_of_item(usize::from(has_history));
            } else {
                window.request_animation_frame();
            }
        }
        let error = self
            .request_error
            .as_ref()
            .or(self.transcript.error.as_ref());
        // An outside session's messages come from the agent, which its title
        // names, not from the user or from Codex.
        let provider = if outside {
            "Outside agent"
        } else if self.thread.provider == "fake" {
            "Recorded Codex"
        } else {
            "Codex"
        };
        let messages = self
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
                    .gap(px(5.))
                    .px(px(16.))
                    .py(px(12.))
                    .when(user, |view| view.rounded(px(12.)).bg(theme.fill))
                    .child(div().text_color(theme.ink_3).text_size(px(12.)).child(
                        if user && !outside {
                            "You"
                        } else if role == "browser" {
                            "Browser"
                        } else {
                            provider
                        },
                    ))
                    .child(div().min_w_0().whitespace_normal().child(text.clone()))
                    .into_any_element()
            });
        let approvals = self.transcript.approvals.iter().filter(|_| self.can_reply).map(|request| {
            let accept_id = request.id.clone();
            let decline_id = request.id.clone();
            div().flex().flex_col().gap(px(8.)).rounded(px(12.)).border_1()
                .border_color(theme.line).p(px(14.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(request.title.clone()))
                .child(request.detail.clone())
                .child(div().flex().gap(px(8.))
                    .child(button("deny-ai", "Decline").on_click(cx.listener(move |this, _, _, cx| {
                        this.request(json!({ "method": "answer", "requestId": decline_id, "accept": false }), cx);
                    })))
                    .child(button("allow-ai", "Approve once").on_click(cx.listener(move |this, _, _, cx| {
                        this.request(json!({ "method": "answer", "requestId": accept_id, "accept": true }), cx);
                    }))))
        });
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &SendPrompt, _, cx| {
                let text = this.prompt.read(cx).text().to_owned();
                this.submit(&text, cx);
            }))
            .size_full()
            .relative()
            .occlude()
            .flex()
            .flex_col()
            .bg(page_bg)
            .rounded(px(PAGE_RADIUS))
            .font_family(FONT)
            .text_color(theme.ink)
            .child(crate::overlay::body("ai-thread", 0., 0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(24.))
                    .py(px(14.))
                    .border_b_1()
                    .border_color(theme.line)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.thread.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.ink_3)
                            .child(provider),
                    )
                    .child(
                        button(
                            "close-ai-thread",
                            if self.can_reply {
                                "Close thread"
                            } else {
                                "Close"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let id = this.thread.id.clone();
                            let _ = this
                                .shell
                                .update(cx, |shell, cx| shell.shelve_thread(&id, cx));
                        })),
                    ),
            )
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
                    .py(px(28.))
                    .gap(px(18.))
                    .when(has_history, |view| {
                        view.child(lane().children(messages).children(approvals))
                    })
                    .when(!work.is_empty(), |view| view.child(lane().children(work)))
                    .when(!status.is_empty() || error.is_some(), |view| {
                        view.child(
                            lane()
                                .when(!status.is_empty(), |view| {
                                    view.child(status_line(status, &theme))
                                })
                                .children(error.map(|error| {
                                    div()
                                        .px(px(16.))
                                        .text_color(theme.ink_2)
                                        .child(error.clone())
                                })),
                        )
                    }),
            )
            .when(!self.can_reply, |page| {
                page.child(
                    div()
                        .px(px(24.))
                        .py(px(14.))
                        .border_t_1()
                        .border_color(theme.line)
                        .text_color(theme.ink_3)
                        .child("AI is off"),
                )
            })
            .when(self.can_reply && outside && running, |page| {
                page.child(button("stop-outside", "Stop").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.request(json!({ "method": "interrupt" }), cx);
                    },
                )))
            })
            .when(self.can_reply && !outside, |page| {
                page.child(
                    div()
                        .w_full()
                        .max_w(px(760.))
                        .mx_auto()
                        .p(px(24.))
                        .flex()
                        .gap(px(8.))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .px(px(12.))
                                .py(px(5.))
                                .rounded(px(10.))
                                .border_1()
                                .border_color(theme.line)
                                .child(self.prompt.clone()),
                        )
                        .child(
                            button("send-ai", if running { "Steer" } else { "Send" }).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let text = this.prompt.read(cx).text().to_owned();
                                    this.submit(&text, cx);
                                }),
                            ),
                        )
                        .when(running, |view| {
                            view.child(button("stop-ai", "Stop").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.request(json!({ "method": "interrupt" }), cx);
                                },
                            )))
                        }),
                )
            })
    }
}

/// The thread's status. With the fake provider it logs when "Thinking…"
/// first paints, which the AI latency check measures.
fn status_line(status: &str, theme: &Theme) -> impl IntoElement {
    div()
        .relative()
        .px(px(16.))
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
