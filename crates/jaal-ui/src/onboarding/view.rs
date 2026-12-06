//! The layout for each setup screen in option A (docs/plan.md). Sizes are in DIPs.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, BoxShadow, Context, FontWeight, Hsla, IntoElement, ParentElement, Render, Rgba,
    SharedString, Styled, Window, WindowControlArea, div, linear_color_stop, linear_gradient,
    point, prelude::*, px, svg,
};

use super::import::{self, Browser, Kind};
use super::palette::Palette;
use super::sound::Sfx;
use super::steps::{DefaultStage, ENGINES, PasswordStage, SWATCHES, Screen, TIPS, Theme};
use super::{Back, FocusNext, FocusPrevious, Primary, Setup, ToggleMute, and_list, fmt, plural};
use crate::icons;
use crate::motion;
use crate::theme::{FONT, oklch};

#[cfg(not(target_os = "macos"))]
const DISPLAY: &str = "Segoe UI Variable Display";
#[cfg(target_os = "macos")]
const DISPLAY: &str = FONT;

const COMPUTER: &str = if cfg!(target_os = "macos") {
    "Mac"
} else {
    "PC"
};
const OTHER_COMPUTER: &str = if cfg!(target_os = "macos") {
    "computer"
} else {
    "PC"
};

fn shadow(color: Rgba, y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow {
        color: Hsla::from(color),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur / 2.),
        spread_radius: px(spread),
    }
}

/// A ring drawn as a shadow round something opaque, so it adds no size.
/// Over a see-through fill a shadow would tint the whole box, so those take
/// a border instead.
fn ring(color: Rgba, width: f32) -> BoxShadow {
    shadow(color, 0., 1., width)
}

fn icon(path: &'static str, size: f32, color: Rgba) -> gpui::Svg {
    svg()
        .path(path)
        .size(px(size))
        .flex_none()
        .text_color(color)
}

/// Set when a browser's icon has loaded on its thread: the next tick
/// redraws.
pub(super) static ICONS_LOADED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// The installed app icon, or an initial while it loads or for a missing app.
fn mark(p: &Palette, id: &str, name: &str, size: f32) -> AnyElement {
    let loaded = super::browser_icon::icon(id, || {
        ICONS_LOADED.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    match loaded {
        Some(image) => gpui::img(image)
            .size(px(size))
            .flex_none()
            .into_any_element(),
        None => div()
            .size(px(size))
            .flex_none()
            .rounded(px(size * 0.27))
            .bg(p.fill)
            .border_1()
            .border_color(p.line)
            .flex()
            .items_center()
            .justify_center()
            .text_color(p.ink_2)
            .font_family(DISPLAY)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(size * 0.5))
            .child(name.chars().next().unwrap_or('?').to_string())
            .into_any_element(),
    }
}

/// A profile picture's stand-in: a tinted initial.
fn avatar(name: &str, size: f32) -> impl IntoElement {
    let hue = name
        .bytes()
        .fold(40u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32))
        % 360;
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(oklch(0.62, 0.11, hue as f32, 1.))
        .flex()
        .items_center()
        .justify_center()
        .text_color(gpui::rgb(0xffffff))
        .text_size(px(size * 0.52))
        .font_weight(FontWeight::SEMIBOLD)
        .child(
            name.chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string(),
        )
}

/// A small planet in a hue, as the space icons draw them.
fn planet(hue: f32, size: f32) -> impl IntoElement {
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(linear_gradient(
            150.,
            linear_color_stop(oklch(0.9, 0.06, hue, 1.), 0.),
            linear_color_stop(oklch(0.5, 0.13, hue, 1.), 1.),
        ))
}

fn checkbox(p: &Palette, on: bool, size: f32) -> impl IntoElement {
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(size * 0.28))
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| {
            d.bg(p.accent)
                .child(icon("setup/check.svg", size * 0.66, p.on_accent))
        })
        .when(!on, |d| d.border_1().border_color(p.line_strong))
}

fn switch(p: &Palette, on: bool) -> impl IntoElement {
    div()
        .w(px(30.))
        .h(px(18.))
        .flex_none()
        .rounded(px(9.))
        .bg(if on { p.accent } else { p.line_strong })
        .relative()
        .child(
            div()
                .absolute()
                .top(px(3.))
                .left(px(if on { 15. } else { 3. }))
                .size(px(12.))
                .rounded_full()
                .bg(gpui::rgb(0xffffff))
                .shadow(vec![shadow(oklch(0., 0., 0., 0.25), 1., 2., 0.)]),
        )
}

fn radio(p: &Palette, on: bool) -> impl IntoElement {
    div()
        .size(px(18.))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| {
            d.bg(p.accent)
                .child(div().size(px(9.)).rounded_full().bg(p.on_accent))
        })
        .when(!on, |d| d.border_1().border_color(p.line_strong))
}

fn badge(text: &str, color: Rgba, fill: Rgba) -> impl IntoElement {
    div()
        .flex_none()
        .px(px(7.))
        .py(px(1.))
        .rounded_full()
        .bg(fill)
        .text_color(color)
        .text_size(px(11.))
        .child(SharedString::from(text.to_string()))
}

impl Setup {
    /// Makes `el` act on a click, on Enter or Space while it has the
    /// keyboard, and a stop for Tab and the arrow keys. A click gives the
    /// keyboard back to the window, so Enter then means the screen's main
    /// button again.
    pub(super) fn act(
        &self,
        el: gpui::Stateful<gpui::Div>,
        primary: bool,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Setup, &mut Context<Setup>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        if self.painting_leaving {
            return el;
        }
        let index = self.focus_count.get();
        self.focus_count.set(index + 1);
        let handle = {
            let mut handles = self.focusables.borrow_mut();
            while handles.len() <= index {
                let order = handles.len() as isize;
                handles.push(cx.focus_handle().tab_index(order).tab_stop(true));
            }
            handles[index].clone()
        };
        let p = self.palette();
        let on_click = std::rc::Rc::new(f);
        let on_key = on_click.clone();
        el.track_focus(&handle)
            .when(primary, |el| {
                el.focus(move |s| s.shadow(vec![ring(p.accent, 2.)]))
            })
            .when(!primary, |el| {
                // An outline over the control leaves its size and its selected
                // fill intact. This also works on the transparent theme tiles.
                el.relative().child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            if handle.is_focused(window) {
                                window.paint_quad(
                                    gpui::outline(bounds, p.accent, Default::default())
                                        .corner_radii(px(5.))
                                        .border_widths(px(2.)),
                                );
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                on_click(this, cx);
                window.focus(&this.focus);
            }))
            .on_action(cx.listener(move |this, _: &Primary, window, cx| {
                on_key(this, cx);
                window.focus(&this.focus);
            }))
    }

    /// A button with the hover blip.
    fn button(
        &self,
        id: impl Into<gpui::ElementId>,
        p: &Palette,
        label: String,
        primary: bool,
        enabled: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let sound = self.hover_sound();
        div()
            .id(id)
            .h(px(36.))
            .px(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(9.))
            .text_size(px(13.5))
            .when(primary, |b| {
                b.bg(p.pri)
                    .text_color(p.on_pri)
                    .font_weight(FontWeight::SEMIBOLD)
                    .shadow(vec![shadow(oklch(0.2, 0.03, p.h, 0.3), 1., 2., 0.)])
            })
            .when(primary && enabled, |b| {
                let level = if p.dark { 0.94 } else { 1.15 };
                let hover = Rgba {
                    r: (p.pri.r * level).min(1.),
                    g: (p.pri.g * level).min(1.),
                    b: (p.pri.b * level).min(1.),
                    ..p.pri
                };
                b.hover(move |s| s.bg(hover))
            })
            .when(!primary, |b| {
                b.text_color(p.ink_2)
                    .font_weight(FontWeight::MEDIUM)
                    .hover(|s| s.bg(p.fill))
            })
            .when(!enabled, |b| b.opacity(0.4))
            .when(enabled, |b| b.cursor_pointer())
            .on_hover(move |hovered, _, _| {
                if *hovered && enabled {
                    sound.play(Sfx::Hover);
                }
            })
            .child(label)
    }

    fn link(
        &self,
        id: impl Into<gpui::ElementId>,
        p: &Palette,
        label: &str,
        size: f32,
    ) -> gpui::Stateful<gpui::Div> {
        let sound = self.hover_sound();
        div()
            .id(id)
            .cursor_pointer()
            .text_color(p.accent_ink)
            .text_size(px(size))
            .hover(|s| s.underline())
            .on_hover(move |hovered, _, _| {
                if *hovered {
                    sound.play(Sfx::Hover);
                }
            })
            .child(SharedString::from(label.to_string()))
    }

    fn head(&self, p: &Palette, title: String, sub: Option<String>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .mb(px(16.))
            .text_center()
            .when_some(
                self.flow.caption(self.screen_time_and_name().0),
                |d, caption| d.child(div().text_size(px(12.)).text_color(p.ink_3).child(caption)),
            )
            .child(
                div()
                    .font_family(DISPLAY)
                    .font_weight(FontWeight::SEMIBOLD)
                    // The design's -0.012em tracking fits its longest title on
                    // one line; GPUI has no tracking, so long titles go a size
                    // down instead.
                    .text_size(px(if title.len() > 32 { 22. } else { 24. }))
                    .line_height(px(29.))
                    .text_color(p.ink)
                    .child(title),
            )
            .when_some(sub, |d, sub| {
                d.child(
                    div()
                        .max_w(px(400.))
                        .text_size(px(13.5))
                        .line_height(px(20.))
                        .text_color(p.ink_2)
                        .child(sub),
                )
            })
    }

    fn buttons(children: Vec<AnyElement>) -> impl IntoElement {
        div()
            .flex()
            .justify_center()
            .gap(px(8.))
            .pt(px(12.))
            .children(children)
    }

    // ---------------------------------------------------------------- A1

    fn welcome(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let (line, dots) = p.kolam();
        let t = self.screen_time_and_name().1.elapsed().as_secs_f32();
        let reduced = motion::reduced();
        let mark_in = if reduced {
            1.
        } else {
            motion::spring((t / 0.9).min(1.))
        };
        let dots_in = if reduced {
            1.
        } else {
            motion::pop(((t - 1.35) / 0.6).clamp(0., 1.))
        };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .mt(px(-20.))
                    .text_center()
                    .child(
                        div()
                            .size(px(132.))
                            .relative()
                            .opacity(mark_in.clamp(0., 1.))
                            .child(div().absolute().size_full().flex().items_center().justify_center().child(svg().path(icons::KOLAM_LINE).size(px(132. * mark_in.max(0.2))).text_color(line)))
                            .child(
                                div().absolute().size(px(132.)).flex().items_center().justify_center().child(
                                    svg().path(icons::KOLAM_DOTS).size(px(132. * dots_in.max(0.01))).text_color(dots),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .mt(px(18.))
                            .font_family(DISPLAY)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(30.))
                            .text_color(p.ink)
                            .child("Welcome to jaal"),
                    )
                    .child(
                        div()
                            .max_w(px(330.))
                            .text_size(px(14.))
                            .line_height(px(21.))
                            .text_color(p.ink_2)
                            .child("A calm browser for everything you do on the web. Five short steps, about a minute."),
                    ),
            )
            .child(Self::buttons(vec![
                self.button("welcome-start", p, "Get started".into(), true, true)
                    .map(|el| self.act(el, true, cx, |this, cx| this.next(cx)))
                    .into_any_element(),
            ]))
            .child(
                div().flex().justify_center().pt(px(6.)).child(
                    self.button("welcome-skip", p, "Skip, I'll set it up later".into(), false, true)
                        .h(px(30.))
                        .text_size(px(12.5))
                        .map(|el| self.act(el, false, cx, |this, cx| this.finish(true, cx))),
                ),
            )
            .into_any_element()
    }

    // ---------------------------------------------------------------- A2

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

    fn import_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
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
                // 42 with the card's border, as the design's row.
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
                .child(mark(p, &browser.id, &browser.name, 26.))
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
                                                .child(avatar(n, 16.))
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
                            .child(avatar(&profile.name, 18.))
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
                            .child(format!("Moving from another {OTHER_COMPUTER}? Export there, then come back here, or use \"Import from another browser\" in the command bar.")),
                    ),
            )
            .child(Self::buttons(vec![
                self.button("fresh", p, "Start fresh".into(), true, true)
                    .map(|el| self.act(el, true, cx, |this, cx| this.start_fresh(cx)))
                    .into_any_element(),
            ]))
            .into_any_element()
    }

    // ---------------------------------------------------------------- A3

    /// Where the things come from: each chosen browser with its own icon.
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
                    .child(mark(p, &browser.id, &browser.name, 16.))
                    .child(if profiles > 1 {
                        format!("{} · {profiles} profiles", browser.name)
                    } else {
                        browser.name.clone()
                    })
                    .into_any_element()
            })
            .collect()
    }

    fn choose_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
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

    // ---------------------------------------------------------------- A4

    fn coming_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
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
        // A browser that couldn't be read says so, in a sentence, with a way on.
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

    // ---------------------------------------------------------------- A5

    fn passwords_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let flow = &self.flow;
        let browser = flow.password_browser();
        let name = browser.map_or("Your browser".to_string(), |b| b.name.clone());
        let gecko = browser.is_some_and(|browser| browser.is_gecko());
        let app_bound = browser
            .into_iter()
            .flat_map(|browser| flow.chosen_profiles(browser))
            .filter_map(|profile| profile.app_bound_password_count)
            .map(|count| count.max(0))
            .sum::<i64>();
        let export_hint = if app_bound > 0 {
            let saved = plural(app_bound, "saved password uses", "saved passwords use");
            format!(
                "{saved} app-bound encryption. Export a password CSV from {name} to bring them over."
            )
        } else {
            format!("Export a password CSV from {name}, then import it here.")
        };
        let export_label = if gecko {
            "Open the three-dot menu and export passwords."
        } else {
            "Click Download file, under Export passwords."
        };
        let export_detail = if gecko {
            "Enter your Primary Password if the browser asks."
        } else if cfg!(target_os = "macos") {
            "Your browser may ask you to authenticate."
        } else {
            "Windows may ask for your PIN."
        };
        let stage = flow.password_stage;
        let current = match stage {
            PasswordStage::Start => 1,
            PasswordStage::Opened => 2,
            PasswordStage::Found | PasswordStage::Importing => 3,
            PasswordStage::Done => 0,
        };
        let csv_rows = self.csv().map_or(0, |(_, rows)| *rows);
        let step =
            |n: usize, title: String, detail: Option<AnyElement>, action: Option<AnyElement>| {
                let done = stage == PasswordStage::Done || n < current;
                let is_current = n == current;
                let later =
                    current > 0 && n > current && !(stage == PasswordStage::Opened && n == 3);
                div()
                    .flex()
                    .items_start()
                    .gap(px(12.))
                    .px(px(12.))
                    .py(px(11.))
                    .rounded(px(10.))
                    .bg(p.tile)
                    .border_1()
                    .border_color(if is_current { p.accent } else { p.tile_edge })
                    .when(later, |d| d.opacity(0.55))
                    .child(
                        div()
                            .size(px(22.))
                            .flex_none()
                            .rounded_full()
                            .bg(if done { p.ok } else { p.fill })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.ink_2)
                            .child(if done {
                                icon("setup/check.svg", 12., gpui::rgb(0xffffff)).into_any_element()
                            } else {
                                div().child(n.to_string()).into_any_element()
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.ink)
                                    .child(title),
                            )
                            .children(detail),
                    )
                    .children(action)
            };
        let small = |text: String| {
            div()
                .text_size(px(12.))
                .text_color(p.ink_3)
                .child(text)
                .into_any_element()
        };
        let open_button = (stage == PasswordStage::Start && !gecko).then(|| {
            div()
                .id("pw-open")
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(9.))
                .bg(p.raised)
                .border_1()
                .border_color(p.raised_edge)
                .shadow(vec![shadow(oklch(0.3, 0.03, p.h, 0.12), 1., 3., 0.)])
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.ink)
                .cursor_pointer()
                .map(|el| self.act(el, false, cx, |this, cx| this.open_password_page(cx)))
                .child("Open")
                .into_any_element()
        });
        let third_detail: AnyElement = match stage {
            PasswordStage::Start if gecko => self
                .link("pw-file", p, "Choose the exported CSV", 12.)
                .map(|el| self.act(el, false, cx, |this, cx| this.choose_csv(cx)))
                .into_any_element(),
            PasswordStage::Start => small("From Downloads, by itself.".into()),
            PasswordStage::Opened => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .mt(px(6.))
                .text_size(px(12.))
                .text_color(p.ink_2)
                .child(spinner(p, self.entered))
                .child("Watching Downloads…")
                .child(
                    self.link("pw-file", p, "or choose the file", 12.)
                        .map(|el| self.act(el, false, cx, |this, cx| this.choose_csv(cx))),
                )
                .into_any_element(),
            PasswordStage::Found | PasswordStage::Importing | PasswordStage::Done => {
                let file_name = self
                    .csv()
                    .and_then(|(path, _)| path.file_name())
                    .map_or(format!("{name} Passwords.csv"), |n| {
                        n.to_string_lossy().into_owned()
                    });
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .mt(px(6.))
                            .h(px(46.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .rounded(px(9.))
                            .bg(p.raised)
                            .border_1()
                            .border_color(p.raised_edge)
                            .shadow(vec![shadow(oklch(0.3, 0.03, p.h, 0.12), 1., 3., 0.)])
                            .child(
                                div()
                                    .w(px(24.))
                                    .h(px(28.))
                                    .rounded(px(4.))
                                    .bg(oklch(0.56, 0.09, 140., 1.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(7.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(gpui::rgb(0xffffff))
                                    .child("CSV"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .text_size(px(12.5))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.ink)
                                            .child(file_name),
                                    )
                                    .child(div().text_size(px(11.5)).text_color(p.ink_3).child(
                                        format!(
                                            "{} · in Downloads",
                                            plural(csv_rows, "password", "passwords")
                                        ),
                                    )),
                            ),
                    )
                    .when_some(self.csv_error.clone(), |d, error| {
                        d.child(
                            div()
                                .mt(px(6.))
                                .text_size(px(12.))
                                .text_color(p.warn_ink)
                                .child(error),
                        )
                    })
                    .when(stage == PasswordStage::Importing, |d| {
                        d.child(
                            div()
                                .mt(px(6.))
                                .text_size(px(12.))
                                .text_color(p.ink_3)
                                .child(if self.csv_queued {
                                    "Waiting for the browser import to finish…"
                                } else {
                                    "Importing passwords…"
                                }),
                        )
                    })
                    .when(stage == PasswordStage::Done, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .mt(px(6.))
                                .text_color(p.ok)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(13.))
                                .child(icon("setup/check.svg", 16., p.ok))
                                .child(format!(
                                    "{} are in.{}",
                                    plural(flow.passwords_in, "password", "passwords"),
                                    if self.csv_recycled() {
                                        format!(
                                            " The file is in the {}.",
                                            super::system::TRASH_NAME
                                        )
                                    } else {
                                        String::new()
                                    }
                                )),
                        )
                    })
                    .into_any_element()
            }
        };
        let more_locked = flow.locked().len() > 1 && flow.password_index + 1 < flow.locked().len();
        let later_label = if more_locked {
            format!("Skip {name}")
        } else {
            "Do this later".into()
        };
        let mut buttons = Vec::new();
        if stage == PasswordStage::Done {
            buttons.push(
                self.button("pw-next", p, "Continue".into(), true, true)
                    .map(|el| self.act(el, true, cx, |this, cx| this.password_continue(cx)))
                    .into_any_element(),
            );
        } else {
            buttons.push(
                self.button("pw-later", p, later_label, false, !self.csv_importing)
                    .map(|el| self.act(el, false, cx, |this, cx| this.password_continue(cx)))
                    .into_any_element(),
            );
            let found = stage == PasswordStage::Found;
            let label = if found {
                format!("Import {}", plural(csv_rows, "password", "passwords"))
            } else {
                "Import passwords".into()
            };
            buttons.push(
                self.button("pw-import", p, label, true, found)
                    .map(|el| {
                        self.act(el, true, cx, move |this, cx| {
                            if found {
                                this.import_csv(cx)
                            }
                        })
                    })
                    .into_any_element(),
            );
        }
        let delete = flow.delete_csv;
        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(self.head(
                p,
                format!("{name}'s passwords take one more step"),
                Some(export_hint),
            ))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(step(1, format!("Open {name}'s password settings"), Some(small(
                        if gecko { format!("In {name}, go to about:logins.") } else { format!("jaal opens {name} at Settings › Passwords.") },
                    )), open_button))
                    .child(step(2, export_label.into(), Some(small(export_detail.into())), None))
                    .child(step(3, "Import the exported file".into(), Some(third_detail), None))
                    .child(
                        div()
                            .id("pw-delete")
                            .flex()
                            .items_start()
                            .gap(px(10.))
                            .mt(px(8.))
                            .mx(px(4.))
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .text_color(p.ink_2)
                            .map(|el| self.act(el, false, cx, |this, cx| this.toggle_delete_csv(cx)))
                            .child(div().mt(px(1.)).child(switch(p, delete)))
                            .child("Delete the file after importing. It holds every password as plain text."),
                    ),
            )
            .child(Self::buttons(buttons))
            .into_any_element()
    }

    // ---------------------------------------------------------------- A6

    fn look_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let swatch = &SWATCHES[self.flow.swatch];
        let mini = |theme: Theme| {
            let light_bg = oklch(0.95, 0.03, p.h, 1.);
            let dark_bg = oklch(0.23, 0.03, p.h, 1.);
            let (bg, page, line): (Rgba, Rgba, Rgba) = match theme {
                Theme::Light => (light_bg, gpui::rgb(0xfffdf9), oklch(0.3, 0.03, p.h, 0.18)),
                Theme::Dark => (dark_bg, oklch(0.17, 0.006, p.h, 1.), oklch(1., 0., 0., 0.2)),
                Theme::System => (light_bg, gpui::rgb(0xfffdf9), oklch(0.5, 0.02, p.h, 0.4)),
            };
            let lines = [(10., 16.), (20., 22.), (28., 18.)];
            div()
                .w(px(118.))
                .h(px(78.))
                .rounded(px(9.))
                .overflow_hidden()
                .relative()
                .bg(bg)
                .when(theme == Theme::System, |d| {
                    d.bg(linear_gradient(
                        135.,
                        linear_color_stop(light_bg, 0.5),
                        linear_color_stop(dark_bg, 0.5),
                    ))
                })
                .children(lines.iter().map(move |(top, width)| {
                    div()
                        .absolute()
                        .left(px(6.))
                        .top(px(*top))
                        .w(px(*width))
                        .h(px(4.))
                        .rounded(px(2.))
                        .bg(line)
                }))
                .child(
                    div()
                        .absolute()
                        .right(px(5.))
                        .top(px(5.))
                        .bottom(px(5.))
                        .left(px(44.))
                        .rounded(px(5.))
                        .bg(page)
                        .when(theme == Theme::System, |d| {
                            d.bg(linear_gradient(
                                135.,
                                linear_color_stop(gpui::rgb(0xfffdf9), 0.5),
                                linear_color_stop(oklch(0.17, 0.006, p.h, 1.), 0.5),
                            ))
                        }),
                )
        };
        let themes = [Theme::Light, Theme::Dark, Theme::System].map(|theme| {
            let on = self.flow.theme == theme;
            let sound = self.hover_sound();
            let label = match theme {
                Theme::Light => "Light",
                Theme::Dark => "Dark",
                Theme::System => "System",
            };
            div()
                .id(SharedString::from(format!("theme-{label}")))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(7.))
                .cursor_pointer()
                .text_size(px(12.5))
                .text_color(if on { p.ink } else { p.ink_2 })
                .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                .on_hover(move |hovered, _, _| {
                    if *hovered {
                        sound.play(Sfx::Hover);
                    }
                })
                .map(|el| self.act(el, false, cx, move |this, cx| this.set_theme(theme, cx)))
                .child(
                    div()
                        .rounded(px(9.))
                        .shadow(if on {
                            vec![
                                ring(p.accent, 2.),
                                shadow(oklch(0.3, 0.05, p.ha, 0.18), 4., 14., 0.),
                            ]
                        } else {
                            vec![ring(oklch(0., 0., 0., 0.18), 0.5)]
                        })
                        .child(mini(theme)),
                )
                .child(label)
        });
        let swatches = SWATCHES.iter().enumerate().map(|(index, s)| {
            let on = self.flow.swatch == index;
            let fill: gpui::Background = if s.galaxy {
                linear_gradient(
                    135.,
                    linear_color_stop(oklch(0.78, 0.12, 50., 1.), 0.),
                    linear_color_stop(oklch(0.45, 0.14, 330., 1.), 1.),
                )
            } else if s.tint < 0.2 {
                oklch(0.5, 0.012, s.hue, 1.).into()
            } else if index == steps_clay() {
                gpui::rgb(0xc4502a).into()
            } else {
                oklch(0.66, 0.11, s.hue, 1.).into()
            };
            let sound = self.hover_sound();
            div()
                .id(SharedString::from(format!("color-{}", s.name)))
                .size(px(38.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .when(on, |d| {
                    d.shadow(vec![ring(p.accent, 2.)])
                        .border_2()
                        .border_color(p.paint_top)
                })
                .cursor_pointer()
                .on_hover(move |hovered, _, _| {
                    if *hovered {
                        sound.play(Sfx::Hover);
                    }
                })
                .map(|el| self.act(el, false, cx, move |this, cx| this.set_swatch(index, cx)))
                .child(
                    div()
                        .size(px(30.))
                        .rounded_full()
                        .bg(fill)
                        .shadow(vec![ring(oklch(0., 0., 0., 0.15), 0.5)]),
                )
        });
        // The imported spaces' own hues once the sidebars are read, the
        // colors new spaces take until then.
        let read: Vec<f32> = self
            .run()
            .map(|run| {
                run.sidebars()
                    .iter()
                    .flat_map(|(_, sidebar)| sidebar.spaces.iter())
                    .map(|space| {
                        space
                            .colors
                            .first()
                            .and_then(|hex| import::dot_of_hex(hex))
                            .map_or(38., |dot| dot.hue())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let kept = self
            .flow
            .new_spaces()
            .iter()
            .filter(|(_, _, first)| !first)
            .count();
        let mut kept_hues: Vec<f32> = (0..kept.saturating_sub(read.len()))
            .map(|i| crate::look::NEW_SPACE_COLORS[i % 8].hue())
            .collect();
        kept_hues.extend(read);
        let first_name = "Personal";
        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(self.head(
                p,
                "Pick a look".into(),
                Some("This window changes as you pick.".into()),
            ))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .mt(px(-10.))
                    .child(div().flex().justify_center().gap(px(12.)).children(themes))
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .gap(px(4.))
                            .mt(px(28.))
                            .mb(px(8.))
                            .text_size(px(12.))
                            .text_color(p.ink_3)
                            .child(format!("Color for {first_name} ·"))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink_2)
                                    .child(swatch.name),
                            ),
                    )
                    .child(div().flex().justify_center().gap(px(2.)).children(swatches))
                    .when(kept > 0, |d| {
                        d.child(
                            div()
                                .flex()
                                .justify_center()
                                .items_center()
                                .gap(px(8.))
                                .mt(px(16.))
                                .text_size(px(12.))
                                .text_color(p.ink_3)
                                .child(div().flex().children(
                                    kept_hues.iter().take(6).enumerate().map(|(i, hue)| {
                                        div()
                                            .when(i > 0, |d| d.ml(px(-5.)))
                                            .rounded_full()
                                            .shadow(vec![ring(p.ring_bg, 1.5)])
                                            .child(planet(*hue, 12.))
                                    }),
                                ))
                                .child(format!(
                                    "Your {} keep their own colors.",
                                    plural(kept as i64, "imported space", "imported spaces")
                                )),
                        )
                    }),
            )
            .child(Self::buttons(vec![
                self.button("back", p, "Back".into(), false, true)
                    .map(|el| self.act(el, false, cx, |this, cx| this.back(cx)))
                    .into_any_element(),
                self.button("continue", p, "Continue".into(), true, true)
                    .map(|el| self.act(el, true, cx, |this, cx| this.next(cx)))
                    .into_any_element(),
            ]))
            .into_any_element()
    }

    // ---------------------------------------------------------------- A7

    fn search_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let first = self.imported_engine();
        let from = first.and_then(|_| {
            self.flow
                .chosen()
                .iter()
                .find(|b| b.can("search_engine"))
                .map(|b| b.name.clone())
        });
        let mut order: Vec<&'static str> = self.flow.engine_order.clone();
        if let Some(first) = first {
            order.retain(|e| *e != first);
            order.insert(0, first);
        }
        let engine_color = |key: &str| -> (u32, &'static str) {
            match key {
                "google" => (0x4285f4, "G"),
                "bing" => (0x138a8a, "b"),
                "ddg" => (0xde5833, "D"),
                "brave" => (0xf0582f, "B"),
                "ecosia" => (0x2f8f5b, "e"),
                "kagi" => (0xe3a92a, "K"),
                _ => (0x5b6ee1, "S"),
            }
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, key) in order.iter().enumerate() {
            if first.is_some() && index == 1 {
                rows.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .mx(px(12.))
                        .mt(px(2.))
                        .mb(px(4.))
                        .text_size(px(11.5))
                        .text_color(p.ink_3)
                        .child("The others, in random order")
                        .child(div().flex_1().h(px(1.)).bg(p.line))
                        .into_any_element(),
                );
            }
            let name = ENGINES
                .iter()
                .find(|(k, _)| k == key)
                .map_or("", |(_, n)| *n);
            let on = self.flow.engine == *key;
            let (color, letter) = engine_color(key);
            let key = *key;
            let sound = self.hover_sound();
            rows.push(
                div()
                    .id(SharedString::from(format!("engine-{key}")))
                    .h(px(38.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .rounded(px(9.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(p.accent_fill))
                    .when(!on, |d| d.hover(|s| s.bg(p.fill_hover)))
                    .when(first.is_some() && index == 0, |d| d.mb(px(6.)))
                    .on_hover(move |hovered, _, _| {
                        if *hovered {
                            sound.play(Sfx::Hover);
                        }
                    })
                    .map(|el| self.act(el, false, cx, move |this, cx| this.set_engine(key, cx)))
                    .child(
                        div()
                            .size(px(22.))
                            .rounded_full()
                            .bg(gpui::rgb(color))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(gpui::rgb(0xffffff))
                            .text_size(px(11.5))
                            .font_weight(FontWeight::BOLD)
                            .child(letter),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.ink)
                            .child(name),
                    )
                    .when(key == "kagi", |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.ink_3)
                                .child("Needs an account"),
                        )
                    })
                    .when_some(from.clone().filter(|_| index == 0), |d, from| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.ink_3)
                                .child(format!("{from} used this")),
                        )
                    })
                    .child(radio(p, on))
                    .into_any_element(),
            );
        }
        let sub = match (&from, first) {
            (Some(from), Some(engine)) => format!(
                "For anything that isn't an address. {from} used {}, so it's picked.",
                ENGINES
                    .iter()
                    .find(|(k, _)| *k == engine)
                    .map_or("", |(_, n)| *n)
            ),
            _ => "For anything you type that isn't an address.".into(),
        };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(self.head(p, "Search with".into(), Some(sub)))
            .child(div().flex_1().flex().flex_col().gap(px(2.)).children(rows))
            .child(Self::buttons(vec![
                self.button("back", p, "Back".into(), false, true)
                    .map(|el| self.act(el, false, cx, |this, cx| this.back(cx)))
                    .into_any_element(),
                self.button("continue", p, "Continue".into(), true, true)
                    .map(|el| self.act(el, true, cx, |this, cx| this.next(cx)))
                    .into_any_element(),
            ]))
            .into_any_element()
    }

    // ---------------------------------------------------------------- A8

    fn default_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let (line, dots) = (gpui::rgb(0xc4502a), gpui::rgb(0x2a1d16));
        let t = self.screen_time_and_name().1.elapsed().as_secs_f32();
        let flow_dot = |index: usize| {
            let phase = ((t - index as f32 * 0.15) / 1.6).rem_euclid(1.);
            let lit = if phase < 0.4 {
                phase / 0.4
            } else {
                (1. - phase) / 0.6
            };
            div()
                .size(px(5.))
                .rounded_full()
                .bg(if lit > 0.6 { p.accent } else { p.ink_4 })
                .opacity(0.25 + 0.75 * lit)
        };
        let message = "Here's the plan for next quarter: Q1 roadmap";
        let link = message.len() - "Q1 roadmap".len()..message.len();
        let message = gpui::StyledText::new(message).with_highlights([(
            link,
            gpui::HighlightStyle {
                color: Some(p.accent_ink.into()),
                underline: Some(gpui::UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )]);
        let stage = self.flow.default;
        let (settings_button, description, instructions) = if cfg!(target_os = "macos") {
            (
                "Open System Settings",
                "Links from mail, chat and other apps will open here.",
                "In Desktop & Dock, choose jaal as the default web browser.",
            )
        } else {
            (
                "Open Windows Settings",
                "Links from mail, chat and other apps will open here. Windows asks you to confirm in Settings, so jaal opens the right page.",
                "In Windows Settings, pick jaal for links. This step finishes by itself when it's set.",
            )
        };
        let mut buttons = Vec::new();
        if stage != DefaultStage::Done {
            buttons.push(
                self.button("def-later", p, "Not now".into(), false, true)
                    .map(|el| self.act(el, false, cx, |this, cx| this.default_later(cx)))
                    .into_any_element(),
            );
        }
        if stage == DefaultStage::Ask {
            buttons.push(
                self.button("def-open", p, settings_button.into(), true, true)
                    .map(|el| self.act(el, true, cx, |this, cx| this.open_default_apps(cx)))
                    .into_any_element(),
            );
        } else {
            buttons.push(
                self.button("continue", p, "Continue".into(), true, true)
                    .map(|el| self.act(el, true, cx, |this, cx| this.next(cx)))
                    .into_any_element(),
            );
        }
        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(self.head(p, "Open links in jaal".into(), Some(description.into())))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(18.))
                            .mt(px(10.))
                            .mb(px(18.))
                            .child(
                                div()
                                    .w(px(176.))
                                    .rounded(px(10.))
                                    .bg(p.raised)
                                    .border_1()
                                    .border_color(p.raised_edge)
                                    .shadow(vec![shadow(oklch(0.3, 0.03, p.h, 0.12), 1., 3., 0.)])
                                    .px(px(12.))
                                    .py(px(10.))
                                    .text_size(px(11.5))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(7.))
                                            .mb(px(4.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_size(px(12.))
                                            .text_color(p.ink)
                                            .child(avatar("Maya", 20.))
                                            .child("Maya"),
                                    )
                                    .child(div().text_color(p.ink_2).child(message)),
                            )
                            .child(div().flex().gap(px(4.)).children((0..3).map(flow_dot)))
                            .child(
                                div()
                                    .size(px(64.))
                                    .rounded(px(14.))
                                    .bg(gpui::rgb(0xf6eee3))
                                    .relative()
                                    .child(
                                        div().absolute().left(px(9.)).top(px(9.)).child(
                                            svg()
                                                .path(icons::KOLAM_LINE)
                                                .size(px(46.))
                                                .text_color(line),
                                        ),
                                    )
                                    .child(
                                        div().absolute().left(px(9.)).top(px(9.)).child(
                                            svg()
                                                .path(icons::KOLAM_DOTS)
                                                .size(px(46.))
                                                .text_color(dots),
                                        ),
                                    ),
                            ),
                    )
                    .when(stage == DefaultStage::Done, |d| {
                        d.child(
                            div()
                                .flex()
                                .justify_center()
                                .items_center()
                                .gap(px(8.))
                                .mt(px(10.))
                                .text_color(p.ok)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(13.))
                                .child(icon("setup/check.svg", 16., p.ok))
                                .child("jaal is your default browser"),
                        )
                    })
                    .when(stage == DefaultStage::Opened, |d| {
                        d.child(
                            div()
                                .text_center()
                                .mt(px(8.))
                                .text_size(px(12.))
                                .text_color(p.ink_3)
                                .child(instructions),
                        )
                    })
                    .when(stage == DefaultStage::Ask, |d| {
                        d.child(
                            div()
                                .text_center()
                                .mt(px(8.))
                                .text_size(px(12.))
                                .text_color(p.ink_3)
                                .child("Not now asks once more in a week, then never."),
                        )
                    }),
            )
            .child(Self::buttons(buttons))
            .into_any_element()
    }

    // ---------------------------------------------------------------- A9

    fn tips(&self) -> [(String, Option<[&'static str; 2]>, String); TIPS] {
        let tabs = self.run().map_or(0, |run| run.count(Kind::Tabs).total);
        let bookmarks = self.run().map_or(0, |run| run.count(Kind::Bookmarks).total);
        let spaces = self
            .flow
            .new_spaces()
            .iter()
            .filter(|(_, _, first)| !first)
            .count()
            + self
                .run()
                .map_or(0, |run| {
                    run.sidebars()
                        .iter()
                        .map(|(_, s)| s.spaces.len())
                        .sum::<usize>()
                })
                .saturating_sub(
                    self.flow
                        .new_spaces()
                        .iter()
                        .filter(|(n, _, _)| n.contains(" space "))
                        .count(),
                );
        [
            if tabs > 0 {
                (
                    format!("Your {} tabs are here", fmt(tabs)),
                    None,
                    "Pinned ones stay. Today's tabs go to the Library after 12 hours. They load when you click them.".into(),
                )
            } else {
                (
                    "Tabs live in the sidebar".into(),
                    None,
                    "Pin the ones you keep. Today's tabs go to the Library after 12 hours.".into(),
                )
            },
            (
                if spaces > 0 {
                    format!("Your {} spaces", spaces + 1)
                } else {
                    "Spaces".into()
                },
                None,
                "Each with its own tabs and color. Switch at the bottom, or swipe sideways.".into(),
            ),
            (
                "The command bar".into(),
                Some([
                    if cfg!(target_os = "macos") {
                        "Cmd"
                    } else {
                        "Ctrl"
                    },
                    "T",
                ]),
                "A site, a search or an open tab: type it and press Enter.".into(),
            ),
            (
                "The Library".into(),
                None,
                format!(
                    "Closed tabs, Later, Saved and Downloads, with one search.{}",
                    if bookmarks > 0 {
                        " Use the command bar to find your imported bookmarks."
                    } else {
                        ""
                    }
                ),
            ),
        ]
    }

    fn tour_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let tip = self.flow.tip;
        let (title, keys, detail) = self.tips()[tip].clone();
        let dots = (0..TIPS).map(|index| {
            let on = index == tip;
            div()
                .id(SharedString::from(format!("tip-{index}")))
                .w(px(if on { 20. } else { 7. }))
                .h(px(7.))
                .rounded(px(4.))
                .bg(if on { p.accent } else { p.line_strong })
                .cursor_pointer()
                .map(|el| self.act(el, false, cx, move |this, cx| this.set_tip(index, cx)))
        });
        let label = if tip + 1 < TIPS { "Next" } else { "Open jaal" };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(
                div()
                    .mb(px(-2.))
                    .child(self.head(p, "How jaal works".into(), None)),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(tour_figure(p, tip, &self.flow))
                    .child(
                        div()
                            .mt(px(16.))
                            .min_h(px(68.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .text_center()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .font_family(DISPLAY)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(15.))
                                    .text_color(p.ink)
                                    .child(title)
                                    .when_some(keys, |d, keys| {
                                        d.child(div().flex().gap(px(3.)).children(keys.iter().map(
                                            |k| {
                                                div()
                                                    .px(px(6.))
                                                    .py(px(3.))
                                                    .rounded(px(5.))
                                                    .bg(p.raised)
                                                    .border_1()
                                                    .border_color(p.raised_edge)
                                                    .shadow(vec![shadow(
                                                        oklch(0.3, 0.03, p.h, 0.12),
                                                        1.,
                                                        2.,
                                                        0.,
                                                    )])
                                                    .font_family(FONT)
                                                    .text_size(px(11.))
                                                    .child(*k)
                                            },
                                        )))
                                    }),
                            )
                            .child(
                                div()
                                    .mt(px(4.))
                                    .max_w(px(380.))
                                    .text_size(px(13.))
                                    .line_height(px(19.))
                                    .text_color(p.ink_2)
                                    .child(detail),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .justify_center()
                            .mt(px(4.))
                            .children(dots),
                    ),
            )
            .child(Self::buttons(vec![
                self.button("back", p, "Back".into(), false, true)
                    .map(|el| self.act(el, false, cx, |this, cx| this.back(cx)))
                    .into_any_element(),
                self.button("tip-next", p, label.into(), true, true)
                    .map(|el| self.act(el, true, cx, |this, cx| this.next_tip(cx)))
                    .into_any_element(),
            ]))
            .into_any_element()
    }

    // ---------------------------------------------------------------- frame

    fn titlebar(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (line, dots) = p.kolam();
        let caption_button = |id: &'static str, path: &'static str, close: bool| {
            div()
                .id(id)
                .w(px(46.))
                .h(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.ink_2)
                .group(id)
                .when(close, |d| d.hover(|s| s.bg(p.close_hover)))
                .when(!close, |d| d.hover(|s| s.bg(p.fill)))
                .child(
                    svg()
                        .path(path)
                        .size(px(14.))
                        .text_color(p.ink_2)
                        .when(close, |s| {
                            s.group_hover(id, |s| s.text_color(gpui::rgb(0xffffff)))
                        }),
                )
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(32.))
            .flex()
            .items_center()
            .child(
                div()
                    .id("drag")
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(12.))
                    .window_control_area(WindowControlArea::Drag)
                    .text_size(px(12.))
                    .text_color(p.ink_3)
                    .child(
                        div()
                            .size(px(14.))
                            .relative()
                            .child(
                                svg()
                                    .path(icons::KOLAM_LINE)
                                    .absolute()
                                    .size(px(14.))
                                    .text_color(line),
                            )
                            .child(
                                svg()
                                    .path(icons::KOLAM_DOTS)
                                    .absolute()
                                    .size(px(14.))
                                    .text_color(dots),
                            ),
                    )
                    .child("Set up jaal"),
            )
            .child(
                caption_button("minimize", "setup/minimize.svg", false)
                    .on_click(|_, window, _| window.minimize_window()),
            )
            .child(
                caption_button("close", "setup/close.svg", true).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.closed_by_user(cx);
                        window.remove_window();
                    },
                )),
            )
    }

    fn progress(&self, p: &Palette) -> impl IntoElement {
        let progress = self.flow.progress(self.flow.screen);
        div()
            .absolute()
            .top(px(40.))
            .left(px(40.))
            .right(px(40.))
            .h(px(3.))
            .flex()
            .gap(px(6.))
            .when(progress.is_none(), |d| d.opacity(0.))
            .children((0..5).map(|index| {
                let fill = match progress {
                    Some((part, _)) if index < part => 1.,
                    Some((part, share)) if index == part => share,
                    _ => 0.,
                };
                div()
                    .flex_1()
                    .h_full()
                    .rounded(px(2.))
                    .bg(p.line)
                    .overflow_hidden()
                    .child(div().h_full().w(gpui::relative(fill)).bg(p.accent))
            }))
    }

    fn foot(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let pill = self
            .run()
            .filter(|_| !matches!(self.flow.screen, Screen::Coming | Screen::Welcome))
            .map(|run| {
                let done = run.is_done();
                let text = if done {
                    let tabs = run.count(Kind::Tabs).total;
                    let bookmarks = run.count(Kind::Bookmarks).total;
                    let mut parts = Vec::new();
                    if tabs > 0 {
                        parts.push(plural(tabs, "tab", "tabs"));
                    }
                    if bookmarks > 0 {
                        parts.push(plural(bookmarks, "bookmark", "bookmarks"));
                    }
                    if parts.is_empty() {
                        "Everything is in".to_string()
                    } else {
                        format!("{} are in", and_list(&parts))
                    }
                } else {
                    let current = Kind::ALL.iter().find(|kind| {
                        let count = run.count(**kind);
                        !count.finished && count.total > 0
                    });
                    let (done_sum, total_sum) = Kind::ALL
                        .iter()
                        .map(|k| run.count(*k))
                        .fold((0, 0), |(d, t), c| (d + c.done, t + c.total));
                    let percent = if total_sum > 0 {
                        done_sum * 100 / total_sum
                    } else {
                        0
                    };
                    match current {
                        Some(kind) => format!(
                            "{}… {percent}%",
                            if *kind == Kind::Tabs {
                                "Tabs"
                            } else {
                                kind.name()
                            }
                        ),
                        None => format!("Finishing… {percent}%"),
                    }
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(28.))
                    .pl(px(8.))
                    .pr(px(12.))
                    .rounded_full()
                    .bg(p.fill)
                    .text_size(px(12.))
                    .text_color(p.ink_2)
                    .child(if done {
                        div()
                            .size(px(16.))
                            .rounded_full()
                            .bg(p.ok)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("setup/check.svg", 10., gpui::rgb(0xffffff)))
                            .into_any_element()
                    } else {
                        spinner(p, self.entered).into_any_element()
                    })
                    .child(text)
            });
        let muted = self.muted;
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(56.))
            .flex()
            .items_center()
            .px(px(12.))
            .gap(px(6.))
            .child(
                div()
                    .id("mute")
                    .size(px(32.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(p.fill))
                    .map(|el| self.act(el, false, cx, |this, cx| this.toggle_mute(cx)))
                    .child(icon(
                        if muted { icons::MUTE } else { icons::SOUND },
                        16.,
                        p.ink_3,
                    )),
            )
            .children(pill)
    }
}

fn steps_clay() -> usize {
    super::steps::CLAY
}

/// The design's `.spin`: a ring with one bright arc, turning.
fn spinner(p: &Palette, since: Instant) -> impl IntoElement {
    let turn = (since.elapsed().as_secs_f32() / 0.9).fract();
    let angle = turn * std::f32::consts::TAU;
    let (x, y) = (7. + 4.5 * angle.cos(), 7. + 4.5 * angle.sin());
    div()
        .size(px(14.))
        .flex_none()
        .rounded_full()
        .relative()
        .border_1()
        .border_color(p.line_strong)
        .child(
            div()
                .absolute()
                .left(px(x - 2.))
                .top(px(y - 2.))
                .size(px(4.))
                .rounded_full()
                .bg(p.accent),
        )
}

/// A small drawing of the browser with one part ringed, for the tour.
fn tour_figure(p: &Palette, tip: usize, flow: &super::steps::Flow) -> impl IntoElement {
    let swatch = &SWATCHES[flow.swatch];
    let chrome = if p.dark {
        oklch(0.25, 0.03, swatch.paper, 1.)
    } else {
        oklch(0.95, 0.03, swatch.paper, 1.)
    };
    let page = if p.dark {
        oklch(0.17, 0.006, swatch.paper, 1.)
    } else {
        gpui::rgb(0xfffdf9)
    };
    let row = |width: f32, active: bool| {
        div()
            .h(px(10.))
            .mx(px(4.))
            .px(px(4.))
            .flex()
            .items_center()
            .gap(px(3.))
            .rounded(px(3.))
            .when(active, |d| d.bg(p.raised))
            .child(
                div()
                    .size(px(5.))
                    .rounded(px(1.5))
                    .bg(oklch(0.62, 0.12, 38., 1.)),
            )
            .child(div().w(px(width)).h(px(2.5)).rounded(px(1.)).bg(p.ink_4))
    };
    let highlight = |on: bool| {
        move |d: gpui::Div| {
            if on {
                d.rounded(px(4.)).border_2().border_color(p.accent)
            } else if tip != usize::MAX {
                d.opacity(0.45)
            } else {
                d
            }
        }
    };
    let favorites = div()
        .flex()
        .gap(px(3.))
        .mx(px(4.))
        .mt(px(4.))
        .children((0..3).map(|_| div().flex_1().h(px(17.)).rounded(px(4.)).bg(p.tile)));
    let pinned = div()
        .flex()
        .flex_col()
        .gap(px(1.))
        .mt(px(6.))
        .child(row(30., false))
        .child(row(22., false));
    let today = div()
        .flex()
        .flex_col()
        .gap(px(1.))
        .mt(px(4.))
        .flex_1()
        .child(row(18., false))
        .child(row(34., true))
        .child(row(26., false))
        .child(row(30., false))
        .child(row(20., false));
    let foot = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(14.))
        .mx(px(4.))
        .mb(px(3.))
        .child(
            div()
                .map(highlight(tip == 3))
                .child(icon(icons::LIBRARY, 8., p.ink_3)),
        )
        .child(
            div()
                .flex()
                .gap(px(2.))
                .px(px(3.))
                .map(highlight(tip == 1))
                .child(planet(38., 6.))
                .child(planet(250., 5.))
                .child(planet(150., 5.)),
        )
        .child(icon(icons::PLUS, 8., p.ink_3));
    let command = (tip == 2).then(|| {
        div()
            .absolute()
            .left(px(140.))
            .top(px(40.))
            .w(px(205.))
            .rounded(px(6.))
            .bg(if p.dark {
                oklch(0.25, 0.012, p.h, 0.95)
            } else {
                oklch(0.985, 0.008, p.h, 0.95)
            })
            .shadow(vec![
                ring(p.line, 0.5),
                shadow(oklch(0.2, 0.03, p.h, 0.25), 6., 16., 0.),
            ])
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .h(px(14.))
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .text_size(px(7.))
                    .text_color(p.ink)
                    .child(icon(icons::SEARCH, 7., p.ink_3))
                    .child("road"),
            )
            .child(
                div()
                    .h(px(11.))
                    .px(px(4.))
                    .rounded(px(3.))
                    .bg(p.accent_fill)
                    .flex()
                    .items_center()
                    .text_size(px(6.))
                    .text_color(p.ink)
                    .child("Q1 roadmap"),
            )
            .child(
                div()
                    .h(px(11.))
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .text_size(px(6.))
                    .text_color(p.ink_2)
                    .child("Roadmap · Linear"),
            )
    });
    div()
        .w(px(410.))
        .h(px(249.))
        .flex_none()
        .rounded(px(10.))
        .overflow_hidden()
        .relative()
        .bg(chrome)
        .shadow(vec![
            ring(p.tile_edge, 0.5),
            shadow(oklch(0.3, 0.03, p.h, 0.08), 1., 4., 0.),
        ])
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(px(90.))
                .flex()
                .flex_col()
                .pt(px(4.))
                .child(
                    div()
                        .h(px(10.))
                        .mx(px(4.))
                        .flex()
                        .gap(px(3.))
                        .items_center()
                        .children((0..4).map(|_| div().size(px(4.)).rounded_full().bg(p.ink_4))),
                )
                .child(
                    div()
                        .h(px(13.))
                        .mx(px(4.))
                        .mt(px(2.))
                        .rounded(px(4.))
                        .bg(p.fill),
                )
                .child(favorites)
                .child(div().map(highlight(tip == 0)).child(pinned))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .map(highlight(tip == 0))
                        .child(today),
                )
                .child(foot),
        )
        .child(
            div()
                .absolute()
                .left(px(92.))
                .right(px(3.))
                .top(px(3.))
                .bottom(px(3.))
                .rounded(px(4.))
                .bg(page)
                .map(highlight(tip == 2))
                .px(px(60.))
                .pt(px(24.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .font_family("Georgia")
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.ink)
                        .child("A slower web"),
                )
                .child(div().text_size(px(6.5)).text_color(p.ink_2).child(
                    "What we lost when every page learned to shout, and how to get it back.",
                ))
                .children((0..4).map(|i| {
                    div()
                        .h(px(2.5))
                        .w(gpui::relative(if i == 3 { 0.6 } else { 1. }))
                        .rounded(px(1.))
                        .bg(p.line_strong)
                })),
        )
        .children(command)
}

impl Setup {
    fn screen_time_and_name(&self) -> (Screen, Instant) {
        if self.painting_leaving
            && let Some(previous) = self.leaving
        {
            return previous;
        }
        (self.flow.screen, self.entered)
    }

    fn screen_content(&self, screen: Screen, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        match screen {
            Screen::Welcome => self.welcome(p, cx),
            Screen::Import => self.import_screen(p, cx),
            Screen::Choose => self.choose_screen(p, cx),
            Screen::Coming => self.coming_screen(p, cx),
            Screen::Passwords => self.passwords_screen(p, cx),
            Screen::Look => self.look_screen(p, cx),
            Screen::Search => self.search_screen(p, cx),
            Screen::Default => self.default_screen(p, cx),
            Screen::Tour => self.tour_screen(p, cx),
        }
    }
}

fn panel(content: AnyElement, shift: f32, opacity: f32) -> gpui::Div {
    div()
        .absolute()
        .top_0()
        .left(px(shift))
        .size_full()
        .opacity(opacity)
        .pt(px(22.))
        .px(px(44.))
        .flex()
        .flex_col()
        .child(content)
}

impl Render for Setup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.shown_palette();
        if self.fading() {
            window.request_animation_frame();
        }
        self.focus_count.set(0);
        // Keys go to the setup window's root when nothing has them, and
        // after a step change, whose buttons are new.
        if !self.flow.ended && (self.refocus.take() || window.focused(cx).is_none()) {
            window.focus(&self.focus);
        }
        let elapsed = self.entered.elapsed();
        let length = Duration::from_millis(420);
        let animating = !motion::reduced() && elapsed < length;
        let t = (elapsed.as_secs_f32() / length.as_secs_f32()).min(1.);
        let shift = if animating {
            self.direction as f32 * 26. * (1. - motion::spring(t))
        } else {
            0.
        };
        let fade = if animating { motion::ease_out(t) } else { 1. };
        // The welcome mark, a spinner or the default step's dots move.
        let moving = (self.flow.screen == Screen::Welcome && elapsed < Duration::from_secs(3))
            || (self.flow.screen == Screen::Passwords
                && self.flow.password_stage == PasswordStage::Opened)
            || (self.flow.screen == Screen::Default && self.flow.default == DefaultStage::Ask)
            || self.run().is_some_and(|run| !run.is_done());
        if animating || (moving && !motion::reduced()) {
            window.request_animation_frame();
        }
        let exit = elapsed.as_secs_f32() / 0.22;
        let outgoing = if animating
            && exit < 1.
            && let Some((previous, _)) = self.leaving
        {
            self.painting_leaving = true;
            let content = self.screen_content(previous, &p, cx);
            self.painting_leaving = false;
            Some(panel(content, -18. * self.direction as f32 * exit, 1. - exit).id("leaving"))
        } else {
            self.leaving = None;
            None
        };
        let screen = self.screen_content(self.flow.screen, &p, cx);
        let root = div().key_context(super::CONTEXT).track_focus(&self.focus);
        #[cfg(target_os = "macos")]
        let root = root.on_action(cx.listener(|this, _: &super::Close, window, cx| {
            this.closed_by_user(cx);
            window.remove_window();
        }));
        root.on_action(cx.listener(|this, _: &Primary, _, cx| this.primary(cx)))
            .on_action(cx.listener(|this, _: &Back, _, cx| this.back(cx)))
            .on_action(cx.listener(|this, _: &ToggleMute, _, cx| this.toggle_mute(cx)))
            .on_action(
                cx.listener(|this, _: &FocusNext, window, cx| this.move_focus(false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &FocusPrevious, window, cx| {
                    this.move_focus(true, window, cx)
                }),
            )
            .size_full()
            .relative()
            .font_family(FONT)
            .text_color(p.ink)
            .bg(linear_gradient(
                172.,
                linear_color_stop(p.paint_top, 0.),
                linear_color_stop(p.paint_bottom, 1.),
            ))
            .when(!cfg!(target_os = "macos"), |el| {
                el.child(self.titlebar(&p, cx))
            })
            .child(self.progress(&p))
            .child(
                div()
                    .absolute()
                    .top(px(52.))
                    .left_0()
                    .right_0()
                    .bottom(px(56.))
                    .children(outgoing)
                    .child(panel(screen, shift, fade).id("current").occlude()),
            )
            .child(self.foot(&p, cx))
    }
}
