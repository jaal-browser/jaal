//! The plate that holds an outside agent's tabs in the sidebar. Claude Code
//! or T3 Code drives them from its own window, so there is no thread page:
//! the plate is the session (docs/design/2026-12-11/asks.html, `out-work`).

use gpui::SharedString;

use super::agent_rows::THREAD_ROW;
use super::*;
use crate::theme::radius;

/// The session's two lines.
const OUTSIDE_ROW: f32 = 44.;

impl Shell {
    /// An outside session by its own title, over the app that runs it. A
    /// click folds its tabs.
    pub(super) fn outside_header(
        &self,
        thread: &Thread,
        tabs: usize,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        let id = thread.id.clone();
        let asker = self.asker(&id);
        let count = match tabs {
            0 => "no tabs".to_owned(),
            1 => "1 tab".into(),
            tabs => format!("{tabs} tabs"),
        };
        // "Outside" leads, so a long name can't push it out of the row.
        let (title, app) = if asker.session.is_empty() {
            (asker.who, format!("Outside \u{b7} {count}"))
        } else {
            (asker.session, format!("Outside \u{b7} {}", asker.who))
        };
        div()
            .id(SharedString::from(format!("outside-session-{id}")))
            .group(THREAD_ROW)
            .h(px(OUTSIDE_ROW))
            .flex_none()
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(9.))
            .rounded(px(radius::MEDIUM + 2.))
            .cursor_pointer()
            .child(crate::agent_bar::mark(&asker.provider, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .body()
                            .line_height(px(18.))
                            .strong()
                            .text_color(theme.ink)
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .badge_text()
                            .line_height(px(15.))
                            .text_color(theme.ink_3)
                            .child(app),
                    ),
            )
            .children(self.status_mark(&id))
            .when(tabs > 0, |row| {
                row.child(self.thread_tabs_toggle(&id, tabs, collapsed, cx))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_thread_tabs(&id, cx)))
            })
    }
}
