//! "Downloads are still running": what jaal asks when closing its window or
//! quitting would cancel them, in place of Chrome's dialog. Chrome waits
//! for the answer (Engine::confirm_close).
//!
//! A glass card centered over the page, like the command bar: a see-through
//! child window, with the engine blurring the page under it. It offers what
//! Chrome does, cancel the downloads or keep them, and one thing Chrome
//! doesn't: wait for them and quit when they are done.

use crate::command_bar::{child_window_options, glass_shadow};
use crate::log;
use crate::shell::Shell;
use crate::theme::{self, Theme};
#[cfg(any(target_os = "windows", feature = "mock"))]
use gpui::KeyBinding;
use gpui::{
    App, Context, FocusHandle, Focusable, FontWeight, SharedString, WeakEntity, Window,
    WindowHandle, actions, div, prelude::*, px,
};
use jaal_engine::{Engine, NativeView, Placement, ViewOptions};

const WIDTH: i32 = 380;
const HEIGHT: i32 = 132;
/// Room around the card for its shadow.
const MARGIN: i32 = 32;
const RADIUS: f32 = 14.;
const BLUR: f32 = 28.;

actions!(close_prompt, [KeepDownloading]);

const CONTEXT: &str = "ClosePrompt";

#[cfg(any(target_os = "windows", feature = "mock"))]
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", KeepDownloading, Some(CONTEXT))]);
}

/// What the user picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Cancel the downloads and close (or quit) now.
    CloseNow,
    /// Keep the window and its downloads.
    KeepDownloading,
    /// Keep the downloads, and quit when the last one is done.
    QuitWhenDone,
}

/// The card's words for `downloads` running downloads.
pub fn words_for(downloads: u32) -> (String, String) {
    if downloads == 1 {
        (
            "A download is still running".into(),
            "Quitting now cancels it.".into(),
        )
    } else {
        (
            format!("{downloads} downloads are still running"),
            "Quitting now cancels them.".into(),
        )
    }
}

/// Centered over the page, a third of the way down: `page_left` and
/// `page_right` are the page's edges from the window's.
pub(crate) fn view_options(page_left: i32, page_right: i32) -> ViewOptions {
    ViewOptions {
        placement: Placement {
            left: Some(page_left),
            right: Some(page_right),
            width: Some(WIDTH + 2 * MARGIN),
            top: Some(140 - MARGIN),
            height: Some(HEIGHT + 2 * MARGIN),
            bottom: None,
        },
        visible: true,
        backdrop_blur: BLUR,
        backdrop_inset: MARGIN,
        backdrop_corner_radius: RADIUS,
    }
}

pub struct ClosePrompt {
    shell: WeakEntity<Shell>,
    pub view: NativeView,
    downloads: u32,
    theme: Theme,
    focus_handle: FocusHandle,
}

impl ClosePrompt {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        downloads: u32,
        theme: Theme,
        page_left: i32,
        page_right: i32,
        cx: &mut App,
    ) -> Option<(WindowHandle<ClosePrompt>, NativeView)> {
        let prompt = cx
            .open_window(
                child_window_options(WIDTH + 2 * MARGIN, HEIGHT + 2 * MARGIN),
                |window, cx| cx.new(|cx| ClosePrompt::new(shell, downloads, theme, window, cx)),
            )
            .map_err(|error| log(&format!("ui: close prompt window: {error}")))
            .ok()?;
        let view = prompt
            .update(cx, |prompt, window, _| {
                crate::activate(window);
                prompt.view
            })
            .ok()?;
        engine
            .attach_view(engine_window, view, view_options(page_left, page_right))
            .ok()?;
        Some((prompt, view))
    }

    pub(crate) fn new(
        shell: WeakEntity<Shell>,
        downloads: u32,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle);
        Self {
            shell,
            view: crate::native_view(window),
            downloads,
            theme,
            focus_handle,
        }
    }

    fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        log(&format!("ui: close prompt {answer:?}"));
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.answer_close_prompt(answer, cx));
    }
}

impl Focusable for ClosePrompt {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ClosePrompt {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let (title, detail) = words_for(self.downloads);
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .h(px(32.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .cursor_pointer()
                .font_weight(FontWeight::MEDIUM)
                .map(|button| {
                    if primary {
                        button
                            .bg(theme.accent)
                            .text_color(theme.on_accent)
                            .hover(|style| style.opacity(0.9))
                    } else {
                        button
                            .bg(theme.fill)
                            .hover(|style| style.bg(theme.fill_hover))
                    }
                })
                .child(label)
        };
        div()
            .size_full()
            .relative()
            .p(px(MARGIN as f32))
            .children(glass_shadow(
                MARGIN as f32,
                WIDTH as f32,
                HEIGHT as f32,
                RADIUS,
                theme.glass_shadow.clone(),
            ))
            .font_family(theme::FONT)
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(theme.ink)
            .child(
                div()
                    .key_context(CONTEXT)
                    .track_focus(&self.focus_handle)
                    .on_action(cx.listener(|this, _: &KeepDownloading, _, cx| {
                        this.answer(Answer::KeepDownloading, cx)
                    }))
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(18.))
                    .rounded(px(RADIUS))
                    .relative()
                    .occlude()
                    .child(crate::overlay::body("close-prompt", RADIUS, BLUR))
                    .bg(theme.glass)
                    .border_1()
                    .border_color(theme.glass_edge)
                    .child(
                        div()
                            .text_size(px(15.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(SharedString::from(title)),
                    )
                    .child(
                        div()
                            .text_color(theme.ink_2)
                            .child(SharedString::from(detail)),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(button("prompt-keep", "Keep downloading", false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.answer(Answer::KeepDownloading, cx)
                                }),
                            ))
                            .child(button("prompt-wait", "Quit when done", false).on_click(
                                cx.listener(|this, _, _, cx| this.answer(Answer::QuitWhenDone, cx)),
                            ))
                            .child(button("prompt-quit", "Quit now", true).on_click(
                                cx.listener(|this, _, _, cx| this.answer(Answer::CloseNow, cx)),
                            )),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_counts_the_downloads_it_would_cancel() {
        assert_eq!(words_for(1).0, "A download is still running");
        assert_eq!(words_for(3).0, "3 downloads are still running");
        assert_eq!(words_for(3).1, "Quitting now cancels them.");
    }
}
