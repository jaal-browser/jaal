//! Settings › AI › Tools: the user's MCP servers, then the servers found in
//! Claude Code's and Codex's own configs, ready to copy in. Structure from
//! T3 Code's Settings › Tools.
use gpui::{AnyElement, Context, Div, SharedString, div, prelude::*, px, svg};

use super::{SettingsView, ai_pages::AiPage, controls::Kind, parts::RowState, trace};
use crate::{
    ai::tools::{FoundServer, ServerConfig, ServerState, ServerStatus},
    icons,
    theme::{TypeScale, radius, space},
    ui,
};

/// How many of a server's tools an open row names before "and 34 more".
const NAMED_TOOLS: usize = 4;

/// The agents whose configs jaal reads, as jaal-ai names them.
const AGENTS: [(Option<&str>, &str); 3] = [
    (None, "All agents"),
    (Some("claude"), "Claude Code"),
    (Some("codex"), "Codex"),
];

/// A check's sentence as the end of a line: "Couldn't reach it." becomes
/// "couldn't reach it".
fn aside(sentence: &str) -> SharedString {
    let sentence = sentence.trim_end_matches('.');
    let mut chars = sentence.chars();
    let Some(first) = chars.next() else {
        return "".into();
    };
    if chars.clone().next().is_some_and(char::is_lowercase) {
        format!("{}{}", first.to_lowercase(), chars.as_str()).into()
    } else {
        sentence.to_owned().into()
    }
}

/// What a working server's address doesn't say by itself.
fn how_it_connects(config: &ServerConfig, status: &ServerStatus) -> Option<SharedString> {
    if status.signed_in {
        Some("signed in".into())
    } else if config.url.is_none() {
        Some("runs on this computer".into())
    } else {
        match config.headers.len() {
            0 => None,
            1 => Some("uses a header".into()),
            count => Some(format!("uses {count} headers").into()),
        }
    }
}

impl SettingsView {
    pub(super) fn tools_page(&self, cx: &mut Context<Self>) -> Div {
        let ai = &self.data.ai;
        let add = Self::large(self.row_button(
            "ai-add-server",
            "Add server",
            Some(icons::PLUS),
            Kind::Raised,
            cx.listener(|this, _, window, cx| {
                this.open_server_form(None, window, cx);
                cx.notify();
            }),
        ))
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
                self.note_row("No servers of your own yet. Add one, or copy one your agents use."),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(self.page_head(
                Some(AiPage::Tools),
                "MCP servers every thread can use, on top of jaal's browser. Threads never load the servers in your own Claude Code or Codex config.",
                vec![add],
                cx,
            ))
            .child(self.group_head("Your servers", Some(div().child(note).into_any_element())))
            .child(self.boxed("ai-servers", rows))
            .child(self.group_head("Found in your agents", self.agent_filter(cx)))
            .child(self.found_servers(cx))
    }

    fn builtin_row(&self) -> AnyElement {
        let theme = &self.data.theme;
        let lead = self
            .lead(
                svg()
                    .path(icons::SPOOL)
                    .size(px(17.))
                    .text_color(theme.on_accent)
                    .into_any_element(),
            )
            .bg(theme.accent);
        self.page_row(
            Some(lead),
            self.label_lines(
                self.name("jaal browser"),
                vec!["Built in".into()],
                self.caption_line("Tabs, pages, sign-ins and approvals. Every thread has it."),
            ),
            Some(self.status(true, "Always on")),
            Vec::new(),
        )
        .into_any_element()
    }

    fn server_lead(&self, config: &ServerConfig) -> Div {
        match &config.url {
            Some(url) => self.lead(self.site_icon(url, crate::theme::size::ICON)),
            None => self.icon_lead(icons::space_icon("terminal")),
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
        let RowState {
            detail,
            status: word,
            controls,
        } = self.server_state(name, config, on, status, cx);
        let state = match status {
            _ if !on => "Off".to_string(),
            Some(status) => format!("{:?}", status.state),
            None => "Unchecked".to_string(),
        };
        let owned = name.to_owned();
        let row = self
            .page_row(
                Some(self.server_lead(config).when(!on, |lead| lead.opacity(0.5))),
                self.label_lines(self.name(name.to_owned()), tags, detail)
                    .when(!on, |label| label.opacity(0.5)),
                word,
                controls,
            )
            .id(SharedString::from(format!("ai-server-{name}")))
            .cursor_pointer()
            .when(open, |row| row.bg(theme.fill_hover))
            .hover(|style| style.bg(theme.fill_hover))
            .children(trace(format!("ai-server-state-{name}-{state}")))
            .on_click(cx.listener(move |this, _, _, cx| this.open_row(&owned, cx)));
        div()
            .flex()
            .flex_col()
            .child(row)
            .when(open, |block| {
                block.child(self.server_more(name, config, status, cx))
            })
            .into_any_element()
    }

    /// The row's second line and its right end, from the last check.
    fn server_state(
        &self,
        name: &str,
        config: &ServerConfig,
        on: bool,
        status: Option<&ServerStatus>,
        cx: &mut Context<Self>,
    ) -> RowState {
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
        let row = |aside: Option<SharedString>, ready: bool, word: SharedString| RowState {
            detail: self.code_line(address.clone(), aside, false),
            status: Some(self.status(ready, word)),
            controls: vec![switch],
        };
        if let Some(message) = self.data.ai.busy_with(name) {
            return row(None, false, message.to_owned().into());
        }
        if !on {
            return row(None, false, "Turned off".into());
        }
        let Some(status) = status else {
            let checking = self.data.ai.tools_checking;
            let word = if checking {
                "Checking…"
            } else {
                "Not checked yet"
            };
            return row(None, false, word.into());
        };
        let detail = status.detail.as_deref();
        match status.state {
            ServerState::Ready => {
                let tools = match status.tools.len() {
                    1 => "1 tool".to_string(),
                    count => format!("{count} tools"),
                };
                row(how_it_connects(config, status), true, tools.into())
            }
            ServerState::NeedsSignIn => RowState {
                detail: self.code_line(
                    address,
                    Some(aside(detail.unwrap_or("Sign in so threads can use it."))),
                    true,
                ),
                status: None,
                controls: self.sign_in_controls(name, cx),
            },
            ServerState::Unreachable => row(detail.map(aside), false, "Unreachable".into()),
            ServerState::Error => row(detail.map(aside), false, "Problem".into()),
        }
    }

    /// Sign in, and a menu dot that opens the row, where it can be turned off.
    fn sign_in_controls(&self, name: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (server, row) = (name.to_owned(), name.to_owned());
        vec![
            self.row_button(
                format!("ai-server-sign-in-{name}"),
                "Sign in",
                None,
                Kind::Primary,
                cx.listener(move |this, _, _, cx| {
                    let name = server.clone();
                    this.call(cx, move |shell, cx| shell.sign_in_server(&name, true, cx));
                }),
            )
            .into_any_element(),
            self.row_button(
                format!("ai-server-more-{name}"),
                "",
                Some(icons::MORE),
                Kind::Ghost,
                cx.listener(move |this, _, _, cx| this.open_row(&row, cx)),
            )
            .into_any_element(),
        ]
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
        let mut facts: Vec<(SharedString, AnyElement)> = Vec::new();
        if !self.data.ai.spaces.is_empty() {
            facts.push(("Spaces".into(), self.server_spaces(name, cx)));
        }
        let tools = status.map_or(&[][..], |status| &status.tools);
        facts.push(("Tools it offers".into(), self.tool_names(tools)));
        facts.push(("Sign-in".into(), self.server_secret(config, status)));
        self.row_more(facts, self.server_actions(name, config, status, cx))
    }

    /// A switch for the server in each space.
    fn server_spaces(&self, name: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let ai = &self.data.ai;
        div()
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
                    .rounded(px(radius::MEDIUM - 1.))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.line)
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
            }))
            .into_any_element()
    }

    fn tool_names(&self, tools: &[String]) -> AnyElement {
        let theme = &self.data.theme;
        if tools.is_empty() {
            return div().child("None listed yet").into_any_element();
        }
        let more = tools.len().saturating_sub(NAMED_TOOLS);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(3.))
            .children(tools.iter().take(NAMED_TOOLS).map(|tool| {
                div()
                    .px(px(5.))
                    .py(px(1.))
                    .rounded(px(radius::SMALL - 2.))
                    .bg(theme.fill)
                    .code()
                    .child(tool.clone())
            }))
            .when(more > 0, |names| {
                names.child(div().pl(px(space::S1)).child(format!("and {more} more")))
            })
            .into_any_element()
    }

    /// What proves the user to the server, and where jaal keeps it.
    fn server_secret(&self, config: &ServerConfig, status: Option<&ServerStatus>) -> AnyElement {
        if status.is_some_and(|status| status.signed_in) {
            return div()
                .child("Signed in through jaal. The token is in Windows Credential Manager.")
                .into_any_element();
        }
        let label = if config.url.is_some() {
            "Header"
        } else {
            "Variable"
        };
        let keys = |secret: bool| -> Option<String> {
            let keys: Vec<&str> = config
                .values()
                .iter()
                .filter(|(_, value)| value.contains("${") == secret)
                .map(|(key, _)| key.as_str())
                .collect();
            (!keys.is_empty()).then(|| keys.join(", "))
        };
        if let Some(secret) = keys(true) {
            self.naming(label, secret, ", kept in Windows Credential Manager")
        } else if config.variables().is_empty() {
            match keys(false) {
                Some(plain) => self.naming(label, plain, ", not a secret"),
                None => div().child("None").into_any_element(),
            }
        } else {
            self.naming(
                if config.url.is_some() {
                    "Address"
                } else {
                    "Argument"
                },
                config.variables().join(", "),
                ", kept in Windows Credential Manager",
            )
        }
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
            ),
            self.row_button(
                format!("ai-server-check-{name}"),
                "Check again",
                Some(icons::RELOAD),
                Kind::Ghost,
                cx.listener(|this, _, _, cx| {
                    this.call(cx, |shell, cx| shell.check_ai_tools(cx));
                }),
            ),
        ];
        let off = self.data.ai.settings.mcp_servers_off.iter();
        // Its row has Sign in where the others have their switch.
        if status.is_some_and(|status| status.state == ServerState::NeedsSignIn)
            && !off.into_iter().any(|item| item == name)
        {
            let owned = name.to_owned();
            actions.push(self.row_button(
                format!("ai-server-turn-off-{name}"),
                "Turn off",
                None,
                Kind::Ghost,
                cx.listener(move |this, _, _, cx| {
                    let name = owned.clone();
                    this.call(cx, move |shell, cx| shell.set_server_on(&name, false, cx));
                }),
            ));
        }
        if status.is_some_and(|status| status.signed_in) {
            let owned = name.to_owned();
            actions.push(self.row_button(
                format!("ai-server-sign-out-{name}"),
                "Sign out",
                None,
                Kind::Ghost,
                cx.listener(move |this, _, _, cx| {
                    let name = owned.clone();
                    this.call(cx, move |shell, cx| shell.sign_in_server(&name, false, cx));
                }),
            ));
        }
        let confirming = self.pages.confirm.as_deref() == Some(name);
        let owned = name.to_owned();
        actions.push(self.row_button(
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
        ));
        actions
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect()
    }

    fn found(&self) -> &[FoundServer] {
        self.data
            .ai
            .tools
            .as_ref()
            .map_or(&[], |report| &report.found)
    }

    /// Which agent's servers to list, once both have some.
    fn agent_filter(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let found = self.found();
        let has = |agent: &str| found.iter().any(|server| server.from == agent);
        if !(has("claude") && has("codex")) {
            return None;
        }
        let theme = &self.data.theme;
        let open = self.pages.agent_menu;
        let (_, current) = AGENTS
            .into_iter()
            .find(|(agent, _)| *agent == self.pages.agent)
            .unwrap_or(AGENTS[0]);
        let button = div()
            .id("ai-found-filter")
            .h(px(26.))
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(radius::MEDIUM - 1.))
            .bg(if open { theme.fill_press } else { theme.fill })
            .hover(|style| style.bg(theme.fill_press))
            .cursor_pointer()
            .text_color(theme.ink_2)
            .child(current)
            .child(
                svg()
                    .path(icons::CHEVRON_DOWN)
                    .size(px(11.))
                    .text_color(theme.ink_3),
            )
            .children(trace("ai-found-filter".into()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.pages.agent_menu = !open;
                cx.notify();
            }));
        let menu = open.then(|| {
            ui::menu(theme)
                .id("ai-found-filter-menu")
                .occlude()
                .mt(px(space::S1))
                .w(px(168.))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.pages.agent_menu = false;
                    cx.notify();
                }))
                .children(AGENTS.map(|(agent, label)| {
                    let item = ui::MenuItem::new(label, label, theme).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.pages.agent = agent;
                            this.pages.agent_menu = false;
                            cx.notify();
                        },
                    ));
                    div()
                        .relative()
                        .child(if agent == self.pages.agent {
                            item.icon(icons::CHECK)
                        } else {
                            item
                        })
                        .children(trace(format!(
                            "ai-found-only-{}",
                            agent.unwrap_or("everyone")
                        )))
                }))
                .into_any_element()
        });
        Some(self.dropdown(button, menu))
    }

    fn found_servers(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = self
            .found()
            .iter()
            .filter(|server| self.pages.agent.is_none_or(|agent| server.from == agent))
            .map(|server| self.found_row(server, cx))
            .collect();
        if rows.is_empty() {
            rows.push(self.note_row(if self.data.ai.tools.is_none() {
                "jaal reads Claude Code's and Codex's configs when it checks your servers."
            } else {
                "Neither Claude Code nor Codex names a server in its config."
            }));
        }
        self.boxed("ai-found", rows).into_any_element()
    }

    fn found_row(&self, server: &FoundServer, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let lead = if server.summary.starts_with("http") {
            self.lead(self.site_icon(&server.summary, crate::theme::size::ICON))
        } else {
            self.icon_lead(icons::space_icon("terminal"))
        };
        let from: SharedString = match (server.from.as_str(), server.scope.as_str()) {
            ("claude", "user") => "Claude Code".into(),
            ("claude", scope) => format!("Claude Code · {scope}").into(),
            _ => "Codex".into(),
        };
        let action = if server.added {
            div()
                .w(px(space::S8 * 2.))
                .flex()
                .justify_end()
                .items_center()
                .gap(px(5.))
                .note()
                .text_color(theme.ink_3)
                .child(ui::icon(icons::CHECK, theme.ink_3).size(px(13.)))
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
                Kind::Raised,
                cx.listener(move |this, _, _, cx| {
                    let (id, name) = (id.clone(), name.clone());
                    this.call(cx, move |shell, cx| shell.import_server(&id, &name, cx));
                }),
            )
            .w(px(space::S8 * 2.))
            .into_any_element()
        };
        self.page_row(
            Some(lead.when(server.added, |lead| lead.opacity(0.5))),
            self.label_lines(
                self.name(server.name.clone()),
                Vec::new(),
                self.code_line(server.summary.clone(), None, false),
            )
            .when(server.added, |label| label.opacity(0.5)),
            Some(self.found_from(&server.from, from)),
            vec![action],
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::aside;

    #[test]
    fn a_checks_sentence_ends_the_address_line() {
        assert_eq!(aside("Couldn't reach it."), "couldn't reach it");
        assert_eq!(aside("SSE isn't supported."), "SSE isn't supported");
        assert_eq!(aside(""), "");
    }
}
