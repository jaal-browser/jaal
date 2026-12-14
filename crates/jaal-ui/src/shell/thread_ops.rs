mod address;
pub(super) mod agent_rows;
pub(super) mod asks;
#[cfg(feature = "mock")]
mod demo;
mod outside_rows;
mod prompt;
use std::time::Duration;

use gpui::{AnyElement, AppContext, Context, div, prelude::*, px};
use jaal_engine::Tab;
use serde_json::{Value, json};

use super::{Shell, tab_element_id};
use crate::{
    ai::{self, Thread},
    log,
    overlay::Hosted,
    prompt_input::{Attachment, Source},
    sidebar::Place,
    theme::TypeScale,
    thread_view::{ModelPick, Opening, Prefill, ThreadUpdate, ThreadView},
};

impl Shell {
    pub(crate) fn rewind_page_icon(&self, url: &str, theme: &crate::theme::Theme) -> AnyElement {
        crate::favicons::render(
            self.favicons.image(url).as_ref(),
            crate::favicons::Ground::of(theme),
            crate::theme::size::ICON,
        )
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
        // The thread page's pick, or the space's model, or the default.
        let pick = context.pick.unwrap_or_else(|| self.new_thread_pick());
        let thread = Thread {
            id: ai::id(),
            space: self.layout.active_space,
            title: prompt::placeholder_title(&prompt),
            provider: pick.choice.provider.clone(),
            model: pick.choice.model.clone(),
            ..Thread::default()
        };
        let attachments = context
            .tabs
            .into_iter()
            .filter_map(|tab| self.row_for(tab))
            .filter(|row| ai::is_web_page(&row.url))
            .take(crate::composer::MAX_TABS)
            .map(|row| Attachment {
                source: Source::Tab(row.tab),
                url: row.url.clone(),
                title: row.title.to_string(),
                icon: None,
            })
            .chain(context.pages)
            .collect();
        self.show_thread(thread.clone(), None, cx);
        self.send_prompt(thread, prompt, attachments, pick, true, cx);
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
            if thread.provider == "outside" {
                // The tab with a question first.
                let tabs = self.thread_browser.tabs.iter();
                let tab = tabs
                    .filter(|(_, owned)| owned.thread == id)
                    .max_by_key(|(_, owned)| owned.sign_in.is_some() || !owned.approvals.is_empty())
                    .map(|(tab, _)| *tab);
                if let Some(tab) = tab {
                    self.activate_tab(tab, cx);
                }
                return;
            }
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
        // A background row can close while a different thread has focus.
        if self.ai.threads.iter().any(|t| {
            t.id == id
                && t.provider != "outside"
                && (t.activity.running() || self.browser_run_going(id))
        }) {
            self.take_queued(id);
            self.stop_browsing(id);
            self.send_ai(json!({ "method": "interrupt", "threadId": id }), cx);
        }
        self.close_thread(id, cx);
        if self
            .selected_thread
            .as_ref()
            .is_some_and(|thread| thread.id == id)
        {
            self.hide_thread(true, cx);
        }
    }

    fn close_thread(&mut self, id: &str, cx: &mut Context<Self>) {
        #[cfg(windows)]
        self.stop_outside_thread(id, cx);
        self.end_thread_grants(id);
        if !self.settings.ai.threads_on() {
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
    }

    fn show_thread(&mut self, thread: Thread, prefill: Option<Prefill>, cx: &mut Context<Self>) {
        self.close_settings(false, cx);
        self.close_library(false, cx);
        self.close_find_bar(false, cx);
        self.hide_thread(false, cx);
        self.start_thread_clock(cx);
        self.selected_thread = Some(thread.clone());
        // Settings may never have opened, or an account signed in since.
        if self.signed_in_providers().next().is_none() {
            self.check_providers(cx);
        }
        // The thread's card asks instead of the picker over the page.
        self.sync_over_tabs(cx);
        let shell = cx.entity().downgrade();
        let opening = Opening {
            started: prefill.is_none(),
            pick: if prefill.is_some() {
                self.new_thread_pick()
            } else {
                self.thread_pick(&thread)
            },
            prefill,
            theme: self.theme.clone(),
            favicons: self.favicons.clone(),
            thread,
        };
        if self.shared_overlay || self.engine.is_mock() {
            self.later_in_window(cx, move |this, window, cx| {
                if this.selected_thread.as_ref().map(|selected| &selected.id)
                    != Some(&opening.thread.id)
                {
                    return;
                }
                let page = cx.new(|cx| ThreadView::new(shell, opening, window, cx));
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
                opening,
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
        self.sync_over_tabs(cx);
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
        #[cfg(windows)]
        if request["method"] == "interrupt"
            && id
                .as_deref()
                .is_some_and(|thread| self.stop_outside_thread(thread, cx))
        {
            return;
        }
        // An ask that names no model runs the one chosen for its thread's
        // provider.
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
        if request["method"] == "ask"
            && let Some(id) = &id
        {
            request["hosts"] = self.thread_hosts(id).into();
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
                    {
                        shell.expire_outside_grants(cx);
                        shell.end_idle_outside_sessions(cx);
                    }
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
            let finished: Vec<String> = self
                .ai
                .threads
                .iter()
                .filter(|thread| running.contains(&thread.id) && !thread.activity.running())
                .filter(|thread| {
                    thread.activity.status == "completed"
                        || self
                            .ai
                            .queued
                            .get(&thread.id)
                            .is_some_and(|queued| queued.now)
                })
                .map(|thread| thread.id.clone())
                .collect();
            // A stopped or failed turn leaves its queue for the thread page
            // to put back in the box; a finished one sends it, as does one
            // stopped by "Send now".
            for id in finished {
                if let Some(queued) = self.ai.queued.remove(&id) {
                    self.send_queued(&id, queued, cx);
                }
            }
            self.push_library(cx);
            self.update_thread(cx);
            cx.notify();
        }
    }

    pub(crate) fn take_queued(&mut self, id: &str) -> Option<crate::ai::Queued> {
        self.ai.queued.remove(id)
    }

    /// "Send now" on a queued follow-up: Claude takes nothing mid-turn, so
    /// the turn stops and the queue goes as soon as it has.
    pub(crate) fn send_queued_now(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(queued) = self.ai.queued.get_mut(id) else {
            return;
        };
        queued.now = true;
        log("ui: queued follow-up sent now");
        self.send_ai(json!({ "method": "interrupt", "threadId": id }), cx);
    }

    pub(crate) fn remove_queued(&mut self, id: &str, index: usize, cx: &mut Context<Self>) {
        self.take_queued_text(id, index, cx);
    }

    /// One queued follow-up out of the queue, for the box. The last one
    /// takes the queue's pages with it.
    pub(crate) fn take_queued_text(
        &mut self,
        id: &str,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<(String, Vec<Attachment>)> {
        let queued = self.ai.queued.get_mut(id)?;
        if index >= queued.texts.len() {
            return None;
        }
        let text = queued.texts.remove(index);
        let attachments = if queued.texts.is_empty() {
            self.ai.queued.remove(id).map(|queued| queued.attachments)
        } else {
            None
        };
        self.update_thread(cx);
        Some((text, attachments.unwrap_or_default()))
    }

    /// Holds a follow-up until the thread's Claude turn ends.
    pub(crate) fn queue_follow_up(
        &mut self,
        id: &str,
        text: String,
        attachments: Vec<Attachment>,
        pick: ModelPick,
        cx: &mut Context<Self>,
    ) {
        let queued = self.ai.queued.entry(id.to_owned()).or_default();
        queued.texts.push(text);
        log("ui: follow-up queued");
        for attachment in attachments {
            if !queued
                .attachments
                .iter()
                .any(|known| known.url == attachment.url)
            {
                queued.attachments.push(attachment);
            }
        }
        queued.pick = Some(pick);
        self.update_thread(cx);
    }

    /// A finished Claude turn's queue, sent as its next turn.
    fn send_queued(&mut self, id: &str, queued: crate::ai::Queued, cx: &mut Context<Self>) {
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
        let pick = queued.pick.unwrap_or_else(|| self.thread_pick(&thread));
        let text = queued.texts.join("\n\n");
        self.send_prompt(thread, text, queued.attachments, pick, false, cx);
    }

    pub(super) fn update_thread(&self, cx: &mut Context<Self>) {
        // What the thread says changed for its tabs too.
        let shell = cx.entity();
        cx.defer(move |cx| shell.update(cx, Self::sync_over_tabs));
        if let (Some(view), Some(thread)) = (&self.thread_view, &self.selected_thread) {
            self.take_ask_pictures(&thread.id, cx);
            let mut transcript = self.ai.transcript(&thread.id);
            transcript.browser = self.browser_thread_tabs(&thread.id);
            transcript.browser_step = self.browser_thread_step(&thread.id);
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
            let title = self
                .ai
                .threads
                .iter()
                .find(|known| known.id == thread.id)
                .map(|known| known.title.clone());
            let update = ThreadUpdate {
                transcript,
                theme: self.theme.clone(),
                can_reply,
                context: self.prompt_context(),
                title,
                provider: thread.provider.clone(),
                favicons: self.favicons.clone(),
                queued: self.ai.queued.get(&thread.id).cloned(),
                who: self.model_short_name(thread),
            };
            let entity = view.entity.clone();
            cx.defer(move |cx| {
                entity.update(cx, |view, cx| {
                    view.update(update, cx);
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
        self.keep_ticking(cx);
        self.ai
            .threads
            .iter()
            .filter(|thread| !thread.closed && thread.space == self.layout.active_space)
            // An outside session is its tabs; one that ended has none.
            .filter(|thread| {
                thread.provider != "outside"
                    || self.browser_run_going(&thread.id)
                    || self
                        .thread_browser
                        .tabs
                        .values()
                        .any(|tab| tab.thread == thread.id)
            })
            .map(|thread| {
                let owned: Vec<_> = self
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
                    .child(self.thread_group(thread, owned, cx))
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
