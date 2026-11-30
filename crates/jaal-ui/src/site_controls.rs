//! Site controls: the popover from the icon at the left of the address
//! (docs/design/jaal.html, the "site" view). It says how the page is
//! connected and lists the extensions that can act on it: a click on one
//! opens its popup, as its button does in Chrome, and its pin puts its
//! button in the address. The design's permissions section waits for the
//! engine's site settings.
//!
//! Like the command bar, it is its own child window over the page, on glass
//! the engine blurs.

use crate::command_bar::{child_window_options, glass_shadow};
use crate::icons;
use crate::log;
use crate::shell::{ExtensionRow, Shell, favicon, split_url};
use crate::theme::{self, Theme};
use gpui::{
    App, Bounds, Context, FocusHandle, Focusable, FontWeight, KeyBinding, Pixels, SharedString,
    Subscription, WeakEntity, Window, WindowHandle, actions, canvas, div, prelude::*, px, svg,
};
use jaal_engine::{Engine, NativeView, Placement, Rect, ViewOptions};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The popover's width, as in the design.
pub const WIDTH: i32 = 300;
// The design's pop shadow drops 14 DIPs and blurs 34; this much room keeps
// it from being cut at the window's edge.
const MARGIN: i32 = 56;
const RADIUS: f32 = 14.;
/// "Menus and popovers use the command bar's glass, one size down."
const BLUR: f32 = 20.;

const PADDING: i32 = 12;
const HEAD_HEIGHT: i32 = 18;
const TITLE_HEIGHT: i32 = 26;
const LABEL_HEIGHT: i32 = 32;
const ROW_HEIGHT: i32 = 42;
const FOOTER_HEIGHT: i32 = 44;
/// More extensions than this scroll.
const MAX_ROWS: usize = 7;

const CHROME_WEB_STORE: &str = "https://chromewebstore.google.com/category/extensions";
const MANAGE_EXTENSIONS: &str = "chrome://extensions";

actions!(site_controls, [Dismiss]);

const CONTEXT: &str = "SiteControls";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Dismiss, Some(CONTEXT))]);
}

/// How the page reached the browser, for the popover's first line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Secure,
    NotSecure,
    /// The browser's own pages, local files, blank pages: nothing crossed a
    /// network.
    Local,
}

pub fn connection_for(url: &str) -> Connection {
    let scheme = url
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    match scheme.as_deref() {
        Some("https" | "wss") => Connection::Secure,
        Some("http" | "ws" | "ftp") => Connection::NotSecure,
        _ => Connection::Local,
    }
}

/// The line under an extension's name.
pub fn extension_note(info: &jaal_engine::Extension) -> String {
    // Extensions often put their state in the title, such as an ad blocker's
    // count. A title that only repeats the name says nothing.
    if !info.title.trim().is_empty() && info.title != info.name {
        return info.title.clone();
    }
    if info.enabled {
        "Click to open".into()
    } else {
        "Not available on this page".into()
    }
}

/// The popover's box, without its shadow's room.
pub fn box_height(rows: usize) -> i32 {
    let rows = rows.clamp(1, MAX_ROWS) as i32;
    2 * PADDING + HEAD_HEIGHT + TITLE_HEIGHT + LABEL_HEIGHT + rows * ROW_HEIGHT + FOOTER_HEIGHT
}

pub struct SiteControls {
    shell: WeakEntity<Shell>,
    view: NativeView,
    /// Where this window's top-left corner is in the browser window's client
    /// area, in DIPs: a row's bounds plus this are where its popup anchors.
    origin: (i32, i32),
    url: String,
    rows: Vec<ExtensionRow>,
    row_bounds: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    theme: Theme,
    focus_handle: FocusHandle,
    /// Whether this window has had keyboard focus yet. It opens without it.
    was_active: bool,
    _subscriptions: Vec<Subscription>,
}

impl SiteControls {
    /// Opens the popover below `button`, the site icon's bounds in client
    /// DIPs, and gives it keyboard focus.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        button: Bounds<Pixels>,
        url: String,
        rows: Vec<ExtensionRow>,
        theme: Theme,
        cx: &mut App,
    ) -> Option<(WindowHandle<SiteControls>, NativeView)> {
        // The box lines up with the address field: the site button sits 6
        // DIPs in from the field's edge and 5 above its bottom, and the design
        // hangs the popover 6 DIPs below the field.
        let box_left = f32::from(button.origin.x) as i32 - 6;
        let box_top = f32::from(button.origin.y + button.size.height) as i32 + 5 + 6;
        let origin = (box_left - MARGIN, box_top - MARGIN);
        let height = box_height(rows.len());
        let options = ViewOptions {
            placement: Placement {
                left: Some(origin.0),
                top: Some(origin.1),
                width: Some(WIDTH + 2 * MARGIN),
                height: Some(height + 2 * MARGIN),
                ..Placement::default()
            },
            visible: true,
            backdrop_blur: BLUR,
            backdrop_inset: MARGIN,
            backdrop_corner_radius: RADIUS,
        };
        let popover = cx
            .open_window(
                child_window_options(WIDTH + 2 * MARGIN, height + 2 * MARGIN),
                |window, cx| {
                    cx.new(|cx| {
                        let focus_handle = cx.focus_handle();
                        window.focus(&focus_handle);
                        let subscriptions = vec![
                            // A click anywhere else takes keyboard focus away,
                            // which closes the popover, as it does a menu.
                            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                                if this.was_active && !window.is_window_active() {
                                    this.close(false, cx);
                                }
                                this.was_active = window.is_window_active();
                            }),
                        ];
                        SiteControls {
                            shell,
                            view: crate::native_view(window),
                            origin,
                            url,
                            rows,
                            row_bounds: Rc::default(),
                            theme,
                            focus_handle,
                            was_active: false,
                            _subscriptions: subscriptions,
                        }
                    })
                },
            )
            .map_err(|error| log(&format!("ui: site controls window: {error}")))
            .ok()?;
        let view = popover
            .update(cx, |popover, window, _| {
                window.activate_window();
                popover.view
            })
            .ok()?;
        engine.attach_view(engine_window, view, options).ok()?;
        Some((popover, view))
    }

    /// New extension state while the popover is open: a pin changed, or a
    /// badge did.
    pub fn set_rows(&mut self, rows: Vec<ExtensionRow>, cx: &mut Context<Self>) {
        self.rows = rows;
        cx.notify();
    }

    fn close(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.close_site_controls(refocus_page, cx));
    }

    /// A click on an extension's row: what a click on its button does.
    fn run(&mut self, id: String, cx: &mut Context<Self>) {
        let anchor = self.row_bounds.borrow().get(&id).map(|bounds| Rect {
            x: self.origin.0 + f32::from(bounds.origin.x) as i32,
            y: self.origin.1 + f32::from(bounds.origin.y) as i32,
            width: f32::from(bounds.size.width) as i32,
            height: f32::from(bounds.size.height) as i32,
        });
        let _ = self.shell.update(cx, |shell, cx| {
            // Closed first: the popup takes focus, and this window losing it
            // would close it anyway, from inside the popup's show.
            shell.close_site_controls(false, cx);
            if let Some(anchor) = anchor {
                shell.run_extension(&id, anchor, cx);
            }
        });
    }

    fn toggle_pin(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(pinned) = self
            .rows
            .iter()
            .find(|row| row.info.id == id)
            .map(|row| row.info.pinned)
        else {
            return;
        };
        let id = id.to_string();
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.set_extension_pinned(&id, !pinned, cx));
    }

    fn open_page(&mut self, url: &'static str, cx: &mut Context<Self>) {
        let _ = self.shell.update(cx, |shell, cx| {
            shell.close_site_controls(false, cx);
            shell.open_tab(url, cx);
        });
    }

    fn render_row(&self, row: &ExtensionRow, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let id = row.info.id.clone();
        let pinned = row.info.pinned;
        let bounds = self.row_bounds.clone();
        let measured = id.clone();
        let run_id = id.clone();
        let pin_id = id.clone();
        div()
            .id(SharedString::from(format!("extension-{id}")))
            .relative()
            .h(px(ROW_HEIGHT as f32))
            .flex_none()
            .mx(px(-6.))
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .hover(|style| style.bg(theme.fill_hover))
            .on_click(cx.listener(move |this, _, _, cx| this.run(run_id.clone(), cx)))
            // The row's bounds, for the popup to drop down from.
            .child(
                canvas(
                    move |row_bounds, _, _| {
                        bounds.borrow_mut().insert(measured, row_bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(favicon(&row.info.name, row.icon.as_ref(), theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_color(if row.info.enabled {
                                theme.ink
                            } else {
                                theme.ink_3
                            })
                            .child(row.info.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.5))
                            .line_height(px(15.))
                            .text_color(theme.ink_2)
                            .child(extension_note(&row.info)),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("pin-{id}")))
                    .size(px(26.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .when(pinned, |pin| pin.bg(theme.accent_fill))
                    .hover(|style| style.bg(theme.line))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // The row's own click would open the popup.
                        cx.stop_propagation();
                        this.toggle_pin(&pin_id, cx);
                    }))
                    .child(svg().path(icons::PIN).size(px(14.)).text_color(if pinned {
                        theme.accent
                    } else {
                        theme.ink_3
                    })),
            )
    }
}

impl Focusable for SiteControls {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SiteControls {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let (host, _) = split_url(&self.url);
        let (lock, connection) = match connection_for(&self.url) {
            Connection::Secure => (icons::LOCK, "Connection is secure"),
            Connection::NotSecure => (icons::SITE, "Connection is not secure"),
            Connection::Local => (icons::SITE, "Nothing crosses the network"),
        };
        let rows: Vec<_> = self
            .rows
            .iter()
            .map(|row| self.render_row(row, cx).into_any_element())
            .collect();
        let height = box_height(self.rows.len()) as f32;
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .h(px(30.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .when(primary, |b| b.bg(theme.fill).hover(|s| s.bg(theme.line)))
                .when(!primary, |b| {
                    b.text_color(theme.ink_2).hover(|s| s.bg(theme.fill_hover))
                })
                .child(label)
        };

        div()
            .size_full()
            .relative()
            // Room for the shadow. A click here is a click outside the box.
            .p(px(MARGIN as f32))
            .children(glass_shadow(
                MARGIN as f32,
                WIDTH as f32,
                height,
                RADIUS,
                theme.glass_shadow.clone(),
            ))
            .font_family(theme::FONT)
            .text_size(px(13.))
            .line_height(px(17.))
            .text_color(theme.ink)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close(true, cx)),
            )
            .child(
                div()
                    .key_context(CONTEXT)
                    .track_focus(&self.focus_handle)
                    .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.close(true, cx)))
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .size_full()
                    .flex()
                    .flex_col()
                    .p(px(PADDING as f32))
                    .rounded(px(RADIUS))
                    .bg(theme.glass)
                    .border_1()
                    .border_color(theme.glass_edge)
                    .child(
                        div()
                            .h(px(HEAD_HEIGHT as f32))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .text_size(px(12.))
                            .text_color(theme.ink_2)
                            .child(svg().path(lock).size(px(14.)).text_color(theme.ink_2))
                            .child(connection),
                    )
                    .child(
                        div()
                            .h(px(TITLE_HEIGHT as f32))
                            .flex_none()
                            .flex()
                            .items_center()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if host.is_empty() {
                                "New tab".to_string()
                            } else {
                                host
                            }),
                    )
                    .child(
                        div()
                            .h(px(LABEL_HEIGHT as f32))
                            .flex_none()
                            .pt(px(12.))
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.ink_2)
                            .child("Extensions on this page"),
                    )
                    .child(if rows.is_empty() {
                        div()
                            .h(px(ROW_HEIGHT as f32))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .text_color(theme.ink_2)
                            .child(
                                svg()
                                    .path(icons::EXTENSION)
                                    .size(px(16.))
                                    .text_color(theme.ink_3),
                            )
                            .child("No extensions yet")
                            .into_any_element()
                    } else {
                        div()
                            .id("extensions")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .children(rows)
                            .into_any_element()
                    })
                    .child(
                        div()
                            .h(px(FOOTER_HEIGHT as f32))
                            .flex_none()
                            .pt(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(button("manage", "Manage extensions", false).on_click(
                                cx.listener(|this, _, _, cx| this.open_page(MANAGE_EXTENSIONS, cx)),
                            ))
                            .child(div().flex_1())
                            .child(button("store", "Get extensions", true).on_click(
                                cx.listener(|this, _, _, cx| this.open_page(CHROME_WEB_STORE, cx)),
                            )),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extension(title: &str, enabled: bool) -> jaal_engine::Extension {
        jaal_engine::Extension {
            id: "cjpalhdlnbpafiamejdnhcphjbkeiagm".into(),
            name: "uBlock Origin".into(),
            title: title.into(),
            badge: String::new(),
            badge_color: "#000000".into(),
            pinned: false,
            enabled,
            icon: None,
        }
    }

    #[test]
    fn the_connection_comes_from_the_scheme() {
        assert_eq!(connection_for("https://example.com/"), Connection::Secure);
        assert_eq!(connection_for("HTTPS://example.com/"), Connection::Secure);
        assert_eq!(
            connection_for("http://neverssl.com/"),
            Connection::NotSecure
        );
        assert_eq!(connection_for("chrome://extensions/"), Connection::Local);
        assert_eq!(connection_for("file:///C:/notes.html"), Connection::Local);
        assert_eq!(connection_for(""), Connection::Local);
    }

    #[test]
    fn an_extension_says_its_title_or_whether_it_works_here() {
        assert_eq!(
            extension_note(&extension("uBlock Origin: 12 blocked", true)),
            "uBlock Origin: 12 blocked"
        );
        assert_eq!(
            extension_note(&extension("uBlock Origin", true)),
            "Click to open"
        );
        assert_eq!(
            extension_note(&extension("", false)),
            "Not available on this page"
        );
    }

    #[test]
    fn the_box_grows_with_its_rows_and_scrolls_past_seven() {
        assert_eq!(box_height(0), box_height(1));
        assert_eq!(box_height(2) - box_height(1), ROW_HEIGHT);
        assert_eq!(box_height(20), box_height(MAX_ROWS));
    }
}
