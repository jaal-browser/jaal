use std::time::Duration;

use gpui::{AnyElement, AppContext, Context, div, prelude::*, px, svg};
use jaal_engine::{Error, Tab};
use serde_json::{Value, json};

use super::{Shell, tab_element_id};
use crate::{
    ai::{self, Thread},
    icons, log,
    overlay::Hosted,
    thread_view::ThreadView,
};

impl Shell {
    pub fn ask(&mut self, prompt: String, tab: Option<Tab>, cx: &mut Context<Self>) {
        let thread = Thread {
            id: ai::id(),
            space: self.layout.active_space,
            title: prompt.trim().chars().take(88).collect(),
            provider: std::env::var("JAAL_AI_PROVIDER").unwrap_or_else(|_| "codex".into()),
            closed: false,
        };
        let page = tab.and_then(|tab| {
            self.active_row()
                .filter(|row| row.tab == tab)
                .filter(|row| row.url.starts_with("https://") || row.url.starts_with("http://"))
                .map(|row| {
                    (
                        tab,
                        ai::PageAttachment {
                            url: row.url.clone(),
                            title: row.title.to_string(),
                        },
                    )
                })
        });
        self.show_thread(thread.clone(), cx);
        let run = ai::id();
        let engine = self.engine;
        let model = self.settings.default_model.clone();
        let Some((tab, page)) = page else {
            self.send_ai(
                ai::ask_request(&thread.id, thread.space, &run, &prompt, &model, None),
                cx,
            );
            return;
        };
        cx.spawn(async move |this, cx| {
            let mut lease = engine.browser_lease_start(tab);
            // A3 refuses to start a lease while the page is loading. Give
            // this document a moment to finish before using metadata alone.
            for _ in 0..20 {
                if !matches!(lease, Err(Error::Cancelled)) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let same_page = this.update(cx, |shell, _| {
                    shell.row_for(tab).is_some_and(|row| row.url == page.url)
                });
                if !matches!(same_page, Ok(true)) {
                    break;
                }
                lease = engine.browser_lease_start(tab);
            }
            // A denied lease can mean this is a private window.
            let include_metadata =
                matches!(lease, Ok(_) | Err(Error::Unsupported | Error::Cancelled));
            let snapshot = if let Ok(lease) = lease {
                let (send, receive) = futures::channel::oneshot::channel();
                let _ = engine.browser_snapshot(lease, move |snapshot| {
                    let _ = send.send(snapshot.ok());
                });
                let snapshot = receive.await.ok().flatten();
                // Leave the engine callback before closing its DevTools session.
                let _ = engine.browser_lease_end(lease);
                snapshot
            } else {
                None
            };
            let _ = this.update(cx, |shell, cx| {
                // The snapshot may complete after navigation in the same tab.
                let snapshot = snapshot
                    .as_ref()
                    .filter(|_| shell.row_for(tab).is_some_and(|row| row.url == page.url));
                let attachment = include_metadata.then_some((&page, snapshot));
                let request =
                    ai::ask_request(&thread.id, thread.space, &run, &prompt, &model, attachment);
                if let Some(text) = request["page"]["text"].as_str() {
                    log(&format!("ui: Ask attached {} page text bytes", text.len()));
                } else {
                    log("ui: Ask could not attach the selected tab");
                }
                shell.send_ai(request, cx);
            });
        })
        .detach();
    }

    pub fn reopen_thread(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(thread) = self
            .ai
            .threads
            .iter()
            .find(|thread| thread.id == id)
            .cloned()
        {
            self.set_active_space(thread.space, false, cx);
            if thread.closed {
                self.send_ai(
                    json!({ "method": "shelve", "threadId": id, "closed": false }),
                    cx,
                );
            }
            self.show_thread(thread, cx);
        }
    }

    pub fn shelve_thread(&mut self, id: &str, cx: &mut Context<Self>) {
        self.send_ai(
            json!({ "method": "shelve", "threadId": id, "closed": true }),
            cx,
        );
        self.hide_thread(true, cx);
    }

    fn show_thread(&mut self, thread: Thread, cx: &mut Context<Self>) {
        self.close_settings(false, cx);
        self.close_library(false, cx);
        self.close_find_bar(false, cx);
        self.hide_thread(false, cx);
        self.start_thread_clock(cx);
        self.selected_thread = Some(thread.clone());
        let shell = cx.entity().downgrade();
        if self.shared_overlay || self.engine.is_mock() {
            self.later_in_window(cx, move |this, window, cx| {
                if this.selected_thread.as_ref().map(|selected| &selected.id) != Some(&thread.id) {
                    return;
                }
                let theme = this.theme.clone();
                let page = cx.new(|cx| ThreadView::new(shell, thread, theme, window, cx));
                crate::activate(window);
                this.thread_view = Some(Hosted::inline(page));
                this.update_thread(cx);
                log("ui: AI thread page opened");
                cx.notify();
            });
        } else {
            self.thread_view = ThreadView::open(
                shell,
                self.engine,
                self.engine_window,
                thread,
                self.theme.clone(),
                self.page_placement,
                cx,
            )
            .and_then(|(window, view)| Hosted::attached(window, view, cx));
            if let Some((window, _)) = self.thread_view.as_ref().and_then(|view| view.child) {
                let _ = window.update(cx, |_, window, _| crate::activate(window));
                log("ui: AI thread page opened");
            }
            self.update_thread(cx);
            cx.notify();
        }
    }

    pub fn hide_thread(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
        if self.selected_thread.take().is_none() {
            return;
        }
        self.thread_error = None;
        if let Some(view) = self.thread_view.take() {
            view.close(self.engine, self.engine_window, cx);
        }
        if refocus_page {
            self.refocus_page(cx);
        }
        cx.notify();
    }

    pub fn send_ai(&mut self, mut request: Value, cx: &mut Context<Self>) {
        let id = request["threadId"].as_str().map(str::to_owned);
        let reply = if let Some(events) = self.prepare_thread_browser(&mut request, cx) {
            self.ai.send_with_browser_events(request, events)
        } else {
            self.ai.send(request)
        };
        cx.spawn(async move |this, cx| {
            let result = reply
                .await
                .unwrap_or_else(|_| Err("jaal AI stopped".into()));
            let _ = this.update(cx, |shell, cx| {
                if let Err(error) = result {
                    log(&format!("ui: AI request failed: {error}"));
                    if shell.selected_thread.as_ref().map(|thread| &thread.id) == id.as_ref() {
                        shell.thread_error = Some(error);
                        shell.update_thread(cx);
                    }
                }
                shell.refresh_threads(cx);
            });
        })
        .detach();
    }

    pub(super) fn start_thread_clock(&mut self, cx: &mut Context<Self>) {
        if self.thread_clock {
            return;
        }
        self.thread_clock = true;
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(active) = this.update(cx, |shell, cx| {
                    shell.refresh_threads(cx);
                    shell.selected_thread.is_some()
                }) else {
                    break;
                };
                let delay = if active { 90 } else { 750 };
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
            }
        })
        .detach();
    }

    fn refresh_threads(&mut self, cx: &mut Context<Self>) {
        if self.ai.refresh() {
            self.push_library(cx);
            self.update_thread(cx);
            cx.notify();
        }
    }

    pub(super) fn update_thread(&self, cx: &mut Context<Self>) {
        if let (Some(view), Some(thread)) = (&self.thread_view, &self.selected_thread) {
            let mut transcript = self.ai.transcript(&thread.id);
            transcript.browser = self.browser_thread_tabs(&thread.id);
            transcript.browser_step = self.browser_thread_step(&thread.id);
            let theme = self.theme.clone();
            let error = self.thread_error.clone();
            if !transcript.status.is_empty() {
                let bytes: usize = transcript
                    .messages
                    .iter()
                    .filter(|(role, _)| role == "assistant")
                    .map(|(_, text)| text.len())
                    .sum();
                log(&format!(
                    "ui: AI thread rendered {} ({bytes} reply bytes)",
                    transcript.status
                ));
            }
            let entity = view.entity.clone();
            cx.defer(move |cx| {
                entity.update(cx, |view, cx| {
                    view.update(transcript, theme, cx);
                    if let Some(error) = error {
                        view.error(error, cx);
                    }
                });
            });
        }
    }

    pub(super) fn thread_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.ai
            .threads
            .iter()
            .filter(|thread| !thread.closed && thread.space == self.layout.active_space)
            .map(|thread| {
                let id = thread.id.clone();
                let selected = self
                    .selected_thread
                    .as_ref()
                    .is_some_and(|thread| thread.id == id);
                let step = self.browser_thread_step(&thread.id);
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!("ai-thread-row-{id}")))
                            .relative()
                            .h(px(36.))
                            .flex_none()
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .rounded(px(10.))
                            .text_size(px(12.5))
                            .text_color(self.theme.ink)
                            .when(selected, |row| row.bg(self.theme.fill))
                            .children(crate::thread_browser_view::fixture_target("thread"))
                            .hover(|row| row.bg(self.theme.fill_hover))
                            .child(
                                svg()
                                    .path(icons::FILE)
                                    .size(px(15.))
                                    .text_color(self.theme.accent_ink),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(thread.title.clone()),
                            )
                            .children(step.map(|step| {
                                div()
                                    .max_w(px(108.))
                                    .truncate()
                                    .text_size(px(10.))
                                    .text_color(self.theme.ink_3)
                                    .child(step)
                            }))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.reopen_thread(&id, cx)),
                            ),
                    )
                    .children(
                        self.browser_thread_tabs(&thread.id)
                            .into_iter()
                            .map(|work| {
                                let tab = work.tab;
                                let thread_id = thread.id.clone();
                                let status = if work.paused {
                                    "You took over"
                                } else if work.approvals.is_empty() {
                                    "Agent tab"
                                } else {
                                    "Waiting for approval"
                                };
                                div()
                                    .id(gpui::SharedString::from(format!(
                                        "agent-tab-{}",
                                        tab_element_id(tab)
                                    )))
                                    .relative()
                                    .ml(px(18.))
                                    .px(px(9.))
                                    .h(px(32.))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .rounded(px(8.))
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .text_color(self.theme.ink_2)
                                    .hover(|row| row.bg(self.theme.fill_hover))
                                    .child(div().truncate().flex_1().child(work.title))
                                    .child(div().text_color(self.theme.accent_ink).child(status))
                                    .children(crate::thread_browser_view::fixture_target(
                                        "agent-tab",
                                    ))
                                    .when(work.paused && work.approvals.is_empty(), |row| {
                                        row.child(
                                            div()
                                                .id(gpui::SharedString::from(format!(
                                                    "agent-tab-give-back-{}",
                                                    tab_element_id(tab)
                                                )))
                                                .relative()
                                                .px(px(4.))
                                                .underline()
                                                .child("Give back")
                                                .children(
                                                    crate::thread_browser_view::fixture_target(
                                                        "give-back",
                                                    ),
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.give_back_browser_tab(&thread_id, tab, cx);
                                                })),
                                        )
                                    })
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            this.activate_tab(tab, cx)
                                        }),
                                    )
                            }),
                    )
                    .into_any_element()
            })
            .collect()
    }
}
