//! A scripted A4c run for jaal-mock, with no engine lease and no sidecar:
//! `JAAL_UI_MOCK_AGENT=working` (or approval, paused, giveback, finished,
//! failed, background, or thread for the card in the thread page) holds one
//! state for a screenshot, and `walk` steps through all of them. Each state logs `ui: live view mock <state>`.

use std::time::Duration;

use gpui::Context;
use jaal_engine::Tab;
use serde_json::{Value, json};

use super::super::Shell;
use crate::agent_bar::BarAction;
use crate::ai::Thread;
use crate::live_view::{Bar, Phase};
use crate::log;
use crate::sidebar::Place;

pub(crate) const STATES: &[&str] = &[
    "working",
    "approval",
    "paused",
    "giveback",
    "finished",
    "failed",
    "background",
    "thread",
];

const THREAD: &str = "0b9f6c2e-5d1a-4c3e-9a77-2f1e8d4c6a01";
const OTHER: &str = "7c2d9e41-0a6b-4f58-b3c2-91e6d7a4f502";
const ISSUE: &str = "https://github.com/jaal-browser/jaal/issues/new";
const DEPLOYS: &str = "https://vercel.com/studi/studi-web/deployments";

pub(crate) struct MockAgent {
    state: &'static str,
    walk: bool,
}

fn approval() -> Value {
    json!({
        "id": "mock-approval", "method": "POST",
        "url": "https://github.com/jaal-browser/jaal/issues",
        "origin": "https://github.com", "path": "/jaal-browser/jaal/issues",
        "button": "Submit new issue",
        "submitter_rect": {"x": 604, "y": 578, "width": 143, "height": 32},
        "fields": [
            {"name": "issue[title]", "label": "Title", "value": "Favicons go blank after the laptop sleeps", "sensitive": false},
            {"name": "issue[body]", "label": "Description",
             "value": "**What happens**\nAfter the laptop wakes\n\n**Steps**\n1. Open a few tabs\n2. Sleep\n3. Wake\n\n**Expected**\nIcons stay\nas they were\nSeen on 0.3.2", "sensitive": false},
            {"name": "issue[labels][]", "label": "Labels", "value": "bug", "sensitive": false},
            {"name": "issue[labels][]", "label": "Labels", "value": "windows", "sensitive": false},
        ],
    })
}

fn changes() -> Value {
    json!({
        "fields": [
            {"label": "Title", "before": "Favicons go blank after the laptop sleeps",
             "after": "Favicons go blank after the laptop sleeps (Windows 11)", "sensitive": false},
            {"label": "Description", "before": "**Expected**\nIcons stay as they were.\n",
             "after": "**Expected**\nIcons stay as they were.\n\nSeen on 0.3.2 in both themes.", "sensitive": false},
        ],
        "navigations": [], "submits": [],
    })
}

impl Shell {
    /// Starts the scripted run when `JAAL_UI_MOCK_AGENT` asks for one.
    pub(in crate::shell) fn start_live_mock(&mut self, cx: &mut Context<Self>) {
        let Ok(state) = std::env::var("JAAL_UI_MOCK_AGENT") else {
            return;
        };
        let walk = state == "walk";
        match STATES
            .iter()
            .copied()
            .find(|name| *name == state)
            .or(walk.then_some(STATES[0]))
        {
            Some(first) => self.play_live_mock(first, walk, cx),
            None => log(&format!("ui: unknown JAAL_UI_MOCK_AGENT {state}")),
        }
    }

    /// Opens the two scripted threads' tabs and shows `state` once they
    /// are in the sidebar; `walk` moves on through every state.
    pub(in crate::shell) fn play_live_mock(
        &mut self,
        state: &'static str,
        walk: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(mock) = &mut self.live.mock {
            mock.state = state;
            mock.walk = walk;
            self.show_mock_state(cx);
            return;
        }
        // AI on for this window only; nothing is saved.
        self.settings.ai.enabled = true;
        self.settings.ai.threads = true;
        self.providers = serde_json::from_value(json!({
            "version": 1, "checkedAt": 0,
            "instances": [{"id": "mock", "name": "Codex", "status": "signedIn",
                           "models": [{"id": "sol", "name": "Sol", "default": true}]}],
        }))
        .ok();
        let space = self.layout.active_space;
        self.ai.threads = vec![
            Thread {
                id: THREAD.into(),
                space,
                title: "File the favicon bug".into(),
                provider: "mock".into(),
                closed: false,
            },
            Thread {
                id: OTHER.into(),
                space,
                title: "Redeploy studi".into(),
                provider: "mock".into(),
                closed: false,
            },
        ];
        let _ = self.engine.open_tab(self.engine_window, DEPLOYS, false);
        let _ = self.engine.open_tab(self.engine_window, ISSUE, true);
        self.live.mock = Some(MockAgent { state, walk });
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = this.update(cx, |shell, cx| shell.show_mock_state(cx));
        })
        .detach();
    }

    fn mock_tab(&self, url: &str) -> Option<Tab> {
        self.tabs()
            .iter()
            .find(|row| row.url == url)
            .map(|row| row.tab)
    }

    fn show_mock_state(&mut self, cx: &mut Context<Self>) {
        let Some(MockAgent { state, walk }) = self.live.mock.as_ref().map(|m| MockAgent {
            state: m.state,
            walk: m.walk,
        }) else {
            return;
        };
        let (Some(issue), Some(deploys)) = (self.mock_tab(ISSUE), self.mock_tab(DEPLOYS)) else {
            return;
        };
        let space = self.layout.active_space;
        for (tab, thread) in [(issue, THREAD), (deploys, OTHER)] {
            if let Some(owner) = self
                .ai
                .threads
                .iter()
                .find(|item| item.id == thread)
                .and_then(Thread::owner_key)
            {
                self.places.insert(tab, Place::Thread { space, owner });
            }
        }
        self.mock_release(issue);
        self.mock_release(deploys);
        self.live.ended.clear();
        self.live.hidden.clear();
        self.live.edits.clear();
        let other = self
            .tabs()
            .iter()
            .find(|row| row.url != ISSUE && row.url != DEPLOYS)
            .map(|row| row.tab);
        let ended = |phase, steps, outcome: &str| Bar {
            tab: issue,
            thread: THREAD.into(),
            title: "File the favicon bug".into(),
            agent: "Sol".into(),
            phase,
            step: String::new(),
            steps,
            held: None,
            changes: 0,
            outcome: outcome.into(),
        };
        match state {
            "working" => self.mock_drive(issue, THREAD, "Filling in the title", 4, false, None),
            "approval" | "thread" => self.mock_drive(
                issue,
                THREAD,
                "Create a public issue in jaal-browser/jaal?",
                6,
                false,
                Some(approval()),
            ),
            "paused" | "giveback" => {
                self.mock_drive(issue, THREAD, "Adding the labels", 4, true, None);
                self.live.edits.insert(issue, 2);
            }
            "finished" => {
                self.live.ended.insert(
                    issue,
                    ended(Phase::Finished, 7, "GitHub created issue #131"),
                );
            }
            "failed" => {
                self.live.ended.insert(
                    issue,
                    ended(Phase::Failed, 6, "GitHub said it couldn't create the issue"),
                );
            }
            _ => {
                self.mock_drive(issue, THREAD, "Adding the labels", 5, false, None);
                let mut held = approval();
                held["button"] = json!("Redeploy");
                self.mock_drive(deploys, OTHER, "Redeploy studi-web", 3, false, Some(held));
            }
        }
        let front = if state == "background" {
            other
        } else {
            Some(issue)
        };
        if let Some(tab) = front {
            self.activate_tab(tab, cx);
        }
        self.sync_live_view(cx);
        if state == "thread" {
            self.reopen_thread(THREAD, cx);
            self.update_thread(cx);
        }
        if state == "giveback" {
            self.open_change_list(issue, &changes(), cx);
        }
        log(&format!("ui: live view mock {state}"));
        cx.notify();
        // A window behind others gets no animation frames, so draw twice more
        // once the fades are done: GPUI's frame dump (JAAL_GPUI_CAPTURE_DIR)
        // writes at most every 250 ms, and the second draw gets past that.
        cx.spawn(async move |this, cx| {
            for (wait, settled) in [(1500, false), (300, true)] {
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
                let _ = this.update(cx, |_, cx| cx.notify());
                if settled {
                    log(&format!("ui: live view mock {state} settled"));
                }
            }
        })
        .detach();
        if walk {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(2500))
                    .await;
                let _ = this.update(cx, |shell, cx| {
                    if let Some(mock) = &mut shell.live.mock {
                        let next = STATES
                            .iter()
                            .position(|name| *name == mock.state)
                            .unwrap_or(0)
                            + 1;
                        mock.state = STATES[next % STATES.len()];
                    }
                    shell.show_mock_state(cx);
                });
            })
            .detach();
        }
    }

    /// The bar's buttons in the mock move the scripted run along.
    pub(in crate::shell) fn mock_agent_action(
        &mut self,
        tab: Tab,
        action: BarAction,
        cx: &mut Context<Self>,
    ) {
        let next = match action {
            BarAction::TakeOver => Some("paused"),
            BarAction::GiveBack => Some("working"),
            BarAction::Changes => {
                let open = self.live.popover.is_some();
                if open {
                    self.close_live_popover(tab, false, cx);
                    None
                } else {
                    Some("giveback")
                }
            }
            BarAction::Step => {
                self.live.hidden.clear();
                self.sync_live_view(cx);
                None
            }
            BarAction::Stop | BarAction::Dismiss => {
                self.mock_release(tab);
                self.live.ended.remove(&tab);
                self.sync_live_view(cx);
                None
            }
            BarAction::Receipt | BarAction::OpenThread => None,
        };
        if let Some(next) = next
            && let Some(mock) = &mut self.live.mock
        {
            mock.state = STATES
                .iter()
                .copied()
                .find(|name| *name == next)
                .unwrap_or(STATES[0]);
            mock.walk = false;
            self.show_mock_state(cx);
        }
    }
}
