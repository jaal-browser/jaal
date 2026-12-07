use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

use super::super::import::{self, Kind};
use super::super::sound::Sfx;
use super::super::{Setup, and_list, fmt, plural};
use super::{Palette, browser_icon_or_initial, icon, planet, switch};

impl Setup {
    fn source_chips(&self, p: &Palette) -> Vec<AnyElement> {
        self.flow
            .chosen()
            .iter()
            .map(|browser| {
                let profiles = self.flow.chosen_profiles(browser).len();
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(24.))
                    .pl(px(4.))
                    .pr(px(9.))
                    .rounded_full()
                    .bg(p.fill)
                    .text_size(px(12.))
                    .text_color(p.ink_2)
                    .child(browser_icon_or_initial(p, &browser.id, &browser.name, 16.))
                    .child(if profiles > 1 {
                        format!("{} · {profiles} profiles", browser.name)
                    } else {
                        browser.name.clone()
                    })
                    .into_any_element()
            })
            .collect()
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    pub(super) fn choose_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let flow = &self.flow;
        let chosen = flow.chosen();
        let chips = self.source_chips(p);
        let tabs = flow.sum(|profile| profile.tabs.unwrap_or(0));
        let spaces = flow.new_spaces().len() as i64;
        let has_gecko = chosen.iter().any(|browser| browser.is_gecko());
        let mut store_items = std::collections::BTreeMap::new();
        let chrome_ext: i64 = chosen
            .iter()
            .filter(|b| !b.is_gecko() && b.can("extensions"))
            .flat_map(|b| flow.chosen_profiles(b))
            .inspect(|p| {
                for extension in &p.webstore_extensions {
                    store_items.insert(extension.id.as_str(), extension.name.as_str());
                }
            })
            .map(|p| p.extensions.unwrap_or(0))
            .sum();
        let locked: Vec<String> = flow.locked().iter().map(|b| b.name.clone()).collect();
        let open: Vec<String> = chosen
            .iter()
            .filter(|b| b.can("passwords") && !locked.contains(&b.name))
            .map(|b| b.name.clone())
            .collect();
        let can = |kind: Kind| {
            chosen.iter().any(|b| b.can(kind.item()))
                || (kind == Kind::Passwords && !locked.is_empty())
        };
        let mut rows: Vec<(Kind, i64, String, bool)> = Vec::new();
        if can(Kind::Tabs) {
            rows.push((
                Kind::Tabs,
                tabs,
                "Into Today and Pinned. They load when you click them.".into(),
                false,
            ));
        }
        if spaces > 0 {
            let by: Vec<String> = chosen
                .iter()
                .filter(|b| b.can("sidebar") || flow.chosen_profiles(b).len() > 1)
                .map(|b| {
                    if b.can("sidebar") {
                        format!("{}'s spaces", b.name)
                    } else {
                        format!("{}'s profiles", b.name)
                    }
                })
                .collect();
            rows.push((
                Kind::Spaces,
                spaces,
                format!("{} become jaal spaces with their tabs.", and_list(&by)),
                false,
            ));
        }
        if can(Kind::Bookmarks) {
            rows.push((
                Kind::Bookmarks,
                flow.sum(|p| p.bookmarks),
                "Saved in a folder for each browser.".into(),
                false,
            ));
        }
        if can(Kind::History) {
            rows.push((
                Kind::History,
                flow.sum(|p| p.history),
                "Every page they kept.".into(),
                false,
            ));
        }
        if chrome_ext > 0 {
            let note = if store_items.is_empty() {
                "Install from the Chrome Web Store.".into()
            } else {
                let names: Vec<_> = store_items.values().map(|name| name.to_string()).collect();
                format!("Install {} from the Chrome Web Store.", and_list(&names))
            };
            let count = if store_items.is_empty() {
                chrome_ext
            } else {
                store_items.len() as i64
            };
            rows.push((Kind::Extensions, count, note, false));
        }
        if can(Kind::Passwords) {
            let count = flow.sum(|p| p.password_count.unwrap_or(0));
            let note = if !locked.is_empty() {
                format!(
                    "Export a password CSV from {} to bring saved passwords over.{}",
                    and_list(&locked),
                    if open.is_empty() {
                        String::new()
                    } else {
                        format!(" {}'s come straight over.", and_list(&open))
                    }
                )
            } else {
                "Straight over.".into()
            };
            rows.push((Kind::Passwords, count, note, !locked.is_empty()));
        }
        let row_elements = rows.into_iter().map(|(kind, count, note, step)| {
            let on = flow.item(kind);
            let sound = self.hover_sound();
            div()
                .id(SharedString::from(format!("item-{}", kind.item())))
                .min_h(px(46.))
                .py(px(6.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(px(9.))
                .cursor_pointer()
                .hover(|s| s.bg(p.fill_hover))
                .on_hover(move |hovered, _, _| {
                    if *hovered {
                        sound.play(Sfx::Hover);
                    }
                })
                .map(|el| self.act(el, false, cx, move |this, cx| this.toggle_item(kind, cx)))
                .child(
                    div()
                        .size(px(28.))
                        .flex_none()
                        .rounded(px(8.))
                        .bg(p.fill)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(kind.icon(), 16., p.ink_2)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .items_baseline()
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.ink)
                                        .child(kind.name()),
                                )
                                .when(count > 0, |d| {
                                    d.child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.ink_3)
                                            .child(fmt(count)),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(if step && on { p.warn_ink } else { p.ink_3 })
                                .child(note),
                        ),
                )
                .child(switch(p, on))
                .into_any_element()
        });
        let cookies_note = if locked.is_empty() {
            "Browsers keep them to themselves. You'll sign in to sites again.".to_string()
        } else {
            format!(
                "{} locks them to itself. You'll sign in to sites again.",
                and_list(&locked)
            )
        };
        let cookies = div()
            .min_h(px(46.))
            .py(px(6.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .size(px(28.))
                    .flex_none()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.line)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("setup/cookie.svg", 16., p.ink_4)),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.ink_3)
                            .child("Sign-ins and cookies"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(p.ink_3)
                            .child(cookies_note),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(p.ink_3)
                    .px(px(8.))
                    .py(px(1.))
                    .rounded_full()
                    .border_1()
                    .border_color(p.line)
                    .child("Can't"),
            );
        div()
            .flex_1()
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .mb(px(-6.))
                    .child(self.head(p, "What comes over".into(), None)),
            )
            .child(
                div()
                    .flex()
                    .justify_center()
                    .flex_wrap()
                    .gap(px(6.))
                    .mt(px(-4.))
                    .mb(px(6.))
                    .children(chips),
            )
            .child(
                div()
                    .id("items")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(row_elements)
                    .when(has_gecko, |items| {
                        items.child(
                            div()
                                .px(px(10.))
                                .py(px(6.))
                                .text_size(px(12.))
                                .text_color(p.ink_3)
                                .child("Firefox and Zen add-ons need Firefox and cannot be installed in jaal."),
                        )
                    })
                    .child(cookies),
            )
            .child(Self::buttons(vec![
                self.button("back", p, "Back".into(), false, true)
                    .map(|el| self.act(el, false, cx, |this, cx| this.back(cx)))
                    .into_any_element(),
                self.button("bring", p, "Bring them over".into(), true, true)
                    .map(|el| self.act(el, true, cx, |this, cx| this.start_import(cx)))
                    .into_any_element(),
            ]))
            .into_any_element()
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    pub(super) fn coming_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(run) = self.run() {
            let spaces_made: Vec<(String, f32)> = run
                .sidebars()
                .iter()
                .flat_map(|(_, sidebar)| {
                    sidebar.spaces.iter().map(|s| {
                        (
                            s.title.clone(),
                            s.colors
                                .first()
                                .and_then(|h| import::dot_of_hex(h))
                                .map_or(38., |d| d.hue()),
                        )
                    })
                })
                .collect();
            let profile_spaces: Vec<(String, f32)> = self
                .flow
                .new_spaces()
                .into_iter()
                .filter(|(name, _, _)| !name.contains(" space "))
                .enumerate()
                .map(|(i, (name, _, _))| {
                    (
                        name,
                        if i == 0 {
                            38.
                        } else {
                            crate::look::NEW_SPACE_COLORS[(i - 1) % 8].hue()
                        },
                    )
                })
                .collect();
            for kind in [
                Kind::Tabs,
                Kind::Spaces,
                Kind::Bookmarks,
                Kind::History,
                Kind::Extensions,
            ] {
                let count = run.count(kind);
                let asked =
                    self.flow.item(kind) && self.flow.chosen().iter().any(|b| b.can(kind.item()));
                if !asked && !(kind == Kind::Spaces && !profile_spaces.is_empty()) {
                    continue;
                }
                let done = count.finished
                    || (kind == Kind::Spaces
                        && !self.flow.chosen().iter().any(|b| b.can("sidebar"))
                        && !profile_spaces.is_empty());
                let part = if done {
                    1.
                } else if count.total > 0 {
                    let progress = if kind == Kind::Extensions {
                        count.done + count.skipped
                    } else {
                        count.done
                    };
                    (progress as f32 / count.total as f32).min(1.)
                } else {
                    0.
                };
                let value = match kind {
                    Kind::Extensions if done && count.skipped > 0 => {
                        format!(
                            "{} installed, {} already here",
                            fmt(count.done),
                            fmt(count.skipped)
                        )
                    }
                    Kind::Extensions if done => format!("{} installed", fmt(count.done)),
                    Kind::Extensions => format!(
                        "Installing {} of {}",
                        fmt((count.done + count.skipped + 1).min(count.total.max(1))),
                        fmt(count.total)
                    ),
                    Kind::Spaces => {
                        let total =
                            spaces_made.len().max(count.total as usize) + profile_spaces.len();
                        fmt(total as i64)
                    }
                    _ if done => fmt(count.total),
                    _ => format!(
                        "{} of {}",
                        fmt(count.done),
                        fmt(count.total.max(count.done))
                    ),
                };
                let ic = div()
                    .size(px(28.))
                    .flex_none()
                    .rounded(px(8.))
                    .bg(if done { p.ok_fill } else { p.fill })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if done {
                        icon("setup/check.svg", 14., p.ok)
                    } else {
                        icon(kind.icon(), 16., p.ink_2)
                    });
                let extra: AnyElement = if kind == Kind::Spaces {
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(10.))
                        .gap_y(px(4.))
                        .mt(px(5.))
                        .text_size(px(12.))
                        .text_color(p.ink_2)
                        .children(profile_spaces.iter().chain(spaces_made.iter()).map(
                            |(name, hue)| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .child(planet(*hue, 11.))
                                    .child(SharedString::from(name.clone()))
                            },
                        ))
                        .into_any_element()
                } else {
                    div()
                        .h(px(3.))
                        .mt(px(5.))
                        .rounded(px(2.))
                        .bg(p.line)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(part.clamp(0., 1.)))
                                .bg(if done { p.ok } else { p.accent }),
                        )
                        .into_any_element()
                };
                rows.push(
                    div()
                        .flex()
                        .gap(px(12.))
                        .px(px(10.))
                        .py(px(6.))
                        .child(ic)
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .text_color(p.ink)
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(kind.name()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(if done { p.ink_2 } else { p.ink_3 })
                                                .child(value),
                                        ),
                                )
                                .child(extra),
                        )
                        .into_any_element(),
                );
            }
            if self.flow.item(Kind::Passwords) {
                let locked: Vec<String> =
                    self.flow.locked().iter().map(|b| b.name.clone()).collect();
                let open = run.count(Kind::Passwords);
                let open_from: Vec<String> = self
                    .flow
                    .chosen()
                    .iter()
                    .filter(|b| b.can("passwords"))
                    .map(|b| b.name.clone())
                    .collect();
                let text = if !open_from.is_empty() {
                    format!(
                        "{} from {}{}",
                        plural(open.done, "password", "passwords"),
                        and_list(&open_from),
                        if locked.is_empty() {
                            String::new()
                        } else {
                            format!(" · {} next", and_list(&locked))
                        }
                    )
                } else if !locked.is_empty() {
                    format!("{}: one more step, next", and_list(&locked))
                } else {
                    String::new()
                };
                if !text.is_empty() {
                    let next = !locked.is_empty();
                    rows.push(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .px(px(10.))
                            .py(px(6.))
                            .child(
                                div()
                                    .size(px(28.))
                                    .flex_none()
                                    .rounded(px(8.))
                                    .bg(if next { p.warn_fill } else { p.ok_fill })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icon(
                                        if open_from.is_empty() {
                                            "setup/lock.svg"
                                        } else {
                                            "setup/key.svg"
                                        },
                                        16.,
                                        if next { p.warn_ink } else { p.ok },
                                    )),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.ink)
                                    .child("Passwords"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(if next { p.warn_ink } else { p.ink_2 })
                                    .child(text),
                            )
                            .into_any_element(),
                    );
                }
            }
        }
        let failed: Vec<String> = self
            .run()
            .map(|run| {
                run.failed_browsers()
                    .iter()
                    .map(|id| {
                        let name = self.flow.browser(id).map_or(id.as_str(), |browser| browser.name.as_str());
                        match run.failure_reason(id) {
                            "locked" => format!("{name} is still using its files. Close {name}, then try again."),
                            "missing" | "Invalid" => format!("Some of {name}'s profile files could not be found."),
                            "extension_install_failed" => format!("The Chrome Web Store couldn't install every extension from {name}."),
                            "primary_password" => format!("{name} protects its passwords with a Primary Password. Export a CSV from {name} to import them."),
                            _ => format!("jaal couldn't read some of {name}'s things."),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !failed.is_empty() {
            rows.push(
                div()
                    .flex()
                    .items_start()
                    .gap(px(12.))
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(9.))
                    .bg(p.warn_fill)
                    .child(icon("setup/lock.svg", 16., p.warn_ink))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .text_size(px(12.5))
                            .text_color(p.warn_ink)
                            .children(failed.into_iter().map(|message| div().child(message)))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(10.))
                                    .child(self.link("retry", p, "Try again", 12.5).map(|el| {
                                        self.act(el, false, cx, |this, cx| this.retry_import(cx))
                                    }))
                                    .child(
                                        self.link(
                                            "files-instead",
                                            p,
                                            "Import a file instead",
                                            12.5,
                                        )
                                        .map(|el| {
                                            self.act(el, false, cx, |this, cx| this.choose_csv(cx))
                                        }),
                                    ),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let sub = if self.import_finished()
            && self
                .run()
                .is_some_and(|run| run.failed_browsers().is_empty())
        {
            "Everything is in."
        } else {
            "Keep going. It finishes in the background."
        };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(self.head(p, "Coming over".into(), Some(sub.into())))
            .child(
                div()
                    .flex()
                    .justify_center()
                    .flex_wrap()
                    .gap(px(6.))
                    .mt(px(-6.))
                    .mb(px(10.))
                    .children(self.source_chips(p)),
            )
            .child(div().flex_1().flex().flex_col().gap(px(4.)).children(rows))
            .child(Self::buttons(vec![
                self.button("continue", p, "Continue".into(), true, true)
                    .map(|el| self.act(el, true, cx, |this, cx| this.next(cx)))
                    .into_any_element(),
            ]))
            .into_any_element()
    }
}
