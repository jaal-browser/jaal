//! How the window shows the Library outside it: the button at the left of
//! the foot, the line that says tabs went there, and the address while it
//! is open.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::*, px, svg};

use super::Shell;
use crate::downloads;
use crate::icons;
use crate::library_view::Section;
use crate::theme::TypeScale;

impl Shell {
    /// "3 tabs went to the Library · Review", at the top of Today.
    pub(super) fn render_archived_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.archived_line == 0 {
            return None;
        }
        let theme = &self.theme;
        let count = self.archived_line;
        Some(
            div()
                .id("archived-line")
                .h(px(30.))
                .flex_none()
                .px(px(9.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(8.))
                .caption()
                .text_color(theme.ink_3)
                .hover(|style| style.bg(theme.fill_hover))
                .on_click(cx.listener(|this, _, _, cx| this.open_library(Section::Archive, cx)))
                .child(
                    svg()
                        .path(icons::LIBRARY)
                        .size(px(14.))
                        .text_color(theme.ink_3),
                )
                .child(div().flex_1().truncate().child(format!(
                    "{count} {} went to the Library",
                    if count == 1 { "tab" } else { "tabs" }
                )))
                .child(div().text_color(theme.accent_ink).child("Review"))
                .into_any_element(),
        )
    }

    /// The Library's button at the left of the foot, where Downloads was.
    /// While something downloads it takes the accent, with a bar under it.
    pub(super) fn render_library_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let open = self.library_view.is_some() || self.peek_open();
        let running = downloads::any_running(&self.downloads);
        let (received, total) = self
            .downloads
            .iter()
            .filter(|download| {
                download.state == jaal_engine::DownloadState::InProgress && download.total > 0.
            })
            .fold((0., 0.), |(received, total), download| {
                (received + download.received, total + download.total)
            });
        div()
            .id("library")
            .relative()
            .size(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .when(open, |button| button.bg(theme.fill))
            .hover(|style| style.bg(theme.fill_hover))
            .on_click(cx.listener(|this, _, window, cx| {
                if this.library_view.is_some() {
                    this.close_library(true, cx);
                } else {
                    this.toggle_peek(window, cx);
                }
            }))
            .child(
                svg()
                    .path(icons::LIBRARY)
                    .size(px(16.))
                    .text_color(if running || open {
                        theme.accent_ink
                    } else {
                        theme.ink_2
                    }),
            )
            .when(running, |button| {
                let share = if total > 0. {
                    (received / total) as f32
                } else {
                    0.3
                };
                button.child(
                    div()
                        .absolute()
                        .bottom(px(2.))
                        .left(px(6.))
                        .w(px(16.))
                        .h(px(2.))
                        .rounded(px(1.))
                        .bg(theme.line)
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(share.clamp(0.05, 1.)))
                                .bg(theme.accent),
                        ),
                )
            })
    }

    /// While the Library is open, the address shows it.
    pub(super) fn render_library_address(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.library_view.as_ref()?;
        let theme = &self.theme;
        Some(
            div()
                .id("library-address")
                .h(px(32.))
                .flex_none()
                .px(px(9.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(9.))
                .bg(theme.fill)
                .text_size(px(12.5))
                .on_click(cx.listener(|this, _, _, cx| this.close_library(true, cx)))
                .child(
                    svg()
                        .path(icons::LIBRARY)
                        .size(px(15.))
                        .text_color(theme.ink_2),
                )
                .child(div().flex_1().text_color(theme.ink).child("Library"))
                .child(
                    div()
                        .px(px(5.))
                        .rounded(px(4.))
                        .bg(theme.fill)
                        .caption()
                        .text_color(theme.ink_3)
                        .child("Esc"),
                )
                .into_any_element(),
        )
    }
}
