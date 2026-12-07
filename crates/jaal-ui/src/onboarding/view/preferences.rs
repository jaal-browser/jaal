use gpui::{
    AnyElement, Context, FontWeight, Rgba, SharedString, div, linear_color_stop, linear_gradient,
    prelude::*, px, svg,
};

use super::super::import;
use super::super::sound::Sfx;
use super::super::steps::{CLAY, DefaultStage, ENGINES, SWATCHES, Theme};
use super::super::{Setup, plural};
use super::{Palette, icon, initial_avatar, planet, radio, ring, shadow};
use crate::{icons, theme::oklch};

impl Setup {
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    pub(super) fn look_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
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
            } else if index == CLAY {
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

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    pub(super) fn search_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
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

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    pub(super) fn default_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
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
                                            .child(initial_avatar("Maya", 20.))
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
}
