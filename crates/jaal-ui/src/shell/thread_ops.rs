use std::time::Duration;

use gpui::{AnyElement, AppContext, Context, SharedString, div, prelude::*, px};
use jaal_engine::{Error, Tab};
use serde_json::{Value, json};

use super::Shell;
use crate::{
    ai::{self, Thread, providers::Choice},
    icons, log,
    overlay::Hosted,
    theme::{TypeScale, space},
    thread_view::{ThreadContext, ThreadView},
    ui,
};

impl Shell {
    pub(crate) fn ask(
        &mut self,
        prompt: String,
        context: crate::command_bar::ask::AskContext,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.ai.threads_on() {
            log("ui: Ask ignored because AI threads are off");
            return;
        }
        // The composer's chip, or the space's model, or the default.
        let choice = context.model.unwrap_or_else(|| self.ai_choice());
        let thread = Thread {
            id: ai::id(),
            space: self.layout.active_space,
            title: prompt.trim().chars().take(88).collect(),
            provider: choice.provider.clone(),
            model: choice.model.clone(),
            ..Thread::default()
        };
        self.show_thread(thread.clone(), cx);
        self.start_run(thread, prompt, context.tabs, choice, cx);
    }

    /// A follow-up from the thread page: on the thread's provider, with the
    /// model picked there or the one it last used.
    pub(crate) fn follow_up(
        &mut self,
        id: &str,
        prompt: String,
        tabs: Vec<Tab>,
        model: Option<Choice>,
        cx: &mut Context<Self>,
    ) {
        let Some(thread) = self
            .ai
            .threads
            .iter()
            .chain(self.selected_thread.as_ref())
            .find(|thread| thread.id == id)
            .cloned()
        else {
            return;
        };
        let choice = model.unwrap_or_else(|| Choice {
            provider: thread.provider.clone(),
            model: if thread.model.is_empty() {
                self.settings.ai.model(&thread.provider).to_owned()
            } else {
                thread.model.clone()
            },
        });
        self.start_run(thread, prompt, tabs, choice, cx);
    }

    /// Sends one run: the prompt, and the readable text of each web page
    /// among `tabs`, snapshotted now.
    fn start_run(
        &mut self,
        thread: Thread,
        prompt: String,
        tabs: Vec<Tab>,
        choice: Choice,
        cx: &mut Context<Self>,
    ) {
        // Only web pages: a tab on a jaal page or a file has nothing to give.
        let pages: Vec<(Tab, ai::PageAttachment)> = tabs
            .into_iter()
            .filter_map(|tab| {
                let row = self.row_for(tab)?;
                (row.url.starts_with("https://") || row.url.starts_with("http://")).then(|| {
                    (
                        tab,
                        ai::PageAttachment {
                            url: row.url.clone(),
                            title: row.title.to_string(),
                        },
                    )
                })
            })
            .collect();
        let run = ai::id();
        let engine = self.engine;
        let request =
            move || ai::ask_request(&thread.id, thread.space, &run, &prompt, &choice, None);
        if pages.is_empty() {
            self.send_ai(request(), cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut attached = Vec::with_capacity(pages.len());
            for (tab, page) in pages {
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
                if !matches!(lease, Ok(_) | Err(Error::Unsupported | Error::Cancelled)) {
                    continue;
                }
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
                // The snapshot may complete after navigation in the same tab.
                let current = this
                    .update(cx, |shell, _| {
                        shell.row_for(tab).is_some_and(|row| row.url == page.url)
                    })
                    .unwrap_or(false);
                attached.push((page, snapshot.filter(|_| current)));
            }
            let _ = this.update(cx, |shell, cx| {
                let mut request = request();
                if attached.is_empty() {
                    log("ui: Ask could not attach the selected tab");
                } else {
                    ai::attach_pages(&mut request, &attached);
                    let bytes: usize = request["pages"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|page| page["text"].as_str())
                        .map(str::len)
                        .sum();
                    log(&format!(
                        "ui: Ask attached {} tabs, {bytes} page text bytes",
                        attached.len()
                    ));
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
        self.unseen.remove(&thread.id);
        self.selected_thread = Some(thread.clone());
        let shell = cx.entity().downgrade();
        if self.shared_overlay || self.engine.is_mock() {
            self.later_in_window(cx, move |this, window, cx| {
                if this.selected_thread.as_ref().map(|selected| &selected.id) != Some(&thread.id) {
                    return;
                }
                let context = this.thread_context();
                let page = cx.new(|cx| ThreadView::new(shell, thread, context, window, cx));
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
                self.thread_context(),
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

    /// The provider and model a new thread in the active space uses, from
    /// the space's model or Settings → AI.
    pub(crate) fn ai_choice(&self) -> ai::providers::Choice {
        ai::providers::choice(
            &self.settings.ai,
            self.providers.as_ref(),
            self.settings.space_models.get(&self.layout.active_space),
        )
    }

    pub fn send_ai(&mut self, mut request: Value, cx: &mut Context<Self>) {
        if !self.settings.ai.enabled {
            // Turning AI off promises that jaal-ai never starts.
            log("ui: AI request ignored because AI is off");
            return;
        }
        let id = request["threadId"].as_str().map(str::to_owned);
        // A follow-up stays on its thread's provider, with that provider's
        // chosen model.
        if request["method"] == "ask" && request["model"].is_null() {
            let provider = self
                .ai
                .threads
                .iter()
                .chain(self.selected_thread.as_ref())
                .find(|thread| Some(&thread.id) == id.as_ref())
                .map(|thread| thread.provider.clone());
            if let Some(provider) = provider {
                request["model"] = self.settings.ai.model(&provider).into();
            }
        }
        let reply = self.ai.send(request);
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
        let running: Vec<String> = self
            .ai
            .threads
            .iter()
            .filter(|thread| thread.activity.running())
            .map(|thread| thread.id.clone())
            .collect();
        if self.ai.refresh() {
            // A reply that finished out of sight gets a check on its row
            // until the thread is opened.
            let shown = self.selected_thread.as_ref().map(|thread| &thread.id);
            for thread in &self.ai.threads {
                if running.contains(&thread.id)
                    && thread.activity.status == "completed"
                    && shown != Some(&thread.id)
                {
                    self.unseen.insert(thread.id.clone());
                }
            }
            self.push_library(cx);
            self.update_thread(cx);
            cx.notify();
        }
    }

    /// What the thread page shows beside the transcript: accounts for model
    /// names, and open tabs for `@`.
    fn thread_context(&self) -> ThreadContext {
        ThreadContext {
            theme: self.theme.clone(),
            providers: self.signed_in_providers().cloned().collect(),
            tabs: self.open_tabs(),
            this_tab: self.active,
            favicons: self.favicons.clone(),
        }
    }

    fn update_thread(&self, cx: &mut Context<Self>) {
        if let (Some(view), Some(thread)) = (&self.thread_view, &self.selected_thread) {
            let transcript = self.ai.transcript(&thread.id);
            let context = self.thread_context();
            let error = self.thread_error.clone();
            if !transcript.status.is_empty() {
                let bytes: usize = transcript.turns.iter().map(|turn| turn.reply.len()).sum();
                let steps: usize = transcript.turns.iter().map(|turn| turn.steps.len()).sum();
                log(&format!(
                    "ui: AI thread rendered {} ({bytes} reply bytes)",
                    transcript.status
                ));
                if steps > 0 {
                    log(&format!("ui: AI thread steps {steps}"));
                }
            }
            let entity = view.entity.clone();
            cx.defer(move |cx| {
                entity.update(cx, |view, cx| {
                    view.update(transcript, context, cx);
                    if let Some(error) = error {
                        view.error(error, cx);
                    }
                });
            });
        }
    }

    /// Today's thread rows, newest first. Each says where its run stands
    /// at the right: a spinner while it works, with the step under the
    /// title; an amber "Needs you" when it waits; a check when it finished
    /// out of sight; nothing once seen.
    pub(super) fn thread_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use super::sidebar_view::ROW;
        let theme = &self.theme;
        let hover = theme.fill_hover;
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
                let activity = &thread.activity;
                let waiting = activity.waiting > 0;
                let status: Option<AnyElement> = if waiting {
                    Some(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::S1))
                            .caption()
                            .text_color(theme.ink_2)
                            .child(
                                div()
                                    .size(px(space::S2))
                                    .rounded_full()
                                    .bg(theme.folder(crate::sidebar::FolderColor::Amber)),
                            )
                            .child("Needs you")
                            .into_any_element(),
                    )
                } else if activity.running() {
                    Some(ui::spinner(
                        SharedString::from(format!("ai-thread-spin-{id}")),
                        theme.ink_3,
                    ))
                } else if self.unseen.contains(&id) {
                    Some(ui::icon(icons::CHECK, theme.ink_3).into_any_element())
                } else {
                    None
                };
                let caption = activity
                    .step
                    .clone()
                    .filter(|_| activity.running() && !waiting);
                div()
                    .id(SharedString::from(format!("ai-thread-row-{id}")))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .rounded(px(10.))
                    .body()
                    .text_color(theme.ink)
                    .when(selected, |row| {
                        row.bg(theme.raised).shadow(theme.raised_shadow.clone())
                    })
                    .when(!selected, |row| row.hover(move |style| style.bg(hover)))
                    .child(
                        div()
                            .h(px(ROW))
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .gap(px(9.))
                            .child(ui::icon(icons::THREAD, theme.accent_ink))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(thread.title.clone()),
                            )
                            .children(status),
                    )
                    .children(caption.map(|step| {
                        // Under the title, where the title's text starts.
                        div()
                            .mt(px(-space::S2))
                            .pb(px(space::S2))
                            .pl(px(9. + 16. + 9.))
                            .pr(px(9.))
                            .caption()
                            .text_color(theme.ink_3)
                            .truncate()
                            .child(step)
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| this.reopen_thread(&id, cx)))
                    .into_any_element()
            })
            .collect()
    }
}

impl Shell {
    /// A tab's row reads as current only while its page is in front, not
    /// under the Library or a thread.
    pub(super) fn page_in_front(&self) -> bool {
        self.library_view.is_none() && self.selected_thread.is_none()
    }

    /// The address field's host and path. A thread's page reads as jaal's
    /// own address, as the Library's does.
    pub(super) fn shown_address(&self) -> (String, String) {
        match &self.selected_thread {
            Some(thread) => ("jaal".into(), format!("/thread/{}", slug(&thread.title))),
            None => self
                .active_row()
                .map(|row| super::split_url(&row.url))
                .unwrap_or_default(),
        }
    }
}

/// "Book a study room!" as "book-a-study-room", for the address field.
fn slug(title: &str) -> String {
    let words: Vec<String> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut slug = String::new();
    for word in words {
        if slug.len() + 1 + word.len() > 48 {
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&word);
    }
    slug
}

#[cfg(test)]
mod tests {
    use super::slug;

    #[test]
    fn a_thread_reads_as_a_jaal_address() {
        assert_eq!(slug("Book a study room!"), "book-a-study-room");
        assert_eq!(
            slug("Compare Vercel and Cloudflare pricing for a small app, please"),
            "compare-vercel-and-cloudflare-pricing-for-a"
        );
    }
}
