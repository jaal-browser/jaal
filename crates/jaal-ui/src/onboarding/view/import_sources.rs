use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

use super::super::import::{self, Browser};
use super::super::sound::Sfx;
use super::super::{Setup, and_list, plural};
use super::{
    COMPUTER, OTHER_COMPUTER, Palette, badge, browser_icon_or_initial, checkbox, icon,
    initial_avatar, ring,
};

impl Setup {
    fn source_meta(&self, browser: &Browser) -> (Option<Vec<String>>, String) {
        let when = import::when(browser.last_active, import::now_seconds());
        let with_when = |text: String| {
            if when.is_empty() {
                text
            } else {
                format!("{text} · {when}")
            }
        };
        if let Some(spaces) = browser.spaces.filter(|_| browser.can("sidebar")) {
            return (None, with_when(plural(spaces as i64, "space", "spaces")));
        }
        if browser.profiles.len() > 1 {
            let names: Vec<String> = browser.profiles.iter().map(|p| p.name.clone()).collect();
            return (Some(names.clone()), with_when(and_list(&names)));
        }
        (None, with_when("1 profile".into()))
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    pub(super) fn import_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.scanning {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .child(self.head(p, "Looking for your browsers…".into(), None))
                .into_any_element();
        }
        if self.flow.show_files {
            return self.nothing_found(p, cx);
        }
        let chosen = self.flow.chosen();
        let last = self.flow.sources.last_used_browser.clone();
        let mut cards = Vec::new();
        for browser in &self.flow.sources.browsers {
            let on = chosen.iter().any(|b| b.id == browser.id);
            let (avatars, meta) = self.source_meta(browser);
            let id = browser.id.clone();
            let sound = self.hover_sound();
            let row = div()
                .id(SharedString::from(format!("src-{}", browser.id)))
                .h(px(40.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(12.))
                .cursor_pointer()
                .on_hover(move |hovered, _, _| {
                    if *hovered {
                        sound.play(Sfx::Hover);
                    }
                })
                .map(|el| self.act(el, false, cx, move |this, cx| this.toggle_browser(&id, cx)))
                .child(browser_icon_or_initial(p, &browser.id, &browser.name, 26.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.ink)
                                .child(SharedString::from(browser.name.clone())),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(12.))
                                .text_color(p.ink_3)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .when_some(avatars, |d, names| {
                                    d.child(div().flex().children(names.iter().enumerate().map(
                                        |(i, n)| {
                                            div()
                                                .when(i > 0, |d| d.ml(px(-4.)))
                                                .rounded_full()
                                                .shadow(vec![ring(p.ring_bg, 1.5)])
                                                .child(initial_avatar(n, 16.))
                                        },
                                    )))
                                })
                                .child(div().min_w_0().truncate().child(meta)),
                        ),
                )
                .when(last.as_deref() == Some(browser.id.as_str()), |d| {
                    d.child(badge("Used last", p.accent_ink, p.accent_fill))
                })
                .when(browser.id == "arc", |d| {
                    d.child(badge("Stops Dec 22", p.warn_ink, p.warn_fill))
                })
                .child(checkbox(p, on, 18.));
            let profiles = (on && browser.profiles.len() > 1).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .pb(px(6.))
                    .children(browser.profiles.iter().map(|profile| {
                        let picked = self
                            .flow
                            .profiles
                            .contains(&(browser.id.clone(), profile.dir.clone()));
                        let (b, d) = (browser.id.clone(), profile.dir.clone());
                        let count = profile
                            .tabs
                            .map(|tabs| plural(tabs, "tab", "tabs"))
                            .or_else(|| {
                                (profile.bookmarks >= 0)
                                    .then(|| plural(profile.bookmarks, "bookmark", "bookmarks"))
                            })
                            .unwrap_or_default();
                        let sound = self.hover_sound();
                        div()
                            .id(SharedString::from(format!(
                                "prof-{}-{}",
                                browser.id, profile.dir
                            )))
                            .h(px(30.))
                            .pl(px(50.))
                            .pr(px(14.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .hover(|s| s.bg(p.fill_hover))
                            .on_hover(move |hovered, _, _| {
                                if *hovered {
                                    sound.play(Sfx::Hover);
                                }
                            })
                            .map(|el| {
                                self.act(el, false, cx, move |this, cx| {
                                    this.toggle_profile(&b, &d, cx)
                                })
                            })
                            .child(initial_avatar(&profile.name, 18.))
                            .child(
                                div()
                                    .max_w(px(110.))
                                    .min_w_0()
                                    .truncate()
                                    .text_color(p.ink)
                                    .child(SharedString::from(profile.name.clone())),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(p.ink_3)
                                    .child(SharedString::from(profile.email.clone())),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.5))
                                    .text_color(p.ink_3)
                                    .child(count),
                            )
                            .child(checkbox(p, picked, 16.))
                    }))
            });
            cards.push(
                div()
                    .rounded(px(10.))
                    .bg(p.tile)
                    .border_1()
                    .border_color(if on { p.accent } else { p.tile_edge })
                    .hover(|s| s.bg(p.tile_hover))
                    .child(row)
                    .children(profiles),
            );
        }
        let found: Vec<&str> = self
            .flow
            .sources
            .browsers
            .iter()
            .map(|b| b.id.as_str())
            .collect();
        let missing: Vec<String> = [
            ("brave", "Brave"),
            ("opera", "Opera"),
            ("vivaldi", "Vivaldi"),
            ("edge", "Edge"),
            ("firefox", "Firefox"),
        ]
        .iter()
        .filter(|(id, _)| !found.contains(id))
        .take(2)
        .map(|(_, name)| name.to_string())
        .collect();
        let locked: Vec<String> = self.flow.locked().iter().map(|b| b.name.clone()).collect();
        let mut what = Vec::new();
        if !locked.is_empty() {
            what.push(format!(
                "{} {} passwords, so they take one more step.",
                and_list(&locked),
                if locked.len() > 1 {
                    "lock their"
                } else {
                    "locks its"
                }
            ));
        } else if chosen.iter().any(|browser| browser.can("passwords")) {
            what.push("Passwords come straight over.".into());
        }
        what.push("Sign-ins stay behind.".into());
        let label = match chosen.len() {
            0 => "Pick a browser".to_string(),
            1 => format!("Bring over from {}", chosen[0].name),
            n => format!("Bring over from {n} browsers"),
        };
        let any = !chosen.is_empty();
        div()
            .flex_1()
            .flex()
            .flex_col()
            .min_h_0()
            .child(self.head(
                p,
                "Bring your things".into(),
                Some(format!(
                    "Found on this {COMPUTER}. jaal reads them here; nothing is uploaded."
                )),
            ))
            .child(
                div()
                    .id("sources")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .p(px(2.))
                            .children(cards),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .gap(px(4.))
                            .text_size(px(12.))
                            .text_color(p.ink_3)
                            .when(!missing.is_empty(), |d| {
                                d.child(format!(
                                    "{} {} on this {COMPUTER} ·",
                                    and_list(&missing),
                                    if missing.len() > 1 { "aren't" } else { "isn't" }
                                ))
                            })
                            .child(
                                self.link("import-file", p, "Import a file", 12.).map(|el| {
                                    self.act(el, false, cx, |this, cx| this.show_files(cx))
                                }),
                            ),
                    )
                    .when(any, |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(2.))
                                .text_center()
                                .child(
                                    div()
                                        .max_w(px(400.))
                                        .text_size(px(12.))
                                        .line_height(px(17.))
                                        .text_color(p.ink_3)
                                        .child(what.join(" ")),
                                )
                                .child(
                                    self.link("choose", p, "Choose what comes over", 12.5).map(
                                        |el| self.act(el, false, cx, |this, cx| this.choose(cx)),
                                    ),
                                ),
                        )
                    }),
            )
            .child(Self::buttons(vec![
                self.button("fresh", p, "Start fresh".into(), false, true)
                    .map(|el| self.act(el, false, cx, |this, cx| this.start_fresh(cx)))
                    .into_any_element(),
                self.button("bring", p, label, true, any)
                    .map(|el| {
                        self.act(el, true, cx, move |this, cx| {
                            if any {
                                this.start_import(cx)
                            }
                        })
                    })
                    .into_any_element(),
            ]))
            .into_any_element()
    }

    fn nothing_found(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let file_row =
            |id: &'static str, ic: &'static str, name: &'static str, detail: &'static str| {
                let sound = self.hover_sound();
                div()
                    .id(id)
                    .w_full()
                    .h(px(50.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .rounded(px(10.))
                    .bg(p.tile)
                    .border_1()
                    .border_color(p.tile_edge)
                    .hover(|s| s.bg(p.tile_hover))
                    .cursor_pointer()
                    .on_hover(move |hovered, _, _| {
                        if *hovered {
                            sound.play(Sfx::Hover);
                        }
                    })
                    .child(icon(ic, 16., p.ink_2))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.ink)
                                    .child(name),
                            )
                            .child(div().text_size(px(12.)).text_color(p.ink_3).child(detail)),
                    )
                    .child(icon("setup/chevron.svg", 16., p.ink_4))
            };
        let found = !self.flow.sources.browsers.is_empty();
        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(self.head(
                p,
                if found { "Import a file".into() } else { "Nothing to bring over".into() },
                Some(if found {
                    format!("From a browser on another {OTHER_COMPUTER}, or a password manager.")
                } else {
                    format!("jaal didn't find another browser on this {COMPUTER}.")
                }),
            ))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .size(px(64.))
                            .rounded(px(18.))
                            .bg(p.fill)
                            .mt(px(4.))
                            .mb(px(10.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("setup/inbox.svg", 28., p.ink_3)),
                    )
                    .child(file_row("file-bookmarks", "setup/bookmark.svg", "Bookmarks from a file", "An HTML file any browser can export"))
                    .child(
                        file_row("file-passwords", "setup/key.svg", "Passwords from a file", "A CSV from a browser or a password manager")
                            .map(|el| self.act(el, false, cx, |this, cx| this.choose_csv(cx))),
                    )
                    .child(
                        div()
                            .mt(px(10.))
                            .max_w(px(340.))
                            .text_center()
                            .text_size(px(12.))
                            .text_color(p.ink_3)
                            .child("Moving from another PC? Export there, then come back here, or use \"Import from another browser\" in the command bar."),
                    ),
            )
            .child(Self::buttons(vec![
                self.button("fresh", p, "Start fresh".into(), true, true)
                    .map(|el| self.act(el, true, cx, |this, cx| this.start_fresh(cx)))
                    .into_any_element(),
            ]))
            .into_any_element()
    }
}
