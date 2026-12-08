//! What floats over the sidebar: its right-click menus, and the box
//! that edits a space.

use super::*;

impl Shell {
    /// The rows of one menu box. `top_level` rows open and close the
    /// submenu as the pointer passes over them.
    fn menu_rows(
        &self,
        entries: &[Entry],
        top_level: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = self.theme.clone();
        let open_sub = self.menu.as_ref().and_then(|menu| menu.sub);
        entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let id = if top_level { index } else { 1000 + index };
                let row = |icon: &Option<&'static str>, label: &SharedString| {
                    menu::row(("menu-item", id), &theme)
                        .child(match icon {
                            Some(icon) => svg()
                                .path(*icon)
                                .size(px(size::ICON))
                                .flex_none()
                                .text_color(theme.ink_3)
                                .into_any_element(),
                            // Top-level rows keep the icons' column; a
                            // submenu of times has none.
                            None if top_level => {
                                div().size(px(size::ICON)).flex_none().into_any_element()
                            }
                            None => div().into_any_element(),
                        })
                        .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                };
                match entry {
                    Entry::Separator => div()
                        .h(px(menu::SEPARATOR_HEIGHT))
                        .flex_none()
                        .flex()
                        .items_center()
                        .px(px(9.))
                        .child(crate::ui::hairline(&theme).flex_1())
                        .into_any_element(),
                    Entry::Item {
                        icon,
                        label,
                        shortcut,
                        action,
                    } => {
                        let action = action.clone();
                        row(icon, label)
                            .when(top_level, |row| {
                                row.on_hover(cx.listener(
                                    move |this, hovered: &bool, window, cx| {
                                        if *hovered {
                                            this.open_submenu(None, window, cx);
                                        }
                                    },
                                ))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_menu(cx);
                                this.run_menu_action(action.clone(), window, cx);
                            }))
                            .when_some(shortcut.clone(), |item, keys| {
                                item.child(
                                    div()
                                        .flex_none()
                                        .caption()
                                        .text_color(theme.ink_3)
                                        .child(keys),
                                )
                            })
                            .into_any_element()
                    }
                    Entry::Submenu { icon, label, .. } => {
                        let open = open_sub == Some(index);
                        row(icon, label)
                            .when(open, |row| row.bg(theme.fill))
                            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                                if *hovered {
                                    this.open_submenu(Some(index), window, cx);
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_submenu(Some(index), window, cx);
                            }))
                            .child(
                                svg()
                                    .path(icons::CHEVRON)
                                    .size(px(14.))
                                    .flex_none()
                                    .text_color(theme.ink_3),
                            )
                            .into_any_element()
                    }
                }
            })
            .collect()
    }

    /// Opens the submenu of the open menu's row `index`, or closes it. The
    /// sidebar's window reaches over the page for it.
    fn open_submenu(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let width = self.sidebar_width();
        let right = self.layout.sidebar_right;
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        if menu.sub == index {
            return;
        }
        menu.sub = index;
        self.menu_reach = match index.and_then(|index| Some((index, menu.entries.get(index)?))) {
            Some((index, Entry::Submenu { entries, .. })) => {
                let height: f32 = window.viewport_size().height.into();
                let (x, _) = menu::submenu_origin(
                    menu.origin,
                    menu::entry_top(&menu.entries, index),
                    menu::box_height(entries),
                    height,
                    right,
                );
                // Room for the box and its shadow, beyond the sidebar.
                let room = 24.;
                if right {
                    width + (room - x).max(0.).ceil() as i32
                } else {
                    (x + menu::WIDTH + room).ceil() as i32
                }
            }
            _ => 0,
        };
        self.apply_layout(cx);
        cx.notify();
    }

    fn menu_box(&self, id: &'static str, rows: Vec<AnyElement>) -> gpui::Stateful<gpui::Div> {
        menu::surface(id, &self.theme, self.shared_overlay)
            .w(px(menu::WIDTH))
            .body()
            .text_color(self.theme.ink)
            .children(rows)
    }

    fn render_menu(
        &self,
        menu: &OpenMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Menus are placed in the sidebar's DIPs. With the sidebar on the
        // right, its window reaches left over the page for a submenu, and
        // the sidebar sits at that window's right end.
        let viewport: f32 = window.viewport_size().width.into();
        let shift = if self.layout.sidebar_right {
            (viewport - self.sidebar_width() as f32).max(0.)
        } else {
            0.
        };
        let height: f32 = window.viewport_size().height.into();
        let rows = self.menu_rows(&menu.entries, true, cx);
        let main = deferred(
            anchored()
                .position(point(px(menu.origin.0 + shift), px(menu.origin.1)))
                .child(
                    self.menu_box("menu", rows)
                        .key_context(MENU_CONTEXT)
                        .track_focus(&self.menu_focus)
                        .on_action(cx.listener(|this, _: &DismissMenu, _, cx| this.close_menu(cx)))
                        .on_mouse_down_out(cx.listener(
                            |this, event: &MouseDownEvent, window, cx| {
                                // A press in the submenu is not outside.
                                if !this.in_submenu(event.position, window) {
                                    this.close_menu(cx)
                                }
                            },
                        ))
                        .with_animation("menu-in", motion::pop_in(), |menu, t| {
                            let t = motion::pop(t);
                            menu.opacity(t.clamp(0., 1.))
                                .relative()
                                .top(px(motion::mix(-6., 0., t)))
                        }),
                ),
        )
        .with_priority(1);
        let sub = menu.sub.and_then(|index| match menu.entries.get(index) {
            Some(Entry::Submenu { entries, .. }) => {
                let (x, y) = menu::submenu_origin(
                    menu.origin,
                    menu::entry_top(&menu.entries, index),
                    menu::box_height(entries),
                    height,
                    self.layout.sidebar_right,
                );
                let rows = self.menu_rows(entries, false, cx);
                Some(
                    deferred(anchored().position(point(px(x + shift), px(y))).child(
                        self.menu_box("submenu", rows).with_animation(
                            ("submenu-in", index),
                            motion::pop_in(),
                            |menu, t| menu.opacity(motion::pop(t).clamp(0., 1.)),
                        ),
                    ))
                    .with_priority(2),
                )
            }
            _ => None,
        });
        div()
            .children(
                [
                    Some(main.into_any_element()),
                    sub.map(|sub| sub.into_any_element()),
                ]
                .into_iter()
                .flatten(),
            )
            .into_any_element()
    }

    /// Whether a point (in the sidebar window's DIPs) is on the open submenu.
    fn in_submenu(&self, position: gpui::Point<gpui::Pixels>, window: &Window) -> bool {
        let Some(menu) = &self.menu else { return false };
        let Some(index) = menu.sub else { return false };
        let Some(Entry::Submenu { entries, .. }) = menu.entries.get(index) else {
            return false;
        };
        let height: f32 = window.viewport_size().height.into();
        let viewport: f32 = window.viewport_size().width.into();
        let shift = if self.layout.sidebar_right {
            (viewport - self.sidebar_width() as f32).max(0.)
        } else {
            0.
        };
        let sub_height = menu::box_height(entries);
        let (x, y) = menu::submenu_origin(
            menu.origin,
            menu::entry_top(&menu.entries, index),
            sub_height,
            height,
            self.layout.sidebar_right,
        );
        let (px_, py) = (f32::from(position.x) - shift, f32::from(position.y));
        px_ >= x && px_ <= x + menu::WIDTH && py >= y && py <= y + sub_height
    }

    /// What floats over the sidebar: the site panel, and a menu (which may
    /// be a panel tile's), or the downloads, or the space editor.
    pub(in crate::shell) fn render_overlay(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut overlay = Vec::new();
        if self.site_panel_open {
            overlay.push(self.render_site_panel(window, cx));
        }
        overlay.extend(self.render_one_overlay(window, cx));
        overlay
    }

    fn render_one_overlay(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some(menu) = &self.menu {
            return Some(self.render_menu(menu, window, cx));
        }
        if self.downloads_open {
            return Some(self.render_downloads(window, cx));
        }
        let editor = self.space_editor.clone()?;
        // Over the page's edge, above the space switcher, as the design has
        // it; with the sidebar on the right, the same from the right.
        let height: f32 = window.viewport_size().height.into();
        let width: f32 = window.viewport_size().width.into();
        let right = self.layout.sidebar_right;
        Some(
            deferred(
                anchored()
                    .anchor(if right {
                        gpui::Corner::BottomRight
                    } else {
                        gpui::Corner::BottomLeft
                    })
                    .position(point(
                        px(if right {
                            width - space_editor::LEFT
                        } else {
                            space_editor::LEFT
                        }),
                        px(height - space_editor::BOTTOM),
                    ))
                    .child(div().child(editor).with_animation(
                        "space-editor-in",
                        motion::pop_in(),
                        |editor, t| {
                            let t = motion::pop(t);
                            editor
                                .opacity(t.clamp(0., 1.))
                                .relative()
                                .top(px(motion::mix(10., 0., t)))
                        },
                    )),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
