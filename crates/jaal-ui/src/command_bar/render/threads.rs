//! A thread in the composer: its lab's mark, its title, what it is doing,
//! and the pages it works in. New thread wears the spool instead.

use std::time::Duration;

use gpui::{Animation, Transformation, percentage};

use super::*;
use crate::bar_model::{ThreadRow, ThreadState};

/// Side of the favicon plates in a thread's stack.
const PLATE: f32 = 18.;
/// The New thread badge: the spool on the accent.
const BADGE: f32 = 32.;

impl CommandBar {
    pub(super) fn render_thread(&self, thread: &ThreadRow, selected: bool) -> gpui::Div {
        let theme = &self.theme;
        let logo = crate::ai::model_menu::logo(&thread.provider, theme.dark, size::ICON);
        let lead = if thread.top {
            // As a top hit the mark sits on a plate the size of New thread's.
            div()
                .size(px(BADGE))
                .rounded(px(radius::MEDIUM + 2.))
                .bg(theme.surface)
                .border_1()
                .border_color(theme.line)
        } else {
            div().size(px(size::ICON))
        };
        let title = div()
            .min_w_0()
            .truncate()
            .strong()
            .child(thread.title.clone());
        let text = if thread.top {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(title)
                .children(self.thread_state(&thread.state))
        } else {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .overflow_hidden()
                .child(title)
                .children(self.thread_state(&thread.state))
        };
        div()
            .h(px(if thread.top {
                bar_model::TOP_HIT_HEIGHT
            } else {
                bar_model::ROW_HEIGHT
            } as f32))
            .flex_none()
            .px(px(ROW_PADDING))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .rounded(px(radius::MEDIUM))
            .body()
            .when(selected, |row| row.bg(theme.selected))
            .child(
                lead.flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(logo),
            )
            .child(text)
            .child(if selected {
                self.trailing(&thread.pick, "Thread", "", true)
            } else {
                self.page_stack(&thread.pages).into_any_element()
            })
    }

    fn thread_state(&self, state: &ThreadState) -> Option<gpui::Div> {
        let theme = &self.theme;
        let line = || {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::S1 + 2.))
                .caption()
        };
        match state {
            ThreadState::Working(step) => Some(
                line()
                    .min_w_0()
                    .flex_shrink()
                    .text_color(theme.ink_3)
                    .child(
                        svg()
                            .path(icons::SPINNER)
                            .size(px(12.))
                            .flex_none()
                            .text_color(theme.ink_3)
                            .with_animation(
                                "thread-working",
                                Animation::new(Duration::from_millis(900)).repeat(),
                                |icon, turn| {
                                    icon.with_transformation(Transformation::rotate(percentage(
                                        turn,
                                    )))
                                },
                            ),
                    )
                    .child(div().min_w_0().truncate().child(step.clone())),
            ),
            ThreadState::NeedsYou => Some(
                line()
                    .strong()
                    .text_color(theme.accent_ink)
                    .child(div().size(px(6.)).rounded_full().bg(theme.accent))
                    .child("Needs you"),
            ),
            ThreadState::Idle => None,
        }
    }

    /// The thread's pages as overlapping favicon plates, newest on top.
    fn page_stack(&self, pages: &[String]) -> gpui::Div {
        let theme = &self.theme;
        let mut stack = div().flex_none().flex().items_center();
        for (index, url) in pages.iter().enumerate() {
            stack = stack.child(
                div()
                    .size(px(PLATE))
                    .when(index > 0, |plate| plate.ml(px(-5.)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.line)
                    .child(self.page_icon("composer-thread", url, None, 12.)),
            );
        }
        stack
    }

    pub(super) fn new_thread_badge(&self) -> AnyElement {
        let theme = &self.theme;
        div()
            .size(px(BADGE))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::MEDIUM + 2.))
            .bg(theme.accent)
            .child(
                svg()
                    .path(icons::SPOOL)
                    .size(px(20.))
                    .text_color(theme.on_accent),
            )
            .into_any_element()
    }
}
