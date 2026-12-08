use super::apply::moved_title;
use super::*;

/// With JAAL_UI_CHECK_CLEANUP set, logs where a control's center is, so the
/// Cleanup check clicks it wherever the layout put it.
fn control_trace(label: gpui::SharedString) -> Option<impl IntoElement> {
    std::env::var_os("JAAL_UI_CHECK_CLEANUP")?;
    Some(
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
}

impl Shell {
    fn cleanup_control(
        &self,
        base: Stateful<gpui::Div>,
        label: gpui::SharedString,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Shell, &mut gpui::Window, &mut Context<Shell>) + 'static,
    ) -> Stateful<gpui::Div> {
        let accent = self.theme.accent;
        base.relative()
            .children(control_trace(label))
            .focusable()
            .tab_stop(true)
            .focus(move |style| style.border_1().border_color(accent))
            .cursor_pointer()
            .on_click(cx.listener(move |shell, _, window, cx| action(shell, window, cx)))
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
            .text_size(px(if narrow {
                ui::COMPACT_CAPTION
            } else {
                ui::CAPTION
            }))
            .hover(|row| row.bg(theme.fill_hover));
        let button = match style {
            CleanupButtonStyle::Quiet => button.text_color(theme.ink_2),
            CleanupButtonStyle::Secondary => button.bg(theme.fill).text_color(theme.ink),
            CleanupButtonStyle::Primary => button
                .bg(theme.accent)
                .text_color(theme.on_accent)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .hover(|row| row.bg(theme.accent).opacity(0.88)),
        };
        self.cleanup_control(button, label.clone(), cx, action)
            .child(div().truncate().child(label))
    }

    /// A standard button for the receipt's wrapping row: it fills what its
    /// line leaves, so a row too narrow for all of them stacks them evenly.
    pub(super) fn receipt_button(
        &self,
        id: &'static str,
        label: &'static str,
        kind: crate::ui::ButtonKind,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Shell, &mut gpui::Window, &mut Context<Shell>) + 'static,
    ) -> gpui::Div {
        div()
            .relative()
            .flex()
            .flex_grow()
            .child(
                crate::ui::Button::new(id, label, kind, &self.theme)
                    .tab_stop(&self.theme)
                    .grow()
                    .on_click(cx.listener(move |shell, _, window, cx| action(shell, window, cx))),
            )
            .children(control_trace(label.into()))
    }

    fn cleanup_menu_row(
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
            .text_size(px(ui::CAPTION))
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
            MenuAccessory::Submenu => row.child(
                svg()
                    .path(icons::CHEVRON)
                    .size(px(14.))
                    .flex_none()
                    .text_color(theme.ink_3),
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

    pub(in crate::shell) fn render_cleanup_button(
        &self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.cleanup_button("cleanup", "Clean up", cx, |shell, window, cx| {
            if matches!(shell.cleanup.panel, Some(Panel::Loading)) {
                return;
            }
            shell.cleanup.panel = if shell.cleanup.panel.is_some() {
                None
            } else {
                window.focus(&shell.cleanup.menu_focus);
                Some(Panel::Menu)
            };
            shell.cleanup.status = shell
                .cleanup
                .undo
                .as_ref()
                .map(|undo| moved_title(&shell.layout, &undo.moves));
            log("ui: cleanup menu toggled");
            cx.notify();
        })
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
            surface = surface
                .child(
                    self.cleanup_menu_row(
                        "cleanup-now",
                        "Clean up now",
                        icons::SPARKLE,
                        MenuAccessory::None,
                        cx,
                        |shell, _, cx| shell.preview_cleanup(cx),
                    )
                    .track_focus(&self.cleanup.menu_focus),
                )
                .child(self.cleanup_menu_row(
                    "cleanup-add",
                    "Add a rule",
                    icons::PLUS,
                    MenuAccessory::None,
                    cx,
                    |shell, window, cx| shell.open_cleanup_rule(None, window, cx),
                ))
                .child(self.cleanup_menu_row(
                    "cleanup-rules",
                    "Rules",
                    icons::FILE,
                    MenuAccessory::None,
                    cx,
                    |shell, _, cx| {
                        shell.cleanup.panel = Some(Panel::Rules);
                        cx.notify();
                    },
                ))
                .child(self.cleanup_menu_row(
                    "cleanup-auto",
                    "Auto clean",
                    icons::CLOCK,
                    MenuAccessory::Submenu,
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
                    icons::SITE,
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
