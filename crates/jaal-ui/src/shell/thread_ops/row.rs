use gpui::{AnyElement, Context, SharedString, div, prelude::*, px};

use crate::{
    ai::Thread,
    icons,
    shell::Shell,
    theme::{TypeScale, space},
    ui,
};

impl Shell {
    /// A thread's own row. It says where its run stands at the right: a
    /// spinner while it works, with the step under the title; an amber
    /// "Needs you" when it waits; a check when it finished out of sight;
    /// nothing once seen.
    pub(super) fn thread_row(
        &self,
        thread: &Thread,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::shell::sidebar_view::ROW;
        let theme = &self.theme;
        let hover = theme.fill_hover;
        let id = thread.id.clone();
        let activity = &thread.activity;
        let waiting = activity.waiting > 0
            || self
                .browser_thread_tabs(&id)
                .iter()
                .any(|work| !work.approvals.is_empty() || work.sign_in.is_some());
        let status: Option<AnyElement> = if waiting {
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S1))
                    .caption()
                    .text_color(theme.ink_2)
                    .child(
                        div()
                            .size(px(space::S2))
                            .rounded_full()
                            .bg(theme.folder(crate::sidebar::FolderColor::Amber)),
                    )
                    .child("Needs you")
                    .into_any_element(),
            )
        } else if activity.running() {
            Some(ui::spinner(
                SharedString::from(format!("ai-thread-spin-{id}")),
                theme.ink_3,
            ))
        } else if self.ai.unseen.contains(&id) {
            Some(ui::icon(icons::CHECK, theme.ink_3).into_any_element())
        } else {
            None
        };
        // The browser's step names the page work; otherwise the provider's.
        let caption = self
            .browser_thread_step(&id)
            .or_else(|| activity.step.clone())
            .filter(|_| activity.running() && !waiting);
        div()
            .id(SharedString::from(format!("ai-thread-row-{id}")))
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .rounded(px(10.))
            .body()
            .text_color(theme.ink)
            .when(selected, |row| {
                row.bg(theme.raised).shadow(theme.raised_shadow.clone())
            })
            .when(!selected, |row| row.hover(move |style| style.bg(hover)))
            .children(crate::thread_browser_view::fixture_target("thread"))
            .children(crate::overlay::trace_ai_off_target("sidebar thread"))
            .child(
                div()
                    .h(px(ROW))
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(ui::icon(icons::THREAD, theme.accent_ink))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(thread.title.clone()),
                    )
                    .children(status),
            )
            .children(caption.map(|step| {
                // Under the title, where the title's text starts.
                div()
                    .mt(px(-space::S2))
                    .pb(px(space::S2))
                    .pl(px(9. + 16. + 9.))
                    .pr(px(9.))
                    .caption()
                    .text_color(theme.ink_3)
                    .truncate()
                    .child(step)
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.reopen_thread(&id, cx)))
            .into_any_element()
    }
}
