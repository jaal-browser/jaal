//! `JAAL_UI_THREAD_DEMO=run|collapsed` in the mock: a Codex thread works in
//! three tabs on its rail, a Claude thread waits for an approval and a third
//! sits idle, so the sidebar's thread rows can be looked at without an
//! agent. Run it with four tabs in `JAAL_UI_URL`, the first three for the
//! working thread and the fourth for the waiting one.
//!
//! `submit`, `long`, `signin` or `back` with `JAAL_MOCK_AI=1` and one tab
//! put that question in the study room thread. `tab-` before one, or
//! `tab-work`, stays on the tab, and `outside-` has Claude Code drive it.

use gpui::Context;
use serde_json::json;

use super::super::Shell;
use super::super::thread_browser::AgentTab;
use crate::log;

/// Real favicons for the demo's sites. The mock engine has no favicon
/// database, so the demo seeds the cache the real engine would fill.
const FAVICONS: [(&str, &[u8]); 4] = [
    (
        "https://en.wikipedia.org/",
        include_bytes!(
            "../../../../../docs/design/proposals/2026-12-07-polish/fav/en.wikipedia.org.png"
        ),
    ),
    (
        "https://news.ycombinator.com/",
        include_bytes!(
            "../../../../../docs/design/proposals/2026-12-07-polish/fav/news.ycombinator.com.png"
        ),
    ),
    (
        "https://www.reddit.com/",
        include_bytes!("../../../../../docs/design/proposals/2026-12-07-polish/fav/reddit.com.png"),
    ),
    (
        "https://github.com/",
        include_bytes!("../../../../../docs/design/proposals/2026-12-07-polish/fav/github.com.png"),
    ),
];

/// The landing page's library, drawn by docs/design/2026-12-11/olin.html.
const OLIN_ICON: &[u8] = include_bytes!("../../../../../docs/design/2026-12-11/olin-icon.png");
const OLIN_PAGE: &[u8] = include_bytes!("../../../../../docs/design/2026-12-11/olin-rooms.png");

impl Shell {
    pub(crate) fn thread_demo(&mut self, which: &str, cx: &mut Context<Self>) {
        let tabs: Vec<_> = self.tabs().iter().map(|row| row.tab).collect();
        let (from, asks) = which.split_once('-').unwrap_or(("thread", which));
        if let (
            Some(&tab),
            "submit" | "long" | "signin" | "back" | "work" | "download" | "upload",
        ) = (tabs.first(), asks)
        {
            return self.ask_demo(tab, from, asks, cx);
        }
        let [first, second, third, fourth, ..] = tabs[..] else {
            log("ui: thread demo: needs four tabs");
            return;
        };
        for (site, png) in FAVICONS {
            if let Some(image) = crate::favicons::decode(png) {
                self.favicons.remember_tab(site, image);
            }
        }
        let space = self.layout.active_space;
        for (id, title, provider) in [
            ("demo-run", "Index fund growth", "codex"),
            ("demo-wait", "File the favicon bug", "claude"),
            ("demo-idle", "Understanding ownership", "claude"),
        ] {
            self.ai.threads.push(crate::ai::Thread {
                id: id.into(),
                space,
                title: title.into(),
                provider: provider.into(),
                ..Default::default()
            });
        }
        for tab in [first, second, third] {
            let agent = AgentTab::new("demo-run-1".into(), "demo-run".into());
            self.thread_browser.tabs.insert(tab, agent);
        }
        if let Some(agent) = self.thread_browser.tabs.get_mut(&first) {
            agent.active = Some(json!({ "tool": "read_page" }));
        }
        let mut waiting = AgentTab::new("demo-wait-1".into(), "demo-wait".into());
        waiting.approvals.push(json!({ "id": "demo-approval" }));
        self.thread_browser.tabs.insert(fourth, waiting);
        self.reopen_thread("demo-run", cx);
        if which == "collapsed" {
            self.toggle_thread_tabs("demo-run", cx);
        }
        log(&format!("ui: thread demo {which}"));
        cx.notify();
    }

    fn ask_demo(&mut self, tab: jaal_engine::Tab, from: &str, which: &str, cx: &mut Context<Self>) {
        let site = "https://library.olin.edu/";
        let mut thread = crate::ai::demo::ROOM;
        if from == "outside" {
            thread = "demo-outside";
            for (id, title) in [
                (thread, "Claude Code session"),
                ("demo-landing", "Check the landing page"),
            ] {
                self.ai.threads.push(crate::ai::Thread {
                    id: id.into(),
                    space: self.layout.active_space,
                    title: title.into(),
                    provider: "outside".into(),
                    ..Default::default()
                });
            }
            for slot in 1..=4 {
                let mut other = AgentTab::new("landing-1".into(), "demo-landing".into());
                other.page = Some(("https://github.com/".into(), format!("Preview {slot}")));
                let handle = jaal_engine::sys::jaal_handle {
                    slot: 9000 + slot,
                    generation: 1,
                };
                let other_tab = jaal_engine::Tab::from_raw(handle);
                self.thread_browser.tabs.insert(other_tab, other);
            }
            self.toggle_thread_tabs("demo-landing", cx);
        }
        if let Some(icon) = crate::favicons::decode(OLIN_ICON) {
            self.favicons.remember_tab(site, icon);
        }
        let mut agent = AgentTab::new("room-1".into(), thread.into());
        agent.page = Some((format!("{site}rooms"), "Reserve a room".into()));
        match which {
            "signin" => {
                let account = |username: &str, label: &str| jaal_engine::VaultAccount {
                    id: username.into(),
                    username: username.into(),
                    label: label.into(),
                    source: "jaal".into(),
                    password_changed: None,
                };
                agent.sign_in = Some(crate::shell::vault_ops::PendingSignIn {
                    agent: "Sol".into(),
                    origin: site.trim_end_matches('/').into(),
                    accounts: vec![
                        account("maya23@olin.edu", "Used here this morning"),
                        account("studygroup@olin.edu", "Saved in August"),
                    ],
                    field: None,
                    selected: 0,
                    scope: crate::vault::Scope::Once,
                    confirming: false,
                    once_only: Vec::new(),
                    asked: std::time::Instant::now(),
                });
            }
            "back" => agent.paused = true,
            "work" => {}
            "download" => agent.approvals.push(json!({
                "id": "demo-download", "kind": "download", "method": "Download",
                "url": format!("{site}guides/room-guide.pdf"),
                "file": { "name": "Study room guide and floor plan, fall 2026.pdf",
                    "host": "library.olin.edu" },
                "fields": [
                    { "name": "Size", "value": "1.2 MB" },
                    { "name": "Type", "value": "application/pdf" },
                ],
            })),
            "upload" => agent.approvals.push(json!({
                "id": "demo-upload", "kind": "upload", "method": "Upload",
                "url": format!("{site}rooms"), "upload": { "multiple": false },
                "fields": [{ "name": "Accepts", "value": ".pdf, .docx, image/*" }],
            })),
            _ => {
                let mut fields = vec![
                    json!({ "name": "room", "value": "204, 6 seats, whiteboard" }),
                    json!({ "name": "start_time", "value": "Thu, Dec 10, 4:00 PM" }),
                    json!({ "name": "duration", "value": "2 hours" }),
                ];
                if which == "long" {
                    fields.extend([
                        json!({ "name": "name", "value": "Maya" }),
                        json!({ "name": "card_number", "value": "[redacted]", "sensitive": true }),
                        json!({ "name": "note", "value": "" }),
                        json!({ "name": "csrf_token", "value": "a81f0c" }),
                    ]);
                }
                agent.approvals.push(json!({
                    "id": "demo-submit", "button": "Reserve room", "method": "POST",
                    "url": format!("{site}rooms/reserve"), "fields": fields,
                }));
                if let Some(image) = crate::favicons::decode(OLIN_PAGE) {
                    let picture = crate::ask::Picture {
                        image,
                        at: Some((0.56, 0.83)),
                    };
                    self.drag.thread_groups.pictures.put("demo-submit", picture);
                }
            }
        }
        self.thread_browser.tabs.insert(tab, agent);
        if from == "thread" {
            self.reopen_thread(thread, cx);
        } else {
            self.activate_tab(tab, cx);
            self.sync_over_tabs(cx);
        }
        log(&format!("ui: thread demo {which}"));
        cx.notify();
    }
}
