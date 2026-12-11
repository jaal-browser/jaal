//! The prompt box's round send button, and the speed and browsing row
//! under the model picker's columns.

use gpui::{AnyElement, Context, div, prelude::*, px};

use super::ThreadView;
use crate::{
    icons,
    theme::{TypeScale, radius, size, space},
};

impl ThreadView {
    /// One round button, as T3 Code's: it lights up only with words to
    /// send, and while a turn runs it stops it, or with words steers it
    /// (Codex) or queues them for after it (Claude).
    pub(super) fn render_send(
        &self,
        running: bool,
        empty: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        let ready = !empty && !self.needs_account();
        let claude = self.thread.provider == "claude";
        let (id, path, label, fill, ink) = if running && empty {
            ("stop-ai", icons::STOP, "Stop", theme.ink, theme.surface)
        } else if running && ready && claude {
            (
                "queue-ai",
                icons::QUEUE,
                "Queue for after this turn",
                theme.accent,
                theme.on_accent,
            )
        } else if running && ready {
            (
                "steer-ai",
                icons::STEER,
                "Steer this turn",
                theme.accent,
                theme.on_accent,
            )
        } else if ready {
            (
                "send-ai",
                icons::SEND,
                "Send",
                theme.accent,
                theme.on_accent,
            )
        } else {
            ("send-ai", icons::SEND, "Send", theme.fill, theme.ink_3)
        };
        let tip = crate::ui::TipColors::of(theme);
        div()
            .id(id)
            .relative()
            .children(super::trace(id.into()))
            .ml(px(space::S1))
            .size(px(size::CONTROL))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(fill)
            .when(ready || running, |button| {
                button
                    .cursor_pointer()
                    .active(|button| button.opacity(0.85))
            })
            .child(crate::ui::icon(path, ink))
            .tooltip(move |_, cx| tip.view(label.into(), cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                if running && empty {
                    this.stop(cx);
                } else {
                    this.submit(window, cx);
                }
            }))
    }

    /// Speed and browsing for this thread, under the picker's columns.
    pub(super) fn picker_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let segment = |id: &'static str, label: &'static str, on: bool, fast: bool| {
            div()
                .id(id)
                .relative()
                .children(super::trace(id.into()))
                .h(px(size::CONTROL - 6.))
                .px(px(space::S2 + 2.))
                .flex()
                .items_center()
                .gap(px(space::S1))
                .rounded(px(radius::SMALL))
                .cursor_pointer()
                .text_color(if on { theme.ink } else { theme.ink_2 })
                .when(on, |segment| {
                    segment
                        .bg(theme.raised)
                        .shadow(theme.raised_shadow.clone())
                        .strong()
                })
                .when(fast, |segment| {
                    segment
                        .child(crate::ui::icon(icons::BOLT, theme.ink_3).size(px(size::ICON - 4.)))
                })
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let mut pick = this.pick.clone();
                    pick.fast = fast;
                    this.picked(pick, cx);
                    this.focus_menu(window);
                    cx.notify();
                }))
        };
        let browses = self.context.browses;
        div()
            .h(px(size::CONTROL + space::S3))
            .px(px(space::S3))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .border_t_1()
            .border_color(theme.line)
            .body()
            .when(self.pick.choice.provider == "codex", |footer| {
                footer.child(
                    div()
                        .p(px(2.))
                        .flex()
                        .rounded(px(radius::MEDIUM))
                        .bg(theme.fill)
                        .child(segment(
                            "picker-standard",
                            "Standard",
                            !self.pick.fast,
                            false,
                        ))
                        .child(segment("picker-fast", "Fast", self.pick.fast, true)),
                )
            })
            .child(div().flex_1())
            .when(self.context.browser_use, |footer| {
                footer.child(
                    div()
                        .id("picker-browse")
                        .relative()
                        .children(super::trace("picker-browse".into()))
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .cursor_pointer()
                        .text_color(theme.ink_2)
                        .child("Can browse the web")
                        .child(crate::ui::switch_track(browses, theme))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_browsing(!browses, cx);
                            this.focus_menu(window);
                        })),
                )
            })
            .into_any_element()
    }
}
