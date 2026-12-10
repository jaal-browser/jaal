//! The toast under the sidebar's lists: a line of text and, at times, one
//! action, gone after TOAST_FOR.

use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::*, px};

use super::Shell;
use crate::sidebar::Id;
use crate::theme::TypeScale;

pub(super) const TOAST_FOR: Duration = Duration::from_millis(6500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) enum ToastAction {
    /// Opens the task again, out of Later.
    Undo(Id),
    /// Takes a task that keeps being snoozed out of Later.
    CloseIt(Id),
    /// Reopens the last tabs closed, as Ctrl+Shift+T that many times.
    Reopen(usize),
    /// Keeps what a Rewind delete was about to remove.
    KeepRewind,
    /// Takes back a Rewind Restore's folder.
    UndoRestore(Id),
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
            ToastAction::KeepRewind => self.keep_rewind(cx),
            ToastAction::UndoRestore(folder) => self.undo_rewind_restore(folder, cx),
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
        Some(
            div()
                .mt(px(6.))
                .min_h(px(38.))
                .flex_none()
                .px(px(12.))
                .py(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(11.))
                .bg(if theme.dark { theme.raised } else { theme.ink })
                .text_color(if theme.dark { theme.ink } else { theme.raised })
                .caption()
                // min_w_0 lets a long line wrap inside the sidebar.
                .child(div().flex_1().min_w_0().child(toast.text.clone()))
                .children(toast.action.map(|(label, action)| {
                    div()
                        .id("toast-action")
                        .strong()
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| this.run_toast(action, cx)))
                }))
                .into_any_element(),
        )
    }
}
