use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyWindowHandle, App, Context, Entity, KeyDownEvent, MouseMoveEvent,
    Pixels, Point, Render, SharedString, WeakEntity, Window, WindowHandle, div, prelude::*, px,
    svg,
};
use jaal_engine::{NativeView, Placement, ViewOptions};

use super::Shell;
use crate::{
    command_bar::child_window_options,
    icons, log,
    menu::{self, Entry, OpenMenu, PopupMenu, Rect},
    motion,
    theme::Theme,
};

const HOVER_DELAY: Duration = Duration::from_millis(120);
const AIM_HOLD: Duration = Duration::from_millis(250);
const LEAVE: Duration = Duration::from_millis(80);

#[cfg(windows)]
mod native;

pub(super) struct Popup {
    content: Entity<MenuView>,
    native: Option<(WindowHandle<MenuView>, NativeView)>,
}

struct MenuView {
    shell: WeakEntity<Shell>,
    sidebar: AnyWindowHandle,
    level: usize,
    entries: Vec<Entry>,
    theme: Theme,
    rect: Rect,
    highlight: Option<usize>,
    open_sub: Option<usize>,
    opening: u64,
    slide: f32,
    root_corner: (bool, bool),
    inline: bool,
    closing: bool,
    scroll: gpui::ScrollHandle,
}

impl Shell {
    pub(super) fn open_popup_menu(
        &mut self,
        entries: &[Entry],
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let inline = !cfg!(windows) || self.engine.is_mock() || !self.engine.supports_overlay();
        let Some(info) = self.info else { return false };
        let work_area = if inline {
            client_area(info)
        } else {
            work_area(window, info)
        };
        let client_x =
            if self.layout.sidebar_right && !self.shared_overlay && !self.engine.is_mock() {
                (info.client_width as f32 - f32::from(window.viewport_size().width)).max(0.)
            } else {
                0.
            };
        let anchor = (client_x + f32::from(position.x), f32::from(position.y));
        let root = menu::place_menu(anchor, menu_size(entries, window), work_area, None);
        self.menu = Some(OpenMenu {
            entries: entries.to_vec(),
            sub: None,
            popup: PopupMenu {
                root,
                root_corner: (root.x < anchor.0, root.y < anchor.1),
                work_area,
                submenu: None,
                highlight: [None, None],
                keyboard_level: 0,
                keyboard_pointer: None,
                pointer: None,
                aim: None,
            },
        });
        if !self.show_menu_popup(0, cx) {
            self.menu = None;
            return false;
        }
        self.menu_reach = info.client_width;
        self.apply_layout(cx);
        self.menu_previous_focus = window.focused(cx);
        crate::activate(window);
        window.focus(&self.menu_focus);
        cx.notify();
        true
    }

    fn show_menu_popup(&mut self, level: usize, cx: &mut Context<Self>) -> bool {
        let Some(menu) = &self.menu else { return false };
        let state = &menu.popup;
        let (entries, rect) = if level == 0 {
            (menu.entries.clone(), state.root)
        } else if let (Some(entries), Some(rect)) = (submenu_entries(menu), state.submenu) {
            (entries.to_vec(), rect)
        } else {
            return false;
        };
        let options = popup_options(rect, true);
        let highlight = state.highlight[level];
        let root_corner = state.root_corner;
        let open_sub = (level == 0).then_some(menu.sub).flatten();
        let slide = if level == 0 || rect.x > state.root.x {
            4.
        } else {
            -4.
        };
        let theme = self.theme.clone();
        if let Some(popup) = &self.menu_popups[level] {
            popup.content.update(cx, |view, cx| {
                view.entries = entries;
                view.rect = rect;
                view.highlight = highlight;
                view.open_sub = open_sub;
                view.opening += 1;
                view.slide = slide;
                view.root_corner = root_corner;
                view.theme = theme;
                view.closing = false;
                view.scroll.set_offset(gpui::Point::default());
                cx.notify();
            });
            return popup.native.is_none_or(|(_, view)| {
                self.engine
                    .update_view(self.engine_window, view, options)
                    .is_ok()
            });
        }
        let shell = cx.entity().downgrade();
        let sidebar = self.window_handle;
        let inline = !cfg!(windows) || self.engine.is_mock() || !self.engine.supports_overlay();
        let content = cx.new(|_| MenuView {
            shell,
            sidebar,
            level,
            entries,
            theme,
            rect,
            highlight,
            open_sub,
            opening: 0,
            slide,
            root_corner,
            inline,
            closing: false,
            scroll: gpui::ScrollHandle::new(),
        });
        if inline {
            self.menu_popups[level] = Some(Popup {
                content,
                native: None,
            });
            cx.notify();
            return true;
        }
        let Ok(handle) = cx.open_window(
            child_window_options(rect.width.round() as i32, rect.height.round() as i32),
            |_, _| content.clone(),
        ) else {
            return false;
        };
        let Ok(view) = handle.update(cx, |_, window, _| crate::native_view(window)) else {
            return false;
        };
        if let Err(error) =
            self.engine
                .attach_overlay_popup(self.engine_window, view, options, true)
        {
            log(&format!("ui: attach menu popup: {error}"));
            let _ = handle.update(cx, |_, window, _| window.remove_window());
            return false;
        }
        #[cfg(windows)]
        native::decorate(view);
        self.menu_popups[level] = Some(Popup {
            content,
            native: Some((handle, view)),
        });
        true
    }

    fn hide_menu_popup(&self, level: usize, cx: &mut App) {
        if let Some(popup) = &self.menu_popups[level] {
            popup.content.update(cx, |view, cx| {
                if let Some((_, native)) = popup.native {
                    let _ = self.engine.update_view(
                        self.engine_window,
                        native,
                        popup_options(view.rect, false),
                    );
                }
                view.entries.clear();
                cx.notify();
            });
        }
    }

    pub(super) fn inline_menus(&self, cx: &App) -> Vec<gpui::AnyElement> {
        self.menu_popups
            .iter()
            .flatten()
            .filter_map(|popup| {
                let view = popup.content.read(cx);
                if !view.inline || view.entries.is_empty() {
                    return None;
                }
                let rect = view.rect;
                Some(
                    gpui::deferred(
                        div()
                            .absolute()
                            .left(px(rect.x))
                            .top(px(rect.y))
                            .w(px(rect.width))
                            .h(px(rect.height))
                            .child(popup.content.clone()),
                    )
                    .with_priority(9 + view.level)
                    .into_any_element(),
                )
            })
            .collect()
    }

    pub(super) fn hide_menu_popups(&mut self, cx: &mut Context<Self>) {
        self.menu_hover_task = None;
        self.hide_menu_popup(1, cx);
        self.hide_menu_popup(0, cx);
    }

    pub(super) fn restore_menu_focus(&mut self, cx: &mut Context<Self>) {
        let focus = self
            .menu_previous_focus
            .take()
            .unwrap_or_else(|| self.focus_handle.clone());
        self.later_in_window(cx, move |shell, window, _| {
            if shell.menu.is_none() && shell.menu_focus.is_focused(window) {
                window.focus(&focus);
            }
        });
    }

    pub(super) fn fade_popup_menu(&mut self, cx: &mut Context<Self>) {
        if motion::reduced() || self.menu.is_none() {
            self.close_menu(cx);
            return;
        }
        self.menu = None;
        self.menu_tab = None;
        self.menu_hover_task = None;
        self.restore_menu_focus(cx);
        self.menu_reach = 0;
        self.apply_layout(cx);
        self.fade_menu_level(1, cx);
        self.fade_menu_level(0, cx);
        cx.notify();
    }

    fn fade_menu_level(&self, level: usize, cx: &mut Context<Self>) {
        let Some(popup) = &self.menu_popups[level] else {
            return;
        };
        if motion::reduced() {
            self.hide_menu_popup(level, cx);
            return;
        }
        let opening = popup.content.update(cx, |view, cx| {
            view.closing = true;
            cx.notify();
            view.opening
        });
        cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(LEAVE).await;
            let _ = shell.update(cx, |shell, cx| {
                if shell.menu_popups[level].as_ref().is_some_and(|popup| {
                    let view = popup.content.read(cx);
                    view.closing && view.opening == opening
                }) {
                    shell.hide_menu_popup(level, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn update_menu_highlights(&self, cx: &mut Context<Self>) {
        let Some(menu) = &self.menu else { return };
        let state = &menu.popup;
        for (level, popup) in self.menu_popups.iter().enumerate() {
            if let Some(popup) = popup {
                popup.content.update(cx, |view, cx| {
                    view.highlight = state.highlight[level];
                    view.open_sub = (level == 0).then_some(menu.sub).flatten();
                    if state.keyboard_pointer.is_some()
                        && let Some(index) = view.highlight
                    {
                        view.scroll.scroll_to_item(index);
                    }
                    cx.notify();
                });
            }
        }
    }

    fn select_popup_submenu(
        &mut self,
        index: Option<usize>,
        keyboard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let state = &mut menu.popup;
        let index =
            index.filter(|index| matches!(menu.entries.get(*index), Some(Entry::Submenu { .. })));
        let changed = menu.sub != index;
        menu.sub = index;
        state.aim = None;
        state.keyboard_level = usize::from(keyboard && index.is_some());
        state.highlight[1] = (keyboard && index.is_some()).then_some(0);
        if changed {
            state.submenu = index.and_then(|index| {
                let Entry::Submenu { entries, .. } = &menu.entries[index] else {
                    return None;
                };
                let scroll_y = self.menu_popups[0].as_ref().map_or(0., |popup| {
                    f32::from(popup.content.read(cx).scroll.offset().y)
                });
                let row_top = state.root.y + menu::entry_top(&menu.entries, index) + scroll_y;
                Some(menu::place_menu(
                    (state.root.x, row_top),
                    menu_size(entries, window),
                    state.work_area,
                    Some(state.root),
                ))
            });
            if index.is_some() {
                self.show_menu_popup(1, cx);
            } else {
                self.hide_menu_popup(1, cx);
            }
        }
        self.update_menu_highlights(cx);
    }

    fn popup_hover(
        &mut self,
        level: usize,
        index: usize,
        point: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let state = &mut menu.popup;
        let previous = state.pointer.replace(point);
        if let Some(start) = state.keyboard_pointer {
            if (point.0 - start.0).hypot(point.1 - start.1) < 4. {
                return;
            }
            state.keyboard_pointer = None;
            state.keyboard_level = 0;
        }
        if level == 1 {
            state.aim = None;
            state.highlight[1] = Some(index);
            self.menu_hover_task = None;
            self.update_menu_highlights(cx);
            return;
        }
        let next_sub =
            matches!(menu.entries.get(index), Some(Entry::Submenu { .. })).then_some(index);
        if state.highlight[0] == Some(index) {
            return;
        }
        let mut delay = HOVER_DELAY;
        if let Some(sub) = state.submenu {
            if state.aim.is_none() && state.highlight[0] == menu.sub {
                state.aim = previous.map(|point| (point, cx.background_executor().now()));
            }
            let now = cx.background_executor().now();
            if let Some((exit, since)) = state.aim
                && now.duration_since(since) < AIM_HOLD
                && inside_aim(point, exit, sub, sub.x > state.root.x)
            {
                delay = AIM_HOLD.saturating_sub(now.duration_since(since));
            } else {
                state.aim = None;
            }
        }
        if state.aim.is_none() {
            state.highlight = [Some(index), None];
            self.update_menu_highlights(cx);
        }
        self.menu_hover_task = Some(cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(delay).await;
            let _ = shell.update(cx, |shell, cx| {
                shell.later_in_window(cx, move |shell, window, cx| {
                    if let Some(menu) = &mut shell.menu {
                        menu.popup.highlight[0] = Some(index);
                        shell.select_popup_submenu(next_sub, false, window, cx);
                    }
                });
            });
        }));
    }

    fn invoke_popup_item(
        &mut self,
        level: usize,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_hover_task = None;
        let Some(menu) = &self.menu else { return };
        let entries = if level == 0 {
            &menu.entries
        } else if let Some(entries) = submenu_entries(menu) {
            entries
        } else {
            return;
        };
        match entries.get(index).cloned() {
            Some(Entry::Item { action, .. }) => {
                self.close_menu(cx);
                self.run_menu_action(action, window, cx);
            }
            Some(Entry::Submenu { .. }) if level == 0 => {
                self.select_popup_submenu(Some(index), true, window, cx);
            }
            _ => {}
        }
    }

    pub(super) fn popup_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let state = &mut menu.popup;
        let key = event.keystroke.key.as_str();
        let level = state.keyboard_level;
        let entries = if level == 0 {
            menu.entries.as_slice()
        } else {
            match menu.sub.and_then(|index| menu.entries.get(index)) {
                Some(Entry::Submenu { entries, .. }) => entries,
                _ => return,
            }
        };
        let selected = state.highlight[level];
        let items: Vec<_> = entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| !matches!(entry, Entry::Separator))
            .map(|(index, _)| index)
            .collect();
        let Some(&first) = items.first() else { return };
        let position = selected.and_then(|index| items.iter().position(|&item| item == index));
        let next = match key {
            "down" => Some(items[position.map_or(0, |i| (i + 1) % items.len())]),
            "up" => Some(
                items[position.map_or(items.len() - 1, |i| (i + items.len() - 1) % items.len())],
            ),
            "home" => Some(first),
            "end" => items.last().copied(),
            "right" | "enter" | "space" | "left" => None,
            text if text.chars().count() == 1 => {
                let start = position.map_or(0, |i| i + 1);
                items
                    .iter()
                    .cycle()
                    .skip(start)
                    .take(items.len())
                    .copied()
                    .find(|&index| match &entries[index] {
                        Entry::Item { label, .. } | Entry::Submenu { label, .. } => {
                            label.to_lowercase().starts_with(text)
                        }
                        Entry::Separator => false,
                    })
            }
            _ => return,
        };
        cx.stop_propagation();
        self.menu_hover_task = None;
        state.aim = None;
        state.keyboard_pointer = state.pointer.or(Some((state.root.x, state.root.y)));
        if let Some(index) = next {
            state.highlight[level] = Some(index);
            self.update_menu_highlights(cx);
        } else if key == "left" && level == 1 {
            self.select_popup_submenu(None, false, window, cx);
        } else if let Some(index) = selected {
            match key {
                "enter" | "space" => self.invoke_popup_item(level, index, window, cx),
                "right" if level == 0 => self.select_popup_submenu(Some(index), true, window, cx),
                _ => {}
            }
        }
    }

    pub(super) fn dismiss_popup_level(&mut self, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.menu
            && let Some(row) = menu.sub.take()
        {
            menu.popup.submenu = None;
            menu.popup.aim = None;
            menu.popup.highlight = [Some(row), None];
            menu.popup.keyboard_level = 0;
            self.menu_hover_task = None;
            self.update_menu_highlights(cx);
            self.fade_menu_level(1, cx);
        } else {
            self.fade_popup_menu(cx);
        }
    }
}

impl Render for MenuView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let level = self.level;
        let rect = self.rect;
        let inline = self.inline;
        let sidebar = self.sidebar;
        let mut shortcut_font = gpui::font(crate::theme::FONT);
        shortcut_font.features = gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]));
        let rows = self.entries.iter().enumerate().map(|(index, entry)| {
            let (icon, label, shortcut, submenu) = match entry {
                Entry::Separator => {
                    return div()
                        .h(px(menu::SEPARATOR_HEIGHT))
                        .flex_none()
                        .flex()
                        .items_center()
                        .px(px(4.))
                        .child(div().flex_1().h(px(1.)).bg(theme.line))
                        .into_any_element();
                }
                Entry::Item {
                    icon,
                    label,
                    shortcut,
                    ..
                } => (*icon, label, shortcut.as_ref(), false),
                Entry::Submenu { icon, label, .. } => (*icon, label, None, true),
            };
            let hovered = self.shell.clone();
            let clicked = self.shell.clone();
            div()
                .id(("popup-menu-row", index))
                .h(px(menu::ITEM_HEIGHT))
                .flex_none()
                .px(px(9.))
                .flex()
                .gap(px(9.))
                .items_center()
                .rounded(px(7.))
                .when(self.open_sub == Some(index), |row| row.bg(theme.fill))
                .when(self.highlight == Some(index), |row| {
                    row.bg(theme.accent_fill)
                })
                .when_some(icon, |row, icon| {
                    row.child(
                        svg()
                            .path(icon)
                            .size(px(16.))
                            .flex_none()
                            .text_color(theme.ink_2),
                    )
                })
                .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                .when_some(shortcut.cloned(), |row, shortcut| {
                    row.child(
                        div()
                            .flex_none()
                            .pl(px(9.))
                            .font(shortcut_font.clone())
                            .text_size(px(12.))
                            .text_color(theme.ink_3)
                            .child(shortcut),
                    )
                })
                .when(submenu, |row| {
                    row.child(
                        svg()
                            .path(icons::CHEVRON)
                            .size(px(14.))
                            .flex_none()
                            .text_color(theme.ink_3),
                    )
                })
                .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
                    let point = if inline {
                        (f32::from(event.position.x), f32::from(event.position.y))
                    } else {
                        (
                            rect.x + f32::from(event.position.x),
                            rect.y + f32::from(event.position.y),
                        )
                    };
                    let hovered = hovered.clone();
                    cx.defer(move |cx| {
                        let _ = hovered
                            .update(cx, |shell, cx| shell.popup_hover(level, index, point, cx));
                    });
                })
                .on_click(move |_, _, cx| {
                    let clicked = clicked.clone();
                    cx.defer(move |cx| {
                        let _ = sidebar.update(cx, |_, window, cx| {
                            let _ = clicked.update(cx, |shell, cx| {
                                shell.invoke_popup_item(level, index, window, cx)
                            });
                        });
                    });
                })
                .into_any_element()
        });
        let slide = self.slide;
        let closing = self.closing;
        let (from_right, from_bottom) = self.root_corner;
        let mut box_view = div()
            .id("popup-menu-box")
            .size_full()
            .p(px(menu::PADDING))
            .when(inline, |view| view.rounded(px(menu::RADIUS)))
            .border_color(theme.glass_edge)
            .bg(theme.menu)
            .when(inline, |view| view.shadow(theme.pop_shadow.clone()))
            .text_size(px(13.))
            .font_family(crate::theme::FONT)
            .text_color(theme.ink)
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .occlude()
            .children(rows);
        let edge = Some(px(0.5).into());
        box_view.style().border_widths = gpui::EdgesRefinement {
            top: edge,
            bottom: edge,
            left: edge,
            right: edge,
        };
        box_view.with_animation(
            (
                if closing {
                    "popup-menu-leave"
                } else {
                    "popup-menu-enter"
                },
                self.opening,
            ),
            Animation::new(motion::duration(if closing {
                LEAVE
            } else {
                Duration::from_millis(if level == 0 { 140 } else { 100 })
            })),
            move |view, t| {
                if closing {
                    return view.opacity(1. - motion::leave(t));
                }
                let t = motion::ease_out(t);
                let view = view.opacity(t).relative();
                if level == 0 {
                    let factor = motion::mix(0.97, 1., t);
                    let x = if from_right {
                        rect.width * (1. - factor)
                    } else {
                        0.
                    };
                    let y = if from_bottom {
                        rect.height * (1. - factor)
                    } else {
                        0.
                    };
                    view.w(px(rect.width * factor))
                        .h(px(rect.height * factor))
                        .left(px(x))
                        .top(px(y))
                } else {
                    view.left(px(motion::mix(-slide, 0., t)))
                }
            },
        )
    }
}

fn submenu_entries(menu: &OpenMenu) -> Option<&[Entry]> {
    match menu.entries.get(menu.sub?)? {
        Entry::Submenu { entries, .. } => Some(entries),
        _ => None,
    }
}

fn popup_options(rect: Rect, visible: bool) -> ViewOptions {
    ViewOptions {
        visible,
        ..ViewOptions::opaque(Placement {
            left: Some(rect.x.round() as i32),
            top: Some(rect.y.round() as i32),
            width: Some(rect.width.round() as i32),
            height: Some(rect.height.round() as i32),
            ..Placement::default()
        })
    }
}

fn menu_size(entries: &[Entry], window: &Window) -> (f32, f32) {
    let measure = |text: &SharedString, size| {
        let text = SharedString::from(text.replace('\n', " "));
        let run = window.text_style().to_run(text.len());
        f32::from(
            window
                .text_system()
                .shape_line(text, px(size), &[run], None)
                .width,
        )
    };
    let width = entries.iter().fold(menu::WIDTH, |width, entry| {
        let content = match entry {
            Entry::Item {
                label,
                icon,
                shortcut,
                ..
            } => {
                measure(label, 13.)
                    + if icon.is_some() { 25. } else { 0. }
                    + shortcut
                        .as_ref()
                        .map_or(0., |text| 18. + measure(text, 12.))
            }
            Entry::Submenu { label, icon, .. } => {
                measure(label, 13.) + if icon.is_some() { 25. } else { 0. } + 23.
            }
            Entry::Separator => 0.,
        };
        width.max(content + 2. * (menu::PADDING + 9.) + 1.)
    });
    (width.ceil().min(320.), menu::box_height(entries))
}

fn inside_aim(point: (f32, f32), exit: (f32, f32), sub: Rect, right: bool) -> bool {
    let edge = if right { sub.x } else { sub.right() };
    let distance = edge - exit.0;
    if distance == 0. {
        return false;
    }
    let t = (point.0 - exit.0) / distance;
    (0. ..=1.).contains(&t)
        && point.1 >= motion::mix(exit.1, sub.y, t)
        && point.1 <= motion::mix(exit.1, sub.bottom(), t)
}

fn work_area(window: &Window, info: jaal_engine::WindowInfo) -> Rect {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::{
            Foundation::POINT,
            Graphics::Gdi::{
                GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
                ScreenToClient,
            },
            UI::WindowsAndMessaging::{GA_ROOT, GetAncestor},
        };
        if let Ok(RawWindowHandle::Win32(handle)) =
            HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
        {
            let root = unsafe { GetAncestor(handle.hwnd.get() as _, GA_ROOT) };
            let monitor = unsafe { MonitorFromWindow(root, MONITOR_DEFAULTTONEAREST) };
            let mut area = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if unsafe { GetMonitorInfoW(monitor, &mut area) } != 0 {
                let mut origin = POINT {
                    x: area.rcWork.left,
                    y: area.rcWork.top,
                };
                if unsafe { ScreenToClient(root, &mut origin) } != 0 {
                    return Rect {
                        x: origin.x as f32 / info.scale,
                        y: origin.y as f32 / info.scale,
                        width: (area.rcWork.right - area.rcWork.left) as f32 / info.scale,
                        height: (area.rcWork.bottom - area.rcWork.top) as f32 / info.scale,
                    };
                }
            }
        }
    }
    let _ = window;
    client_area(info)
}

fn client_area(info: jaal_engine::WindowInfo) -> Rect {
    Rect {
        x: 0.,
        y: 0.,
        width: info.client_width as f32,
        height: info.client_height as f32,
    }
}
