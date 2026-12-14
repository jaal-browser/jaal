use super::*;
use crate::theme::{MONO, Theme, TypeScale};
use gpui::{AnyElement, SharedString, div, prelude::*, px};

/// The tallest a script's box grows before it scrolls.
const CODE_HEIGHT: f32 = 240.;

fn operation(request: &Request) -> String {
    let short = |text: &str| text.chars().take(140).collect();
    match request {
        Request::Exec { task, .. } => short(task),
        Request::Tool { name, .. } => format!("Run {name} in the Agent profile"),
        Request::SessionSteer { .. } => "Steer the outside session".into(),
        Request::SessionQueue { text, .. } => short(text),
        Request::SecretSet { name, .. } => short(&format!("Keep a secret named {name}")),
        _ => "Allow an outside request".into(),
    }
}

/// What the request will do. A script shows whole, so the user reads every
/// line before approving it.
fn request_detail(request: &Request, theme: &Theme) -> AnyElement {
    let Request::Repl { code, .. } = request else {
        return div()
            .text_color(theme.ink_2)
            .child(operation(request))
            .into_any_element();
    };
    div()
        .id("outside-repl-code")
        .max_h(px(CODE_HEIGHT))
        .overflow_y_scroll()
        .p(px(6.))
        .rounded(px(6.))
        .border_1()
        .border_color(theme.line)
        .bg(theme.fill)
        .font_family(MONO)
        .text_color(theme.ink)
        .child(code.replace('\t', "    "))
        .into_any_element()
}

impl Shell {
    pub(in crate::shell) fn outside_pairing_card(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some(task) = &self.outside_agents.pending_task {
            let theme = &self.theme;
            let client = self.outside_agents.connected.get(&task.caller.pairing)?;
            return Some(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(10.))
                    .rounded(px(10.))
                    .bg(theme.raised)
                    .text_color(theme.ink)
                    .caption()
                    .child(format!("Approve task for {}?", label(&client.executable)))
                    .child(request_detail(&task.request, theme))
                    .children(
                        [("Approve once", true), ("Refuse task", false)]
                            .into_iter()
                            .map(|(title, approve)| {
                                div()
                                    .id(title)
                                    .cursor_pointer()
                                    .rounded(px(6.))
                                    .relative()
                                    .p(px(5.))
                                    .bg(theme.fill)
                                    .hover(|style| style.bg(theme.fill_hover))
                                    .child(title)
                                    .children(crate::thread_browser_view::fixture_target(
                                        if approve {
                                            "task-approve"
                                        } else {
                                            "task-refuse"
                                        },
                                    ))
                                    .on_click(cx.listener(move |shell, _, _, cx| {
                                        shell.decide_outside_task(approve, cx)
                                    }))
                            }),
                    )
                    .into_any_element(),
            );
        }
        let pending = self.outside_agents.pending.as_ref()?;
        let theme = &self.theme;
        let actions = [
            ("Allow read and act", Some(Access::ReadAndAct)),
            ("Allow read only", Some(Access::Read)),
            ("Refuse", None),
        ];
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(10.))
                .rounded(px(10.))
                .bg(theme.raised)
                .text_color(theme.ink)
                .caption()
                .child(format!("Pair {}", label(&pending.executable)))
                .child(
                    div()
                        .whitespace_normal()
                        .text_color(theme.ink_2)
                        .child(pending.executable.clone()),
                )
                .child(
                    div()
                        .text_color(theme.ink_2)
                        .child("Agent profile · Agents space"),
                )
                .child(div().text_color(theme.ink_2).child("Any website"))
                .child(
                    div()
                        .text_color(theme.ink_2)
                        .child("Access expires after 30 days of inactivity"),
                )
                .children(actions.into_iter().map(|(title, access)| {
                    div()
                        .id(SharedString::from(title))
                        .cursor_pointer()
                        .rounded(px(6.))
                        .relative()
                        .px(px(6.))
                        .py(px(4.))
                        .bg(theme.fill)
                        .hover(|style| style.bg(theme.fill_hover))
                        .child(title)
                        .children(crate::thread_browser_view::fixture_target(match access {
                            Some(Access::ReadAndAct) => "pair-allow",
                            Some(Access::Read) => "pair-read",
                            None => "pair-refuse",
                        }))
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            shell.decide_outside_pairing(access, cx)
                        }))
                }))
                .into_any_element(),
        )
    }
}
