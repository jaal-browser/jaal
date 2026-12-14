//! Jump to a page without losing the conversation or scrolling past a reply.

use super::*;
use crate::thread_browser_view::TabWork;

impl ThreadView {
    pub(super) fn thread_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = &self.transcript.browser;
        let title = if self.thread.title.is_empty() {
            "New thread"
        } else {
            &self.thread.title
        };
        div()
            .flex_none()
            .w_full()
            .flex()
            .justify_center()
            .pt(px(space::S5))
            .pb(px(space::S5))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .max_w(px(COLUMN + 2. * space::S6))
                    .px(px(space::S6))
                    .flex()
                    .flex_col()
                    .gap(px(space::S3))
                    .child(
                        div()
                            .mr(px(space::S8))
                            .flex()
                            .items_center()
                            .gap(px(space::S3))
                            .child(self.thread_mark(size::CONTROL))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .display()
                                    .strong()
                                    .child(title.to_owned()),
                            )
                            .when(!tabs.is_empty(), |line| {
                                let count = match tabs.len() {
                                    1 => "1 tab".to_owned(),
                                    n => format!("{n} tabs"),
                                };
                                line.child(
                                    div()
                                        .flex_none()
                                        .caption()
                                        .text_color(self.theme.ink_3)
                                        .child(count),
                                )
                            }),
                    )
                    .when(!tabs.is_empty(), |header| {
                        header.child(
                            div()
                                .id("thread-live-tabs")
                                .w_full()
                                .flex()
                                .items_center()
                                .overflow_x_scroll()
                                .gap(px(space::S2))
                                .children(tabs.iter().map(|work| self.tab_link(work, cx))),
                        )
                    }),
            )
    }

    fn tab_link(&self, work: &TabWork, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let tab = work.tab;
        let hover = theme.fill_hover;
        let waiting = work.sign_in.is_some() || !work.approvals.is_empty();
        let label = if waiting {
            Some("Needs you")
        } else if work.paused {
            Some("Yours")
        } else if work.acting {
            Some("Working")
        } else {
            None
        };
        div()
            .id(SharedString::from(format!(
                "thread-link-{}-{}",
                tab.raw().slot,
                tab.raw().generation
            )))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .h(px(size::CONTROL))
            .px(px(space::S3))
            .rounded(px(radius::MEDIUM))
            .caption()
            .bg(if waiting || (work.acting && !work.paused) {
                theme.accent_fill
            } else {
                theme.fill
            })
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .active(|s| s.opacity(0.75))
            .child(crate::favicons::render(
                work.icon.as_ref(),
                Ground::of(theme),
                size::ICON,
            ))
            .child(
                div()
                    .max_w(px(168.))
                    .truncate()
                    .child(if work.title.is_empty() {
                        "Untitled tab".into()
                    } else {
                        work.title.clone()
                    }),
            )
            .when_some(label, |link, text| {
                link.child(div().badge_text().text_color(theme.accent_ink).child(text))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                let _ = this
                    .shell
                    .update(cx, |shell, cx| shell.activate_tab(tab, cx));
            }))
            .into_any_element()
    }
}
