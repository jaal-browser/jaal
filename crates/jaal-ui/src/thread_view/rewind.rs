use gpui::{Context, IntoElement, div, prelude::*, px};
use jiff::{Span, Timestamp, Zoned, tz::TimeZone};
use serde::Deserialize;

use super::ThreadView;
use crate::{
    favicons, icons,
    theme::{size, space},
    ui,
};

#[derive(Deserialize)]
struct Excerpt {
    title: String,
    url: String,
    time: i64,
    excerpt: String,
}

impl Excerpt {
    fn presented_time(&self, zone: &TimeZone, now: Timestamp) -> String {
        let Ok(time) = Timestamp::from_millisecond(self.time) else {
            return self.time.to_string();
        };
        let at = time.to_zoned(zone.clone());
        let today = now.to_zoned(zone.clone()).date();
        let day = if at.date() == today {
            "Today".into()
        } else if today.checked_add(Span::new().days(-1)).ok() == Some(at.date()) {
            "Yesterday".into()
        } else {
            at.strftime("%b %-d, %Y").to_string()
        };
        format!("{day} {}", at.strftime("%-I:%M %p"))
    }

    fn host(&self) -> String {
        url::Url::parse(&self.url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_default()
    }
}

impl ThreadView {
    pub(super) fn rewind_receipt(
        &self,
        index: usize,
        text: &str,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let rows = serde_json::from_str::<Vec<Excerpt>>(text).unwrap_or_default();
        let expandable = rows.len() > 3;
        let expanded = self.expanded_rewind.contains(&index);
        let count = rows.len();
        let noun = if count == 1 { "page" } else { "pages" };
        let label = format!("From Rewind · {count} {noun}");
        let header = if expandable {
            ui::Button::ghost(("rewind-toggle", index), label, theme)
                .icon(if expanded {
                    icons::CHEVRON_DOWN
                } else {
                    icons::CHEVRON
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.expanded_rewind.remove(&index) {
                        this.expanded_rewind.insert(index);
                    }
                    cx.notify();
                }))
                .into_any_element()
        } else {
            ui::section_header(label, theme).into_any_element()
        };
        let now = Zoned::now();
        let visible = !expandable || expanded;
        if visible && count > 0 && std::env::var_os("JAAL_AI_REWIND_FIXTURE").is_some() {
            crate::log("ui: Rewind excerpts rendered in the thread");
        }
        div()
            .id(("rewind-receipt", index))
            .px(px(space::S4))
            .child(header)
            .when(visible, |receipt| {
                receipt.children(rows.into_iter().enumerate().map(|(row, excerpt)| {
                    let icon = self.shell.upgrade().map_or_else(
                        || favicons::render(None, favicons::Ground::of(theme), size::ICON),
                        |shell| shell.read(cx).rewind_page_icon(&excerpt.url, theme),
                    );
                    let caption = format!(
                        "{} · {}",
                        excerpt.host(),
                        excerpt.presented_time(now.time_zone(), now.timestamp())
                    );
                    let url = excerpt.url;
                    let shell = self.shell.clone();
                    ui::excerpt_row(
                        ("rewind-page", row),
                        icon,
                        excerpt.title,
                        caption,
                        excerpt.excerpt,
                        theme,
                        move |_, _, cx| {
                            if url::Url::parse(&url)
                                .is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
                            {
                                let _ = shell.update(cx, |shell, cx| {
                                    shell.hide_thread(false, cx);
                                    shell.open_tab(&url, cx);
                                });
                            }
                        },
                    )
                }))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_rows_preserve_the_sent_title_host_time_and_excerpt() {
        let sent = serde_json::json!([{
            "visit": 1,
            "title": "Translation lookaside buffers",
            "url": "https://example.test/notes",
            "time": 1796733600000_i64,
            "space": 2,
            "excerpt": format!("TLBs cache translations.\n{}", "More detail. ".repeat(24)),
        }]);
        let rows: Vec<Excerpt> = serde_json::from_str(&sent.to_string()).expect("sent receipt");
        let [row] = rows.as_slice() else {
            panic!("expected one row")
        };
        let zone = TimeZone::fixed(jiff::tz::Offset::from_hours(-5).expect("offset"));
        let now: Timestamp = "2026-12-08T23:00:00Z".parse().expect("fixture time");
        assert_eq!(row.title, sent[0]["title"].as_str().expect("sent title"));
        assert_eq!(row.host(), "example.test");
        assert_eq!(row.time, sent[0]["time"].as_i64().expect("sent time"));
        assert_eq!(row.presented_time(&zone, now), "Today 7:40 AM");
        assert_eq!(
            row.excerpt,
            sent[0]["excerpt"].as_str().expect("sent excerpt")
        );
    }
}
