mod ai;

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, KeyBinding, ScrollHandle,
    SharedString, Stateful, Subscription, WeakEntity, Window, actions, canvas, div, point,
    prelude::*, px, svg,
};

use crate::{
    ai::providers::ProviderList,
    icons, overlay,
    settings::{AiSettings, Control, OptionItem, ROWS, Row, Section, Setting},
    shell::{CloseTab, FocusAddress, NewTab, OpenSettings, Shell, Shortcut, ToggleCommandBar},
    text_input::{TextInput, TextInputEvent},
    theme::{FONT, PAGE_RADIUS, Theme, TypeScale, radius, size, space},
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
    pub ai: AiSnapshot,
}

#[derive(Clone)]
pub(crate) struct AiSnapshot {
    pub settings: AiSettings,
    pub providers: Option<ProviderList>,
    /// A provider being signed in or out, and what its row says meanwhile.
    pub busy: Option<(String, String)>,
    pub checking: bool,
}

pub(crate) struct SettingsView {
    shell: WeakEntity<Shell>,
    data: Snapshot,
    section: Section,
    search: Entity<TextInput>,
    editing: Option<(Setting, Entity<TextInput>, Subscription)>,
    choosing: Option<Setting>,
    /// The open model menu in the AI section.
    model_menu: Option<Setting>,
    /// A provider whose Sign out waits for a second click.
    confirm: Option<Setting>,
    /// Focus rings show once Tab moves focus, not after a click.
    keyboard: bool,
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
            model_menu: None,
            confirm: None,
            keyboard: false,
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
        self.model_menu = None;
        self.confirm = None;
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

    /// The on/off switch used by every row.
    fn switch(
        &self,
        id: Setting,
        on: bool,
        editable: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = &self.data.theme;
        div()
            .id(SharedString::from(format!("toggle-{id:?}")))
            .relative()
            .flex_none()
            .w(px(space::S8 + 2.))
            .h(px(space::S5))
            .rounded(px(space::S5 / 2.))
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
            .when(editable, |button| {
                button
                    .tab_index(0)
                    .when(self.keyboard, |button| {
                        button.focus(|s| s.border_1().border_color(theme.accent_ink))
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let value = match id.provider() {
                            Some(_) => if on { "disable" } else { "enable" }.to_string(),
                            None => (!on).to_string(),
                        };
                        this.set(id, value, cx)
                    }))
            })
            .when(!editable, |button| button.opacity(0.5))
    }

    /// Two to four short choices side by side, the current one raised.
    fn segmented(
        &self,
        id: Setting,
        value: &str,
        items: &'static [OptionItem],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.data.theme;
        div()
            .flex()
            .flex_none()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(radius::MEDIUM))
            .bg(theme.fill)
            .children(items.iter().map(|item| {
                let (label, key) = (item.0, item.1);
                let current = value == label;
                div()
                    .id(key)
                    .tab_index(0)
                    .when(self.keyboard, |segment| {
                        segment.focus(|s| s.border_1().border_color(theme.accent))
                    })
                    .h(px(size::CONTROL - 8.))
                    .px(px(space::S3))
                    .flex()
                    .items_center()
                    .rounded(px(radius::SMALL))
                    .body()
                    .text_color(if current { theme.ink } else { theme.ink_2 })
                    .when(current, |segment| {
                        segment.bg(theme.raised).shadow(theme.raised_shadow.clone())
                    })
                    .when(!current, |segment| {
                        segment
                            .cursor_pointer()
                            .hover(|style| style.text_color(theme.ink))
                    })
                    .child(label)
                    .children(trace(format!("option-{id:?}-{key}")))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if !current {
                            this.set(id, key.into(), cx);
                        }
                        window.focus(&this.focus);
                    }))
            }))
            .into_any_element()
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn row(&self, row: &Row, control: &Control, cx: &mut Context<Self>) -> AnyElement {
        let id = row.id;
        let theme = &self.data.theme;
        let mut description = None;
        let widget = match control {
            Control::Ai => return div().into_any_element(),
            Control::BangCatalog => {
                description = Some("Search another site with a shortcut such as !w".into());
                let open = self.choosing == Some(id);
                self.button(
                    "bang-catalog".into(),
                    if open {
                        "Hide shortcuts"
                    } else {
                        "View shortcuts"
                    },
                    ai::Kind::Secondary,
                    cx.listener(move |this, _, _, cx| {
                        this.editing = None;
                        this.choosing = (!open).then_some(id);
                        cx.notify();
                    }),
                )
            }
            Control::Switch { on, editable } => {
                let on = *on;
                self.switch(id, on, *editable, cx)
                    .when(id == Setting::Autoplay, |button| {
                        button.children(trace(format!("autoplay-{on}")))
                    })
                    .into_any_element()
            }
            Control::Select {
                value,
                items,
                editable,
            } if *editable
                && items.len() <= 4
                && items.iter().all(|item| item.0.chars().count() <= 10) =>
            {
                self.segmented(id, value, items, cx)
            }
            Control::Select {
                value, editable, ..
            } => {
                let open = self.choosing == Some(id);
                div()
                    .id("select")
                    .h(px(size::CONTROL))
                    .px(px(space::S3))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .rounded(px(radius::MEDIUM))
                    .bg(if open { theme.fill_press } else { theme.fill })
                    .body()
                    .child(div().max_w(px(190.)).truncate().child(value.clone()))
                    .child(
                        svg()
                            .path(icons::CHEVRON_DOWN)
                            .size(px(12.))
                            .flex_none()
                            .text_color(theme.ink_3),
                    )
                    .children(trace(format!("select-{id:?}")))
                    .when(*editable, |button| {
                        button
                            .tab_index(0)
                            .when(self.keyboard, |button| {
                                button.focus(|s| s.border_1().border_color(theme.accent))
                            })
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.fill_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.editing = None;
                                this.choosing = (this.choosing != Some(id)).then_some(id);
                                cx.notify();
                            }))
                    })
                    .when(!editable, |button| button.opacity(0.5))
                    .into_any_element()
            }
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
                if *editable {
                    self.button(
                        "edit".into(),
                        "Change",
                        ai::Kind::Secondary,
                        cx.listener(move |this, _, window, cx| {
                            this.start_editing(id, &value, placeholder, window, cx);
                        }),
                    )
                } else {
                    div().into_any_element()
                }
            }
            Control::Button {
                label,
                value,
                enabled,
            } => {
                description = (!value.is_empty()).then(|| value.clone());
                if *enabled {
                    self.button(
                        format!("run-{id:?}"),
                        label,
                        ai::Kind::Secondary,
                        cx.listener(move |this, _, _, cx| {
                            this.call(cx, move |shell, cx| shell.run_setting(id, cx));
                        }),
                    )
                } else {
                    div()
                        .caption()
                        .text_color(theme.ink_4)
                        .child(*label)
                        .into_any_element()
                }
            }
            Control::Status(value) => div()
                .max_w(px(185.))
                .truncate()
                .body()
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
                    .min_h(px(space::S12 + space::S2))
                    .py(px(space::S2))
                    .flex()
                    .items_center()
                    .gap(px(space::S3))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().body().child(row.label))
                            .children(description.map(|text| {
                                div()
                                    .truncate()
                                    .caption()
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
                            .pb(px(space::S3))
                            .flex()
                            .flex_col()
                            .gap(px(space::S1))
                            .children(crate::search_bangs::builtin_bangs().map(|site| {
                                let favicon = self.data.favicons.image(site.home);
                                let icon = crate::favicons::render(
                                    favicon.as_ref(),
                                    crate::favicons::Ground::of(theme),
                                    size::ICON,
                                );
                                let aliases = site
                                    .aliases
                                    .split_ascii_whitespace()
                                    .map(|alias| format!("!{alias}"))
                                    .collect::<Vec<_>>()
                                    .join("  ");
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(space::S2))
                                    .py(px(space::S1))
                                    .body()
                                    .child(icon)
                                    .child(div().flex_1().child(site.name))
                                    .child(div().caption().text_color(theme.ink_3).child(aliases))
                            })),
                    ),
                    Control::Select { items, value, .. } => Some(
                        div()
                            .pb(px(space::S3))
                            .flex()
                            .flex_col()
                            .children(items.iter().map(|item| {
                                let label = item.0;
                                let key = item.1;
                                let current = value == label;
                                div()
                                    .id(key)
                                    .tab_index(0)
                                    .when(self.keyboard, |option| {
                                        option.focus(|s| s.border_1().border_color(theme.accent))
                                    })
                                    .h(px(size::CONTROL))
                                    .px(px(space::S2))
                                    .flex()
                                    .items_center()
                                    .gap(px(space::S2))
                                    .rounded(px(radius::MEDIUM))
                                    .body()
                                    .children(trace(format!("option-{id:?}-{key}")))
                                    .cursor_pointer()
                                    .when(current, |option| option.bg(theme.selected))
                                    .hover(|style| style.bg(theme.fill_hover))
                                    .child(div().flex_1().child(label))
                                    .child(div().size(px(size::ICON)).flex_none().when(
                                        current,
                                        |slot| {
                                            slot.child(
                                                svg()
                                                    .path(icons::CHECK)
                                                    .size(px(size::ICON))
                                                    .text_color(theme.accent_ink),
                                            )
                                        },
                                    ))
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
                            .pb(px(space::S3))
                            .flex()
                            .items_center()
                            .gap(px(space::S2))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .px(px(space::S2))
                                    .py(px(space::S1))
                                    .rounded(px(radius::MEDIUM))
                                    .border_1()
                                    .border_color(theme.accent)
                                    .body()
                                    .child(input.clone()),
                            )
                            .child(self.button(
                                "save".into(),
                                "Save",
                                ai::Kind::Primary,
                                cx.listener(move |this, _, window, cx| {
                                    let value = edit.read(cx).text().to_string();
                                    this.set(id, value, cx);
                                    window.focus(&this.focus);
                                }),
                            ))
                    }),
            )
            .into_any_element()
    }
}

impl Render for SettingsView {
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.data.theme;
        let query = self.search.read(cx).text();
        let searching = !query.trim().is_empty();
        let narrow = window.viewport_size().width < px(670.);
        let background = theme.surface;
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
            .gap(px(2.))
            .flex_none()
            .when(narrow, |region| region.flex_wrap())
            .when(!narrow, |region| region.flex_col().w(px(160.)))
            .children(Section::ALL.map(|section| {
                let current = !searching && self.section == section;
                div()
                    .id(section.label())
                    .relative()
                    .tab_index(0)
                    .when(self.keyboard, |button| {
                        button.focus(|style| style.border_1().border_color(theme.accent))
                    })
                    .px(px(space::S2))
                    .h(px(size::CONTROL))
                    .flex()
                    .gap(px(space::S2))
                    .items_center()
                    .rounded(px(radius::MEDIUM))
                    .cursor_pointer()
                    .body()
                    .text_color(if current { theme.ink } else { theme.ink_2 })
                    .when(current, |button| button.bg(theme.selected))
                    .when(!current, |button| {
                        button.hover(|style| style.bg(theme.fill_hover))
                    })
                    .child(
                        svg()
                            .path(section.icon())
                            .size(px(size::ICON))
                            .text_color(if current { theme.ink_2 } else { theme.ink_3 }),
                    )
                    .child(section.label())
                    .children(trace(format!("section-{section:?}")))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_section(section, cx)))
            }));
        let sections = Section::ALL
            .into_iter()
            .filter_map(|section| {
                let matched: Vec<&Row> = visible
                    .iter()
                    .copied()
                    .filter(|row| row.section == section)
                    .collect();
                let ai_rows: Vec<&Row> = matched
                    .iter()
                    .copied()
                    .filter(|row| {
                        self.data
                            .controls
                            .iter()
                            .any(|(id, control)| *id == row.id && matches!(control, Control::Ai))
                    })
                    .collect();
                let mut rows: Vec<AnyElement> = if ai_rows.is_empty() {
                    Vec::new()
                } else {
                    self.ai_section(&ai_rows, cx)
                };
                if self.data.ai.settings.enabled || section != Section::Ai {
                    rows.extend(
                        matched
                            .iter()
                            .filter(|row| !ai_rows.iter().any(|ai| ai.id == row.id))
                            .filter_map(|row| {
                                self.data
                                    .controls
                                    .iter()
                                    .find(|(id, _)| *id == row.id)
                                    .map(|(_, control)| self.row(row, control, cx))
                            }),
                    );
                }
                if rows.is_empty() {
                    return None;
                }
                Some(
                    div()
                        .pb(px(space::S6))
                        .child(div().pb(px(space::S2)).title().child(section.label()))
                        .children(rows)
                        .when(section != Section::Ai, |section_body| {
                            section_body.child(
                                div()
                                    .id(SharedString::from(format!("advanced-{section:?}")))
                                    .tab_index(0)
                                    .focus(|style| style.text_color(theme.accent_ink))
                                    .mt(px(space::S2))
                                    .py(px(space::S1))
                                    .cursor_pointer()
                                    .caption()
                                    .text_color(theme.ink_3)
                                    .hover(|style| style.text_color(theme.accent_ink))
                                    .child("Advanced in Chrome settings ›")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.call(cx, move |shell, cx| {
                                            shell.open_settings_link(section.chrome(), cx)
                                        });
                                    })),
                            )
                        }),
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
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| {
                this.keyboard = true;
                window.focus_next();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FocusPrevious, window, cx| {
                this.keyboard = true;
                window.focus_prev();
                cx.notify();
            }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.keyboard {
                        this.keyboard = false;
                        cx.notify();
                    }
                }),
            )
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
            .body()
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
                            .px(px(space::S6))
                            .py(px(space::S5))
                            .flex()
                            .flex_col()
                            .gap(px(space::S4))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(div().display().child("Settings"))
                                    .child(
                                        div()
                                            .id("close-settings")
                                            .tab_index(0)
                                            .when(self.keyboard, |button| {
                                                button.focus(|style| {
                                                    style.border_1().border_color(theme.accent)
                                                })
                                            })
                                            .size(px(size::CONTROL))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(radius::MEDIUM))
                                            .cursor_pointer()
                                            .hover(|style| style.bg(theme.fill_hover))
                                            .child(
                                                svg()
                                                    .path(icons::CLOSE)
                                                    .size(px(size::ICON))
                                                    .text_color(theme.ink_2),
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                                    ),
                            )
                            .child(
                                div()
                                    .h(px(size::ROW))
                                    .px(px(space::S3))
                                    .rounded(px(radius::MEDIUM))
                                    .bg(theme.fill)
                                    .flex()
                                    .items_center()
                                    .gap(px(space::S2))
                                    .child(
                                        svg()
                                            .path(icons::SEARCH)
                                            .size(px(size::ICON))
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
                                    .gap(px(space::S6))
                                    .when(narrow, |layout| layout.flex_col())
                                    .child(nav)
                                    .child(div().flex_1().min_w_0().children(sections).when(
                                        empty,
                                        |body| {
                                            body.text_color(theme.ink_3)
                                                .child("No settings match your search.")
                                        },
                                    )),
                            ),
                    ),
            )
    }
}
