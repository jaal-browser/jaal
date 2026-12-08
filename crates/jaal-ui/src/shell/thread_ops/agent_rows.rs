//! The sidebar's A4c status: the thread row's trailing mark, the step line
//! under it, the driven tab's favicon mark and the space button's dot.

use super::*;
use crate::live_view::{Bar, Phase};
use crate::theme::{LiveType, TypeScale};
use crate::{motion, sidebar::Place};
use gpui::{Animation, AnimationExt, SharedString, Transformation, percentage};

impl Shell {
    /// The thread row's trailing status while a run drives a tab or just
    /// ended: spinner, "Needs you", pause, check or alert.
    pub(super) fn thread_status(&self, bar: &Bar) -> AnyElement {
        let theme = &self.theme;
        let icon = |path: &'static str, color| {
            svg()
                .path(path)
                .size(px(14.))
                .flex_none()
                .text_color(color)
                .into_any_element()
        };
        match bar.phase {
            Phase::Working => spinner(theme),
            Phase::Waiting => div()
                .flex_none()
                .h(px(18.))
                .px(px(7.))
                .flex()
                .items_center()
                .rounded(px(9.))
                .bg(theme.wait_fill)
                .text_color(theme.wait_ink)
                .pill()
                .child("Needs you")
                .into_any_element(),
            Phase::Driving => icon(icons::PAUSE, theme.ink_3),
            Phase::Finished => icon(icons::CHECK, theme.ink_3),
            Phase::Failed => icon(icons::ALERT, theme.danger),
        }
    }

    /// "Filling in the title · step 4" under the thread's row.
    pub(super) fn thread_step_line(&self, bar: &Bar) -> AnyElement {
        div()
            .h(px(22.))
            .pl(px(10.))
            .pr(px(8.))
            .flex()
            .items_center()
            .caption()
            .text_color(if bar.phase == Phase::Waiting {
                self.theme.wait_ink
            } else {
                self.theme.ink_3
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(bar.sidebar_line()),
            )
            .into_any_element()
    }

    /// The thread's driven tabs, as tab rows with a mark on the favicon:
    /// accent with a pulse while the agent works, wait while it waits,
    /// ink_4 while the person drives.
    pub(super) fn agent_tab_rows(
        &self,
        thread_id: &str,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = self.theme.clone();
        self.browser_thread_tabs(thread_id)
            .into_iter()
            .map(|work| {
                let tab = work.tab;
                let active = self.library_view.is_none() && Some(tab) == self.active;
                let row = self.row_for(tab);
                let url = row.map(|row| row.url.clone()).unwrap_or_default();
                let (mark, pulse) = if work.paused {
                    (theme.ink_4, false)
                } else if !work.approvals.is_empty() {
                    (theme.wait, false)
                } else {
                    (theme.accent, !motion::reduced())
                };
                let ring = if active {
                    theme.raised
                } else {
                    theme.chrome_top
                };
                div()
                    .id(SharedString::from(format!(
                        "agent-tab-{}",
                        tab_element_id(tab)
                    )))
                    .relative()
                    .h(px(super::super::sidebar_view::ROW))
                    .flex_none()
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .rounded(px(10.))
                    .body()
                    .text_color(theme.ink)
                    .when(active, |row| {
                        row.bg(theme.raised).shadow(theme.raised_shadow.clone())
                    })
                    .when(!active, |row| row.hover(|style| style.bg(theme.fill_hover)))
                    .child(
                        div()
                            .relative()
                            .size(px(16.))
                            .flex_none()
                            .child(self.page_favicon("agent", &url, row))
                            .child(tab_mark(tab, mark, ring, pulse)),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(work.title))
                    .children(crate::thread_browser_view::fixture_target("agent-tab"))
                    .on_click(cx.listener(move |this, _, _, cx| this.activate_tab(tab, cx)))
                    .into_any_element()
            })
            .collect()
    }

    /// A space button's dot: wait when a run in that space waits for the
    /// person, else accent when a tab came back from Later.
    pub(in crate::shell) fn space_dot(&self, space: u64) -> Option<gpui::Div> {
        let waiting = self.ai.threads.iter().any(|thread| {
            thread.space == space
                && self
                    .thread_live_bar(&thread.id)
                    .is_some_and(|bar| bar.phase == Phase::Waiting)
        });
        let woke = self
            .woke
            .iter()
            .any(|tab| self.places.get(tab) == Some(&Place::Today(space)));
        if waiting {
            Some(
                div()
                    .absolute()
                    .top(px(2.5))
                    .right(px(3.5))
                    .size(px(7.))
                    .child(ringed(7., self.theme.wait, self.theme.chrome_bottom)),
            )
        } else {
            woke.then(|| {
                div()
                    .absolute()
                    .top(px(2.))
                    .right(px(3.))
                    .size(px(6.))
                    .rounded_full()
                    .bg(self.theme.accent)
            })
        }
    }
}

/// A 14 ring in line_strong with an accent arc turning once per 800 ms.
fn spinner(theme: &crate::theme::Theme) -> AnyElement {
    let arc = svg()
        .path(icons::ARC)
        .size(px(14.))
        .text_color(theme.accent);
    div()
        .relative()
        .size(px(14.))
        .flex_none()
        .rounded_full()
        .border(px(1.5))
        .border_color(theme.line_strong)
        .child(
            div()
                .absolute()
                .top(px(-1.5))
                .left(px(-1.5))
                .child(if motion::reduced() {
                    arc.with_transformation(Transformation::rotate(percentage(30. / 360.)))
                        .into_any_element()
                } else {
                    arc.with_animation(
                        "thread-spinner",
                        Animation::new(std::time::Duration::from_millis(800)).repeat(),
                        |arc, t| arc.with_transformation(Transformation::rotate(percentage(t))),
                    )
                    .into_any_element()
                }),
        )
        .into_any_element()
}

/// The 8 dot at the favicon's bottom right, ringed in the row's own
/// background. While working, a copy grows to 2.4x and fades every 1.6 s.
fn tab_mark(tab: Tab, color: gpui::Rgba, ring: gpui::Rgba, pulse: bool) -> AnyElement {
    div()
        .absolute()
        .right(px(-3.))
        .bottom(px(-3.))
        .size(px(8.))
        .child(ringed(8., color, ring))
        .when(pulse, |mark| {
            mark.child(
                div()
                    .absolute()
                    .size(px(8.))
                    .rounded_full()
                    .bg(color)
                    .with_animation(
                        ("tab-mark-pulse", tab_element_id(tab)),
                        Animation::new(std::time::Duration::from_millis(1600))
                            .repeat()
                            .with_easing(motion::ease_out),
                        |dot, t| {
                            let grow = 4. * 1.4 * t;
                            dot.top(px(-grow))
                                .left(px(-grow))
                                .size(px(8. + 2. * grow))
                                .opacity(0.7 * (1. - t))
                        },
                    ),
            )
        })
        .into_any_element()
}

/// A dot with a 1.5 ring outside it, as CSS's `box-shadow: 0 0 0 1.5px`.
fn ringed(size: f32, color: gpui::Rgba, ring: gpui::Rgba) -> gpui::Div {
    div()
        .absolute()
        .top(px(-1.5))
        .left(px(-1.5))
        .size(px(size + 3.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(ring)
        .child(div().size(px(size)).rounded_full().bg(color))
}
