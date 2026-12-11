//! Settings › AI › Tools and Skills: two pages under AI in the nav
//! (docs/design/2026-12-11/ai-tools.html). This file holds their state and
//! the parts both draw: the page head, groups, boxed rows and switches.
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, SharedString, Stateful, Subscription, Window,
    div, point, prelude::*, px, svg,
};

use super::{AiSnapshot, SettingsView, server_form::ServerForm, trace};
use crate::{
    icons,
    settings::Section,
    text_input::TextInput,
    theme::{TypeScale, radius, size, space},
};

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

/// A control's click, kept from the row under it, which opens on a click.
fn alone(
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static {
    move |event, window, cx| {
        cx.stop_propagation();
        on_click(event, window, cx);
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

    pub(super) fn render_ai_page(&self, page: AiPage, cx: &mut Context<Self>) -> AnyElement {
        match page {
            AiPage::Tools => self.tools_page(cx),
            AiPage::Skills => self.skills_page(cx),
        }
        .children(trace(format!("ai-page-body-{page:?}")))
        .into_any_element()
    }

    /// "AI ›", the page's name, one line about it, and its actions.
    pub(super) fn page_head(
        &self,
        page: AiPage,
        detail: &'static str,
        actions: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.data.theme;
        div()
            .flex()
            .items_end()
            .gap(px(space::S3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .id("ai-page-back")
                            .flex()
                            .items_center()
                            .gap(px(space::S1))
                            .caption()
                            .text_color(theme.ink_3)
                            .cursor_pointer()
                            .hover(|style| style.text_color(theme.accent_ink))
                            .child("AI")
                            .child(
                                svg()
                                    .path(icons::CHEVRON)
                                    .size(px(size::ICON_SMALL))
                                    .text_color(theme.ink_3),
                            )
                            .on_click(
                                cx.listener(|this, _, _, cx| this.select_section(Section::Ai, cx)),
                            ),
                    )
                    .child(div().title().child(page.label()))
                    .child(
                        div()
                            .max_w(px(470.))
                            .caption()
                            .text_color(theme.ink_2)
                            .child(detail),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(space::S2))
                    .children(actions),
            )
    }

    /// A group's label, with an optional note at its right.
    pub(super) fn group_head(&self, label: &'static str, note: Option<AnyElement>) -> Div {
        div()
            .pt(px(space::S6))
            .pb(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .caption()
            .strong()
            .text_color(self.data.theme.ink_3)
            .child(label)
            .children(note.map(|note| div().ml_auto().regular().child(note)))
    }

    /// Rows in one rounded box, a hairline between them.
    pub(super) fn boxed(&self, id: &'static str, rows: Vec<AnyElement>) -> Stateful<Div> {
        let theme = &self.data.theme;
        div()
            .id(id)
            .rounded(px(radius::LARGE - 2.))
            .border_1()
            .border_color(theme.line)
            .overflow_hidden()
            .flex()
            .flex_col()
            .children(rows.into_iter().enumerate().map(|(index, row)| {
                div()
                    .when(index > 0, |row| row.border_t_1().border_color(theme.line))
                    .child(row)
            }))
    }

    /// A row's 28 px tile for its icon or the site's own.
    pub(super) fn lead(&self, child: AnyElement) -> Div {
        let theme = &self.data.theme;
        div()
            .size(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::MEDIUM))
            .bg(theme.surface)
            .shadow(theme.raised_shadow.clone())
            .child(child)
    }

    pub(super) fn site_icon(&self, url: &str) -> AnyElement {
        let image = self.data.favicons.image(url);
        crate::favicons::render(
            image.as_ref(),
            crate::favicons::Ground::of(&self.data.theme),
            size::ICON,
        )
    }

    /// A name with tags beside it and one caption line under it.
    pub(super) fn label_lines(
        &self,
        name: AnyElement,
        tags: Vec<SharedString>,
        detail: AnyElement,
    ) -> Div {
        let theme = &self.data.theme;
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(1.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(name)
                    .children(tags.into_iter().map(|tag| {
                        div()
                            .flex_none()
                            .h(px(18.))
                            .px(px(6.))
                            .rounded(px(5.))
                            .bg(theme.fill)
                            .caption()
                            .text_color(theme.ink_2)
                            .child(tag)
                    })),
            )
            .child(detail)
    }

    pub(super) fn caption_line(&self, text: impl Into<SharedString>) -> AnyElement {
        div()
            .caption()
            .text_color(self.data.theme.ink_3)
            .truncate()
            .child(text.into())
            .into_any_element()
    }

    /// A status: a colored dot and a short word.
    pub(super) fn status(&self, ready: bool, text: impl Into<SharedString>) -> Div {
        let theme = &self.data.theme;
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .caption()
            .text_color(theme.ink_3)
            .child(div().size(px(7.)).rounded(px(3.5)).bg(if ready {
                theme.ok
            } else {
                theme.ink_4
            }))
            .child(text.into())
    }

    /// A switch for something that isn't a Setting row: a server, a space, a skill.
    pub(super) fn toggle(
        &self,
        id: impl Into<SharedString>,
        on: bool,
        small: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        let theme = &self.data.theme;
        let id: SharedString = id.into();
        let (width, height, knob) = if small {
            (28., 16., 12.)
        } else {
            (space::S8 + 2., space::S5, 14.)
        };
        div()
            .id(id.clone())
            .flex_none()
            .w(px(width))
            .h(px(height))
            .rounded(px(height / 2.))
            .px(px((height - knob) / 2.))
            .flex()
            .items_center()
            .when(on, |style| style.justify_end())
            .bg(if on { theme.accent } else { theme.line_strong })
            .child(div().size(px(knob)).rounded(px(knob / 2.)).bg(if on {
                theme.on_accent
            } else {
                theme.raised
            }))
            .tab_index(0)
            .when(self.keyboard, |button| {
                button.focus(|s| s.border_1().border_color(theme.accent_ink))
            })
            .cursor_pointer()
            .children(trace(format!("{id}-{on}")))
            .on_click(alone(on_click))
    }

    /// A small labeled button on a row; `primary` is the accent one.
    pub(super) fn row_button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        icon: Option<&'static str>,
        kind: super::controls::Kind,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        use super::controls::Kind;
        let theme = &self.data.theme;
        let id: SharedString = id.into();
        let hover = theme.fill_hover;
        let (bg, ink) = match kind {
            Kind::Primary => (Some(theme.accent), theme.on_accent),
            Kind::Secondary => (Some(theme.fill), theme.ink),
            Kind::Ghost => (None, theme.ink_2),
            Kind::Danger => (None, theme.danger),
        };
        div()
            .id(id.clone())
            .flex_none()
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(radius::MEDIUM - 1.))
            .body()
            .when(kind == Kind::Primary, |button| button.strong())
            .text_color(ink)
            .when_some(bg, |button, bg| button.bg(bg))
            .tab_index(0)
            .when(self.keyboard, |button| {
                button.focus(|s| s.border_1().border_color(theme.accent))
            })
            .cursor_pointer()
            .hover(move |style| {
                if kind == Kind::Primary {
                    style.opacity(0.9)
                } else {
                    style.bg(hover)
                }
            })
            .active(|style| style.opacity(0.8))
            .children(icon.map(|icon| svg().path(icon).size(px(14.)).text_color(ink)))
            .child(label.into())
            .children(trace(id.to_string()))
            .on_click(alone(on_click))
    }

    /// The facts and actions under an open row.
    pub(super) fn row_more(
        &self,
        facts: Vec<(&'static str, AnyElement)>,
        actions: Vec<AnyElement>,
    ) -> Div {
        let theme = &self.data.theme;
        div()
            .pl(px(space::S4 + 28. + space::S3))
            .pr(px(space::S4))
            .pt(px(space::S1))
            .pb(px(space::S3))
            .bg(theme.fill)
            .flex()
            .flex_col()
            .gap(px(space::S3))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S2))
                    .children(facts.into_iter().map(|(label, value)| {
                        div()
                            .flex()
                            .items_start()
                            .gap(px(space::S3))
                            .child(
                                div()
                                    .w(px(112.))
                                    .flex_none()
                                    .h(px(24.))
                                    .flex()
                                    .items_center()
                                    .caption()
                                    .text_color(theme.ink_3)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h(px(24.))
                                    .flex()
                                    .items_center()
                                    .child(value),
                            )
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap(px(space::S1))
                    .ml(px(-10.))
                    .children(actions),
            )
    }

    /// Settings › AI's links to Tools and Skills, each with a one-line summary.
    pub(super) fn ai_links(
        &self,
        ids: &[crate::settings::Setting],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::settings::Setting;
        let theme = &self.data.theme;
        let ai = &self.data.ai;
        let rows = ids
            .iter()
            .map(|id| {
                let (page, icon) = if *id == Setting::AiTools {
                    (AiPage::Tools, icons::PLUG)
                } else {
                    (AiPage::Skills, icons::CUBE)
                };
                let detail = if page == AiPage::Tools {
                    self.tools_summary()
                } else {
                    self.skills_summary()
                };
                let needs_you = page == AiPage::Tools && ai.server_needs_you();
                div()
                    .id(SharedString::from(format!("setting-{id:?}")))
                    .min_h(px(52.))
                    .px(px(space::S4))
                    .py(px(space::S2))
                    .flex()
                    .items_center()
                    .gap(px(space::S3))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.fill))
                    .child(
                        self.lead(
                            svg()
                                .path(icon)
                                .size(px(size::ICON))
                                .text_color(theme.ink_2)
                                .into_any_element(),
                        ),
                    )
                    .child(self.label_lines(
                        div().body().child(page.label()).into_any_element(),
                        Vec::new(),
                        self.caption_line(detail),
                    ))
                    .when(needs_you, |row| {
                        row.child(div().size(px(8.)).rounded(px(4.)).bg(theme.accent))
                    })
                    .child(
                        svg()
                            .path(icons::CHEVRON)
                            .size(px(14.))
                            .text_color(theme.ink_3),
                    )
                    .children(trace(format!("ai-link-{page:?}")))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_ai_page(page, cx)))
                    .into_any_element()
            })
            .collect();
        div()
            .mt(px(space::S1))
            .child(self.boxed("ai-links", rows))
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
