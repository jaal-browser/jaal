use gpui::{AnyElement, FontWeight, SharedString, WeakEntity, div, prelude::*, px};
use jaal_engine::Tab;
use serde_json::Value;

use crate::{shell::Shell, theme::Theme};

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
            let Some(id) = request["id"].as_str() else {
                continue;
            };
            let Some(url) = request["url"].as_str() else {
                continue;
            };
            let method = request["method"].as_str().unwrap_or("Send");
            let fields = request["fields"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|field| {
                    Some(div().child(format!(
                        "{} · {}",
                        field["name"].as_str()?,
                        field["value"].as_str()?
                    )))
                });
            let actions = [
                ("Approve once", Decision::Approve),
                ("Take over", Decision::TakeOver),
                ("Deny", Decision::Deny),
            ]
            .into_iter()
            .map(|(label, decision)| {
                let shell = shell.clone();
                let thread = thread.to_owned();
                let id = id.to_owned();
                div()
                    .id(SharedString::from(format!("browser-approval-{id}-{label}")))
                    .relative()
                    .cursor_pointer()
                    .px(px(11.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .bg(theme.fill)
                    .hover(|style| style.bg(theme.fill_hover))
                    .child(label)
                    .when(decision == Decision::Approve, |button| {
                        button.children(fixture_target("approve"))
                    })
                    .on_click(move |_, _, cx| {
                        let _ = shell.update(cx, |shell, cx| {
                            shell.decide_browser_request(&thread, tab, &id, decision, cx)
                        });
                    })
            });
            rows.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(theme.line)
                    .p(px(14.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Approve browser request?"),
                    )
                    .child(format!("{method} {url}"))
                    .children(
                        request["button"]
                            .as_str()
                            .filter(|text| !text.is_empty())
                            .map(|text| {
                                div()
                                    .text_color(theme.ink_2)
                                    .child(format!("Button · {text}"))
                            }),
                    )
                    .children(request["worker"].as_str().map(|worker| {
                        div()
                            .text_color(theme.ink_2)
                            .child(format!("Service worker · {worker}"))
                    }))
                    .children(fields)
                    .child(div().flex().gap(px(8.)).children(actions))
                    .into_any_element(),
            );
        }
    }
    rows
}
