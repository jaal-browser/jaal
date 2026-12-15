//! The site panel: what the button at the address's right end opens, after
//! Zen's. Quick actions for the page, every extension as a tile (a click
//! runs it, a right click pins it to the address or manages it), the way to
//! get more, and how the page is connected.
//!
//! It draws inside the sidebar's own window, as the sidebar's menus do: as
//! a window of its own over the sidebar it blanked the address field under
//! it (Windows clips sibling child windows, even where the upper one is
//! clear). It is wider than the sidebar, so while it is open the sidebar's
//! window reaches over the page's edge, clear outside the sidebar.

use super::Shell;
use super::sidebar_view::{DismissMenu, MENU_CONTEXT};
use crate::icons;
use crate::log;
use crate::menu::{Action, Entry};
use crate::motion;
use crate::site_controls::{Connection, connection_for};
use crate::theme::TypeScale;
use gpui::{
    AnimationExt, AnyElement, Bounds, Context, FontWeight, MouseButton, MouseDownEvent, Pixels,
    SharedString, Window, anchored, canvas, deferred, div, point, prelude::*, px, svg,
};
use jaal_engine::TabCommand;

/// The panel's width, and where it hangs: 6 DIPs under the address field,
/// in line with the sidebar's menus.
pub const WIDTH: f32 = 280.;
const LEFT: f32 = 8.;
const TOP: f32 = 42. + 32. + 6.;
/// Room right of the panel for its shadow, inside the sidebar's window.
const SHADOW_ROOM: i32 = 24;
const PADDING: f32 = 12.;
const GAP: f32 = 8.;
const COLUMNS: usize = 4;

const CHROME_WEB_STORE: &str = "https://chromewebstore.google.com/category/extensions";
const MANAGE_EXTENSIONS: &str = "chrome://extensions";

/// How wide the sidebar's window must be while the panel is open.
pub fn reach() -> i32 {
    (LEFT + WIDTH) as i32 + SHADOW_ROOM
}

/// A tile's width in the panel's four columns.
fn tile_width() -> f32 {
    (WIDTH - 2. * PADDING - GAP * (COLUMNS as f32 - 1.)) / COLUMNS as f32
}

/// Chrome's settings page for the site of `url`, or for every site when it
/// has none (a new tab, a browser page).
pub fn site_settings_url(url: &str) -> String {
    let origin = url
        .split_once("://")
        .filter(|(scheme, _)| matches!(*scheme, "http" | "https"))
        .map(|(scheme, rest)| {
            let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
            format!("{scheme}://{host}")
        });
    match origin {
        Some(origin) => format!("chrome://settings/content/siteDetails?site={origin}"),
        None => "chrome://settings/content".into(),
    }
}

impl Shell {
    pub(super) fn toggle_site_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.site_panel_open {
            self.close_site_panel(cx);
            return;
        }
        self.close_menu(cx);
        self.close_peek(false, cx);
        self.close_command_bar(false, cx);
        self.close_space_editor(cx);
        self.site_panel_open = true;
        log("ui: site panel opened");
        self.refresh_extensions(cx);
        crate::activate(window);
        window.focus(&self.site_panel_focus);
        // The window widens over the page for the panel.
        self.apply_layout(cx);
        cx.notify();
    }

    pub(super) fn close_site_panel(&mut self, cx: &mut Context<Self>) {
        if !self.site_panel_open {
            return;
        }
        self.site_panel_open = false;
        log("ui: site panel closed");
        self.apply_layout(cx);
        if self.sidebar_out {
            self.hide_sidebar_soon(cx);
        }
        cx.notify();
    }

    fn open_from_panel(&mut self, url: &str, cx: &mut Context<Self>) {
        self.close_site_panel(cx);
        self.open_tab(url, cx);
    }

    /// A tile's click: what the extension's button does in Chrome, with the
    /// popup hanging from the tile.
    fn run_from_panel(&mut self, id: &str, window: &Window, cx: &mut Context<Self>) {
        let origin_x = self.sidebar_origin_x(window);
        let anchor = self
            .extension_tiles
            .borrow()
            .get(id)
            .map(|bounds| super::bounds_to_rect(*bounds, origin_x));
        // Closed first: the popup takes the keyboard.
        self.close_site_panel(cx);
        if let Some(anchor) = anchor {
            self.run_extension(id, anchor, cx);
        }
    }

    /// The right click on an extension's tile.
    fn extension_menu(&self, id: &str) -> Vec<Entry> {
        let pinned = self
            .extensions
            .iter()
            .any(|row| row.info.id == id && row.info.pinned);
        vec![
            Entry::item(
                Some(icons::PIN),
                if pinned {
                    "Unpin from the address"
                } else {
                    "Pin to the address"
                },
                Action::PinExtension(id.to_string(), !pinned),
            ),
            Entry::item(
                Some(icons::EXTENSION),
                "Manage extension",
                Action::ManageExtension(id.to_string()),
            ),
        ]
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    pub(super) fn render_site_panel(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let row = self.active_row();
        let url = row.map(|row| row.url.clone()).unwrap_or_default();
        let tab = self.active;
        let width = tile_width();

        let action = |id: &'static str, icon: &'static str| {
            div()
                .id(id)
                .w(px(width))
                .h(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(9.))
                .bg(theme.fill)
                .hover(|style| style.bg(theme.line))
                .child(svg().path(icon).size(px(17.)).text_color(theme.ink))
        };
        let copy_url = url.clone();
        let actions = div()
            .flex()
            .gap(px(GAP))
            .child(action("panel-copy", icons::LINK).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.close_site_panel(cx);
                    this.run_menu_action(Action::CopyLink(copy_url.clone()), window, cx);
                },
            )))
            .child(action("panel-pin", icons::PIN).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.close_site_panel(cx);
                    if let Some(tab) = tab {
                        this.run_menu_action(Action::PinTab(tab), window, cx);
                    }
                },
            )))
            .child(action("panel-favorite", icons::STAR).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.close_site_panel(cx);
                    if let Some(tab) = tab {
                        this.run_menu_action(Action::FavoriteTab(tab), window, cx);
                    }
                },
            )))
            .child(action("panel-find", icons::SEARCH).on_click(cx.listener(
                |this, _, window, cx| {
                    this.close_site_panel(cx);
                    this.run_shortcut(super::Shortcut::Find, window, cx);
                },
            )));

        let tiles: Vec<AnyElement> = self
            .extensions
            .iter()
            .map(|row| {
                let id = row.info.id.clone();
                let run_id = id.clone();
                let menu_id = id.clone();
                let measured = id.clone();
                let bounds = self.extension_tiles.clone();
                let badge = row.info.badge.clone();
                let badge_color = super::parse_hex_color(&row.info.badge_color).unwrap_or(0x5f6368);
                div()
                    .id(SharedString::from(format!("panel-extension-{id}")))
                    .relative()
                    .w(px(width))
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(9.))
                    .bg(theme.fill)
                    .hover(|style| style.bg(theme.line))
                    .when(row.info.pinned, |tile| {
                        tile.border_1().border_color(theme.accent_fill)
                    })
                    .when(!row.info.enabled, |tile| tile.opacity(0.45))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run_from_panel(&run_id, window, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            let entries = this.extension_menu(&menu_id);
                            this.open_menu(entries, event, window, cx);
                        }),
                    )
                    .child(
                        canvas(
                            move |tile, _, _| {
                                bounds.borrow_mut().insert(measured, tile);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(crate::favicons::render(
                        row.icon.as_ref(),
                        crate::favicons::Ground::of(&theme),
                        16.,
                    ))
                    .when(!badge.is_empty(), |tile| {
                        tile.child(
                            div()
                                .absolute()
                                .right(px(6.))
                                .top(px(4.))
                                .h(px(13.))
                                .min_w(px(13.))
                                .px(px(3.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(7.))
                                .bg(gpui::rgb(badge_color))
                                .text_size(px(9.))
                                .line_height(px(11.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(gpui::white())
                                .child(badge),
                        )
                    })
                    .into_any_element()
            })
            .chain(std::iter::once(
                div()
                    .id("panel-get-extensions")
                    .w(px(width))
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(9.))
                    .bg(theme.fill)
                    .hover(|style| style.bg(theme.line))
                    .on_click(
                        cx.listener(|this, _, _, cx| this.open_from_panel(CHROME_WEB_STORE, cx)),
                    )
                    .child(
                        svg()
                            .path(icons::PLUS)
                            .size(px(17.))
                            .text_color(theme.ink_2),
                    )
                    .into_any_element(),
            ))
            .collect();

        let heading = |label: &'static str| {
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.ink)
                .child(label)
        };
        let settings_url = site_settings_url(&url);
        let (lock, connection) = match connection_for(&url) {
            Connection::Secure => (icons::LOCK, "Secure"),
            Connection::NotSecure => (icons::SITE, "Not secure"),
            Connection::Local => (icons::SITE, "Browser page"),
        };
        let more_url = settings_url.clone();
        let autoplay = self.engine.site_autoplay(self.engine_window, &url).ok();

        // The page's tools, Chrome's own commands: zoom, then print,
        // DevTools, the source and the task manager.
        let zoom = row.map_or(100, |row| row.zoom_percent);
        let zoom_button = |id: &'static str, icon: &'static str, command: TabCommand| {
            div()
                .id(id)
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .hover(|style| style.bg(theme.line))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.run_tab_command(command);
                    cx.notify();
                }))
                .child(svg().path(icon).size(px(14.)).text_color(theme.ink_2))
        };
        let page_heading = div()
            .pt(px(6.))
            .flex()
            .items_center()
            .child(div().flex_1().child(heading("Page")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .rounded(px(8.))
                    .bg(theme.fill)
                    .child(zoom_button(
                        "panel-zoom-out",
                        icons::MINUS,
                        TabCommand::ZoomOut,
                    ))
                    .child(
                        div()
                            .id("panel-zoom-reset")
                            .min_w(px(44.))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(7.))
                            .text_size(px(12.))
                            .text_color(if zoom == 100 { theme.ink_3 } else { theme.ink })
                            .hover(|style| style.bg(theme.line))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.run_tab_command(TabCommand::ZoomReset);
                                cx.notify();
                            }))
                            .child(SharedString::from(format!("{zoom}%"))),
                    )
                    .child(zoom_button(
                        "panel-zoom-in",
                        icons::PLUS,
                        TabCommand::ZoomIn,
                    )),
            );
        let tool =
            |id: &'static str, icon: &'static str, label: &'static str, command: TabCommand| {
                div()
                    .id(id)
                    .w(px(width))
                    .h(px(52.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(3.))
                    .rounded(px(9.))
                    .bg(theme.fill)
                    .hover(|style| style.bg(theme.line))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.close_site_panel(cx);
                        this.run_tab_command(command);
                    }))
                    .child(svg().path(icon).size(px(16.)).text_color(theme.ink))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.ink_2)
                            .child(label),
                    )
            };
        let tools = div()
            .flex()
            .gap(px(GAP))
            .child(tool(
                "panel-print",
                icons::PRINT,
                "Print",
                TabCommand::Print,
            ))
            .child(tool(
                "panel-devtools",
                icons::CODE,
                "DevTools",
                TabCommand::DevTools,
            ))
            .child(tool(
                "panel-source",
                icons::FILE,
                "Source",
                TabCommand::ViewSource,
            ))
            .child(tool(
                "panel-task-manager",
                icons::ACTIVITY,
                "Tasks",
                TabCommand::TaskManager,
            ));

        let contents = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .p(px(PADDING))
            .child(actions)
            .child(page_heading)
            .child(tools)
            .child(
                div()
                    .pt(px(6.))
                    .flex()
                    .items_center()
                    .child(div().flex_1().child(heading("Extensions")))
                    .child(
                        div()
                            .id("panel-manage")
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(6.))
                            .text_size(px(12.))
                            .text_color(theme.ink_3)
                            .hover(|style| style.bg(theme.fill).text_color(theme.ink_2))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_from_panel(MANAGE_EXTENSIONS, cx)
                            }))
                            .child("Manage"),
                    ),
            )
            .child(div().flex().flex_wrap().gap(px(GAP)).children(tiles))
            .child(div().pt(px(6.)).child(heading("Site")))
            .when_some(autoplay, |contents, allowed| {
                contents.child(
                    div()
                        .id("panel-site-autoplay")
                        .h(px(40.))
                        .px(px(8.))
                        .mx(px(-4.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .rounded(px(9.))
                        .hover(|style| style.bg(theme.fill_hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            match this
                                .engine
                                .set_site_autoplay(this.engine_window, &url, !allowed)
                            {
                                Ok(()) => log(if allowed {
                                    "ui: site autoplay exception removed"
                                } else {
                                    "ui: site autoplay allowed"
                                }),
                                Err(error) => log(&format!("ui: site autoplay: {error}")),
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child("Allow autoplay on this site")
                                .child(
                                    div()
                                        .caption()
                                        .text_color(theme.ink_3)
                                        .child("Applies on the next page load"),
                                ),
                        )
                        .child(
                            div()
                                .caption()
                                .text_color(if allowed {
                                    theme.accent_ink
                                } else {
                                    theme.ink_3
                                })
                                .child(if allowed { "On" } else { "Off" }),
                        ),
                )
            })
            .child(
                div()
                    .id("panel-site-settings")
                    .h(px(40.))
                    .px(px(8.))
                    .mx(px(-4.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(9.))
                    .hover(|style| style.bg(theme.fill_hover))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.open_from_panel(&settings_url, cx)),
                    )
                    .child(
                        div()
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(theme.fill)
                            .child(svg().path(icons::SITE).size(px(15.)).text_color(theme.ink)),
                    )
                    .child(
                        div().flex().flex_col().child("Site settings").child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.ink_3)
                                .child("Permissions, cookies and data"),
                        ),
                    ),
            )
            .child(
                div()
                    .pt(px(4.))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .h(px(30.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .rounded(px(8.))
                            .bg(theme.fill)
                            .text_size(px(12.5))
                            .child(svg().path(lock).size(px(14.)).text_color(theme.ink_2))
                            .child(connection),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("panel-more")
                            .size(px(30.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .bg(theme.fill)
                            .hover(|style| style.bg(theme.line))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_from_panel(&more_url, cx)
                            }))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.ink_2)
                                    .child("···"),
                            ),
                    ),
            );
        let height = f32::from(window.viewport_size().height);
        let panel = div()
            .id("site-panel")
            .key_context(MENU_CONTEXT)
            .track_focus(&self.site_panel_focus)
            .on_action(cx.listener(|this, _: &DismissMenu, _, cx| this.close_site_panel(cx)))
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                // The tile menu and the button have their own click handlers.
                let toggle = event.button == MouseButton::Left
                    && this.site_button.get().contains(&event.position);
                if this.menu.is_none() && !toggle {
                    this.close_site_panel(cx);
                }
            }))
            .w(px(WIDTH))
            .max_h(px((height - TOP - 8.).max(0.)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .occlude()
            .rounded(px(13.))
            .when(self.sidebar_overlay, |panel| {
                panel
                    .relative()
                    .child(crate::overlay::body("site-panel", 13., 0.))
            })
            .bg(theme.menu)
            .border_1()
            .border_color(theme.glass_edge)
            .shadow(theme.glass_shadow.clone())
            .font_family(crate::theme::FONT)
            .text_size(px(13.))
            .text_color(theme.ink)
            .child(contents)
            .with_animation("site-panel-in", motion::pop_in(), |panel, t| {
                let t = motion::pop(t);
                panel
                    .opacity(t.clamp(0., 1.))
                    .relative()
                    .top(px(motion::mix(-6., 0., t)))
            });
        // Under the address, over the page's edge: from the right when the
        // sidebar is on the right.
        let right = self.layout.sidebar_right;
        let width: f32 = window.viewport_size().width.into();
        let place = if right {
            anchored()
                .anchor(gpui::Corner::TopRight)
                .position(point(px(width - LEFT), px(TOP)))
        } else {
            anchored().position(point(px(LEFT), px(TOP)))
        };
        deferred(place.child(panel))
            .with_priority(1)
            .into_any_element()
    }
}

/// Where each extension's tile is, for its popup to hang from.
pub type TileBounds =
    std::rc::Rc<std::cell::RefCell<std::collections::HashMap<String, Bounds<Pixels>>>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_settings_open_for_the_pages_origin() {
        assert_eq!(
            site_settings_url("https://www.youtube.com/watch?v=1"),
            "chrome://settings/content/siteDetails?site=https://www.youtube.com"
        );
        assert_eq!(
            site_settings_url("http://127.0.0.1:9344/files"),
            "chrome://settings/content/siteDetails?site=http://127.0.0.1:9344"
        );
        assert_eq!(
            site_settings_url("chrome://newtab/"),
            "chrome://settings/content"
        );
        assert_eq!(site_settings_url(""), "chrome://settings/content");
    }

    #[test]
    fn four_tiles_fill_a_row_and_the_window_reaches_past_the_panel() {
        assert_eq!(tile_width() * 4. + GAP * 3. + 2. * PADDING, WIDTH);
        assert!(reach() > 236 + 40);
    }
}
