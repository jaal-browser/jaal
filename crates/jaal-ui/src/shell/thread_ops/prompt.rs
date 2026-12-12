//! What the thread page's prompt box needs from the browser: a new thread,
//! the tabs and Library pages `@` offers, and sending a prompt with the
//! pages it carries.

use std::time::Duration;

use gpui::{AsyncApp, Context, WeakEntity};
use jaal_engine::{Engine, Error, Tab};
use serde_json::{Value, json};

use crate::{
    ai::{self, PageAttachment, Thread, providers::Choice},
    library::How,
    log,
    prompt_input::{Attachment, Source},
    shell::Shell,
    sidebar::Place,
    thread_view::{MAX_PAGES, MentionTab, ModelPick, Prefill, PromptContext},
};

/// The longest a placeholder title runs, as jaal-ai's store cuts it.
const PLACEHOLDER_TITLE_CHARS: usize = 88;

/// A thread's title until the small-jobs model names it: the prompt's first
/// line.
pub(crate) fn placeholder_title(prompt: &str) -> String {
    prompt
        .trim()
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(PLACEHOLDER_TITLE_CHARS)
        .collect()
}

impl Shell {
    /// A thread page with nothing sent yet, offering the page it was opened
    /// over. Ctrl+Enter in the command bar fills in what was typed.
    pub(crate) fn open_new_thread(&mut self, prompt: String, cx: &mut Context<Self>) {
        self.open_new_thread_with(prompt, Vec::new(), cx);
    }

    /// As open_new_thread, with `tabs` already in the box: the page Ctrl+J
    /// was pressed on goes with the prompt, not as an offer.
    pub(crate) fn open_new_thread_with(
        &mut self,
        prompt: String,
        tabs: Vec<Tab>,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.ai.threads_on() {
            log("ui: New thread ignored because AI threads are off");
            return;
        }
        let pick = self.new_thread_pick();
        let thread = Thread {
            id: ai::id(),
            space: self.layout.active_space,
            title: "New thread".into(),
            provider: pick.choice.provider.clone(),
            ..Thread::default()
        };
        let page = |tab: Tab| {
            self.row_for(tab)
                .filter(|row| ai::is_web_page(&row.url))
                .map(|row| Attachment {
                    source: Source::Tab(row.tab),
                    url: row.url.clone(),
                    title: row.title.to_string(),
                    icon: row.favicon.as_ref().map(|(_, image)| image.clone()),
                })
        };
        let offered = self.active.filter(|tab| !tabs.contains(tab)).and_then(page);
        let pages = tabs.into_iter().filter_map(page).collect();
        log("ui: new thread page, not started");
        self.show_thread(
            thread,
            Some(Prefill {
                prompt,
                offered,
                pages,
            }),
            cx,
        );
    }

    /// The model a new thread starts on: the space's own model, else the
    /// default with its reasoning.
    pub(crate) fn new_thread_pick(&self) -> ModelPick {
        let space_model = self
            .settings
            .space_models
            .contains_key(&self.layout.active_space);
        let effort = &self.settings.ai.effort;
        ModelPick {
            choice: self.ai_choice(),
            effort: (!space_model && !effort.is_empty()).then(|| effort.clone()),
            fast: false,
        }
    }

    /// A thread that has run follows up on its own provider, with the model
    /// and effort it last ran on.
    pub(in crate::shell) fn thread_pick(&self, thread: &Thread) -> ModelPick {
        // A space's own model runs at the model's default reasoning, as its
        // first turn did.
        let space_model = self.settings.space_models.contains_key(&thread.space);
        let effort = &self.settings.ai.effort;
        ModelPick {
            choice: Choice {
                provider: thread.provider.clone(),
                // "default" is how older versions saved Claude's default.
                model: if thread.model.is_empty() || thread.model == "default" {
                    self.settings.ai.model(&thread.provider).into()
                } else {
                    thread.model.clone()
                },
            },
            effort: thread
                .effort
                .clone()
                .or_else(|| (!space_model && !effort.is_empty()).then(|| effort.clone())),
            fast: false,
        }
    }

    /// A prompt that waits for Settings › AI to connect an account; it
    /// starts its thread when Settings closes with one.
    pub(crate) fn wait_for_account(
        &mut self,
        prompt: String,
        context: crate::command_bar::ask::AskContext,
    ) {
        self.ai.pending_ask = Some((prompt, context));
    }

    /// "Can browse the web" for one thread.
    pub(crate) fn set_browsing(&mut self, thread: &str, on: bool, cx: &mut Context<Self>) {
        if on {
            self.ai.browse_off.remove(thread);
        } else {
            self.ai.browse_off.insert(thread.to_owned());
            self.stop_browsing(thread);
        }
        log(&format!("ui: thread browsing {on}"));
        self.update_thread(cx);
    }

    /// With "Use the last model and reasoning I picked" on, a pick in a
    /// thread becomes the default for the next one.
    pub(crate) fn remember_model_pick(&mut self, pick: &ModelPick, _cx: &mut Context<Self>) {
        if !self.settings.ai.use_last_pick {
            return;
        }
        let mut settings = self.settings.clone();
        settings.ai.provider.clone_from(&pick.choice.provider);
        settings
            .ai
            .models
            .insert(pick.choice.provider.clone(), pick.choice.model.clone());
        settings.ai.effort = pick.effort.clone().unwrap_or_default();
        if let Err(error) = self.save_settings(settings) {
            log(&format!("ui: could not remember the model pick: {error}"));
        }
    }

    pub(super) fn prompt_context(&self) -> PromptContext {
        let instances = self
            .providers
            .iter()
            .flat_map(|list| list.usable(&self.settings.ai))
            .cloned()
            .collect();
        let tabs = self
            .tabs
            .iter()
            .map(|row| MentionTab {
                tab: row.tab,
                title: row.title.to_string(),
                url: row.url.clone(),
                pinned: matches!(
                    self.places.get(&row.tab),
                    Some(Place::Pinned(_) | Place::Favorite(_))
                ),
                icon: row.favicon.as_ref().map(|(_, image)| image.clone()),
            })
            .collect();
        PromptContext {
            instances,
            accounts_known: self.providers.is_some(),
            checking_accounts: self.checks.provider_checking,
            new_pick: Some(self.new_thread_pick()),
            tabs,
            browser_use: self.settings.ai.browser_use,
            browses: self.settings.ai.browser_use
                && !self
                    .selected_thread
                    .as_ref()
                    .is_some_and(|thread| self.ai.browse_off.contains(&thread.id)),
        }
    }

    /// Library pages that match `query`, newest first, with the section
    /// each is in.
    pub(crate) fn library_pages(&self, query: &str) -> Vec<(Attachment, &'static str)> {
        self.library
            .search(query)
            .into_iter()
            .filter_map(|task| {
                let page = task.last_page()?;
                let section = if task.later.is_some() {
                    "Later"
                } else if task.how == How::Archived || task.how == How::Closed {
                    "Archive"
                } else {
                    return None;
                };
                ai::is_web_page(&page.url).then(|| {
                    (
                        Attachment {
                            source: Source::Page,
                            url: page.url.clone(),
                            title: page.title.clone(),
                            icon: self.favicons.image(&page.url),
                        },
                        section,
                    )
                })
            })
            .collect()
    }

    /// Sends a prompt on `thread`, reading each tab it carries first. The
    /// first prompt also asks the small-jobs model for a title.
    pub(crate) fn send_prompt(
        &mut self,
        thread: Thread,
        prompt: String,
        attachments: Vec<Attachment>,
        pick: ModelPick,
        first: bool,
        cx: &mut Context<Self>,
    ) {
        let effort = self
            .providers
            .as_ref()
            .and_then(|list| pick.effort(&list.instances));
        let choice = pick.choice;
        if let Some(selected) = self
            .selected_thread
            .as_mut()
            .filter(|selected| selected.id == thread.id)
        {
            selected.provider.clone_from(&choice.provider);
            selected.model.clone_from(&choice.model);
            if first {
                log("ui: new thread started");
                selected.title = placeholder_title(&prompt);
            }
        }
        let run = ai::id();
        let mut request = ai::ask_request(&thread.id, thread.space, &run, &prompt, &choice, None);
        if let Some(effort) = effort {
            request["effort"] = effort.into();
        }
        if pick.fast && choice.provider == "codex" {
            request["speed"] = "fast".into();
        }
        // Every ask carries the title job: jaal-ai names the thread only on
        // the ask that creates it, which may follow a refused first try.
        let small = ai::providers::small_choice(&self.settings.ai, self.providers.as_ref());
        request["title"] = json!({ "provider": small.provider, "model": small.model });
        let attachments: Vec<Attachment> = attachments
            .into_iter()
            .filter(|page| matches!(page.source, Source::File { .. }) || ai::is_web_page(&page.url))
            .take(MAX_PAGES)
            .collect();
        if attachments.is_empty() {
            self.send_ai(request, cx);
            return;
        }
        let engine = self.engine;
        cx.spawn(async move |this, cx| {
            let mut pages = Vec::with_capacity(attachments.len());
            let mut tabs = 0;
            for attachment in attachments {
                let page = PageAttachment {
                    url: attachment.url,
                    title: attachment.title,
                };
                match attachment.source {
                    Source::Tab(tab) => {
                        if let Some(snapshot) = read_tab(engine, &this, tab, &page.url, cx).await {
                            tabs += 1;
                            pages.push(ai::page_json(&page, snapshot.as_ref()));
                        }
                    }
                    Source::Page => pages.push(ai::page_json(&page, None)),
                    Source::File { text } => {
                        pages.push(json!({ "url": page.url, "title": page.title, "text": text }));
                    }
                }
            }
            let _ = this.update(cx, |shell, cx| {
                let bytes: usize = pages
                    .iter()
                    .filter_map(|page| page["text"].as_str())
                    .map(str::len)
                    .sum();
                log(&format!(
                    "ui: Ask attached {tabs} tabs, {bytes} page text bytes"
                ));
                if !pages.is_empty() {
                    request["pages"] = Value::Array(pages);
                }
                shell.send_ai(request, cx);
            });
        })
        .detach();
    }
}

/// A tab's readable snapshot, or `Some(None)` when it can be named but not
/// read. None leaves the tab out: a denied lease can mean a private window.
async fn read_tab(
    engine: Engine,
    this: &WeakEntity<Shell>,
    tab: Tab,
    url: &str,
    cx: &mut AsyncApp,
) -> Option<Option<Value>> {
    let same_page = |cx: &mut AsyncApp| {
        this.update(cx, |shell, _| {
            shell.row_for(tab).is_some_and(|row| row.url == url)
        })
        .unwrap_or(false)
    };
    let mut lease = engine.browser_lease_start(tab);
    // A3 refuses to start a lease while the page is loading. Give this
    // document a moment to finish before using metadata alone.
    for _ in 0..20 {
        if !matches!(lease, Err(Error::Cancelled)) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(250))
            .await;
        if !same_page(cx) {
            break;
        }
        lease = engine.browser_lease_start(tab);
    }
    if !matches!(lease, Ok(_) | Err(Error::Unsupported | Error::Cancelled)) {
        return None;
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
    Some(snapshot.filter(|_| same_page(cx)))
}

#[cfg(test)]
mod tests {
    use super::placeholder_title;

    #[test]
    fn a_placeholder_title_is_the_prompts_first_line() {
        assert_eq!(
            placeholder_title("  Plan a trip to Lisbon\nwith a budget of 2k"),
            "Plan a trip to Lisbon"
        );
        assert_eq!(placeholder_title(&"a".repeat(120)).len(), 88);
    }
}
