//! `/` in the thread page's prompt, after T3 Code's command menu: jaal's
//! own commands first, then the agent's (Codex's /compact) and its skills,
//! as one list. jaal runs its own; the agent's go into the text, since the
//! agent reads a typed `/name`.

use gpui::{AnyElement, Context, Focusable, SharedString, Window, div, prelude::*, px};

use super::ThreadView;
use crate::{
    ai::providers::{AgentCommand, CommandKind},
    composer::mention_score as score,
    icons,
    theme::{MONO, TypeScale, radius, size, space},
};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Item {
    Model,
    /// Turns this thread's browsing on or off; `on` is what it becomes.
    Web {
        on: bool,
    },
    Today,
    New,
    Agent {
        command: AgentCommand,
        /// Whose it is, for the row's badge: "Codex", "Claude".
        agent: &'static str,
    },
}

pub(super) struct Slash {
    pub items: Vec<Item>,
    pub selected: usize,
}

/// What the menu needs to know about the thread.
pub(super) struct Facts<'a> {
    pub started: bool,
    /// Settings › AI lets agents browse.
    pub browser_use: bool,
    pub browses: bool,
    pub provider: &'a str,
    pub commands: &'a [AgentCommand],
}

/// The word after a `/` that starts the prompt, while it is being typed:
/// "/comp" is "comp"; "/compact now" or "a/b" is nothing.
pub(super) fn query(text: &str) -> Option<&str> {
    let word = text.strip_prefix('/')?;
    (!word.contains(char::is_whitespace)).then_some(word)
}

impl Item {
    pub fn name(&self) -> &str {
        match self {
            Self::Model => "model",
            Self::Web { .. } => "web",
            Self::Today => "today",
            Self::New => "new",
            Self::Agent { command, .. } => &command.name,
        }
    }

    fn description(&self) -> &str {
        match self {
            Self::Model => "Switch the model or its effort for this thread",
            Self::Web { on: false } => "Turn browsing off for this thread",
            Self::Web { on: true } => "Let the agent browse the web in this thread",
            Self::Today => "Give it every tab in Today",
            Self::New => "Start a new thread",
            Self::Agent { command, .. } => &command.description,
        }
    }
}

fn agent_name(provider: &str) -> &'static str {
    match provider {
        "codex" => "Codex",
        "claude" => "Claude",
        _ => "Agent",
    }
}

/// The rows for `query`, jaal's first, each found by its name.
pub(super) fn items(query: &str, facts: &Facts) -> Vec<Item> {
    let query = query.to_lowercase();
    let mut all = vec![Item::Model];
    if facts.browser_use {
        all.push(Item::Web { on: !facts.browses });
    }
    all.push(Item::Today);
    if facts.started {
        all.push(Item::New);
    }
    let agent = agent_name(facts.provider);
    let (commands, skills): (Vec<_>, Vec<_>) = facts
        .commands
        .iter()
        .partition(|command| command.kind == CommandKind::Command);
    all.extend(
        commands
            .into_iter()
            .chain(skills)
            .map(|command| Item::Agent {
                command: command.clone(),
                agent,
            }),
    );
    let mut found: Vec<(u32, usize, Item)> = all
        .into_iter()
        .enumerate()
        .filter_map(|(order, item)| Some((score(item.name(), &query)?, order, item)))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    found.into_iter().map(|(_, _, item)| item).collect()
}

impl ThreadView {
    pub(super) fn pick_slash(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(super::Menu::Slash(slash)) = self.menu.take() else {
            return;
        };
        self.prompt.update(cx, |input, _| input.menu_open = false);
        let Some(item) = slash.items.into_iter().nth(index) else {
            return;
        };
        crate::log(&format!("ui: thread slash {}", item.name()));
        let tabs = self.chip_tabs(cx);
        let text = match &item {
            Item::Agent { command, .. } => format!("/{} ", command.name),
            _ => String::new(),
        };
        self.prompt
            .update(cx, |input, cx| input.set_text(&text, cx));
        window.focus(&self.prompt.focus_handle(cx));
        match item {
            Item::Model => self.open_picker(window, cx),
            Item::Web { on } => self.set_browsing(on, cx),
            Item::Today => self.add_today(cx),
            Item::New => {
                let _ = self.shell.update(cx, |shell, cx| {
                    shell.open_new_thread_with(String::new(), tabs, cx);
                });
            }
            Item::Agent { .. } => {}
        }
        cx.notify();
    }

    pub(super) fn set_browsing(&mut self, on: bool, cx: &mut Context<Self>) {
        let id = self.thread.id.clone();
        self.context.browses = on;
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.set_browsing(&id, on, cx));
        cx.notify();
    }

    fn chip_tabs(&self, cx: &Context<Self>) -> Vec<jaal_engine::Tab> {
        self.prompt
            .read(cx)
            .attachments()
            .filter_map(|page| match page.source {
                crate::prompt_input::Source::Tab(tab) => Some(tab),
                _ => None,
            })
            .collect()
    }

    /// Every Today tab that is a web page and not already given, as far as
    /// a prompt takes them.
    fn add_today(&mut self, cx: &mut Context<Self>) {
        let given = self.chip_tabs(cx);
        let room = super::MAX_PAGES.saturating_sub(self.prompt.read(cx).attachments().count());
        let pages: Vec<_> = self
            .context
            .tabs
            .iter()
            .filter(|tab| !tab.pinned && !given.contains(&tab.tab))
            .filter(|tab| crate::ai::is_web_page(&tab.url))
            .take(room)
            .map(super::MentionTab::attachment)
            .collect();
        self.prompt.update(cx, |input, cx| {
            for page in pages {
                input.insert_chip(page, cx);
            }
        });
    }

    pub(super) fn render_slash(&self, slash: &Slash, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let rows = slash.items.iter().enumerate().map(|(index, item)| {
            let (icon, badge) = match item {
                Item::Model => (icons::SPARKLE, None),
                Item::Web { .. } => (icons::SITE, None),
                Item::Today => (icons::SPACES, None),
                Item::New => (icons::PLUS, None),
                Item::Agent { command, agent } => match command.kind {
                    CommandKind::Command => (icons::CODE, Some((*agent, false))),
                    CommandKind::Skill => (icons::SKILL, Some(("Skill", true))),
                },
            };
            div()
                .id(SharedString::from(format!("slash-row-{index}")))
                .relative()
                .children(super::trace(format!("slash-row-{index}")))
                .h(px(size::CONTROL + 4.))
                .flex_none()
                .px(px(space::S2 + 2.))
                .flex()
                .items_center()
                .gap(px(space::S2 + 2.))
                .rounded(px(radius::MEDIUM))
                .cursor_pointer()
                .when(index == slash.selected, |row| row.bg(theme.selected))
                .hover(|row| row.bg(theme.fill_hover))
                .child(crate::ui::icon(icon, theme.ink_2))
                .child(
                    div()
                        .flex_none()
                        .font_family(MONO)
                        .text_color(theme.ink)
                        .child(format!("/{}", item.name())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.ink_3)
                        .child(item.description().to_owned()),
                )
                .children(
                    badge.map(|(label, accent)| crate::ai::picker::badge(label, accent, theme)),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.pick_slash(index, window, cx)),
                )
                .into_any_element()
        });
        div()
            .flex()
            .flex_col()
            .children(rows)
            .when(slash.items.is_empty(), |list| {
                list.child(
                    div()
                        .h(px(size::CONTROL + 4.))
                        .px(px(space::S2 + 2.))
                        .flex()
                        .items_center()
                        .text_color(theme.ink_3)
                        .child("No matching command"),
                )
            })
            .child(
                div()
                    .h(px(size::CONTROL))
                    .px(px(space::S2 + 2.))
                    .flex()
                    .items_center()
                    .caption()
                    .text_color(theme.ink_3)
                    .child(
                        // Fills the line: an auto margin on the link would
                        // swallow the gap after the key.
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(space::S2))
                            .child(crate::ui::keycap("Enter", theme))
                            .child("run"),
                    )
                    .child(self.slash_settings_link(cx)),
            )
            .into_any_element()
    }

    fn slash_settings_link(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .id("slash-settings")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .cursor_pointer()
            .text_color(theme.ink_2)
            .hover(|link| link.text_color(theme.ink))
            .child(crate::ui::icon(icons::SETTINGS, theme.ink_3).size(px(size::ICON - 4.)))
            .child("Skills and MCP servers in Settings › AI")
            .on_click(cx.listener(|this, _, _, cx| {
                let _ = this.shell.update(cx, |shell, cx| {
                    shell.open_settings(crate::settings::Section::Ai, String::new(), cx);
                });
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(name: &str, kind: CommandKind) -> AgentCommand {
        AgentCommand {
            name: name.into(),
            description: String::new(),
            kind,
        }
    }

    fn names(query: &str, facts: &Facts) -> Vec<String> {
        items(query, facts)
            .iter()
            .map(|item| item.name().to_owned())
            .collect()
    }

    #[test]
    fn a_slash_starting_the_prompt_asks_for_a_command() {
        assert_eq!(query("/comp"), Some("comp"));
        assert_eq!(query("/"), Some(""));
        assert_eq!(query("/compact now"), None);
        assert_eq!(query("and/or"), None);
    }

    #[test]
    fn jaals_commands_then_the_agents_then_its_skills() {
        let commands = [
            command("research", CommandKind::Skill),
            command("compact", CommandKind::Command),
        ];
        let facts = Facts {
            started: true,
            browser_use: true,
            browses: true,
            provider: "codex",
            commands: &commands,
        };
        assert_eq!(
            names("", &facts),
            ["model", "web", "today", "new", "compact", "research"]
        );
        assert_eq!(names("comp", &facts), ["compact"]);
        assert!(matches!(items("web", &facts)[0], Item::Web { on: false }));
    }

    #[test]
    fn a_new_thread_offers_no_new_and_no_web_when_agents_cant_browse() {
        let facts = Facts {
            started: false,
            browser_use: false,
            browses: false,
            provider: "claude",
            commands: &[],
        };
        assert_eq!(names("", &facts), ["model", "today"]);
    }
}
