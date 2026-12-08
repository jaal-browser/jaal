//! The toast under the sidebar's lists: a line of text and, at times, one
//! action, gone after TOAST_FOR.

use std::time::{Duration, Instant};

use gpui::{
    AnimationExt, AnyElement, Context, ElementId, IntoElement, ParentElement, SharedString, Styled,
    div, prelude::*, px,
};

use super::Shell;
use crate::motion;
use crate::sidebar::Id;
use crate::theme::{TypeScale, radius, space};

const TOAST_FOR: Duration = Duration::from_millis(6500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) enum ToastAction {
    /// Opens the task again, out of Later.
    Undo(Id),
    /// Takes a task that keeps being snoozed out of Later.
    CloseIt(Id),
    /// Reopens the last tabs closed, as Ctrl+Shift+T that many times.
    Reopen(usize),
}

pub(in crate::shell) struct Toast {
    pub text: String,
    pub action: Option<(&'static str, ToastAction)>,
    pub shown: Instant,
}

impl Shell {
    pub(in crate::shell) fn show_toast(
        &mut self,
        text: String,
        action: Option<(&'static str, ToastAction)>,
        cx: &mut Context<Self>,
    ) {
        let shown = Instant::now();
        self.toast = Some(Toast {
            text,
            action,
            shown,
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_FOR).await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .toast
                    .as_ref()
                    .is_some_and(|toast| toast.shown == shown)
                {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn run_toast(&mut self, action: ToastAction, cx: &mut Context<Self>) {
        self.toast = None;
        match action {
            ToastAction::Undo(id) => self.open_task(id, cx),
            ToastAction::Reopen(count) => {
                for _ in 0..count {
                    self.reopen_closed_tab(cx);
                }
            }
            ToastAction::CloseIt(id) => {
                if let Some(task) = self.library.task_mut(id) {
                    task.later = None;
                }
                self.save_library(cx);
            }
        }
        cx.notify();
    }

    pub(in crate::shell) fn render_toast(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let toast = self.toast.as_ref()?;
        let theme = &self.theme;
        // The same surface as the menus and the Clean up panel: the toast
        // was an inverted black box, a fourth look in one sidebar.
        let body = div()
            .mt(px(6.))
            .min_h(px(38.))
            .flex_none()
            .px(px(space::S3))
            .py(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::LARGE))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.glass_edge)
            .shadow(theme.pop_shadow.clone())
            .text_color(theme.ink)
            .caption()
            // min_w_0 lets a long line wrap inside the sidebar.
            .child(div().flex_1().min_w_0().child(toast.text.clone()))
            .children(toast.action.map(|(label, action)| {
                div()
                    .id("toast-action")
                    .mr(px(-space::S1))
                    .px(px(space::S1))
                    .rounded(px(radius::SMALL))
                    .strong()
                    .text_color(theme.accent_ink)
                    .hover(|style| style.bg(theme.fill))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| this.run_toast(action, cx)))
            }));
        // A new line of text is a new toast, and arrives again.
        let arriving = ElementId::Name(SharedString::from(toast.text.clone()));
        Some(
            body.with_animation(arriving, motion::OPEN.animation(), |toast, t| {
                let t = motion::OPEN.ease(t);
                toast
                    .opacity(t.clamp(0., 1.))
                    .relative()
                    .top(px(motion::mix(6., 0., t)))
            })
            .into_any_element(),
        )
    }
}
