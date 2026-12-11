//! `JAAL_UI_THREAD_DEMO=run|collapsed` in the mock: a Codex thread works in
//! three tabs on its rail, a Claude thread waits for an approval and a third
//! sits idle, so the sidebar's thread rows can be looked at without an
//! agent. Run it with four tabs in `JAAL_UI_URL`, the first three for the
//! working thread and the fourth for the waiting one.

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

impl Shell {
    pub(crate) fn thread_demo(&mut self, which: &str, cx: &mut Context<Self>) {
        let tabs: Vec<_> = self.tabs().iter().map(|row| row.tab).collect();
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
}
