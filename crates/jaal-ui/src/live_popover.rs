//! The live view's popovers over the page: the approval card at the held
//! button, and the change list under the bar's "N changes" chip. In the
//! shared overlay they draw in the shell's window; otherwise each is a
//! child window, as menus over the page are.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, App, Context, Div, FocusHandle, Focusable, KeyDownEvent, SharedString,
    WeakEntity, Window, div, prelude::*, px, svg,
};
use jaal_engine::Tab;

use crate::icons;
use crate::live_view::{CARD_WIDTH, Change, Facts};
use crate::motion;
use crate::shell::Shell;
use crate::theme::{LiveType, Theme, TypeScale, radius, space};
use crate::thread_browser_view::Decision;

pub(crate) const CHANGES_WIDTH: f32 = 440.;
/// Room around a popover's box for its shadow, in its own window.
pub(crate) const MARGIN: f32 = 24.;
const TIP: f32 = 14.;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Content {
    /// The card, where its tip points (x in the card), and whether it
    /// opened below the button.
    Approval {
        thread: String,
        agent: String,
        facts: Facts,
        tip: f32,
        below: bool,
    },
    Changes {
        agent: String,
        rows: Vec<Change>,
    },
}

pub(crate) struct LivePopover {
    shell: WeakEntity<Shell>,
    tab: Tab,
    content: Content,
    theme: Theme,
    focus: FocusHandle,
    buttons: [FocusHandle; 3],
}

impl Focusable for LivePopover {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl LivePopover {
    pub fn new(
        shell: WeakEntity<Shell>,
        tab: Tab,
        content: Content,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            shell,
            tab,
            content,
            theme,
            focus: cx.focus_handle(),
            buttons: [0, 1, 2].map(|index| cx.focus_handle().tab_index(index).tab_stop(true)),
        }
    }

    pub fn content(&self) -> &Content {
        &self.content
    }

    pub fn set(&mut self, content: Content, theme: Theme, cx: &mut Context<Self>) {
        if self.content != content || self.theme != theme {
            self.content = content;
            self.theme = theme;
            cx.notify();
        }
    }

    /// Focus goes to the card itself, never a button, so Enter can't
    /// approve by accident.
    pub fn focus_card(&self, window: &mut Window) {
        window.focus(&self.focus);
    }

    fn decide(&self, decision: Decision, cx: &mut App) {
        let tab = self.tab;
        if let Content::Approval { thread, facts, .. } = &self.content {
            let (thread, id) = (thread.clone(), facts.id.clone());
            let _ = self.shell.update(cx, |shell, cx| {
                shell.decide_browser_request(&thread, tab, &id, decision, cx)
            });
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match key {
            // Esc hides the card and leaves the request held; the bar
            // still says "Needs you". It closes the change list.
            "escape" => {
                let tab = self.tab;
                let _ = self
                    .shell
                    .update(cx, |shell, cx| shell.close_live_popover(tab, true, cx));
            }
            "tab" if matches!(self.content, Content::Approval { .. }) => {
                let focused = self.buttons.iter().position(|b| b.is_focused(window));
                let next = match (focused, event.keystroke.modifiers.shift) {
                    (None, false) => 0,
                    (None, true) => 2,
                    (Some(index), false) => (index + 1) % 3,
                    (Some(index), true) => (index + 2) % 3,
                };
                window.focus(&self.buttons[next]);
                cx.notify();
            }
            "enter" | "space" => {
                let decision = match self.buttons.iter().position(|b| b.is_focused(window)) {
                    Some(0) => Decision::Approve,
                    Some(1) => Decision::TakeOver,
                    Some(2) => Decision::Deny,
                    _ => return,
                };
                self.decide(decision, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

/// The card's box and contents, without its tip. The thread page shows
/// the same card in its flow; `focus` is the popover's, for keyboard use.
pub(crate) fn approval_card(
    facts: &Facts,
    agent: &str,
    theme: &Theme,
    decide: Rc<dyn Fn(Decision, &mut Window, &mut App)>,
    focus: Option<(&[FocusHandle; 3], &Window)>,
) -> Div {
    let ring =
        |index: usize| focus.is_some_and(|(buttons, window)| buttons[index].is_focused(window));
    let button = |index: usize, label: &'static str, decision: Decision| {
        let decide = decide.clone();
        let (fill, ink) = match decision {
            Decision::Approve => (theme.accent, theme.on_accent),
            Decision::TakeOver => (theme.fill, theme.ink),
            Decision::Deny => (gpui::transparent_black().into(), theme.danger),
        };
        div()
            .id(SharedString::from(format!("approval-{}-{label}", facts.id)))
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
            .when(decision == Decision::Deny, |button| button.medium())
            .when_some(focus, |button, (buttons, _)| {
                button.track_focus(&buttons[index])
            })
            .when(ring(index), |button| {
                button.border_2().border_color(theme.accent).px(px(10.))
            })
            .when(decision == Decision::TakeOver, |button| {
                button.child(svg().path(icons::HAND).size(px(14.)).text_color(ink))
            })
            .child(label)
            .when(decision == Decision::Approve, |button| {
                // The thread page's copy keeps the name the checks used first.
                button.children(crate::thread_browser_view::fixture_target(
                    if focus.is_some() {
                        "card-approve"
                    } else {
                        "approve"
                    },
                ))
            })
            .hover(move |style| match decision {
                Decision::Approve => style.opacity(0.9),
                Decision::TakeOver => style.bg(theme.fill_press),
                Decision::Deny => style.bg(theme.danger_fill),
            })
            .active(|style| style.opacity(0.8))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                decide(decision, window, cx);
            })
    };
    let row = |label: String, value: gpui::AnyElement| {
        div()
            .flex()
            .gap(px(space::S3))
            .child(
                div()
                    .w(px(84.))
                    .flex_none()
                    .text_color(theme.ink_3)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(value))
    };
    let site = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            svg()
                .path(icons::LOCK)
                .size(px(12.))
                .text_color(theme.ink_3),
        )
        .child(div().truncate().child(facts.site.clone()))
        .into_any_element();
    let (method, path) = facts
        .request
        .split_once(' ')
        .unwrap_or((facts.request.as_str(), ""));
    div()
        .w(px(CARD_WIDTH))
        .p(px(space::S4))
        .flex()
        .flex_col()
        .rounded(px(radius::LARGE))
        .bg(theme.popover)
        .border_1()
        .border_color(theme.glass_edge)
        .shadow(theme.glass_shadow.clone())
        .text_color(theme.ink)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .caption()
                .text_color(theme.ink_3)
                .child(
                    div()
                        .h(px(18.))
                        .px(px(7.))
                        .flex()
                        .items_center()
                        .rounded(px(9.))
                        .bg(theme.wait_fill)
                        .text_color(theme.wait_ink)
                        .pill()
                        .child("Needs you"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .min_w_0()
                        .child(format!("{agent} wants to press"))
                        .child(
                            div()
                                .truncate()
                                .strong()
                                .text_color(theme.ink)
                                .child(facts.held.clone()),
                        ),
                ),
        )
        .child(
            div()
                .mt(px(10.))
                .mb(px(space::S3))
                .question()
                .child(facts.question.clone()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(space::S2))
                .fact()
                .child(row("Site".into(), site))
                .children(facts.rows.iter().map(|(label, values)| {
                    let value = match values.as_slice() {
                        [value] => div().truncate().child(value.clone()),
                        values => div().flex().flex_wrap().gap(px(space::S1)).children(
                            values
                                .iter()
                                .map(|value| crate::ui::chip(value.clone(), theme)),
                        ),
                    };
                    row(label.clone(), value.into_any_element())
                })),
        )
        .child(
            div()
                .mt(px(space::S3))
                .py(px(space::S2))
                .px(px(10.))
                .rounded(px(radius::MEDIUM))
                .bg(theme.fill_hover)
                .request_line()
                .text_color(theme.ink_3)
                .flex()
                .gap(px(6.))
                .overflow_hidden()
                .child(
                    div()
                        .flex_none()
                        .strong()
                        .text_color(theme.ink_2)
                        .child(method.to_owned()),
                )
                .child(div().truncate().child(path.to_owned())),
        )
        .child(
            div()
                .mt(px(space::S4))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(button(0, "Approve once", Decision::Approve))
                .child(button(1, "Take over", Decision::TakeOver))
                .child(div().flex_1())
                .child(button(2, "Deny", Decision::Deny)),
        )
        .child(
            div()
                .mt(px(space::S3))
                .mx(px(-space::S4))
                .mb(px(-space::S4))
                .px(px(space::S4))
                .py(px(10.))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .border_t_1()
                .border_color(theme.line)
                .caption()
                .text_color(theme.ink_3)
                .child(
                    svg()
                        .path(icons::SHIELD)
                        .size(px(14.))
                        .flex_none()
                        .text_color(theme.ink_3),
                )
                .child("If the site, the account or what's sent changes, jaal asks again."),
        )
}

fn change_list(rows: &[Change], agent: &str, theme: &Theme) -> Div {
    let entries = rows.iter().enumerate().map(|(index, change)| {
        let head = div()
            .flex()
            .child(div().strong().child(change.label.clone()))
            .children(
                change
                    .note
                    .as_ref()
                    .map(|note| div().text_color(theme.ink_2).child(format!(", {note}"))),
            );
        let before = change.before.as_ref().map(|before| {
            div()
                .truncate()
                .text_color(theme.ink_3)
                .line_through()
                .child(before.clone())
        });
        let after = (!change.kept.is_empty() || !change.added.is_empty()).then(|| {
            div()
                .flex()
                .min_w_0()
                .overflow_hidden()
                .text_color(theme.ink)
                .when(!change.kept.is_empty(), |line| {
                    line.child(div().truncate().child(change.kept.clone()))
                })
                .when(!change.added.is_empty(), |line| {
                    line.child(
                        div()
                            .flex_none()
                            .px(px(2.))
                            .rounded(px(3.))
                            .bg(theme.accent_fill)
                            .child(change.added.lines().next().unwrap_or_default().to_owned()),
                    )
                })
        });
        div()
            .flex()
            .gap(px(10.))
            .px(px(4.))
            .py(px(space::S2))
            .when(index > 0, |row| row.border_t_1().border_color(theme.line))
            .child(
                svg()
                    .path(icons::PENCIL)
                    .size(px(14.))
                    .mt(px(3.))
                    .flex_none()
                    .text_color(theme.ink_3),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .fact()
                    .child(head)
                    .children(before)
                    .children(after),
            )
    });
    div()
        .w(px(CHANGES_WIDTH))
        .p(px(space::S3))
        .flex()
        .flex_col()
        .rounded(px(radius::LARGE))
        .bg(theme.menu)
        .border_1()
        .border_color(theme.glass_edge)
        .shadow(theme.glass_shadow.clone())
        .text_color(theme.ink)
        .child(
            div()
                .mx(px(4.))
                .mb(px(space::S2))
                .caption()
                .strong()
                .text_color(theme.ink_3)
                .child(format!("Since {agent} paused, you changed")),
        )
        .children(entries)
        .child(
            div()
                .mt(px(4.))
                .mx(px(-space::S3))
                .mb(px(-space::S3))
                .px(px(space::S4))
                .py(px(10.))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .rounded_b(px(radius::LARGE))
                .border_t_1()
                .border_color(theme.line)
                .bg(theme.fill_hover)
                .caption()
                .text_color(theme.ink_3)
                .child(
                    svg()
                        .path(icons::EYE)
                        .size(px(14.))
                        .flex_none()
                        .text_color(theme.ink_3),
                )
                .child(format!(
                    "{agent} gets this list and a fresh look at the page."
                )),
        )
}

impl Render for LivePopover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let body = match &self.content {
            Content::Approval {
                agent,
                facts,
                tip,
                below,
                ..
            } => {
                let this = cx.entity().downgrade();
                let decide: Rc<dyn Fn(Decision, &mut Window, &mut App)> =
                    Rc::new(move |decision, _, cx| {
                        let _ = this.update(cx, |popover, cx| popover.decide(decision, cx));
                    });
                let card =
                    approval_card(facts, agent, &theme, decide, Some((&self.buttons, window)));
                // The tip: a square turned 45°, drawn as a filled triangle
                // in the card's color pointing at the held button.
                let tip = svg()
                    .path(if *below {
                        icons::TIP_UP
                    } else {
                        icons::TIP_DOWN
                    })
                    .absolute()
                    .left(px(tip - TIP / 2.))
                    .when(*below, |tip| tip.top(px(-TIP / 2. + 1.)))
                    .when(!*below, |tip| tip.bottom(px(-TIP / 2. + 1.)))
                    .size(px(TIP))
                    .text_color(theme.popover);
                div().relative().child(card).child(tip)
            }
            Content::Changes { agent, rows } => div().child(change_list(rows, agent, &theme)),
        };
        let body = div()
            .id("live-popover")
            .debug_selector(|| "live-popover".into())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .font_family(crate::theme::FONT)
            .body()
            .child(crate::overlay::body("live-popover", radius::LARGE, 0.))
            .child(body);
        if motion::reduced() {
            return div().p(px(MARGIN)).child(body).into_any_element();
        }
        // Opens from its tip or chip: opacity and a small rise (spec: 160 ms).
        div()
            .p(px(MARGIN))
            .child(body.with_animation(
                "live-popover-open",
                Animation::new(Duration::from_millis(160)).with_easing(motion::ease_out),
                |body, t| body.opacity(t).mt(px((1. - t) * 4.)),
            ))
            .into_any_element()
    }
}
