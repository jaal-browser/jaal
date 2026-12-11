//! Settings › AI › Skills: the skills in jaal-ai's folder, on every site or
//! only on theirs, with the listing's token budget, then the skills Claude
//! Code and Codex have that jaal lacks. Names and the cube match the
//! composer's `/` drawer.
use gpui::{
    AnyElement, Context, Corner, Div, Focusable, SharedString, Window, anchored, deferred, div,
    prelude::*, px, svg,
};

use super::{
    SettingsView,
    ai_pages::{AiPage, Field},
    controls::Kind,
    trace,
};
use crate::{
    ai::tools::{FoundSkill, Skill},
    icons,
    text_input::{TextInput, TextInputEvent},
    theme::{TypeScale, radius, size, space},
};

const NEW_SKILL: &str = "new-skill";

/// A host as a skill's `sites:` holds it: no scheme, path or `www.`.
pub(super) fn site_host(text: &str) -> Option<String> {
    let text = text.trim().to_ascii_lowercase();
    let host = text
        .split("://")
        .last()?
        .split(['/', '?', '#'])
        .next()?
        .trim_start_matches("www.");
    let valid = !host.is_empty()
        && host.contains('.')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    valid.then(|| host.to_string())
}

impl SettingsView {
    pub(super) fn skills_page(&self, cx: &mut Context<Self>) -> Div {
        let ai = &self.data.ai;
        let skills = ai
            .skills
            .as_ref()
            .map(|report| report.skills.clone())
            .unwrap_or_default();
        let (everywhere, sited): (Vec<&Skill>, Vec<&Skill>) =
            skills.iter().partition(|skill| skill.sites.is_empty());
        let mut every_rows: Vec<AnyElement> = everywhere
            .iter()
            .map(|skill| self.skill_row(skill, cx))
            .collect();
        if every_rows.is_empty() {
            every_rows.push(self.note_row(if ai.skills.is_none() {
                "Checking…"
            } else {
                "No skills yet. Add a folder with a SKILL.md, or write one."
            }));
        }
        div()
            .flex()
            .flex_col()
            .child(self.page_head(
                AiPage::Skills,
                "Instructions a thread loads when it needs them. Threads see each skill's name and one line; the rest loads on use.",
                vec![self.add_skill_button(cx)],
                cx,
            ))
            .children(self.new_skill_field(cx))
            .child(self.group_head("On every site", self.budget()))
            .child(self.boxed("ai-skills", every_rows))
            .when(!sited.is_empty(), |page| {
                page.child(self.group_head("Only on their sites", None))
                    .child(self.boxed("ai-site-skills", sited.iter().map(|skill| self.skill_row(skill, cx)).collect()))
            })
            .child(self.group_head("Found in your agents", None))
            .child(self.found_skills(cx))
    }

    fn note_row(&self, text: &'static str) -> AnyElement {
        div()
            .px(px(space::S4))
            .py(px(space::S3))
            .child(self.caption_line(text))
            .into_any_element()
    }

    /// "Listed to threads: 410 of 600 tokens" and a thin bar.
    fn budget(&self) -> Option<AnyElement> {
        let theme = &self.data.theme;
        let listed = self.data.ai.skills.as_ref()?.listed;
        if listed.budget == 0 {
            return None;
        }
        let share = (listed.tokens as f32 / listed.budget as f32).clamp(0., 1.);
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .text_color(theme.ink_3)
                .child(format!(
                    "Listed to threads: {} of {} tokens",
                    listed.tokens, listed.budget
                ))
                .child(
                    div()
                        .w(px(120.))
                        .h(px(4.))
                        .rounded(px(2.))
                        .bg(theme.fill)
                        .child(div().h_full().w(px(120. * share)).rounded(px(2.)).bg(
                            if share >= 1. {
                                theme.accent
                            } else {
                                theme.ink_3
                            },
                        )),
                )
                .children(trace(format!("ai-skills-budget-{}", listed.tokens)))
                .into_any_element(),
        )
    }

    fn add_skill_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.pages.add_menu;
        let button = self
            .row_button(
                "ai-add-skill",
                "Add skill",
                Some(icons::PLUS),
                Kind::Secondary,
                cx.listener(move |this, _, _, cx| {
                    this.pages.add_menu = !open;
                    cx.notify();
                }),
            )
            .child(
                svg()
                    .path(icons::CHEVRON_DOWN)
                    .size(px(12.))
                    .text_color(self.data.theme.ink_3),
            );
        div()
            .flex()
            .flex_col()
            .items_end()
            .child(button)
            .when(open, |anchor| {
                anchor.child(
                    deferred(
                        anchored()
                            .anchor(Corner::TopRight)
                            .snap_to_window_with_margin(px(space::S2))
                            .child(self.add_skill_menu(cx)),
                    )
                    .with_priority(1),
                )
            })
            .into_any_element()
    }

    fn add_skill_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let item =
            |id: &'static str, icon: &'static str, label: &'static str, hint: &'static str| {
                div()
                    .id(id)
                    .min_h(px(size::ROW - 2.))
                    .px(px(10.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(radius::MEDIUM))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.fill_hover))
                    .child(
                        svg()
                            .path(icon)
                            .size(px(size::ICON))
                            .text_color(theme.ink_2),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().body().child(label))
                            .child(div().caption().text_color(theme.ink_3).child(hint)),
                    )
                    .children(trace(id.into()))
            };
        div()
            .id("ai-add-skill-menu")
            .occlude()
            .mt(px(space::S1))
            .w(px(280.))
            .p(px(space::S1))
            .flex()
            .flex_col()
            .rounded(px(radius::LARGE))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.glass_edge)
            .shadow(theme.glass_shadow.clone())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.pages.add_menu = false;
                cx.notify();
            }))
            .child(
                item(
                    "ai-skill-from-folder",
                    icons::FOLDER,
                    "From a folder…",
                    "A folder with a SKILL.md",
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.pages.add_menu = false;
                    this.call(cx, |shell, cx| shell.add_skill_folder(cx));
                    cx.notify();
                })),
            )
            .child(
                item(
                    "ai-skill-write",
                    icons::space_icon("pen"),
                    "Write one",
                    "Opens a blank SKILL.md in jaal's folder",
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.pages.add_menu = false;
                    this.start_field(
                        NEW_SKILL.into(),
                        "Name it, such as compare-prices",
                        window,
                        cx,
                    );
                })),
            )
            .into_any_element()
    }

    /// Opens one line to type into: a new skill's name or a skill's site.
    pub(super) fn start_field(
        &mut self,
        owner: String,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let theme = &self.data.theme;
        let input = cx.new(|cx| {
            TextInput::new(
                placeholder,
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            )
        });
        crate::focus_field(&input.focus_handle(cx), window);
        let subscription =
            cx.subscribe_in(
                &input,
                window,
                |this, input, event, window, cx| match event {
                    TextInputEvent::Submit(_) => {
                        let text = input.read(cx).text().trim().to_string();
                        this.apply_field(text, cx);
                        window.focus(&this.focus);
                    }
                    TextInputEvent::Cancel => {
                        this.pages.field = None;
                        window.focus(&this.focus);
                        cx.notify();
                    }
                    TextInputEvent::Changed(_) => {}
                },
            );
        self.pages.field = Some(Field {
            owner,
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn apply_field(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(field) = self.pages.field.take() else {
            return;
        };
        if field.owner == NEW_SKILL {
            if !text.is_empty() {
                self.call(cx, move |shell, cx| shell.write_skill(&text, cx));
            }
        } else if let Some(skill) = field.owner.strip_prefix("site:")
            && let Some(host) = site_host(&text)
        {
            let current = self
                .skill(skill)
                .map(|skill| skill.sites.clone())
                .unwrap_or_default();
            if !current.contains(&host) {
                let (skill, sites): (String, Vec<String>) = (
                    skill.to_owned(),
                    current.into_iter().chain([host]).collect(),
                );
                self.call(cx, move |shell, cx| {
                    shell.set_skill_sites(&skill, sites, cx)
                });
            }
        }
        cx.notify();
    }

    fn skill(&self, name: &str) -> Option<&Skill> {
        self.data
            .ai
            .skills
            .as_ref()?
            .skills
            .iter()
            .find(|skill| skill.name == name)
    }

    fn field_box(&self, cx: &mut Context<Self>) -> Option<Div> {
        let field = self.pages.field.as_ref()?;
        let theme = &self.data.theme;
        Some(
            div()
                .h(px(30.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(radius::MEDIUM - 1.))
                .bg(theme.surface)
                .border_1()
                .border_color(theme.accent)
                .body()
                .child(div().flex_1().min_w_0().child(field.input.clone()))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.pages.field = None;
                    cx.notify();
                })),
        )
    }

    fn new_skill_field(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (self.pages.field.as_ref()?.owner == NEW_SKILL).then(|| {
            div()
                .pt(px(space::S4))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .caption()
                        .text_color(self.data.theme.ink_2)
                        .child("New skill"),
                )
                .children(self.field_box(cx).map(|field| field.w(px(280.))))
                .child(self.caption_line("Enter creates it and opens SKILL.md"))
                .into_any_element()
        })
    }

    fn skill_row(&self, skill: &Skill, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let open = self.pages.open.as_deref() == Some(skill.name.as_str());
        let lead = match skill.sites.first() {
            Some(site) => self.lead(self.site_icon(&format!("https://{site}/"))),
            None => self.lead(
                svg()
                    .path(icons::CUBE)
                    .size(px(size::ICON))
                    .text_color(theme.ink_2)
                    .into_any_element(),
            ),
        };
        let name = div()
            .body()
            .child(format!("/{}", skill.name))
            .into_any_element();
        let tags = skill
            .sites
            .iter()
            .map(|site| SharedString::from(site.clone()))
            .collect();
        let on = skill.enabled;
        let (toggle_name, open_name) = (skill.name.clone(), skill.name.clone());
        let right: AnyElement = match self.data.ai.busy_with(&skill.name) {
            Some(message) => self.caption_line(message.to_owned()),
            None => self
                .toggle(
                    format!("ai-skill-on-{}", skill.name),
                    on,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        let name = toggle_name.clone();
                        this.call(cx, move |shell, cx| shell.set_skill_on(&name, !on, cx));
                    }),
                )
                .into_any_element(),
        };
        let row = div()
            .id(SharedString::from(format!("ai-skill-{}", skill.name)))
            .min_h(px(52.))
            .px(px(space::S4))
            .py(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .cursor_pointer()
            .when(open, |row| row.bg(theme.fill))
            .hover(|style| style.bg(theme.fill))
            .child(lead.when(!on, |lead| lead.opacity(0.5)))
            .child(
                self.label_lines(name, tags, self.caption_line(skill.description.clone()))
                    .when(!on, |label| label.opacity(0.5)),
            )
            .child(right)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.pages.open = (this.pages.open.as_deref() != Some(open_name.as_str()))
                    .then(|| open_name.clone());
                this.pages.confirm = None;
                this.pages.field = None;
                cx.notify();
            }));
        div()
            .child(row)
            .when(open, |block| block.child(self.skill_more(skill, cx)))
            .into_any_element()
    }

    fn skill_more(&self, skill: &Skill, cx: &mut Context<Self>) -> Div {
        let theme = &self.data.theme;
        let adding = self
            .pages
            .field
            .as_ref()
            .is_some_and(|field| field.owner == format!("site:{}", skill.name));
        let chips = skill
            .sites
            .iter()
            .map(|site| {
                let (name, others): (String, Vec<String>) = (
                    skill.name.clone(),
                    skill
                        .sites
                        .iter()
                        .filter(|other| *other != site)
                        .cloned()
                        .collect(),
                );
                div()
                    .h(px(26.))
                    .pl(px(8.))
                    .pr(px(2.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(7.))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.line)
                    .caption()
                    .child(self.site_icon(&format!("https://{site}/")))
                    .child(site.clone())
                    .child(self.row_button(
                        format!("ai-skill-site-x-{}-{site}", skill.name),
                        "",
                        Some(icons::CLOSE),
                        Kind::Ghost,
                        cx.listener(move |this, _, _, cx| {
                            let (name, sites) = (name.clone(), others.clone());
                            this.call(cx, move |shell, cx| shell.set_skill_sites(&name, sites, cx));
                        }),
                    ))
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let owner = format!("site:{}", skill.name);
        let add_site = if adding {
            self.field_box_plain(cx)
        } else {
            self.row_button(
                format!("ai-skill-add-site-{}", skill.name),
                "Add site",
                Some(icons::PLUS),
                Kind::Ghost,
                cx.listener(move |this, _, window, cx| {
                    this.start_field(owner.clone(), "github.com", window, cx);
                }),
            )
            .into_any_element()
        };
        let sites = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .children(chips)
            .child(add_site);
        let files = match skill.files {
            0 | 1 => "SKILL.md".to_string(),
            count => format!("SKILL.md and {} files", count - 1),
        };
        let facts = vec![
            ("Sites", sites.into_any_element()),
            (
                "Folder",
                self.caption_line(format!("{} · {files}", skill.path)),
            ),
        ];
        div().child(self.row_more(facts, self.skill_actions(skill, cx)))
    }

    fn field_box_plain(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        self.pages
            .field
            .as_ref()
            .map(|field| {
                div()
                    .w(px(180.))
                    .h(px(26.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded(px(7.))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.accent)
                    .caption()
                    .child(div().flex_1().min_w_0().child(field.input.clone()))
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.pages.field = None;
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .unwrap_or_else(|| div().into_any_element())
    }

    fn skill_actions(&self, skill: &Skill, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let folder = skill.path.clone();
        let file = std::path::Path::new(&skill.path)
            .join("SKILL.md")
            .to_string_lossy()
            .into_owned();
        let confirming = self.pages.confirm.as_deref() == Some(skill.name.as_str());
        let name = skill.name.clone();
        vec![
            self.row_button(
                format!("ai-skill-folder-{}", skill.name),
                "Show in folder",
                Some(icons::FOLDER),
                Kind::Ghost,
                cx.listener(move |this, _, _, cx| {
                    let folder = folder.clone();
                    this.call(cx, move |shell, _| shell.show_skill(&folder));
                }),
            )
            .into_any_element(),
            self.row_button(
                format!("ai-skill-edit-{}", skill.name),
                "Edit",
                Some(icons::space_icon("pen")),
                Kind::Ghost,
                cx.listener(move |this, _, _, cx| {
                    let file = file.clone();
                    this.call(cx, move |shell, _| shell.show_skill(&file));
                }),
            )
            .into_any_element(),
            self.row_button(
                format!("ai-skill-remove-{}", skill.name),
                if confirming {
                    format!("Remove /{}?", skill.name)
                } else {
                    "Remove".into()
                },
                Some(icons::TRASH),
                Kind::Danger,
                cx.listener(move |this, _, _, cx| {
                    if this.pages.confirm.as_deref() == Some(name.as_str()) {
                        let name = name.clone();
                        this.pages.confirm = None;
                        this.pages.open = None;
                        this.call(cx, move |shell, cx| shell.remove_skill(&name, cx));
                    } else {
                        this.pages.confirm = Some(name.clone());
                    }
                    cx.notify();
                }),
            )
            .into_any_element(),
        ]
    }

    fn found_skills(&self, cx: &mut Context<Self>) -> AnyElement {
        let found = self
            .data
            .ai
            .skills
            .as_ref()
            .map(|report| report.found.clone())
            .unwrap_or_default();
        if found.is_empty() {
            return self
                .boxed(
                    "ai-found-skills",
                    vec![self.note_row("Claude Code and Codex have no skills jaal lacks.")],
                )
                .into_any_element();
        }
        let rows = found
            .iter()
            .map(|skill| self.found_skill_row(skill, cx))
            .collect();
        self.boxed("ai-found-skills", rows).into_any_element()
    }

    fn found_skill_row(&self, skill: &FoundSkill, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let from = match skill.from.as_str() {
            "claude" => "Claude Code",
            "codex" => "Codex",
            _ => "~/.agents",
        };
        let path = skill.path.clone();
        div()
            .min_h(px(52.))
            .px(px(space::S4))
            .py(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .child(
                self.lead(
                    svg()
                        .path(icons::CUBE)
                        .size(px(size::ICON))
                        .text_color(theme.ink_2)
                        .into_any_element(),
                ),
            )
            .child(
                self.label_lines(
                    div()
                        .body()
                        .child(format!("/{}", skill.name))
                        .into_any_element(),
                    Vec::new(),
                    self.caption_line(skill.description.clone()),
                ),
            )
            .child(div().w(px(112.)).flex_none().child(self.caption_line(from)))
            .child(self.row_button(
                format!("ai-found-skill-{}", skill.name),
                "Copy in",
                None,
                Kind::Secondary,
                cx.listener(move |this, _, _, cx| {
                    let path = std::path::PathBuf::from(&path);
                    this.call(cx, move |shell, cx| shell.copy_skill(&path, cx));
                }),
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::site_host;

    #[test]
    fn sites_are_bare_hosts() {
        assert_eq!(
            site_host("https://www.GitHub.com/jaal-browser").as_deref(),
            Some("github.com")
        );
        assert_eq!(site_host(" linear.app ").as_deref(), Some("linear.app"));
        assert_eq!(site_host("not a host"), None);
        assert_eq!(site_host("localhost"), None);
    }
}
