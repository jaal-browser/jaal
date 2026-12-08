use std::rc::Rc;

use gpui::{AnyElement, App, SharedString, WeakEntity, Window, div, prelude::*, px};
use jaal_engine::Tab;
use serde_json::Value;

use crate::{
    shell::Shell,
    theme::Theme,
};

pub(crate) fn fixture_target(name: &'static str) -> Option<AnyElement> {
    std::env::var_os("JAAL_AI_BROWSER_FIXTURE_URL")?;
    Some(
        gpui::canvas(
            move |bounds, _, _| {
                crate::log(&format!(
                    "ui: browser fixture {name} {} {}",
                    f32::from(bounds.origin.x + bounds.size.width / 2.),
                    f32::from(bounds.origin.y + bounds.size.height / 2.)
                ));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element(),
    )
}

pub(crate) struct TabWork {
    pub tab: Tab,
    pub title: String,
    pub paused: bool,
    pub approvals: Vec<Value>,
    /// The agent's short name and its step title, for the approval card.
    pub agent: String,
    pub step: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    Approve,
    TakeOver,
    Deny,
}

pub(crate) fn work_rows(
    tabs: &[TabWork],
    thread: &str,
    shell: &WeakEntity<Shell>,
    theme: &Theme,
) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    for work in tabs {
        let tab = work.tab;
        let raw = tab.raw();
        let label = if work.paused {
            "You took over"
        } else {
            "Agent tab"
        };
        let mut row = div().flex().items_center().gap(px(10.)).child(
            div()
                .text_color(theme.ink_2)
                .child(format!("{label} · {}", work.title)),
        );
        if work.paused && work.approvals.is_empty() {
            let shell = shell.clone();
            let thread = thread.to_owned();
            row = row.child(
                div()
                    .id(SharedString::from(format!(
                        "give-back-{}-{}",
                        raw.slot, raw.generation
                    )))
                    .cursor_pointer()
                    .px(px(11.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .bg(theme.fill)
                    .hover(|style| style.bg(theme.fill_hover))
                    .child("Give back")
                    .on_click(move |_, _, cx| {
                        let _ = shell.update(cx, |shell, cx| {
                            shell.give_back_browser_tab(&thread, tab, cx)
                        });
                    }),
            );
        }
        rows.push(row.into_any_element());
        for request in &work.approvals {
            let Some(facts) = crate::live_view::facts(request, work.step.as_deref()) else {
                continue;
            };
            let (shell, thread, id) = (shell.clone(), thread.to_owned(), facts.id.clone());
            let decide = Rc::new(move |decision, _: &mut Window, cx: &mut App| {
                let _ = shell.update(cx, |shell, cx| {
                    shell.decide_browser_request(&thread, tab, &id, decision, cx)
                });
            });
            rows.push(
                crate::live_popover::approval_card(&facts, &work.agent, theme, decide, None)
                    .into_any_element(),
            );
        }
    }
    rows
}
