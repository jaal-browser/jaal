//! Settings › AI › Tools: the user's MCP servers, then the servers found in
//! Claude Code's and Codex's own configs, ready to copy in. Structure from
//! T3 Code's Settings › Tools.
use gpui::{AnyElement, Context, Div, SharedString, div, prelude::*, px, svg};

use super::{SettingsView, ai_pages::AiPage, controls::Kind};
use crate::{
    ai::tools::{FoundServer, ServerConfig, ServerState, ServerStatus},
    icons,
    theme::{TypeScale, size, space},
};

impl SettingsView {
    pub(super) fn tools_page(&self, cx: &mut Context<Self>) -> Div {
        let ai = &self.data.ai;
        let add = self
            .row_button(
                "ai-add-server",
                "Add server",
                Some(icons::PLUS),
                Kind::Secondary,
                cx.listener(|this, _, window, cx| {
                    this.open_server_form(None, window, cx);
                    cx.notify();
                }),
            )
            .into_any_element();
        let count = ai.settings.mcp_servers.len();
        let note: SharedString = if ai.tools_checking {
            "Checking…".into()
        } else if count == 1 {
            "1 server".into()
        } else {
            format!("{count} servers").into()
        };
        let mut rows = vec![self.builtin_row()];
        for (name, value) in &ai.settings.mcp_servers {
            if let Some(config) = ServerConfig::parse(value) {
                rows.push(self.server_row(name, &config, cx));
            }
        }
        if count == 0 {
            rows.push(
                div()
                    .px(px(space::S4))
                    .py(px(space::S3))
                    .child(self.caption_line(
                        "No servers of your own yet. Add one, or copy one your agents use.",
                    ))
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(self.page_head(
                AiPage::Tools,
                "MCP servers every thread can use, on top of jaal's browser. Threads never load the servers in your own Claude Code or Codex config.",
                vec![add],
                cx,
            ))
            .child(self.group_head("Your servers", Some(div().child(note).into_any_element())))
            .child(self.boxed("ai-servers", rows))
            .child(self.group_head("Found in your agents", None))
            .child(self.found_servers(cx))
    }

    fn builtin_row(&self) -> AnyElement {
        let theme = &self.data.theme;
        self.server_shell(
            self.lead(
                svg()
                    .path(icons::SPOOL)
                    .size(px(17.))
                    .text_color(theme.accent_ink)
                    .into_any_element(),
            ),
            self.label_lines(
                div().body().child("jaal browser").into_any_element(),
                vec!["Built in".into()],
                self.caption_line("Tabs, pages, sign-ins and approvals. Every thread has it."),
            ),
            vec![self.status(true, "Always on").into_any_element()],
        )
        .into_any_element()
    }

    fn server_shell(&self, lead: Div, label: Div, right: Vec<AnyElement>) -> Div {
        div()
            .min_h(px(52.))
            .px(px(space::S4))
            .py(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .child(lead)
            .child(label)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .children(right),
            )
    }

    fn server_lead(&self, config: &ServerConfig) -> Div {
        let theme = &self.data.theme;
        match &config.url {
            Some(url) => self.lead(self.site_icon(url)),
            None => self.lead(
                svg()
                    .path(icons::space_icon("terminal"))
                    .size(px(size::ICON))
                    .text_color(theme.ink_2)
                    .into_any_element(),
            ),
        }
    }

    fn server_row(&self, name: &str, config: &ServerConfig, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let ai = &self.data.ai;
        let on = !ai.settings.mcp_servers_off.iter().any(|item| item == name);
        let status = ai.tools.as_ref().and_then(|report| report.server(name));
        let open = self.pages.open.as_deref() == Some(name);
        let off_in: Vec<SharedString> = ai
            .spaces
            .iter()
            .filter(|space| {
                ai.settings
                    .mcp_spaces_off
                    .get(name)
                    .is_some_and(|off| off.contains(&space.key))
            })
            .map(|space| format!("Off in {}", space.name).into())
            .collect();
        let tags = if on { off_in } else { Vec::new() };
        let (detail, right) = self.server_state(name, config, on, status, cx);
        let state = match status {
            _ if !on => "Off".to_string(),
            Some(status) => format!("{:?}", status.state),
            None => "Unchecked".to_string(),
        };
        let owned = name.to_owned();
        let row = self
            .server_shell(
                self.server_lead(config).when(!on, |lead| lead.opacity(0.5)),
                self.label_lines(
                    div().body().child(name.to_owned()).into_any_element(),
                    tags,
                    detail,
                )
                .when(!on, |label| label.opacity(0.5)),
                right,
            )
            .id(SharedString::from(format!("ai-server-{name}")))
            .cursor_pointer()
            .when(open, |row| row.bg(theme.fill))
            .hover(|style| style.bg(theme.fill))
            .children(super::trace(format!("ai-server-state-{name}-{state}")))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.pages.open =
                    (this.pages.open.as_deref() != Some(owned.as_str())).then(|| owned.clone());
                this.pages.confirm = None;
                cx.notify();
            }));
        div()
            .child(row)
            .when(open, |block| {
                block.child(self.server_more(name, config, status, cx))
            })
            .into_any_element()
    }

    /// The row's second line and its right side, from the last check.
    fn server_state(
        &self,
        name: &str,
        config: &ServerConfig,
        on: bool,
        status: Option<&ServerStatus>,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Vec<AnyElement>) {
        let address = config.summary();
        let owned = name.to_owned();
        let switch = self
            .toggle(
                format!("ai-server-on-{name}"),
                on,
                false,
                cx.listener(move |this, _, _, cx| {
                    let name = owned.clone();
                    this.call(cx, move |shell, cx| shell.set_server_on(&name, !on, cx));
                }),
            )
            .into_any_element();
        if let Some(message) = self.data.ai.busy_with(name) {
            return (
                self.caption_line(address),
                vec![self.caption_line(message.to_owned()), switch],
            );
        }
        if !on {
            return (
                self.caption_line(address),
                vec![self.status(false, "Turned off").into_any_element(), switch],
            );
        }
        let Some(status) = status else {
            let note = if self.data.ai.tools_checking {
                "Checking…"
            } else {
                "Not checked yet"
            };
            return (
                self.caption_line(address),
                vec![self.status(false, note).into_any_element(), switch],
            );
        };
        match status.state {
            ServerState::Ready => {
                let tools = match status.tools.len() {
                    1 => "1 tool".to_string(),
                    count => format!("{count} tools"),
                };
                let line = if status.signed_in {
                    format!("{address} · signed in")
                } else {
                    address
                };
                (
                    self.caption_line(line),
                    vec![self.status(true, tools).into_any_element(), switch],
                )
            }
            ServerState::NeedsSignIn => self.needs_sign_in(name, address, status, switch, cx),
            ServerState::Unreachable | ServerState::Error => {
                let word = if status.state == ServerState::Unreachable {
                    "Unreachable"
                } else {
                    "Problem"
                };
                let detail = status.detail.clone().unwrap_or_default();
                (
                    self.caption_line(format!("{address} · {detail}")),
                    vec![self.status(false, word).into_any_element(), switch],
                )
            }
        }
    }

    /// A server waiting for its sign-in: why on the second line, Sign in on the right.
    fn needs_sign_in(
        &self,
        name: &str,
        address: String,
        status: &ServerStatus,
        switch: AnyElement,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Vec<AnyElement>) {
        let theme = &self.data.theme;
        let why = status
            .detail
            .clone()
            .unwrap_or_else(|| "Sign in so threads can use it.".into());
        let detail = div()
            .flex()
            .gap(px(space::S1))
            .caption()
            .truncate()
            .child(div().text_color(theme.ink_3).child(format!("{address} ·")))
            .child(div().text_color(theme.accent_ink).child(why))
            .into_any_element();
        let owned = name.to_owned();
        let sign_in = self
            .row_button(
                format!("ai-server-sign-in-{name}"),
                "Sign in",
                None,
                Kind::Primary,
                cx.listener(move |this, _, _, cx| {
                    let name = owned.clone();
                    this.call(cx, move |shell, cx| shell.sign_in_server(&name, true, cx));
                }),
            )
            .into_any_element();
        (detail, vec![sign_in, switch])
    }

    /// Under an open server: its spaces, its tools, where its secret is,
    /// then Edit, Check again, Sign out and Remove.
    fn server_more(
        &self,
        name: &str,
        config: &ServerConfig,
        status: Option<&ServerStatus>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.data.theme;
        let ai = &self.data.ai;
        let spaces = div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .children(ai.spaces.iter().map(|space| {
                let on = !ai
                    .settings
                    .mcp_spaces_off
                    .get(name)
                    .is_some_and(|off| off.contains(&space.key));
                let (server, key) = (name.to_owned(), space.key.clone());
                div()
                    .h(px(26.))
                    .pl(px(9.))
                    .pr(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .rounded(px(7.))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.line)
                    .caption()
                    .text_color(if on { theme.ink } else { theme.ink_3 })
                    .child(
                        div()
                            .size(px(8.))
                            .rounded(px(2.5))
                            .bg(space.color)
                            .when(!on, |dot| dot.opacity(0.45)),
                    )
                    .child(space.name.clone())
                    .child(self.toggle(
                        format!("ai-space-{name}-{}", space.key),
                        on,
                        true,
                        cx.listener(move |this, _, _, cx| {
                            let (server, key) = (server.clone(), key.clone());
                            this.call(cx, move |shell, cx| {
                                shell.set_server_space(&server, &key, !on, cx)
                            });
                        }),
                    ))
            }));
        let tools = status
            .map(|status| status.tools.clone())
            .unwrap_or_default();
        let tools_text = match tools.len() {
            0 => "None listed yet".to_string(),
            1..=4 => tools.join(", "),
            count => format!("{} and {} more", tools[..4].join(", "), count - 4),
        };
        let variables = config.variables();
        let secret = if status.is_some_and(|status| status.signed_in) {
            "Signed in through jaal. The token is in Windows Credential Manager.".to_string()
        } else if variables.is_empty() {
            "None".to_string()
        } else {
            format!(
                "{}, kept in Windows Credential Manager",
                variables.join(", ")
            )
        };
        let mut facts = vec![("Tools it offers", self.caption_line(tools_text))];
        if !ai.spaces.is_empty() {
            facts.insert(0, ("Spaces", spaces.into_any_element()));
        }
        facts.push(("Sign-in", self.caption_line(secret)));
        div().child(self.row_more(facts, self.server_actions(name, config, status, cx)))
    }

    fn server_actions(
        &self,
        name: &str,
        config: &ServerConfig,
        status: Option<&ServerStatus>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (edit_name, edit_config) = (name.to_owned(), config.clone());
        let mut actions = vec![
            self.row_button(
                format!("ai-server-edit-{name}"),
                "Edit",
                Some(icons::space_icon("pen")),
                Kind::Ghost,
                cx.listener(move |this, _, window, cx| {
                    this.open_server_form(
                        Some((edit_name.clone(), edit_config.clone())),
                        window,
                        cx,
                    );
                    cx.notify();
                }),
            )
            .into_any_element(),
            self.row_button(
                format!("ai-server-check-{name}"),
                "Check again",
                Some(icons::RELOAD),
                Kind::Ghost,
                cx.listener(|this, _, _, cx| {
                    this.call(cx, |shell, cx| shell.check_ai_tools(cx));
                }),
            )
            .into_any_element(),
        ];
        if status.is_some_and(|status| status.signed_in) {
            let owned = name.to_owned();
            actions.push(
                self.row_button(
                    format!("ai-server-sign-out-{name}"),
                    "Sign out",
                    None,
                    Kind::Ghost,
                    cx.listener(move |this, _, _, cx| {
                        let name = owned.clone();
                        this.call(cx, move |shell, cx| shell.sign_in_server(&name, false, cx));
                    }),
                )
                .into_any_element(),
            );
        }
        let confirming = self.pages.confirm.as_deref() == Some(name);
        let owned = name.to_owned();
        actions.push(
            self.row_button(
                format!("ai-server-remove-{name}"),
                if confirming {
                    format!("Remove {name} and its sign-in?")
                } else {
                    "Remove".into()
                },
                Some(icons::TRASH),
                Kind::Danger,
                cx.listener(move |this, _, _, cx| {
                    if this.pages.confirm.as_deref() == Some(owned.as_str()) {
                        let name = owned.clone();
                        this.pages.confirm = None;
                        this.pages.open = None;
                        this.call(cx, move |shell, cx| shell.remove_server(&name, cx));
                    } else {
                        this.pages.confirm = Some(owned.clone());
                    }
                    cx.notify();
                }),
            )
            .into_any_element(),
        );
        actions
    }

    fn found_servers(&self, cx: &mut Context<Self>) -> AnyElement {
        let found = self
            .data
            .ai
            .tools
            .as_ref()
            .map(|report| report.found.clone())
            .unwrap_or_default();
        if found.is_empty() {
            let text = if self.data.ai.tools.is_none() {
                "jaal reads Claude Code's and Codex's configs when it checks your servers."
            } else {
                "Neither Claude Code nor Codex names a server in its config."
            };
            return self
                .boxed(
                    "ai-found",
                    vec![
                        div()
                            .px(px(space::S4))
                            .py(px(space::S3))
                            .child(self.caption_line(text))
                            .into_any_element(),
                    ],
                )
                .into_any_element();
        }
        let rows = found
            .iter()
            .map(|server| self.found_row(server, cx))
            .collect();
        self.boxed("ai-found", rows).into_any_element()
    }

    fn found_row(&self, server: &FoundServer, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let lead = if server.summary.starts_with("http") {
            self.lead(self.site_icon(&server.summary))
        } else {
            self.lead(
                svg()
                    .path(icons::space_icon("terminal"))
                    .size(px(size::ICON))
                    .text_color(theme.ink_2)
                    .into_any_element(),
            )
        };
        let from = match (server.from.as_str(), server.scope.as_str()) {
            ("claude", "user") => "Claude Code".to_string(),
            ("claude", scope) => format!("Claude Code · {scope}"),
            _ => "Codex".to_string(),
        };
        let action = if server.added {
            div()
                .w(px(64.))
                .flex()
                .justify_end()
                .items_center()
                .gap(px(5.))
                .caption()
                .text_color(theme.ink_3)
                .child(
                    svg()
                        .path(icons::CHECK)
                        .size(px(13.))
                        .text_color(theme.ink_3),
                )
                .child("Added")
                .into_any_element()
        } else if server.sse {
            self.caption_line("Uses SSE")
        } else {
            let (id, name) = (server.id.clone(), server.name.clone());
            self.row_button(
                format!("ai-found-add-{}", server.id),
                "Add",
                None,
                Kind::Secondary,
                cx.listener(move |this, _, _, cx| {
                    let (id, name) = (id.clone(), name.clone());
                    this.call(cx, move |shell, cx| shell.import_server(&id, &name, cx));
                }),
            )
            .into_any_element()
        };
        self.server_shell(
            lead.when(server.added, |lead| lead.opacity(0.5)),
            self.label_lines(
                div().body().child(server.name.clone()).into_any_element(),
                Vec::new(),
                self.caption_line(server.summary.clone()),
            ),
            vec![
                div()
                    .w(px(150.))
                    .child(self.caption_line(from))
                    .into_any_element(),
                action,
            ],
        )
        .into_any_element()
    }
}
