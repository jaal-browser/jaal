//! Add or edit an MCP server: a name, a URL or a command, and headers or
//! variables, each one secret or not (T3 Code's McpServerDialog). Secret
//! values go to Windows Credential Manager; settings.json keeps `${NAME}`.
//! "Paste JSON" fills the form from a server's docs.
use std::collections::BTreeMap;

use gpui::{
    AnyElement, Context, Div, Entity, Focusable, SharedString, Subscription, Window, div,
    prelude::*, px, svg,
};

use super::{SettingsView, controls::Kind, trace};
use crate::{
    ai::tools::{ServerConfig, ServerEdit, valid_name},
    icons,
    text_input::{TextInput, TextInputEvent},
    theme::{TypeScale, radius, space},
};

/// One header or variable. A saved secret's input stays empty; typing replaces it.
pub(super) struct ValueRow {
    key: Entity<TextInput>,
    value: Entity<TextInput>,
    secret: bool,
    /// The `${NAME}` it already refers to, when it was saved as a secret.
    saved: Option<String>,
}

pub(super) struct ServerForm {
    previous: Option<String>,
    command: bool,
    name: Entity<TextInput>,
    address: Entity<TextInput>,
    rows: Vec<ValueRow>,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

fn input(
    placeholder: &'static str,
    text: &str,
    view: &SettingsView,
    cx: &mut Context<SettingsView>,
) -> Entity<TextInput> {
    let theme = &view.data.theme;
    let input = cx.new(|cx| {
        TextInput::new(
            placeholder,
            theme.ink.into(),
            theme.ink_3.into(),
            theme.accent.into(),
            cx,
        )
    });
    input.update(cx, |input, cx| input.set_text(text.to_owned(), cx));
    input
}

/// A command line split like a shell would: spaces separate, quotes group.
pub(super) fn split_command(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

fn join_command(config: &ServerConfig) -> String {
    let quote = |word: &String| {
        if word.contains(' ') {
            format!("\"{word}\"")
        } else {
            word.clone()
        }
    };
    config
        .command
        .iter()
        .chain(&config.args)
        .map(quote)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The variable a secret header or value is kept under, such as AUTHORIZATION.
pub(super) fn variable(key: &str) -> String {
    key.to_ascii_uppercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// A value from a server's docs or an agent's config may be a token, so it is
/// kept as a secret unless it only refers to a variable.
fn literal(value: &str) -> bool {
    !value.contains("${")
}

/// The server a pasted snippet describes: `{"mcpServers": {name: config}}`,
/// `{name: config}` or a bare config.
pub(super) fn parse_pasted(text: &str) -> Option<(Option<String>, ServerConfig)> {
    let value: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
    if let Some(config) = ServerConfig::parse(&value) {
        return Some((None, config));
    }
    let servers = value
        .get("mcpServers")
        .or(value.get("servers"))
        .unwrap_or(&value);
    let (name, config) = servers.as_object()?.iter().next()?;
    Some((Some(name.clone()), ServerConfig::parse(config)?))
}

impl SettingsView {
    /// Opens the dialog, blank or filled from a server being edited.
    pub(super) fn open_server_form(
        &mut self,
        existing: Option<(String, ServerConfig)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = existing.as_ref().map(|(name, _)| name.clone());
        let form = self.build_form(
            previous,
            existing.map(|(name, config)| (Some(name), config)),
            false,
            window,
            cx,
        );
        self.pages.form = Some(form);
        cx.notify();
    }

    /// The form's inputs from a server, or blank ones.
    fn build_form(
        &mut self,
        previous: Option<String>,
        from: Option<(Option<String>, ServerConfig)>,
        pasted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ServerForm {
        let (name, config) = from.unwrap_or_default();
        let name = input("linear", name.as_deref().unwrap_or_default(), self, cx);
        let command = config.command.is_some();
        let address_text = if command {
            join_command(&config)
        } else {
            config.url.clone().unwrap_or_default()
        };
        let address = input(
            if command {
                "npx -y @upstash/context7-mcp"
            } else {
                "https://"
            },
            &address_text,
            self,
            cx,
        );
        let mut rows = Vec::new();
        for (key, value) in config.values() {
            let saved = value
                .strip_prefix("${")
                .and_then(|rest| rest.strip_suffix('}'))
                .map(str::to_owned);
            let shown = if saved.is_some() { "" } else { value.as_str() };
            rows.push(ValueRow {
                key: input("Authorization", key, self, cx),
                value: input(
                    if saved.is_some() && pasted {
                        "Type it, or leave it to the variable"
                    } else if saved.is_some() {
                        "Saved. Type to replace it."
                    } else {
                        "Value"
                    },
                    shown,
                    self,
                    cx,
                ),
                secret: saved.is_some() || (pasted && literal(value)),
                saved,
            });
        }
        let mut form = ServerForm {
            previous,
            command,
            name,
            address,
            rows,
            error: None,
            _subscriptions: Vec::new(),
        };
        let fields: Vec<Entity<TextInput>> = [form.name.clone(), form.address.clone()]
            .into_iter()
            .chain(
                form.rows
                    .iter()
                    .flat_map(|row| [row.key.clone(), row.value.clone()]),
            )
            .collect();
        for field in &fields {
            let subscription = self.watch_field(field, window, cx);
            form._subscriptions.push(subscription);
        }
        let focus = if form.previous.is_some() {
            &form.address
        } else {
            &form.name
        };
        crate::focus_field(&focus.focus_handle(cx), window);
        form
    }

    /// Enter in any field saves the form; Esc closes it.
    fn watch_field(
        &mut self,
        field: &Entity<TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe_in(field, window, |this, _, event, window, cx| match event {
            TextInputEvent::Submit(_) => this.save_form(cx),
            TextInputEvent::Cancel => {
                this.pages.form = None;
                window.focus(&this.focus);
                cx.notify();
            }
            TextInputEvent::Changed(_) => {}
        })
    }

    fn add_value_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let command = self.pages.form.as_ref().is_some_and(|form| form.command);
        let key = input(
            if command { "API_KEY" } else { "Authorization" },
            "",
            self,
            cx,
        );
        let value = input("Value", "", self, cx);
        crate::focus_field(&key.focus_handle(cx), window);
        let watching = [
            self.watch_field(&key, window, cx),
            self.watch_field(&value, window, cx),
        ];
        if let Some(form) = self.pages.form.as_mut() {
            form.rows.push(ValueRow {
                key,
                value,
                secret: true,
                saved: None,
            });
            form._subscriptions.extend(watching);
        }
        cx.notify();
    }

    /// Checks the form and hands the server to the shell to save.
    fn save_form(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.pages.form.as_ref() else {
            return;
        };
        let (previous, command) = (form.previous.clone(), form.command);
        let name = form.name.read(cx).text().trim().to_string();
        let address = form.address.read(cx).text().trim().to_string();
        let rows: Vec<(String, String, bool, Option<String>)> = form
            .rows
            .iter()
            .map(|row| {
                (
                    row.key.read(cx).text().trim().to_string(),
                    row.value.read(cx).text().to_string(),
                    row.secret,
                    row.saved.clone(),
                )
            })
            .collect();
        let taken = previous.as_deref() != Some(name.as_str())
            && self.data.ai.settings.mcp_servers.contains_key(&name);
        let blank = rows.iter().any(|(key, value, secret, saved)| {
            !key.is_empty() && value.is_empty() && !(*secret && saved.is_some())
        });
        let error = if !valid_name(&name) {
            Some("Use lowercase letters, digits, - and _, starting with a letter.")
        } else if taken {
            Some("There's already a server with this name.")
        } else if !command && !(address.starts_with("https://") || address.starts_with("http://")) {
            Some("Enter an http:// or https:// URL.")
        } else if command && split_command(&address).is_empty() {
            Some("Enter the command that starts the server.")
        } else if blank {
            Some("Enter each value, or remove its row.")
        } else {
            None
        };
        if let Some(error) = error {
            if let Some(form) = self.pages.form.as_mut() {
                form.error = Some(error.into());
            }
            cx.notify();
            return;
        }
        let mut values = BTreeMap::new();
        let mut secrets = BTreeMap::new();
        for (key, value, secret, saved) in rows {
            if key.is_empty() {
                continue;
            }
            match (&saved, secret, value.is_empty()) {
                (Some(saved), true, true) => {
                    values.insert(key, format!("${{{saved}}}"));
                }
                (_, true, _) => {
                    let name = variable(&key);
                    values.insert(key, format!("${{{name}}}"));
                    secrets.insert(name, value);
                }
                (_, false, _) => {
                    values.insert(key, value);
                }
            }
        }
        let mut config = ServerConfig::default();
        if command {
            let mut words = split_command(&address).into_iter();
            config.command = words.next();
            config.args = words.collect();
            config.env = values;
        } else {
            config.kind = Some("http".into());
            config.url = Some(address);
            config.headers = values;
        }
        let edit = ServerEdit {
            previous,
            name,
            config,
            secrets,
        };
        self.pages.form = None;
        self.call(cx, move |shell, cx| shell.save_server(edit, cx));
        cx.notify();
    }

    fn paste_into_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        match parse_pasted(&text) {
            Some((name, config)) => {
                let previous = self
                    .pages
                    .form
                    .as_ref()
                    .and_then(|form| form.previous.clone());
                let form = self.build_form(
                    previous.clone(),
                    Some((name.or(previous), config)),
                    true,
                    window,
                    cx,
                );
                self.pages.form = Some(form);
                cx.notify();
            }
            None => {
                if let Some(form) = self.pages.form.as_mut() {
                    form.error = Some("The clipboard has no MCP server JSON.".into());
                }
                cx.notify();
            }
        }
    }

    fn form_field(
        &self,
        label: &'static str,
        hint: Option<&'static str>,
        field: AnyElement,
    ) -> Div {
        let theme = &self.data.theme;
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .caption()
                    .strong()
                    .text_color(theme.ink_2)
                    .child(label)
                    .children(hint.map(|hint| {
                        div()
                            .ml_auto()
                            .regular()
                            .text_color(theme.ink_3)
                            .child(hint)
                    })),
            )
            .child(field)
    }

    fn input_box(
        &self,
        id: String,
        input: &Entity<TextInput>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.data.theme;
        let focused = input.focus_handle(cx).is_focused(window);
        div()
            .h(px(34.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(radius::MEDIUM))
            .bg(theme.surface)
            .border_1()
            .border_color(if focused {
                theme.accent
            } else {
                theme.line_strong
            })
            .body()
            .child(div().flex_1().min_w_0().child(input.clone()))
            .children(trace(id))
    }

    /// URL or Command, the current one raised.
    fn form_segment(
        &self,
        id: &'static str,
        label: &'static str,
        icon: &'static str,
        command: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let theme = &self.data.theme;
        let on = self
            .pages
            .form
            .as_ref()
            .is_some_and(|form| form.command == command);
        div()
            .id(id)
            .h(px(28.))
            .px(px(space::S3))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(radius::SMALL))
            .caption()
            .text_color(if on { theme.ink } else { theme.ink_2 })
            .when(on, |seg| {
                seg.bg(theme.raised).shadow(theme.raised_shadow.clone())
            })
            .cursor_pointer()
            .child(svg().path(icon).size(px(13.)).text_color(theme.ink_2))
            .child(label)
            .children(trace(format!("{id}-{on}")))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(form) = this.pages.form.as_mut() {
                    form.command = command;
                }
                cx.notify();
            }))
    }

    /// One header or variable: its name, its value, Secret or Plain, and remove.
    fn form_value_row(
        &self,
        index: usize,
        row: &ValueRow,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let secret = row.secret;
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                self.input_box(format!("ai-form-key-{index}"), &row.key, window, cx)
                    .w(px(150.))
                    .flex_none(),
            )
            .child(
                self.input_box(format!("ai-form-value-{index}"), &row.value, window, cx)
                    .flex_1(),
            )
            .child(self.row_button(
                format!("ai-form-secret-{index}"),
                if secret { "Secret" } else { "Plain" },
                secret.then_some(icons::LOCK),
                if secret { Kind::Secondary } else { Kind::Ghost },
                cx.listener(move |this, _, _, cx| {
                    if let Some(row) = this
                        .pages
                        .form
                        .as_mut()
                        .and_then(|form| form.rows.get_mut(index))
                    {
                        row.secret = !row.secret;
                    }
                    cx.notify();
                }),
            ))
            .child(self.row_button(
                format!("ai-form-remove-{index}"),
                "",
                Some(icons::CLOSE),
                Kind::Ghost,
                cx.listener(move |this, _, _, cx| {
                    if let Some(form) = this.pages.form.as_mut()
                        && index < form.rows.len()
                    {
                        form.rows.remove(index);
                    }
                    cx.notify();
                }),
            ))
            .into_any_element()
    }

    fn form_body(&self, form: &ServerForm, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = &self.data.theme;
        let rows: Vec<AnyElement> = form
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| self.form_value_row(index, row, window, cx))
            .collect();
        let add = self.row_button(
            "ai-form-add-value",
            if form.command {
                "Add variable"
            } else {
                "Add header"
            },
            Some(icons::PLUS),
            Kind::Ghost,
            cx.listener(|this, _, window, cx| this.add_value_row(window, cx)),
        );
        let reach = div()
            .flex()
            .child(
                div()
                    .p(px(2.))
                    .flex()
                    .gap(px(2.))
                    .rounded(px(radius::MEDIUM))
                    .bg(theme.fill)
                    .child(self.form_segment("ai-form-url", "URL", icons::LINK, false, cx))
                    .child(self.form_segment(
                        "ai-form-command",
                        "Command",
                        icons::space_icon("terminal"),
                        true,
                        cx,
                    )),
            )
            .into_any_element();
        let name = self
            .input_box("ai-form-name".into(), &form.name, window, cx)
            .into_any_element();
        let address = self
            .input_box("ai-form-address".into(), &form.address, window, cx)
            .into_any_element();
        div()
            .px(px(space::S5))
            .pt(px(space::S3))
            .pb(px(space::S4))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(self.form_field("Name", None, name))
            .child(self.form_field("How jaal reaches it", None, reach))
            .child(self.form_field(if form.command { "Command" } else { "URL" }, None, address))
            .child(self.form_field(
                if form.command { "Environment variables" } else { "Headers" },
                Some("Only if the server's docs ask for one"),
                div().flex().flex_col().gap(px(6.)).children(rows).child(div().ml(px(-10.)).child(add)).into_any_element(),
            ))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .caption()
                    .text_color(theme.ink_3)
                    .child(svg().path(icons::LOCK).size(px(13.)).mt(px(1.5)).text_color(theme.ink_3))
                    .child("Secrets go to Windows Credential Manager, never to jaal's settings file. If the server offers a sign-in, jaal starts it after you add it."),
            )
            .children(form.error.clone().map(|error| div().caption().text_color(theme.danger).child(error)))
    }

    fn form_footer(&self, editing: bool, cx: &mut Context<Self>) -> Div {
        let theme = &self.data.theme;
        div()
            .h(px(60.))
            .pl(px(space::S5))
            .pr(px(14.))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .border_t_1()
            .border_color(theme.line)
            .bg(theme.surface_2)
            .child(self.row_button(
                "ai-form-paste",
                "Paste JSON from the server's docs",
                Some(icons::DOCUMENT),
                Kind::Ghost,
                cx.listener(|this, _, window, cx| this.paste_into_form(window, cx)),
            ))
            .child(div().flex_1())
            .child(self.row_button(
                "ai-form-cancel",
                "Cancel",
                None,
                Kind::Ghost,
                cx.listener(|this, _, window, cx| {
                    this.pages.form = None;
                    window.focus(&this.focus);
                    cx.notify();
                }),
            ))
            .child(self.row_button(
                "ai-form-save",
                if editing { "Save" } else { "Add server" },
                None,
                Kind::Primary,
                cx.listener(|this, _, _, cx| this.save_form(cx)),
            ))
    }

    /// The dialog over the Tools page, when it is open.
    pub(super) fn server_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let form = self.pages.form.as_ref()?;
        let theme = &self.data.theme;
        let title: SharedString = match &form.previous {
            Some(name) => format!("Edit {name}").into(),
            None => "Add an MCP server".into(),
        };
        let dialog = div()
            .id("ai-server-dialog")
            .occlude()
            .w(px(540.))
            .max_w_full()
            .rounded(px(radius::LARGE + 2.))
            .bg(theme.surface)
            .shadow(theme.pop_shadow.clone())
            .overflow_hidden()
            .child(
                div()
                    .px(px(space::S5))
                    .pt(px(18.))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(div().title().strong().child(title))
                    .child(
                        div()
                            .caption()
                            .text_color(theme.ink_2)
                            .child("Every thread gets it, in every space. You can turn it off for a space after."),
                    ),
            )
            .child(self.form_body(form, window, cx))
            .child(self.form_footer(form.previous.is_some(), cx))
            .children(trace("ai-server-dialog".into()));
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(theme.fill_press)
                .flex()
                .justify_center()
                .pt(px(72.))
                .px(px(space::S4))
                .child(dialog)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_lines_split_like_a_shell() {
        assert_eq!(
            split_command(r#"npx -y "@scope/my server" --port 3000"#),
            ["npx", "-y", "@scope/my server", "--port", "3000"]
        );
        assert!(split_command("   ").is_empty());
    }

    #[test]
    fn pasted_docs_fill_the_form() {
        let (name, config) =
            parse_pasted(r#"{"mcpServers": {"linear": {"url": "https://mcp.linear.app/mcp"}}}"#)
                .unwrap();
        assert_eq!(name.as_deref(), Some("linear"));
        assert_eq!(config.url.as_deref(), Some("https://mcp.linear.app/mcp"));
        let (name, config) =
            parse_pasted(r#"{"command": "npx", "args": ["-y", "@upstash/context7-mcp"]}"#).unwrap();
        assert_eq!(
            (name, config.summary()),
            (None, "npx -y @upstash/context7-mcp".to_string())
        );
        assert!(parse_pasted("not json").is_none());
    }

    #[test]
    fn a_pasted_token_is_a_secret_and_a_variable_is_not() {
        assert!(literal("Bearer ghp_1"));
        assert!(!literal("Bearer ${GITHUB_TOKEN}"));
    }

    #[test]
    fn secret_names_are_shouting_snake_case() {
        assert_eq!(variable("Authorization"), "AUTHORIZATION");
        assert_eq!(variable("X-Api-Key"), "X_API_KEY");
    }
}
