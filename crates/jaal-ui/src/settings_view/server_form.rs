//! Add or edit an MCP server: a name, a URL or a command, and headers or
//! variables, each one secret or not (T3 Code's McpServerDialog). Secret
//! values go to Windows Credential Manager; settings.json keeps `${NAME}`.
//! "Paste JSON" fills the form from a server's docs.
use std::collections::BTreeMap;

use gpui::{Context, Entity, Focusable, SharedString, Subscription, Window, prelude::*};

use super::SettingsView;
use crate::{
    ai::tools::{ServerConfig, ServerEdit, valid_name},
    text_input::{TextInput, TextInputEvent},
};

mod dialog;
mod parse;

use parse::{join_command, literal, parse_pasted, split_command, variable};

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

/// A header's or variable's value, drawn as bullets while it is a secret.
fn value_input(
    placeholder: &'static str,
    text: &str,
    secret: bool,
    view: &SettingsView,
    cx: &mut Context<SettingsView>,
) -> Entity<TextInput> {
    let input = input(placeholder, text, view, cx);
    input.update(cx, |input, cx| input.set_masked(secret, cx));
    input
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
            let secret = saved.is_some() || (pasted && literal(value));
            rows.push(ValueRow {
                key: input("Authorization", key, self, cx),
                value: value_input(
                    if saved.is_some() && pasted {
                        "Type it, or leave it to the variable"
                    } else if saved.is_some() {
                        "Saved. Type to replace it."
                    } else {
                        "Value"
                    },
                    shown,
                    secret,
                    self,
                    cx,
                ),
                secret,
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
        let value = value_input("Value", "", true, self, cx);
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
            // An SSE server stays one: Claude threads reach it that way.
            let sse = previous
                .as_ref()
                .and_then(|name| self.data.ai.settings.mcp_servers.get(name))
                .is_some_and(|old| old.kind.as_deref() == Some("sse"));
            config.kind = Some(if sse { "sse" } else { "http" }.into());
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

    /// Makes a value a secret or plain again, which also shows it.
    fn toggle_secret(&mut self, index: usize, cx: &mut Context<Self>) {
        let row = self
            .pages
            .form
            .as_mut()
            .and_then(|form| form.rows.get_mut(index));
        if let Some(row) = row {
            row.secret = !row.secret;
            let secret = row.secret;
            row.value
                .update(cx, |input, cx| input.set_masked(secret, cx));
        }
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
}
