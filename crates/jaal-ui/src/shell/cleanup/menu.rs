use super::*;

impl Shell {
    pub(super) fn cleanup_control(
        &self,
        base: Stateful<gpui::Div>,
        label: gpui::SharedString,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Shell, &mut gpui::Window, &mut Context<Shell>) + 'static,
    ) -> Stateful<gpui::Div> {
        let accent = self.theme.accent;
        base.relative()
            .when(
                std::env::var_os("JAAL_UI_CHECK_CLEANUP").is_some(),
                |button| {
                    button.child(
                        gpui::canvas(
                            move |bounds, _, _| {
                                let x = f32::from(bounds.origin.x + bounds.size.width * 0.5);
                                let y = f32::from(bounds.origin.y + bounds.size.height * 0.5);
                                log(&format!("ui: cleanup control [{label}] {x} {y}"));
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                },
            )
            .focusable()
            .tab_stop(true)
            .focus(move |style| style.border_1().border_color(accent))
            .cursor_pointer()
            .on_click(
                cx.listener(move |shell, event: &gpui::ClickEvent, window, cx| {
                    // A control inside a clickable row, such as a rule's Remove,
                    // acts alone.
                    cx.stop_propagation();
                    // GPUI focuses a control on mouse down, which would draw the
                    // keyboard ring after every click. Keys keep their place.
                    if !event.is_keyboard() {
                        window.focus(&shell.focus_handle);
                    }
                    action(shell, window, cx);
                }),
            )
    }

    /// A 24 px icon button named by its label, such as the card's Dismiss.
    pub(super) fn cleanup_icon_button(
        &self,
        id: impl Into<gpui::ElementId>,
        icon: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Shell, &mut gpui::Window, &mut Context<Shell>) + 'static,
    ) -> Stateful<gpui::Div> {
        let theme = &self.theme;
        let button = div()
            .id(id)
            .size(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(crate::theme::radius::SMALL))
            .text_color(theme.ink_3)
            .hover(|button| button.bg(theme.fill_hover).text_color(theme.ink_2))
            .child(svg().path(icon).size(px(14.)).text_color(theme.ink_3));
        self.cleanup_control(button, label.into(), cx, action)
    }

    pub(super) fn cleanup_button(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Shell, &mut gpui::Window, &mut Context<Shell>) + 'static,
    ) -> Stateful<gpui::Div> {
        self.cleanup_button_styled(id, label, CleanupButtonStyle::Quiet, cx, action)
    }

    pub(super) fn cleanup_button_styled(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        style: CleanupButtonStyle,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Shell, &mut gpui::Window, &mut Context<Shell>) + 'static,
    ) -> Stateful<gpui::Div> {
        let label = label.into();
        let theme = &self.theme;
        let narrow = self.sidebar_width() <= 200;
        let button = div()
            .id(id)
            .px(px(if narrow { ui::GAP / 2. } else { ui::GAP - 1. }))
            .h(px(ui::BUTTON_HEIGHT))
            .min_w_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(ui::BUTTON_RADIUS))
            .caption()
            .hover(|row| row.bg(theme.fill_hover));
        let button = match style {
            CleanupButtonStyle::Quiet => button.text_color(theme.ink_2),
            CleanupButtonStyle::Secondary => button.bg(theme.fill).text_color(theme.ink),
            CleanupButtonStyle::Primary => button
                .bg(theme.accent)
                .text_color(theme.on_accent)
                .strong()
                .hover(|row| row.bg(theme.accent).opacity(0.88)),
        };
        self.cleanup_control(button, label.clone(), cx, action)
            .child(div().truncate().child(label))
    }

    pub(super) fn cleanup_menu_row(
        &self,
        id: &'static str,
        label: &'static str,
        icon: &'static str,
        accessory: MenuAccessory,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Shell, &mut gpui::Window, &mut Context<Shell>) + 'static,
    ) -> Stateful<gpui::Div> {
        let theme = &self.theme;
        let row = menu::row(id, theme)
            .when(self.sidebar_width() <= 200, |row| {
                row.px(px(ui::BUTTON_RADIUS)).gap(px(ui::GAP * 1.5))
            })
            .caption()
            .child(
                svg()
                    .path(icon)
                    .size(px(16.))
                    .flex_none()
                    .text_color(theme.ink_2),
            )
            .child(div().flex_1().min_w_0().truncate().child(label));
        let row = match accessory {
            MenuAccessory::None => row,
            MenuAccessory::Submenu(value) => row.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(ui::GAP))
                    .text_color(theme.ink_3)
                    .children(value)
                    .child(
                        svg()
                            .path(icons::CHEVRON)
                            .size(px(14.))
                            .flex_none()
                            .text_color(theme.ink_3),
                    ),
            ),
            MenuAccessory::Count(count) => row.child(
                div()
                    .flex_none()
                    .text_color(theme.ink_3)
                    .child(count.to_string()),
            ),
            MenuAccessory::Switch(on) => row.child(
                div()
                    .w(px(30.))
                    .h(px(18.))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .px(px(2.))
                    .bg(if on { theme.accent } else { theme.line_strong })
                    .when(on, |track| track.justify_end())
                    .child(div().size(px(14.)).rounded_full().bg(if on {
                        theme.on_accent
                    } else {
                        theme.raised
                    })),
            ),
        };
        self.cleanup_control(row, label.into(), cx, action)
    }

    /// Today's actions as the landing page draws them: "Clean up" with a
    /// broom, its chevron for rules and Auto clean, and "Clear".
    pub(in crate::shell) fn render_today_actions(
        &self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .flex()
            .items_center()
            .gap(px(ui::GAP))
            .child(self.render_cleanup_button(cx))
            .child(
                div()
                    .id("clear-today")
                    .h(px(22.))
                    .px(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .rounded(px(crate::theme::radius::SMALL))
                    .hover(|style| style.bg(theme.fill_hover).text_color(theme.ink_2))
                    .on_click(cx.listener(|this, _, _, cx| this.clear_today(cx)))
                    .child(
                        svg()
                            .path(icons::TRASH)
                            .size(px(12.))
                            .text_color(theme.ink_3),
                    )
                    .child("Clear"),
            )
    }

    /// "Clean up" and the chevron beside it. A click cleans up at once.
    fn render_cleanup_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let working = matches!(self.cleanup.panel, Some(Panel::Loading(_)));
        let open = matches!(self.cleanup.panel, Some(Panel::Menu | Panel::Schedule));
        let clean = div()
            .id("cleanup")
            .h(px(22.))
            .px(px(5.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded(px(crate::theme::radius::SMALL))
            .text_color(if working { theme.ink_2 } else { theme.ink_3 })
            .hover(|button| button.bg(theme.fill_hover).text_color(theme.ink_2))
            .child(
                svg()
                    .path(icons::BROOM)
                    .size(px(12.))
                    .flex_none()
                    .text_color(theme.ink_3),
            )
            .child("Clean up");
        let more = div()
            .id("cleanup-more")
            .h(px(22.))
            .w(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(crate::theme::radius::SMALL))
            .when(open, |more| more.bg(theme.fill_hover))
            .hover(|more| more.bg(theme.fill_hover))
            .child(
                svg()
                    .path(icons::CHEVRON_DOWN)
                    .size(px(10.))
                    .text_color(theme.ink_3),
            );
        div()
            .flex()
            .items_center()
            .child(
                self.cleanup_control(clean, "Clean up".into(), cx, |shell, _, cx| {
                    if matches!(shell.cleanup.panel, Some(Panel::Loading(_))) {
                        return;
                    }
                    shell.cleanup.panel = None;
                    shell.cleanup.hint = false;
                    log("ui: cleanup started");
                    shell.preview_cleanup(true, cx);
                    cx.notify();
                }),
            )
            .child(self.cleanup_control(
                more,
                "Clean up options".into(),
                cx,
                |shell, window, cx| {
                    if matches!(shell.cleanup.panel, Some(Panel::Loading(_))) {
                        return;
                    }
                    shell.cleanup.panel =
                        if matches!(shell.cleanup.panel, Some(Panel::Menu | Panel::Schedule)) {
                            None
                        } else {
                            window.focus(&shell.cleanup.menu_focus);
                            Some(Panel::Menu)
                        };
                    shell.cleanup.status = None;
                    log("ui: cleanup menu toggled");
                    cx.notify();
                },
            ))
    }

    fn cleanup_menu_surface(&self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        menu::surface("cleanup-menu", &self.theme, self.shared_overlay)
            .flex_none()
            .mx(px(8.))
            .mb(px(ui::GAP))
            .text_color(self.theme.ink)
            .on_key_down(
                cx.listener(|shell, event: &gpui::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        shell.cleanup.panel = None;
                        window.focus(&shell.focus_handle);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }),
            )
    }

    pub(super) fn render_cleanup_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut surface = self.cleanup_menu_surface(cx);
        if matches!(self.cleanup.panel, Some(Panel::Menu)) {
            let schedule = Some(match self.cleanup.prefs.schedule {
                Schedule::Off => "Off",
                Schedule::Threshold => "15+ tabs",
                Schedule::Evening => "Evenings",
            });
            surface = surface
                .child(
                    self.cleanup_menu_row(
                        "cleanup-add",
                        "Add a rule",
                        icons::PLUS,
                        MenuAccessory::None,
                        cx,
                        |shell, window, cx| shell.open_cleanup_rule(None, window, cx),
                    )
                    .track_focus(&self.cleanup.menu_focus),
                )
                .child(self.cleanup_menu_row(
                    "cleanup-rules",
                    "Rules",
                    icons::LIST,
                    MenuAccessory::Count(self.cleanup.prefs.rules.len()),
                    cx,
                    |shell, _, cx| {
                        shell.cleanup.panel = Some(Panel::Rules);
                        cx.notify();
                    },
                ))
                .child(
                    div()
                        .h(px(1.))
                        .mx(px(8.))
                        .my(px(ui::GAP))
                        .bg(self.theme.line),
                )
                .child(self.cleanup_menu_row(
                    "cleanup-auto",
                    "Auto clean",
                    icons::CLOCK,
                    MenuAccessory::Submenu(schedule),
                    cx,
                    |shell, window, cx| {
                        shell.cleanup.panel = Some(Panel::Schedule);
                        window.focus(&shell.cleanup.menu_focus);
                        cx.notify();
                    },
                ))
                .child(self.cleanup_menu_row(
                    "cleanup-show-first",
                    "Show me first",
                    icons::EYE,
                    MenuAccessory::Switch(self.cleanup.prefs.show_first),
                    cx,
                    |shell, _, cx| {
                        shell.cleanup.prefs.show_first = !shell.cleanup.prefs.show_first;
                        shell.cleanup.save();
                        shell.cleanup.panel = None;
                        log("ui: cleanup preview setting changed");
                        cx.notify();
                    },
                ));
        } else {
            for (index, (schedule, label)) in Schedule::OPTIONS.into_iter().enumerate() {
                let active = self.cleanup.prefs.schedule == schedule;
                let row = self.cleanup_menu_row(
                    [
                        "cleanup-schedule-off",
                        "cleanup-schedule-tabs",
                        "cleanup-schedule-evening",
                    ][index],
                    label,
                    icons::CLOCK,
                    MenuAccessory::Switch(active),
                    cx,
                    move |shell, _, cx| {
                        shell.cleanup.prefs.schedule = schedule;
                        shell.cleanup.above_threshold.clear();
                        shell.cleanup.save();
                        shell.cleanup.panel = None;
                        shell.start_cleanup_clock(cx);
                        cx.notify();
                    },
                );
                surface = surface
                    .child(row.when(index == 0, |row| row.track_focus(&self.cleanup.menu_focus)));
            }
        }
        surface.into_any_element()
    }
}
