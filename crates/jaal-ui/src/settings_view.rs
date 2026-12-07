use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, FontWeight, KeyBinding, ScrollHandle,
    SharedString, Subscription, WeakEntity, Window, actions, canvas, div, point, prelude::*, px,
    svg,
};

use crate::{
    icons, overlay,
    settings::{Control, ROWS, Row, Section, Setting},
    shell::{CloseTab, FocusAddress, NewTab, OpenSettings, Shell, Shortcut, ToggleCommandBar},
    text_input::{TextInput, TextInputEvent},
    theme::{FONT, PAGE_RADIUS, Theme, oklch},
};

actions!(settings, [CloseSettings, FocusNext, FocusPrevious]);

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", CloseSettings, Some("Settings")),
        KeyBinding::new("tab", FocusNext, Some("Settings")),
        KeyBinding::new("shift-tab", FocusPrevious, Some("Settings")),
    ]);
}

fn trace(target: String) -> Option<impl IntoElement> {
    std::env::var_os("JAAL_UI_LOG")?;
    Some(
        canvas(
            move |bounds, window, _| {
                let pixel = |px| (f32::from(px) * window.scale_factor()).round() as i32;
                crate::log(&format!(
                    "ui: settings target {target} {} {} {} {}",
                    pixel(bounds.left()),
                    pixel(bounds.top()),
                    pixel(bounds.right()),
                    pixel(bounds.bottom()),
                ));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .size_full(),
    )
}

#[derive(Clone)]
pub(crate) struct Snapshot {
    pub theme: Theme,
    pub favicons: crate::favicons::Favicons,
    pub controls: Vec<(Setting, Control)>,
    pub status: Option<String>,
}

pub(crate) struct SettingsView {
    shell: WeakEntity<Shell>,
    data: Snapshot,
    section: Section,
    search: Entity<TextInput>,
    editing: Option<(Setting, Entity<TextInput>, Subscription)>,
    choosing: Option<Setting>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl SettingsView {
    pub fn new(
        shell: WeakEntity<Shell>,
        data: Snapshot,
        section: Section,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            TextInput::new(
                "Search settings",
                data.theme.ink.into(),
                data.theme.ink_3.into(),
                data.theme.accent.into(),
                cx,
            )
        });
        search.update(cx, |input, cx| input.set_text(query.to_string(), cx));
        window.focus(&search.focus_handle(cx));
        let subscription = cx.subscribe_in(&search, window, |this, _, event, _, cx| match event {
            TextInputEvent::Changed(_) => {
                this.choosing = None;
                this.editing = None;
                this.scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }
            TextInputEvent::Cancel => this.close(cx),
            TextInputEvent::Submit(_) => {}
        });
        Self {
            shell,
            data,
            section,
            search,
            editing: None,
            choosing: None,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _subscription: subscription,
        }
    }

    pub fn update_data(&mut self, data: Snapshot, cx: &mut Context<Self>) {
        if self.data.theme.dark != data.theme.dark {
            self.search
                .update(cx, |input, cx| input.set_colors(&data.theme, cx));
        }
        self.data = data;
        cx.notify();
    }

    pub fn show(
        &mut self,
        section: Section,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_section(section, cx);
        self.search
            .update(cx, |input, cx| input.set_text(query.to_string(), cx));
        window.focus(&self.search.focus_handle(cx));
    }

    fn select_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        self.choosing = None;
        self.editing = None;
        self.search.update(cx, |input, cx| input.set_text("", cx));
        self.scroll.set_offset(point(px(0.), px(0.)));
        crate::log(&format!("ui: settings section {section:?}"));
        cx.notify();
    }

    fn call(
        &self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Shell, &mut Context<Shell>) + 'static,
    ) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            let _ = shell.update(cx, action);
        });
    }

    fn close(&self, cx: &mut Context<Self>) {
        self.call(cx, |shell, cx| shell.close_settings(true, cx));
    }

    fn set(&mut self, id: Setting, value: String, cx: &mut Context<Self>) {
        self.choosing = None;
        self.editing = None;
        self.call(cx, move |shell, cx| shell.change_setting(id, &value, cx));
        cx.notify();
    }

    fn start_editing(
        &mut self,
        id: Setting,
        value: &str,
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
        input.update(cx, |input, cx| {
            input.set_text(value.to_owned(), cx);
            input.select_all_text(cx);
        });
        window.focus(&input.focus_handle(cx));
        let subscription =
            cx.subscribe_in(
                &input,
                window,
                move |this, _, event, window, cx| match event {
                    TextInputEvent::Submit(value) => {
                        this.set(id, value.clone(), cx);
                        window.focus(&this.focus);
                    }
                    TextInputEvent::Cancel => {
                        this.editing = None;
                        window.focus(&this.focus);
                        cx.notify();
                    }
                    TextInputEvent::Changed(_) => {}
                },
            );
        self.choosing = None;
        self.editing = Some((id, input, subscription));
        cx.notify();
    }

    fn row(&self, row: &Row, control: &Control, cx: &mut Context<Self>) -> AnyElement {
        let id = row.id;
        let theme = &self.data.theme;
        let mut description = None;
        let button = |label: SharedString| {
            div()
                .relative()
                .min_h(px(28.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .bg(theme.fill)
                .child(label)
        };
        let widget = match control {
            Control::BangCatalog => {
                description = Some("Search another site with a shortcut such as !w".into());
                let open = self.choosing == Some(id);
                button(if open {
                    "Hide shortcuts".into()
                } else {
                    "View shortcuts".into()
                })
                .id("bang-catalog")
                .tab_index(0)
                .cursor_pointer()
                .focus(|style| style.border_1().border_color(theme.accent))
                .hover(|style| style.bg(theme.fill_hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.editing = None;
                    this.choosing = (!open).then_some(id);
                    cx.notify();
                }))
                .into_any_element()
            }
            Control::Switch { on, editable } => {
                let on = *on;
                description = Some(if on { "On" } else { "Off" }.to_string());
                div()
                    .id("toggle")
                    .relative()
                    .w(px(34.))
                    .h(px(20.))
                    .rounded(px(10.))
                    .px(px(3.))
                    .flex()
                    .items_center()
                    .when(on, |style| style.justify_end())
                    .bg(if on { theme.accent } else { theme.line_strong })
                    .child(div().size(px(14.)).rounded(px(7.)).bg(if on {
                        theme.on_accent
                    } else {
                        theme.raised
                    }))
                    .when(*editable, |button| {
                        button
                            .tab_index(0)
                            .focus(|s| s.border_1().border_color(theme.accent_ink))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set(id, (!on).to_string(), cx)
                            }))
                    })
                    .when(id == Setting::Autoplay, |button| {
                        button.children(trace(format!("autoplay-{on}")))
                    })
                    .when(!editable, |button| button.opacity(0.6))
                    .into_any_element()
            }
            Control::Select {
                value, editable, ..
            } => button(value.clone().into())
                .id("select")
                .max_w(px(190.))
                .truncate()
                .children(trace(format!("select-{id:?}")))
                .when(*editable, |button| {
                    button
                        .tab_index(0)
                        .focus(|s| s.border_1().border_color(theme.accent))
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.fill_hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.editing = None;
                            this.choosing = (this.choosing != Some(id)).then_some(id);
                            cx.notify();
                        }))
                })
                .into_any_element(),
            Control::Text {
                value,
                placeholder,
                editable,
            } => {
                description = Some(if value.is_empty() {
                    (*placeholder).into()
                } else {
                    value.clone()
                });
                let value = value.clone();
                let placeholder = *placeholder;
                button("Change".into())
                    .id("edit")
                    .when(*editable, |button| {
                        button
                            .tab_index(0)
                            .focus(|s| s.border_1().border_color(theme.accent))
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.fill_hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_editing(id, &value, placeholder, window, cx);
                            }))
                    })
                    .when(!editable, |button| button.opacity(0.6))
                    .into_any_element()
            }
            Control::Button {
                label,
                value,
                enabled,
            } => {
                description = (!value.is_empty()).then(|| value.clone());
                button((*label).into())
                    .id("run")
                    .when(*enabled, |button| {
                        button
                            .tab_index(0)
                            .focus(|s| s.border_1().border_color(theme.accent))
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.fill_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.call(cx, move |shell, cx| shell.run_setting(id, cx));
                            }))
                    })
                    .when(!enabled, |button| button.opacity(0.6))
                    .into_any_element()
            }
            Control::Status(value) => div()
                .max_w(px(185.))
                .truncate()
                .text_color(theme.ink_3)
                .child(value.clone())
                .into_any_element(),
        };
        div()
            .id(SharedString::from(format!("setting-{id:?}")))
            .border_b_1()
            .border_color(theme.line)
            .child(
                div()
                    .min_h(px(48.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        svg()
                            .path(row.section.icon())
                            .size(px(15.))
                            .flex_none()
                            .text_color(theme.ink_3),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().font_weight(FontWeight::MEDIUM).child(row.label))
                            .children(description.map(|text| {
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(theme.ink_3)
                                    .child(text)
                            })),
                    )
                    .child(widget),
            )
            .children(if self.choosing == Some(id) {
                match control {
                    Control::BangCatalog => Some(
                        div()
                            .ml(px(25.))
                            .pb(px(8.))
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .children(crate::search_bangs::builtin_bangs().map(|site| {
                                let favicon = self.data.favicons.image(site.home);
                                let icon = match favicon.as_ref() {
                                    Some(image) => {
                                        crate::shell::favicon(site.name, Some(image), theme)
                                            .into_any_element()
                                    }
                                    None => svg()
                                        .path(icons::SITE)
                                        .size(px(15.))
                                        .text_color(theme.ink_3)
                                        .into_any_element(),
                                };
                                let aliases = site
                                    .aliases
                                    .split_ascii_whitespace()
                                    .map(|alias| format!("!{alias}"))
                                    .collect::<Vec<_>>()
                                    .join("  ");
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .py(px(3.))
                                    .child(icon)
                                    .child(div().flex_1().child(site.name))
                                    .child(div().text_color(theme.ink_3).child(aliases))
                            })),
                    ),
                    Control::Select { items, value, .. } => Some(
                        div()
                            .ml(px(25.))
                            .pb(px(8.))
                            .flex()
                            .flex_wrap()
                            .gap(px(5.))
                            .children(items.iter().map(|item| {
                                let label = item.0;
                                let key = item.1;
                                button(label.into())
                                    .id(key)
                                    .tab_index(0)
                                    .focus(|s| s.border_1().border_color(theme.accent))
                                    .children(trace(format!("option-{id:?}-{key}")))
                                    .cursor_pointer()
                                    .when(value == label, |button| {
                                        button.bg(theme.accent_fill).text_color(theme.accent_ink)
                                    })
                                    .hover(|style| style.bg(theme.fill_hover))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.set(id, key.into(), cx);
                                        window.focus(&this.focus);
                                    }))
                            })),
                    ),
                    _ => None,
                }
            } else {
                None
            })
            .children(
                self.editing
                    .as_ref()
                    .filter(|(editing, _, _)| *editing == id)
                    .map(|(_, input, _)| {
                        let edit = input.clone();
                        div()
                            .ml(px(25.))
                            .pb(px(8.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .px(px(9.))
                                    .py(px(5.))
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(theme.accent)
                                    .child(input.clone()),
                            )
                            .child(
                                button("Save".into())
                                    .id("save")
                                    .tab_index(0)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let value = edit.read(cx).text().to_string();
                                        this.set(id, value, cx);
                                        window.focus(&this.focus);
                                    })),
                            )
                    }),
            )
            .into_any_element()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.data.theme;
        let query = self.search.read(cx).text();
        let searching = !query.trim().is_empty();
        let narrow = window.viewport_size().width < px(670.);
        let background = if theme.dark {
            oklch(0.17, 0.006, theme.hue, 1.)
        } else {
            oklch(1., 0., 0., 1.)
        };
        let layout = format!(
            "layout-{:?}-{}",
            self.section,
            if theme.dark { "dark" } else { "light" }
        );
        let visible: Vec<_> = ROWS
            .iter()
            .filter(|row| {
                if searching {
                    row.matches(query)
                } else {
                    self.section == row.section
                }
            })
            .collect();
        let matches = visible
            .iter()
            .map(|row| format!("{:?}", row.id))
            .collect::<Vec<_>>()
            .join(",");
        let nav = div()
            .flex()
            .gap(px(3.))
            .flex_none()
            .when(narrow, |region| region.flex_wrap())
            .when(!narrow, |region| region.flex_col().w(px(158.)))
            .children(Section::ALL.map(|section| {
                div()
                    .id(section.label())
                    .relative()
                    .tab_index(0)
                    .focus(|style| style.border_1().border_color(theme.accent))
                    .px(px(8.))
                    .h(px(30.))
                    .flex()
                    .gap(px(8.))
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(!searching && self.section == section, |button| {
                        button.bg(theme.accent_fill).text_color(theme.accent_ink)
                    })
                    .hover(|style| style.bg(theme.fill_hover))
                    .child(
                        svg()
                            .path(section.icon())
                            .size(px(14.))
                            .text_color(theme.ink_3),
                    )
                    .child(section.label())
                    .children(trace(format!("section-{section:?}")))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_section(section, cx)))
            }));
        let sections = Section::ALL
            .into_iter()
            .filter_map(|section| {
                let rows: Vec<_> = visible
                    .iter()
                    .filter(|row| row.section == section)
                    .filter_map(|row| {
                        self.data
                            .controls
                            .iter()
                            .find(|(id, _)| *id == row.id)
                            .map(|(_, control)| self.row(row, control, cx))
                    })
                    .collect();
                if rows.is_empty() {
                    return None;
                }
                Some(
                    div()
                        .pb(px(18.))
                        .child(
                            div()
                                .pb(px(8.))
                                .text_size(px(17.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(section.label()),
                        )
                        .children(rows)
                        .child(
                            div()
                                .id(SharedString::from(format!("advanced-{section:?}")))
                                .tab_index(0)
                                .focus(|style| style.text_color(theme.accent_ink))
                                .mt(px(9.))
                                .py(px(5.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(theme.ink_3)
                                .hover(|style| style.text_color(theme.accent_ink))
                                .child("Advanced in Chrome settings ›")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.call(cx, move |shell, cx| {
                                        shell.open_settings_link(section.chrome(), cx)
                                    });
                                })),
                        ),
                )
            })
            .collect::<Vec<_>>();
        let empty = sections.is_empty();
        div()
            .id("settings")
            .key_context("Settings")
            .track_focus(&self.focus)
            .tab_group()
            .on_action(cx.listener(|this, _: &CloseSettings, _, cx| this.close(cx)))
            .on_action(cx.listener(|_, _: &FocusNext, window, _| window.focus_next()))
            .on_action(cx.listener(|_, _: &FocusPrevious, window, _| window.focus_prev()))
            .on_action(cx.listener(|this, _: &CloseTab, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &NewTab, _, cx| {
                this.call(cx, |shell, cx| {
                    shell.run_shortcut_later(Shortcut::NewTab, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &FocusAddress, _, cx| {
                this.call(cx, |shell, cx| {
                    shell.run_shortcut_later(Shortcut::FocusAddress, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &ToggleCommandBar, _, cx| {
                this.call(cx, |shell, cx| {
                    shell.run_shortcut_later(Shortcut::ToggleCommandBar, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                window.focus(&this.search.focus_handle(cx));
            }))
            .size_full()
            .relative()
            .occlude()
            .overflow_hidden()
            .child(overlay::body("settings", PAGE_RADIUS, 0.))
            .children(trace(layout))
            .children(
                searching
                    .then(|| trace(format!("results-{matches}")))
                    .flatten(),
            )
            .bg(background)
            .rounded(px(PAGE_RADIUS))
            .font_family(FONT)
            .text_color(theme.ink)
            .text_size(px(13.))
            .child(
                div()
                    .id("settings-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        div()
                            .mx_auto()
                            .max_w(px(850.))
                            .w_full()
                            .px(px(22.))
                            .py(px(18.))
                            .flex()
                            .flex_col()
                            .gap(px(14.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(22.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("Settings"),
                                    )
                                    .child(
                                        div()
                                            .id("close-settings")
                                            .tab_index(0)
                                            .focus(|style| {
                                                style.border_1().border_color(theme.accent)
                                            })
                                            .size(px(28.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(6.))
                                            .cursor_pointer()
                                            .hover(|style| style.bg(theme.fill_hover))
                                            .child(
                                                svg()
                                                    .path(icons::CLOSE)
                                                    .size(px(15.))
                                                    .text_color(theme.ink_2),
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                                    ),
                            )
                            .child(
                                div()
                                    .h(px(38.))
                                    .px(px(11.))
                                    .rounded(px(8.))
                                    .bg(theme.fill)
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        svg()
                                            .path(icons::SEARCH)
                                            .size(px(15.))
                                            .text_color(theme.ink_3),
                                    )
                                    .child(div().flex_1().min_w_0().child(self.search.clone())),
                            )
                            .children(
                                self.data
                                    .status
                                    .clone()
                                    .map(|message| div().text_color(theme.ink_2).child(message)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(22.))
                                    .when(narrow, |layout| layout.flex_col())
                                    .child(nav)
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .pt(px(3.))
                                            .children(sections)
                                            .when(empty, |body| {
                                                body.text_color(theme.ink_3)
                                                    .child("No settings match your search.")
                                            }),
                                    ),
                            ),
                    ),
            )
    }
}
