//! The agent bar: the 32 tall strip above a driven tab's page that says
//! who has the tab and what it is doing. It lives in chrome the page was
//! moved down to make room for, so it never covers a page pixel. The
//! cursor and highlight over the page are the engine's (A4c spec).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, Context, ElementId, MouseButton, Rgba, SharedString, WeakEntity,
    Window, div, prelude::*, px, svg,
};

use crate::icons;
use crate::live_view::{Bar, Phase};
use crate::motion;
use crate::shell::Shell;
use crate::theme::{LiveType, Theme, TypeScale, live, radius, size, space};

/// What a click in the bar asks the shell to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BarAction {
    TakeOver,
    Stop,
    GiveBack,
    /// The step text: reopens a hidden approval card, else the thread.
    Step,
    Changes,
    Receipt,
    OpenThread,
    Dismiss,
}

pub(crate) struct AgentBar {
    shell: WeakEntity<Shell>,
    bar: Bar,
    theme: Theme,
    /// The change list is open under the chip.
    changes_open: bool,
    /// Where the chip starts, from the bar's left edge, for the change list
    /// that opens under it; and the bar's own left edge while laying out.
    chip_x: Rc<Cell<f32>>,
    left: Rc<Cell<f32>>,
}

impl AgentBar {
    pub fn new(shell: WeakEntity<Shell>, bar: Bar, theme: Theme, chip_x: Rc<Cell<f32>>) -> Self {
        Self {
            shell,
            bar,
            theme,
            changes_open: false,
            chip_x,
            left: Rc::default(),
        }
    }

    pub fn set(&mut self, bar: Bar, theme: Theme, changes_open: bool, cx: &mut Context<Self>) {
        if self.bar != bar || self.theme != theme || self.changes_open != changes_open {
            self.bar = bar;
            self.theme = theme;
            self.changes_open = changes_open;
            cx.notify();
        }
    }

    fn act(&self, action: BarAction, cx: &mut gpui::App) {
        let tab = self.bar.tab;
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.agent_bar_action(tab, action, cx));
    }

    fn button(
        &self,
        label: &'static str,
        icon: Option<&'static str>,
        kind: Kind,
        action: BarAction,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        let (fill, hover, ink) = match kind {
            Kind::Primary => (theme.accent, theme.accent, theme.on_accent),
            Kind::Secondary => (theme.fill, theme.fill_press, theme.ink),
            Kind::Ghost => (
                gpui::transparent_black().into(),
                theme.fill_hover,
                theme.ink_2,
            ),
        };
        let primary = kind == Kind::Primary;
        let fixture = match action {
            BarAction::GiveBack => crate::thread_browser_view::fixture_target("give-back"),
            BarAction::TakeOver => crate::thread_browser_view::fixture_target("take-over"),
            _ => None,
        };
        div()
            .id(SharedString::from(format!("agent-bar-{label}")))
            .relative()
            .h(px(28.))
            .flex_none()
            .px(px(space::S3))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(7.))
            .bg(fill)
            .text_color(ink)
            .button_text()
            .when(kind == Kind::Ghost, |button| button.medium())
            .children(icon.map(|path| svg().path(path).size(px(14.)).flex_none().text_color(ink)))
            .child(label)
            .children(fixture)
            .when(primary, |button| button.hover(|style| style.opacity(0.9)))
            .when(!primary, |button| {
                button.hover(move |style| style.bg(hover))
            })
            .active(|style| style.opacity(0.8))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| this.act(action, cx)))
    }

    fn who(&self) -> impl IntoElement {
        let theme = &self.theme;
        let (path, fill, ink): (&'static str, Rgba, Rgba) = match self.bar.phase {
            Phase::Working => (icons::THREAD, theme.accent, theme.on_accent),
            Phase::Waiting => (icons::SHIELD, theme.wait, theme.on_wait),
            Phase::Driving => (icons::HAND, theme.fill_press, theme.ink),
            Phase::Finished => (icons::CHECK, theme.accent_fill, theme.accent_ink),
            Phase::Failed => (icons::ALERT, theme.danger_fill, theme.danger),
        };
        div()
            .size(px(size::CHIP))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::SMALL))
            .bg(fill)
            .child(svg().path(path).size(px(13.)).text_color(ink))
    }

    fn step(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let bar = &self.bar;
        let failed = bar.phase == Phase::Failed;
        let text = bar.step_text();
        let lead = div()
            .flex_none()
            .when(failed, |text| text.text_color(theme.danger).strong())
            .child(text);
        let held = (bar.phase == Phase::Waiting).then(|| {
            div()
                .flex_shrink()
                .min_w_0()
                .truncate()
                .text_color(theme.ink)
                .strong()
                .child(bar.held.clone().unwrap_or_else(|| "the request".into()))
        });
        let outcome = failed.then(|| {
            div()
                .flex_shrink()
                .min_w_0()
                .truncate()
                .text_color(theme.ink_2)
                .child(format!("· {}", bar.outcome))
        });
        let clickable = matches!(bar.phase, Phase::Working | Phase::Waiting);
        div()
            .id("agent-bar-step")
            .flex_shrink()
            .min_w_0()
            .h(px(28.))
            .ml(px(-space::S2))
            .pl(px(space::S2))
            .pr(px(6.))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(7.))
            .text_color(theme.ink_2)
            .when(bar.phase == Phase::Working, |step| {
                step.child(
                    div()
                        .flex_shrink()
                        .min_w_0()
                        .truncate()
                        .child(bar.step_text()),
                )
            })
            .when(bar.phase != Phase::Working, |step| {
                step.child(
                    div()
                        .flex_shrink()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .overflow_hidden()
                        .child(lead)
                        .children(held)
                        .children(outcome),
                )
            })
            .children(bar.count_text().map(|count| {
                div()
                    .flex_none()
                    .caption()
                    .text_color(theme.ink_3)
                    .child(count)
            }))
            .when(clickable, |step| {
                step.child(
                    svg()
                        .path(icons::CHEVRON_DOWN)
                        .size(px(12.))
                        .flex_none()
                        .text_color(theme.ink_3),
                )
                .cursor_pointer()
                .hover(|style| style.bg(theme.fill_hover))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, _, cx| this.act(BarAction::Step, cx)))
            })
    }

    fn change_chip(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let label = self.bar.change_chip()?;
        let theme = &self.theme;
        let (chip_x, left) = (self.chip_x.clone(), self.left.clone());
        Some(
            div()
                .id("agent-bar-changes")
                .relative()
                .child(
                    gpui::canvas(
                        move |bounds, _, _| chip_x.set(f32::from(bounds.origin.x) - left.get()),
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .flex_none()
                .h(px(22.))
                .pl(px(space::S2))
                .pr(px(6.))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded(px(11.))
                .bg(if self.changes_open {
                    theme.fill_press
                } else {
                    theme.fill
                })
                .caption()
                .strong()
                .text_color(theme.ink)
                .child(label)
                .child(
                    svg()
                        .path(icons::CHEVRON_DOWN)
                        .size(px(12.))
                        .text_color(theme.ink_3),
                )
                .hover(|style| style.bg(theme.fill_press))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, _, cx| this.act(BarAction::Changes, cx))),
        )
    }

    fn close(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .id("agent-bar-close")
            .size(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .hover(|style| style.bg(theme.fill_hover))
            .child(
                svg()
                    .path(icons::CLOSE)
                    .size(px(14.))
                    .text_color(theme.ink_2),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| this.act(BarAction::Dismiss, cx)))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Primary,
    Secondary,
    Ghost,
}

impl Render for AgentBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use BarAction::*;
        let theme = self.theme.clone();
        let phase = self.bar.phase;
        let buttons: Vec<gpui::AnyElement> = match phase {
            Phase::Working | Phase::Waiting => vec![
                self.button(
                    "Take over",
                    Some(icons::HAND),
                    Kind::Secondary,
                    TakeOver,
                    cx,
                )
                .into_any_element(),
                self.button("Stop", Some(icons::STOP), Kind::Ghost, Stop, cx)
                    .into_any_element(),
            ],
            Phase::Driving => vec![
                self.button("Give back", None, Kind::Primary, GiveBack, cx)
                    .into_any_element(),
                self.button("Stop", Some(icons::STOP), Kind::Ghost, Stop, cx)
                    .into_any_element(),
            ],
            Phase::Finished => vec![
                self.button("Receipt", Some(icons::RECEIPT), Kind::Ghost, Receipt, cx)
                    .into_any_element(),
                self.button("Open thread", None, Kind::Secondary, OpenThread, cx)
                    .into_any_element(),
                self.close(cx).into_any_element(),
            ],
            Phase::Failed => vec![
                self.button("Open thread", None, Kind::Secondary, OpenThread, cx)
                    .into_any_element(),
                self.close(cx).into_any_element(),
            ],
        };
        let content = div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(space::S2))
            .pl(px(2.))
            .child(self.who())
            .child(
                div()
                    .flex_none()
                    .max_w(px(260.))
                    .debug_selector(|| "agent-bar-title".into())
                    .truncate()
                    .body()
                    .strong()
                    .text_color(theme.ink)
                    .child(if phase == Phase::Driving {
                        "You're driving".to_owned()
                    } else {
                        self.bar.title.clone()
                    }),
            )
            .child(div().w(px(1.)).h(px(16.)).flex_none().bg(theme.line_strong))
            .child(self.step(cx))
            .children(self.change_chip(cx))
            .child(div().flex_1().min_w(px(space::S2)))
            .children(buttons);
        let content = if motion::reduced() {
            content.into_any_element()
        } else {
            // A state change crossfades the bar's content (spec: 120 ms).
            content
                .with_animation(
                    ElementId::Name(format!("agent-bar-{phase:?}").into()),
                    Animation::new(Duration::from_millis(120)).with_easing(motion::ease_out),
                    |content, t| content.opacity(t),
                )
                .into_any_element()
        };
        div()
            .id("agent-bar")
            .debug_selector(|| "agent-bar".into())
            .relative()
            .w_full()
            .h(px(live::BAR_HEIGHT))
            .font_family(crate::theme::FONT)
            .body()
            .text_color(theme.ink)
            .child({
                let left = self.left.clone();
                gpui::canvas(
                    move |bounds, _, _| left.set(f32::from(bounds.origin.x)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0()
            })
            .child(crate::overlay::body("agent-bar", 0., 0.))
            .child(content)
            // Empty bar space moves the window, as the rest of the chrome does.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    let _ = this
                        .shell
                        .update(cx, |shell, _| shell.grab_window(event, window));
                }),
            )
    }
}
