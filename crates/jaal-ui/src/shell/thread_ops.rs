mod address;
mod agent_rows;
mod row;
use std::time::Duration;

use gpui::{AnyElement, AppContext, Context, div, prelude::*, px};
use jaal_engine::{Error, Tab};
use serde_json::{Value, json};

use super::{Shell, tab_element_id};
use crate::{
    ai::{self, Thread, providers::Choice},
    log,
    overlay::Hosted,
    sidebar::Place,
    theme::TypeScale,
    thread_view::{ThreadContext, ThreadView},
};

impl Shell {
    pub(crate) fn rewind_page_icon(&self, url: &str, theme: &crate::theme::Theme) -> AnyElement {
        crate::favicons::render(
            self.favicons.image(url).as_ref(),
            crate::favicons::Ground::of(theme),
            crate::theme::size::ICON,
        )
    }

    /// Ctrl+Enter with no provider: Settings › AI, and the prompt after.
    pub(crate) fn ask_after_connecting(
        &mut self,
        prompt: String,
        context: crate::command_bar::ask::AskContext,
        cx: &mut Context<Self>,
    ) {
        self.ai.pending_ask = Some((prompt, context));
        self.open_settings(crate::settings::Section::Ai, String::new(), cx);
    }

    /// The providers a new thread may use, for the composer's model chip.
    pub(crate) fn signed_in_providers(
        &self,
    ) -> impl Iterator<Item = &crate::ai::providers::Instance> {
        self.providers
            .iter()
            .flat_map(|list| list.usable(&self.settings.ai))
    }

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
        // The thread's own pick, or the space's model, or the default.
        let choice = context.model.unwrap_or_else(|| self.ai_choice());
        let thread = Thread {
            id: ai::id(),
            space: self.layout.active_space,
            title: first_title(&prompt),
            provider: choice.provider.clone(),
            model: choice.model.clone(),
            ..Thread::default()
        };
        self.show_thread(thread.clone(), None, cx);
        self.start_run(thread, prompt, context.tabs, choice, cx);
    }

    /// New thread and Ctrl+Enter in the composer: a thread page that has
    /// not started, with `prompt` waiting in its box. Sending it there
    /// starts the thread.
    pub(crate) fn open_new_thread(
        &mut self,
        prompt: String,
        context: crate::command_bar::ask::AskContext,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.ai.threads_on() {
            log("ui: New thread ignored because AI threads are off");
            return;
        }
        let thread = Thread {
            id: ai::id(),
            space: self.layout.active_space,
            title: "New thread".into(),
            provider: self.ai_choice().provider,
            ..Thread::default()
        };
        self.ai.unstarted = Some((thread.id.clone(), context));
        self.show_thread(thread, Some(prompt), cx);
    }

    /// The first prompt sent from a thread page opened by New thread.
    pub(crate) fn start_thread(
        &mut self,
        thread: &Thread,
        prompt: String,
        tabs: Vec<Tab>,
        cx: &mut Context<Self>,
    ) {
        let mut context = match self.ai.unstarted.take() {
            Some((id, context)) if id == thread.id => context,
            other => {
                self.ai.unstarted = other;
                crate::command_bar::ask::AskContext {
                    tabs: Vec::new(),
                    model: None,
                }
            }
        };
        for tab in tabs {
            if !context.tabs.contains(&tab) {
                context.tabs.push(tab);
            }
        }
        if self.providers.is_some() && self.signed_in_providers().next().is_none() {
            // Nothing to run it on yet: Settings › AI, and the prompt after.
            self.hide_thread(false, cx);
            return self.ask_after_connecting(prompt, context, cx);
        }
        let choice = context.model.unwrap_or_else(|| self.ai_choice());
        let thread = Thread {
            title: first_title(&prompt),
            provider: choice.provider.clone(),
            model: choice.model.clone(),
            ..thread.clone()
        };
        log("ui: new thread started");
        self.selected_thread = Some(thread.clone());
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
                ai::is_web_page(&row.url).then(|| {
                    (
                        tab,
                        ai::PageAttachment {
                            url: row.url.clone(),
                            title: row.title.to_string(),
                        },
                    )
                })
            })
            .take(crate::composer::MAX_TABS)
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
            if thread.closed && self.settings.ai.threads_on() {
                self.send_ai(
                    json!({ "method": "shelve", "threadId": id, "closed": false }),
                    cx,
                );
            }
            self.show_thread(thread, None, cx);
        }
    }

    pub fn shelve_thread(&mut self, id: &str, cx: &mut Context<Self>) {
        #[cfg(windows)]
        self.stop_outside_thread(id, cx);
        self.end_thread_grants(id);
        if !self.settings.ai.threads_on() {
            self.hide_thread(true, cx);
            return;
        }
        if let Some(thread) = self.ai.threads.iter().find(|thread| thread.id == id)
            && let Some(owner) = thread.owner_key()
        {
            for place in self.places.values_mut() {
                if let Place::Thread {
                    space,
                    owner: existing,
                } = *place
                    && existing == owner
                {
                    *place = Place::Today(space);
                }
            }
            self.save_layout();
        }
        self.send_ai(
            json!({ "method": "shelve", "threadId": id, "closed": true }),
            cx,
        );
        self.hide_thread(true, cx);
    }

    /// Opens `thread`'s page. A `draft` is the prompt of a thread that has
    /// not started.
    fn show_thread(&mut self, thread: Thread, draft: Option<String>, cx: &mut Context<Self>) {
        self.close_settings(false, cx);
        self.close_library(false, cx);
        self.close_find_bar(false, cx);
        self.hide_thread(false, cx);
        self.start_thread_clock(cx);
        self.ai.unseen.remove(&thread.id);
        self.selected_thread = Some(thread.clone());
        // The thread's card asks instead of the picker over the page.
        self.sync_vault_picker(cx);
        let shell = cx.entity().downgrade();
        if self.shared_overlay || self.engine.is_mock() {
            self.later_in_window(cx, move |this, window, cx| {
                if this.selected_thread.as_ref().map(|selected| &selected.id) != Some(&thread.id) {
                    return;
                }
                let context = this.thread_context();
                let page = cx.new(|cx| ThreadView::new(shell, thread, context, window, cx));
                if let Some(draft) = draft {
                    page.update(cx, |page, cx| page.unstarted(draft, cx));
                }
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
                let _ = window.update(cx, |page, window, cx| {
                    if let Some(draft) = draft {
                        page.unstarted(draft, cx);
                    }
                    crate::activate(window);
                });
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
        self.sync_vault_picker(cx);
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
        #[cfg(windows)]
        if request["method"] == "interrupt"
            && id
                .as_deref()
                .is_some_and(|thread| self.stop_outside_thread(thread, cx))
        {
            return;
        }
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
        let events = self.prepare_thread_browser(&mut request, cx);
        if request["method"] == "ask" && std::env::var_os("JAAL_UI_CHECK_AI_SETTINGS").is_some() {
            log(&format!(
                "ui: Ask browser tools {}",
                request["browserTools"].as_bool().unwrap_or(false)
            ));
        }
        let reply = if let Some(events) = events {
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
                    #[cfg(windows)]
                    shell.expire_outside_grants(cx);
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

    pub(super) fn refresh_threads(&mut self, cx: &mut Context<Self>) {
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
            let mut finished = Vec::new();
            for thread in &self.ai.threads {
                if running.contains(&thread.id) && thread.activity.status == "completed" {
                    finished.push(thread.id.clone());
                    if shown != Some(&thread.id) {
                        self.ai.unseen.insert(thread.id.clone());
                    }
                }
            }
            // A stopped or failed turn leaves its queue for the thread page
            // to put back in the box; a finished one sends it.
            for id in finished {
                if let Some(queued) = self.ai.queued.remove(&id) {
                    self.follow_up(
                        &id,
                        queued.texts.join("\n\n"),
                        queued.tabs,
                        queued.model,
                        cx,
                    );
                }
            }
            self.push_library(cx);
            self.update_thread(cx);
            cx.notify();
        }
    }

    /// What the thread page shows beside the transcript: accounts for model
    /// names, open tabs for `@`, and whether AI is on to reply.
    fn thread_context(&self) -> ThreadContext {
        ThreadContext {
            theme: self.theme.clone(),
            providers: self.signed_in_providers().cloned().collect(),
            tabs: self.open_tabs(),
            this_tab: self.active,
            favicons: self.favicons.clone(),
            can_reply: self.settings.ai.threads_on(),
            queued: self
                .selected_thread
                .as_ref()
                .and_then(|thread| self.ai.queued.get(&thread.id))
                .cloned(),
        }
    }

    pub(crate) fn take_queued(&mut self, id: &str) -> Option<crate::ai::Queued> {
        self.ai.queued.remove(id)
    }

    /// Holds a follow-up until the thread's Claude turn ends.
    pub(crate) fn queue_follow_up(
        &mut self,
        id: &str,
        text: String,
        tabs: Vec<Tab>,
        model: Option<Choice>,
        cx: &mut Context<Self>,
    ) {
        let queued = self.ai.queued.entry(id.to_owned()).or_default();
        queued.texts.push(text);
        for tab in tabs {
            if !queued.tabs.contains(&tab) {
                queued.tabs.push(tab);
            }
        }
        if model.is_some() {
            queued.model = model;
        }
        self.update_thread(cx);
    }

    pub(super) fn update_thread(&self, cx: &mut Context<Self>) {
        if let (Some(view), Some(thread)) = (&self.thread_view, &self.selected_thread) {
            let mut transcript = self.ai.transcript(&thread.id);
            transcript.browser = self.browser_thread_tabs(&thread.id);
            transcript.browser_step = self.browser_thread_step(&thread.id);
            let context = self.thread_context();
            let error = self.thread_error.clone();
            let can_reply = self.settings.ai.threads_on();
            if !can_reply {
                log("ui: AI thread is read-only");
            }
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

    pub(super) fn owned_thread_tabs(&self, thread: &Thread) -> Vec<Tab> {
        let Some(owner) = thread.owner_key() else {
            return Vec::new();
        };
        let place = Place::Thread {
            space: thread.space,
            owner,
        };
        self.strip
            .iter()
            .copied()
            .filter(|tab| self.places.get(tab) == Some(&place))
            .collect()
    }

    fn attach_related_tabs(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(thread) = self
            .ai
            .threads
            .iter()
            .find(|thread| thread.id == id && !thread.closed)
        else {
            return;
        };
        let Some(owner) = thread.owner_key() else {
            return;
        };
        let place = Place::Thread {
            space: thread.space,
            owner,
        };
        for tab in self.related_tabs_to_thread(thread) {
            self.places.insert(tab, place);
        }
        self.save_layout();
        cx.notify();
    }

    pub(super) fn sidebar_agent_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = self.thread_rows(cx);
        if self.settings.ai.threads_on()
            && let Some(card) = self.outside_pairing_card(cx)
        {
            rows.insert(0, card);
        }
        rows
    }

    #[cfg(not(windows))]
    fn outside_pairing_card(&self, _cx: &mut Context<Self>) -> Option<AnyElement> {
        None
    }

    /// Today's thread rows, newest first, each with the tabs it owns
    /// under it.
    pub(super) fn thread_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.settings.ai.threads_on() {
            return Vec::new();
        }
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
                let children: Vec<_> = self
                    .owned_thread_tabs(thread)
                    .into_iter()
                    .filter(|tab| !self.is_agent_tab(*tab))
                    .filter_map(|tab| self.row_for(tab))
                    .enumerate()
                    .map(|(index, row)| self.render_today_tab(index, row, None, cx))
                    .collect();
                let count = self.related_tabs_to_thread(thread).len();
                div()
                    .flex()
                    .flex_col()
                    .child(self.thread_row(thread, selected, cx))
                    .child(div().pl(px(12.)).children(children))
                    .children(self.agent_tab_rows(&thread.id, cx))
                    .when(count > 0, |group| {
                        let thread_id = thread.id.clone();
                        let label = if count == 1 {
                            "Add 1 related tab".into()
                        } else {
                            format!("Add {count} related tabs")
                        };
                        group.child(
                            div()
                                .id(gpui::SharedString::from(format!(
                                    "ai-thread-related-{thread_id}"
                                )))
                                .pl(px(18.))
                                .py(px(4.))
                                .caption()
                                .text_color(self.theme.ink_2)
                                .rounded(px(4.))
                                .cursor_pointer()
                                .hover(|style| style.bg(self.theme.fill_hover))
                                .child(label)
                                .on_click(cx.listener(move |shell, _, _, cx| {
                                    shell.attach_related_tabs(&thread_id, cx)
                                })),
                        )
                    })
                    .into_any_element()
            })
            .collect()
    }
}

/// A thread's name until its agent writes one: its first words.
fn first_title(prompt: &str) -> String {
    prompt.trim().chars().take(88).collect()
}
