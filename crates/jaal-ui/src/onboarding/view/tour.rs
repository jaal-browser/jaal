use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px};

use super::super::import::Kind;
use super::super::steps::{Flow, SWATCHES, TIPS};
use super::super::{Setup, fmt};
use super::{DISPLAY, Palette, icon, planet, ring, shadow};
use crate::{
    icons,
    theme::{FONT, oklch},
};

impl Setup {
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

    pub(super) fn tour_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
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
}

#[expect(clippy::too_many_lines, reason = "predates the slop gates")]
fn tour_figure(p: &Palette, tip: usize, flow: &Flow) -> impl IntoElement {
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
