//! Settings › AI › Tools and Skills: two pages under AI in the nav
//! (docs/design/2026-12-11/ai-tools.html). This file holds their state and
//! Settings › AI's links to them; parts.rs has what they are drawn from.
use gpui::{
    AnyElement, Context, Entity, SharedString, Subscription, div, point, prelude::*, px, svg,
};

use super::{AiSnapshot, SettingsView, server_form::ServerForm, trace};
use crate::{
    icons,
    settings::{Section, Setting},
    text_input::TextInput,
    theme::{radius, size, space},
};

/// The row in Settings › AI that opens to the paired agents.
const AGENTS_ROW: &str = "connected-agents";
/// How many servers the Tools link shows by their icons.
const FACES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AiPage {
    Tools,
    Skills,
}

impl AiPage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tools => "Tools",
            Self::Skills => "Skills",
        }
    }
}

/// One line typed into a row: a site for a skill, or a new skill's name.
pub(super) struct Field {
    pub owner: String,
    pub input: Entity<TextInput>,
    pub _subscription: Subscription,
}

#[derive(Default)]
pub(super) struct AiPages {
    pub page: Option<AiPage>,
    /// The server or skill whose row is open beneath it.
    pub open: Option<String>,
    pub form: Option<ServerForm>,
    pub add_menu: bool,
    /// The agent whose servers "Found in your agents" lists, or everyone's.
    pub agent: Option<&'static str>,
    pub agent_menu: bool,
    /// A Remove waiting for its second click.
    pub confirm: Option<String>,
    pub field: Option<Field>,
}

impl AiSnapshot {
    /// A server the last check found needing a sign-in, which the nav marks.
    pub fn server_needs_you(&self) -> bool {
        self.tools.as_ref().is_some_and(|report| {
            report.servers.iter().any(|server| {
                server.state == crate::ai::tools::ServerState::NeedsSignIn
                    && self.settings.mcp_servers.contains_key(&server.name)
                    && !self.settings.mcp_servers_off.contains(&server.name)
            })
        })
    }

    pub fn busy_with(&self, name: &str) -> Option<&str> {
        self.tools_busy
            .as_ref()
            .filter(|(busy, _)| busy == name)
            .map(|(_, message)| message.as_str())
    }
}

impl SettingsView {
    pub(super) fn open_ai_page(&mut self, page: AiPage, cx: &mut Context<Self>) {
        self.section = Section::Ai;
        self.pages = AiPages {
            page: Some(page),
            ..AiPages::default()
        };
        self.choosing = None;
        self.editing = None;
        self.search.update(cx, |input, cx| input.set_text("", cx));
        self.scroll.set_offset(point(px(0.), px(0.)));
        crate::log(&format!("ui: settings AI page {page:?}"));
        self.call(cx, |shell, cx| shell.check_ai_tools(cx));
        cx.notify();
    }

    /// Opens a row beneath itself, or closes it.
    pub(super) fn open_row(&mut self, name: &str, cx: &mut Context<Self>) {
        self.pages.open = (self.pages.open.as_deref() != Some(name)).then(|| name.to_owned());
        self.pages.confirm = None;
        self.pages.field = None;
        cx.notify();
    }

    pub(super) fn render_ai_page(&self, page: AiPage, cx: &mut Context<Self>) -> AnyElement {
        match page {
            AiPage::Tools => self.tools_page(cx),
            AiPage::Skills => self.skills_page(cx),
        }
        .children(trace(format!("ai-page-body-{page:?}")))
        .into_any_element()
    }

    /// Settings › AI's links to Tools and Skills, each with a one-line
    /// summary, and the agents paired with jaal, which open in place.
    pub(super) fn ai_links(&self, ids: &[Setting], cx: &mut Context<Self>) -> AnyElement {
        let rows = ids
            .iter()
            .map(|id| match id {
                Setting::AiTools => self.page_link(*id, AiPage::Tools, icons::PLUG, cx),
                Setting::AiSkills => self.page_link(*id, AiPage::Skills, icons::CUBE, cx),
                _ => self.agents_row(*id, cx),
            })
            .collect();
        self.boxed("ai-links", rows).into_any_element()
    }

    fn page_link(
        &self,
        id: Setting,
        page: AiPage,
        icon: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.data.theme;
        let (detail, mut right) = if page == AiPage::Tools {
            (self.tools_summary(), vec![self.faces()])
        } else {
            (self.skills_summary(), Vec::new())
        };
        if page == AiPage::Tools && self.data.ai.server_needs_you() {
            right.push(
                div()
                    .mx(px(space::S1))
                    .size(px(7.))
                    .rounded(px(3.5))
                    .bg(theme.accent)
                    .shadow(theme.halo())
                    .into_any_element(),
            );
        }
        right.push(self.chevron(icons::CHEVRON));
        self.page_row(
            Some(self.icon_lead(icon)),
            self.label_lines(
                self.plain_name(page.label()),
                Vec::new(),
                self.caption_line(detail),
            ),
            None,
            right,
        )
        .id(SharedString::from(format!("setting-{id:?}")))
        .cursor_pointer()
        .hover(|style| style.bg(theme.fill_hover))
        .children(trace(format!("ai-link-{page:?}")))
        .on_click(cx.listener(move |this, _, _, cx| this.open_ai_page(page, cx)))
        .into_any_element()
    }

    fn chevron(&self, icon: &'static str) -> AnyElement {
        svg()
            .path(icon)
            .size(px(14.))
            .text_color(self.data.theme.ink_3)
            .into_any_element()
    }

    /// jaal's own browser and the first servers, as overlapping icons.
    fn faces(&self) -> AnyElement {
        let theme = &self.data.theme;
        let ai = &self.data.ai.settings;
        let spool = svg()
            .path(icons::SPOOL)
            .size(px(13.))
            .text_color(theme.accent_ink)
            .into_any_element();
        let servers = ai
            .mcp_servers
            .iter()
            .filter(|(name, _)| !ai.mcp_servers_off.contains(name))
            .take(FACES)
            .map(|(_, config)| match config["url"].as_str() {
                Some(url) => self.site_icon(url, 13.),
                None => svg()
                    .path(icons::space_icon("terminal"))
                    .size(px(13.))
                    .text_color(theme.ink_2)
                    .into_any_element(),
            });
        div()
            .flex()
            .items_center()
            .children(
                std::iter::once(spool)
                    .chain(servers)
                    .enumerate()
                    .map(|(index, icon)| {
                        // A rim of the page's color keeps each from the next.
                        div()
                            .when(index > 0, |face| face.ml(px(-7.)))
                            .p(px(1.5))
                            .rounded(px(radius::MEDIUM - 0.5))
                            .bg(theme.surface)
                            .child(
                                div()
                                    .size(px(size::CHIP))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(radius::SMALL))
                                    .bg(theme.surface)
                                    .shadow(theme.raised_shadow.clone())
                                    .child(icon),
                            )
                    }),
            )
            .into_any_element()
    }

    fn agents_row(&self, id: Setting, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let open = self.pages.open.as_deref() == Some(AGENTS_ROW);
        let chevron = if open {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON
        };
        let row = self
            .page_row(
                Some(self.icon_lead(icons::AGENT)),
                self.label_lines(
                    self.plain_name("Connected agents"),
                    Vec::new(),
                    self.caption_line(self.agents_summary()),
                ),
                None,
                vec![self.chevron(chevron)],
            )
            .id(SharedString::from(format!("setting-{id:?}")))
            .cursor_pointer()
            .when(open, |row| row.bg(theme.fill_hover))
            .hover(|style| style.bg(theme.fill_hover))
            .children(trace("ai-link-Agents".into()))
            .on_click(cx.listener(|this, _, _, cx| this.open_row(AGENTS_ROW, cx)));
        div()
            .flex()
            .flex_col()
            .child(row)
            .when(open, |block| block.child(self.agents_more(cx)))
            .into_any_element()
    }

    fn tools_summary(&self) -> String {
        let ai = &self.data.ai;
        let count = ai.settings.mcp_servers.len();
        let servers = match count {
            0 => "jaal's browser".to_string(),
            1 => "jaal's browser and 1 MCP server".to_string(),
            count => format!("jaal's browser and {count} MCP servers"),
        };
        let waiting: Vec<&str> = ai
            .tools
            .iter()
            .flat_map(|report| &report.servers)
            .filter(|server| {
                server.state == crate::ai::tools::ServerState::NeedsSignIn
                    && ai.settings.mcp_servers.contains_key(&server.name)
            })
            .map(|server| server.name.as_str())
            .collect();
        match waiting.as_slice() {
            [] => servers,
            [one] => format!("{servers} · {one} needs you to sign in"),
            more => format!("{servers} · {} need you to sign in", more.len()),
        }
    }

    fn skills_summary(&self) -> String {
        let Some(report) = &self.data.ai.skills else {
            return "Skills from your folder, loaded when a thread needs one".into();
        };
        let on = report.skills.iter().filter(|skill| skill.enabled).count();
        let sited = report
            .skills
            .iter()
            .filter(|skill| skill.enabled && !skill.sites.is_empty())
            .count();
        match (on, sited) {
            (0, _) => "No skills yet".into(),
            (1, 0) => "1 skill".into(),
            (on, 0) => format!("{on} skills"),
            (on, sited) => format!("{on} skills · {sited} load only on their sites"),
        }
    }
}
