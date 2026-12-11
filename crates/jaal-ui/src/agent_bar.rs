//! The bar under a tab an agent works in: who it is, what it does, and
//! Take over and Stop. It sits outside the page, so it never covers a
//! control, and stays put while the question over it comes and goes
//! (docs/design/2026-12-11/asks.html, state `out-submit`).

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
    pub who: String,
    pub provider: String,
    pub doing: Doing,
    pub theme: Theme,
    /// Under a page with no jaal chrome around it, in the Agent window.
    pub bare: bool,
    /// Drawn inside the browser window's own overlay.
    pub shared: bool,
}

/// Where the bar goes: in the frame under the page, or along the foot of a
/// window that has no frame. `sides` are the page's distances from the
/// window's left and right.
pub(crate) fn view_options(bare: bool, sides: (i32, i32)) -> ViewOptions {
    ViewOptions::opaque(Placement {
        left: Some(sides.0),
        right: Some(sides.1),
        bottom: Some(if bare { 0 } else { PAGE_FRAME / 2 }),
        height: Some(HEIGHT),
        ..Placement::default()
    })
}

impl Render for AgentBar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let act = |label: &'static str,
                   kind: Pill,
                   run: fn(&mut Shell, &str, Tab, &mut Context<Shell>)| {
            let (shell, thread, tab) = (self.shell.clone(), self.thread.clone(), self.tab);
            pill(format!("agent-bar-{label}"), label, kind, theme)
                .h(px(size::CONTROL - 2.))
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
            .pl(px(space::S4))
            .pr(px(space::S1))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .font_family(FONT)
            .body()
            .text_color(theme.ink_2)
            .when(self.bare, |bar| {
                bar.bg(theme.surface).border_t_1().border_color(theme.line)
            })
            .when(self.shared, |bar| {
                bar.occlude()
                    .child(crate::overlay::body("agent-bar", 0., 0.))
            })
            .child(mark(&self.provider, theme))
            .child(
                div()
                    .flex_none()
                    .strong()
                    .text_color(theme.ink)
                    .child(self.who.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(self.doing.words()),
            )
            .children(hand)
            .child(act("Stop", Pill::Quiet, Shell::stop_agent).children(fixture_target("bar-stop")))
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
