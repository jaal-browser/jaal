//! A breadcrumb and manual controls above a controlled page. This strip is
//! outside the web content, so the site cannot cover the controls.

use gpui::{AnyElement, Context, WeakEntity, Window, div, prelude::*, px, svg};
use jaal_engine::{Placement, Tab, ViewOptions};

use crate::ask::{Pill, pill};
use crate::shell::Shell;
use crate::theme::{FONT, PAGE_FRAME, Theme, TypeScale, size, space};
use crate::thread_browser_view::fixture_target;
use crate::{ai, icons};

/// What the page gives up while the bar shows.
pub(crate) const HEIGHT: i32 = 44;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Doing {
    /// The step under way, when the agent named one.
    Working(Option<String>),
    /// A question waits over the tab.
    Waiting,
    /// The user has the tab. A question still open has to be answered
    /// before the tab can go back.
    Yours { can_give_back: bool },
}

impl Doing {
    fn words(&self) -> String {
        match self {
            Self::Working(Some(step)) => step.clone(),
            Self::Working(None) => "Working".into(),
            Self::Waiting => "Waiting for you".into(),
            Self::Yours { .. } => "You\u{2019}re driving".into(),
        }
    }
}

pub(crate) struct AgentBar {
    pub shell: WeakEntity<Shell>,
    pub thread: String,
    pub tab: Tab,
    pub session: String,
    pub page: String,
    pub outside: bool,
    pub provider: String,
    pub doing: Doing,
    pub theme: Theme,
    /// Above a page with no jaal chrome around it, in the Agent window.
    pub bare: bool,
    /// Drawn inside the browser window's own overlay.
    pub shared: bool,
}

/// Where the bar goes: in the frame above the page, or along the top of a
/// window that has no frame. `sides` are the page's distances from the
/// window's left and right.
pub(crate) fn view_options(bare: bool, sides: (i32, i32)) -> ViewOptions {
    ViewOptions::opaque(Placement {
        left: Some(sides.0),
        right: Some(sides.1),
        top: Some(if bare { 0 } else { PAGE_FRAME / 2 }),
        height: Some(HEIGHT),
        ..Placement::default()
    })
}

impl AgentBar {
    fn breadcrumb(&self) -> impl IntoElement {
        let (shell, thread) = (self.shell.clone(), self.thread.clone());
        let theme = &self.theme;
        let hover = theme.accent_ink;
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(mark(&self.provider, theme))
            .child(
                div()
                    .id("back-to-thread")
                    .max_w(gpui::relative(0.46))
                    .min_w_0()
                    .truncate()
                    .strong()
                    .text_color(theme.ink)
                    .child(self.session.clone())
                    .when(!self.outside, |link| {
                        link.cursor_pointer()
                            .hover(move |s| s.text_color(hover).underline())
                            .on_click(move |_, _, cx| {
                                let _ =
                                    shell.update(cx, |shell, cx| shell.reopen_thread(&thread, cx));
                            })
                    }),
            )
            .child(div().flex_none().text_color(theme.ink_3).child("/"))
            .child(div().flex_1().min_w_0().truncate().child(self.page.clone()))
    }
}

impl Render for AgentBar {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let act = |label: &'static str,
                   kind: Pill,
                   run: fn(&mut Shell, &str, Tab, &mut Context<Shell>)| {
            let (shell, thread, tab) = (self.shell.clone(), self.thread.clone(), self.tab);
            pill(format!("agent-bar-{label}"), label, kind, theme)
                .h(px(size::CONTROL - 2.))
                .px(px(space::S2))
                .caption()
                .when(label == "Stop", |stop| stop.text_color(theme.danger))
                .on_click(move |_, _, cx| {
                    let _ = shell.update(cx, |shell, cx| run(shell, &thread, tab, cx));
                })
        };
        let hand = match &self.doing {
            Doing::Yours {
                can_give_back: true,
            } => Some(
                act("Give back", Pill::Main, Shell::give_back_browser_tab)
                    .children(fixture_target("bar-give-back")),
            ),
            Doing::Yours { .. } => None,
            _ => Some(
                act("Take over", Pill::Quiet, Shell::take_over_tab)
                    .children(fixture_target("bar-take-over")),
            ),
        };
        div()
            .id("agent-bar")
            .relative()
            .size_full()
            .pl(px(space::S2))
            .pr(px(space::S1))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .font_family(FONT)
            .body()
            .text_color(theme.ink_2)
            .when(self.bare, |bar| {
                bar.bg(theme.surface).border_b_1().border_color(theme.line)
            })
            .when(self.shared, |bar| {
                bar.occlude()
                    .child(crate::overlay::body("agent-bar", 0., 0.))
            })
            .child(self.breadcrumb())
            .when(
                window.viewport_size().width > px(680.) || !matches!(self.doing, Doing::Working(_)),
                |bar| {
                    bar.child(
                        div()
                            .max_w(gpui::relative(0.24))
                            .truncate()
                            .caption()
                            .text_color(theme.ink_2)
                            .child(self.doing.words()),
                    )
                },
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .rounded(px(crate::theme::radius::LARGE))
                    .bg(theme.raised)
                    .shadow(theme.raised_shadow.clone())
                    .children(hand)
                    .child(
                        act("Stop", Pill::Quiet, Shell::stop_agent)
                            .children(fixture_target("bar-stop")),
                    ),
            )
    }
}

/// The lab's logo for Codex and Claude. An agent of no lab jaal knows wears
/// the AI mark.
pub(crate) fn mark(provider: &str, theme: &Theme) -> AnyElement {
    match provider {
        "claude" | "codex" => ai::model_menu::logo(provider, theme.dark, size::ICON),
        _ => svg()
            .path(icons::SPARKLE)
            .size(px(size::ICON))
            .flex_none()
            .text_color(theme.ink_2)
            .into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_stay_above_the_page_in_either_window() {
        for (bare, sides) in [(true, (0, 0)), (false, (236, 8)), (false, (8, 236))] {
            let bar = view_options(bare, sides).placement;
            assert_eq!((bar.left, bar.right), (Some(sides.0), Some(sides.1)));
            assert_eq!(bar.bottom, None);
            assert!(
                bar.top.unwrap() + bar.height.unwrap()
                    <= HEIGHT + if bare { 0 } else { PAGE_FRAME }
            );
        }
    }
}
