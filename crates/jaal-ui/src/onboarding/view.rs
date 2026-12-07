mod import_choices;
mod import_sources;
mod password_import;
mod preferences;
mod tour;

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, BoxShadow, Context, FontWeight, Hsla, IntoElement, ParentElement, Render, Rgba,
    SharedString, Styled, Window, WindowControlArea, div, linear_color_stop, linear_gradient,
    point, prelude::*, px, svg,
};

use super::import::Kind;
use super::palette::Palette;
use super::sound::Sfx;
use super::steps::{DefaultStage, PasswordStage, Screen};
use super::{Back, FocusNext, FocusPrevious, Primary, Setup, ToggleMute, and_list, plural};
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

/// A browser's own app icon from Windows, or while it loads (and for a
/// browser that isn't installed) a neutral tile with its initial: never a
/// made-up logo.
fn browser_icon_or_initial(p: &Palette, id: &str, name: &str, size: f32) -> AnyElement {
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

fn initial_avatar(name: &str, size: f32) -> impl IntoElement {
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

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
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
        // The welcome browser_icon_or_initial, a spinner or the default step's dots move.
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
