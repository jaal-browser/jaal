//! The page jaal shows where a tab's page crashed, in place of Chrome's sad
//! tab. Chrome draws nothing there in jaal's window (Webium's guards leave
//! out its SadTabHelper), so without this a crashed tab is a blank card.
//!
//! Like the Library it is an opaque window the engine keeps exactly over
//! the page. It shows while the active tab's page is gone and goes when the
//! user reloads it or switches to a tab that is fine.

use crate::icons;
use crate::log;
use crate::shell::Shell;
use crate::theme::{FONT, PAGE_RADIUS, Theme, oklch};
use gpui::{
    App, Bounds, Context, FocusHandle, FontWeight, SharedString, WeakEntity, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, point,
    prelude::*, px, size, svg,
};
use jaal_engine::{Crash, Engine, NativeView, Placement, Tab, ViewOptions};

/// What the page says, by why the page is gone.
pub fn words_for(crash: Crash) -> (&'static str, &'static str) {
    match crash {
        Crash::OutOfMemory => (
            "This page ran out of memory",
            "Close other tabs or apps, then reload it.",
        ),
        Crash::Killed => (
            "This page was stopped",
            "Something ended its process, such as the task manager. Reload it to bring it back.",
        ),
        Crash::Crashed | Crash::None => (
            "This page crashed",
            "The rest of jaal is fine. Reload it to try again.",
        ),
    }
}

pub struct CrashView {
    shell: WeakEntity<Shell>,
    /// The page's dead renderer takes no keys, so the crash page has the
    /// keyboard: Ctrl+R and F5 reload from here.
    focus_handle: FocusHandle,
    pub view: NativeView,
    tab: Tab,
    crash: Crash,
    host: String,
    theme: Theme,
}

impl CrashView {
    /// Opens the page over `placement`, the page's own, for `tab`.
    /// `window_active`: jaal's window is the one in front, so the crash page
    /// may take the keyboard from the page. Otherwise it only takes GPUI's
    /// focus, and never brings jaal to the front.
    #[expect(clippy::too_many_arguments, reason = "predates the slop gates")]
    pub fn open(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        tab: Tab,
        crash: Crash,
        host: String,
        theme: Theme,
        placement: Placement,
        window_active: bool,
        cx: &mut App,
    ) -> Option<(WindowHandle<CrashView>, NativeView)> {
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(0.), px(0.)),
                        size(px(800.), px(600.)),
                    ))),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: None,
                        appears_transparent: false,
                        traffic_light_position: None,
                    }),
                    focus: false,
                    show: false,
                    kind: WindowKind::PopUp,
                    is_movable: false,
                    is_resizable: false,
                    is_minimizable: false,
                    window_background: WindowBackgroundAppearance::Opaque,
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        CrashView::new(shell, tab, crash, host, theme, window_active, window, cx)
                    })
                },
            )
            .map_err(|error| log(&format!("ui: crash page window: {error}")))
            .ok()?;
        let view = window.update(cx, |page, _, _| page.view).ok()?;
        engine
            .attach_view(engine_window, view, ViewOptions::opaque(placement))
            .ok()?;
        Some((window, view))
    }

    #[expect(clippy::too_many_arguments, reason = "predates the slop gates")]
    pub(crate) fn new(
        shell: WeakEntity<Shell>,
        tab: Tab,
        crash: Crash,
        host: String,
        theme: Theme,
        window_active: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle);
        if window_active {
            crate::activate(window);
        }
        Self {
            shell,
            focus_handle,
            view: crate::native_view(window),
            tab,
            crash,
            host,
            theme,
        }
    }

    /// Shows another crashed tab, or the same one crashed for another
    /// reason.
    pub fn show(&mut self, tab: Tab, crash: Crash, host: String, cx: &mut Context<Self>) {
        self.tab = tab;
        self.crash = crash;
        self.host = host;
        cx.notify();
    }
}

impl Render for CrashView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let page_bg = if theme.dark {
            oklch(0.17, 0.006, theme.hue, 1.)
        } else {
            oklch(1., 0., 0., 1.)
        };
        let (title, detail) = words_for(self.crash);
        let tab = self.tab;
        let reload = move |this: &mut Self, cx: &mut Context<Self>| {
            log("ui: crash page reload");
            let _ = this
                .shell
                .update(cx, |shell, cx| shell.reload_crashed(tab, cx));
        };
        div()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(move |this, _: &crate::shell::Reload, _, cx| reload(this, cx)))
            .on_action(
                cx.listener(move |this, _: &crate::shell::ReloadHard, _, cx| reload(this, cx)),
            )
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .rounded(px(PAGE_RADIUS))
            .relative()
            .child(crate::overlay::body("crash", PAGE_RADIUS, 0.))
            .bg(page_bg)
            .font_family(FONT)
            .text_size(px(13.5))
            .line_height(px(19.))
            .text_color(theme.ink)
            .child(
                svg()
                    .path(icons::CRASH)
                    .size(px(44.))
                    .text_color(theme.ink_3),
            )
            .child(
                div()
                    .pt(px(6.))
                    .text_size(px(20.))
                    .line_height(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when(!self.host.is_empty(), |page| {
                page.child(
                    div()
                        .text_color(theme.ink_2)
                        .child(SharedString::from(self.host.clone())),
                )
            })
            .child(
                div()
                    .max_w(px(380.))
                    .text_center()
                    .text_color(theme.ink_3)
                    .child(detail),
            )
            .child(
                div()
                    .id("crash-reload")
                    .mt(px(10.))
                    .h(px(34.))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(9.))
                    .bg(theme.accent)
                    .text_color(theme.on_accent)
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .hover(|style| style.opacity(0.9))
                    .on_click(cx.listener(move |this, _, _, cx| reload(this, cx)))
                    .child(
                        svg()
                            .path(icons::RELOAD)
                            .size(px(15.))
                            .text_color(theme.on_accent),
                    )
                    .child("Reload"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.ink_4)
                    .child(crate::shortcut_label("Ctrl+R")),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_crash_says_what_happened() {
        assert_eq!(words_for(Crash::Crashed).0, "This page crashed");
        assert_eq!(words_for(Crash::Killed).0, "This page was stopped");
        assert_eq!(
            words_for(Crash::OutOfMemory).0,
            "This page ran out of memory"
        );
    }
}
