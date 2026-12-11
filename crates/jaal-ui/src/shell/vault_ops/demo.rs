//! `JAAL_UI_VAULT_DEMO=picker|card|access|activity` in the mock: a Codex
//! thread waits to sign in to github.com on the active tab, with a few
//! grants and a week of activity, so each surface can be looked at without
//! an agent. Run it with `JAAL_UI_URL=https://github.com/login`.

use gpui::Context;
use jaal_engine::{Error, FieldBox, VaultAccount, VaultAccounts};

use super::super::Shell;
use crate::log;
use crate::settings_vault::VaultPage;
use crate::vault::{Entry, Kind, Policy, Request, Scope, Status, Vault};

fn request<'a>(
    agent: &'a str,
    profile: &'a str,
    origin: &'a str,
    account: &'a str,
    thread: &'a str,
    at: i64,
) -> Request<'a> {
    Request {
        agent,
        profile,
        origin,
        frame: origin,
        account,
        thread,
        tab: 0,
        private: false,
        payment: false,
        now: at,
    }
}

fn seed(vault: &mut Vault, profile: &str, now: i64) {
    let linear = request(
        "Claude",
        profile,
        "https://linear.app",
        "login-lin",
        "",
        now - 3 * 86_400,
    );
    vault.grants.grant(&linear, Scope::Site);
    let figma = request(
        "Codex",
        profile,
        "https://www.figma.com",
        "login-fig",
        "triage",
        now - 25 * 60,
    );
    vault.grants.grant(&figma, Scope::Thread);
    vault.grants.set_policy("login-fig", Policy::AlwaysAllow);
    vault.grants.set_policy("login-ex", Policy::Never);
    let entry = |ago: i64, kind: Kind, agent: &str, site: &str| Entry {
        at: now - ago,
        kind,
        agent: agent.into(),
        site: site.into(),
        account: None,
        status: None,
        scope: None,
        thread: None,
    };
    let ada = Some("ada@example.com".to_owned());
    let history = [
        Entry {
            account: ada.clone(),
            scope: Some(Scope::Site),
            ..entry(
                3 * 86_400 + 60,
                Kind::Approved,
                "Claude",
                "https://linear.app",
            )
        },
        Entry {
            status: Some(Status::SignedIn),
            account: ada.clone(),
            ..entry(3 * 86_400, Kind::Filled, "Claude", "https://linear.app")
        },
        Entry {
            status: Some(Status::NeedsCode),
            account: ada.clone(),
            ..entry(86_400 + 300, Kind::Filled, "Codex", "https://www.figma.com")
        },
        entry(86_400 + 200, Kind::Denied, "Codex", "https://example.org"),
        Entry {
            scope: Some(Scope::Thread),
            ..entry(26 * 60, Kind::Approved, "Codex", "https://www.figma.com")
        },
        Entry {
            status: Some(Status::SignedIn),
            account: ada,
            ..entry(25 * 60, Kind::Filled, "Codex", "https://www.figma.com")
        },
    ];
    for item in history {
        vault.record(item);
    }
}

/// Real favicons for the demo's sites. The mock engine has no favicon
/// database, so the demo seeds the cache the real engine would fill.
const FAVICONS: [(&str, &[u8]); 3] = [
    (
        "https://github.com/",
        include_bytes!("../../../../../docs/design/proposals/2026-12-07-polish/fav/github.com.png"),
    ),
    (
        "https://linear.app/",
        include_bytes!("../../../../../docs/design/proposals/2026-12-07-polish/fav/linear.app.png"),
    ),
    (
        "https://www.figma.com/",
        include_bytes!("../../../../../docs/design/proposals/2026-12-07-polish/fav/figma.com.png"),
    ),
];

impl Shell {
    pub(crate) fn vault_demo(&mut self, which: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.active else {
            log("ui: vault demo: no active tab");
            return;
        };
        for (site, png) in FAVICONS {
            if let Some(image) = crate::favicons::decode(png) {
                self.favicons.remember_tab(site, image);
            }
        }
        let thread = "vault-demo".to_owned();
        self.ai.threads.push(crate::ai::Thread {
            id: thread.clone(),
            space: self.layout.active_space,
            title: "Check my GitHub notifications".into(),
            provider: "codex".into(),
            closed: false,
            model: String::new(),
            effort: None,
            activity: crate::ai::Activity::default(),
        });
        self.thread_browser.tabs.insert(
            tab,
            super::super::thread_browser::AgentTab::new("vault-demo-run".into(), thread.clone()),
        );
        let profile = self.thread_browser.vault_profile.clone();
        seed(
            &mut self.thread_browser.vault,
            &profile,
            crate::vault::now(),
        );
        let accounts = self
            .engine
            .vault_list_logins(self.engine_window)
            .unwrap_or_default()
            .into_iter()
            .filter(|login| login.origin == "https://github.com")
            .map(|login| VaultAccount {
                id: login.id,
                username: login.username,
                label: login.label,
                source: "jaal".into(),
                password_changed: None,
            })
            .collect();
        let listed = VaultAccounts {
            origin: "https://github.com".into(),
            form: true,
            field: Some(FieldBox {
                x: 420.,
                y: 236.,
                width: 320.,
                height: 36.,
            }),
            accounts,
            onepassword: false,
        };
        let listed = serde_json::to_value(listed).map_err(|_| Error::Internal);
        self.begin_sign_in(tab, None, listed, cx);
        let page = match which {
            "card" => {
                self.reopen_thread(&thread, cx);
                None
            }
            "access" => Some(VaultPage::Access),
            "activity" => Some(VaultPage::Activity),
            _ => None,
        };
        if let Some(page) = page {
            self.open_settings(crate::settings::Section::Passwords, String::new(), cx);
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(400))
                    .await;
                let _ = this.update(cx, |shell, cx| {
                    if let Some(view) = &shell.settings_view {
                        view.entity.update(cx, |view, cx| view.open_vault(page, cx));
                    }
                });
            })
            .detach();
        }
        log(&format!("ui: vault demo {which}"));
    }
}
