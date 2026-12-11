//! Rewind's page: the capture of the moment and the panel beside it, the
//! timeline under them, and the page for when Rewind is off or has just
//! started.

use std::sync::Arc;

use gpui::{
    AnyElement, Context, Focusable, ImageSource, ObjectFit, RenderImage, Window, canvas, div, img,
    prelude::*, px,
};

use super::super::LibraryView;
use super::day::DayModel;
use super::panel::marked_text;
use super::{CONTEXT, Refocus, RewindChange};
use crate::icons;
use crate::theme::{TypeScale, radius, space};
use crate::ui::{self, Button, EmptyState};

/// Below this Library width the capture goes and the panel takes the row.
const CAPTURE_FROM: f32 = 820.;
/// The panel is wider in a wide window.
const WIDE_PANEL_FROM: f32 = 1600.;
/// The shape of a capture before one has loaded: the recorder's 640 by
/// 430.
const CAPTURE_ASPECT: f32 = 640. / 430.;

impl LibraryView {
    pub(in crate::library_view) fn render_rewind(
        &mut self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.rewind.refocus.take() {
            Some(Refocus::Page) if self.rewind_on() => window.focus(&self.rewind.focus),
            Some(Refocus::Page) => window.focus(&self.focus_handle),
            Some(Refocus::Restore) => {
                if let Some(super::Popover::Restore { input, .. }) = &self.rewind.popover {
                    window.focus(&input.focus_handle(cx));
                }
            }
            None => {}
        }
        if !self.rewind_on() {
            return self.render_rewind_off(cx);
        }
        let Some(day) = self.rewind.day.clone() else {
            return div().flex_1().into_any_element();
        };
        let first = day.visits.is_empty()
            && day.start == self.rewind.today()
            && self.rewind.size.is_none()
            && self.rewind.searched.is_none();
        let stage = if first {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(self.render_first_day())
                .into_any_element()
        } else {
            self.render_stage(&day, width, cx)
        };
        div()
            .id("rewind")
            .key_context(CONTEXT)
            .track_focus(&self.rewind.focus)
            .on_action(cx.listener(|this, _: &super::StepBack, _, cx| this.step(false, false, cx)))
            .on_action(
                cx.listener(|this, _: &super::StepForward, _, cx| this.step(true, false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &super::StretchBack, _, cx| this.step(false, true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &super::StretchForward, _, cx| this.step(true, true, cx)),
            )
            .on_action(cx.listener(|this, _: &super::DayBack, _, cx| this.go_to_day(-1, cx)))
            .on_action(cx.listener(|this, _: &super::DayForward, _, cx| this.go_to_day(1, cx)))
            .on_action(cx.listener(|this, _: &super::FirstVisit, _, cx| this.go_to_end(false, cx)))
            .on_action(cx.listener(|this, _: &super::LastVisit, _, cx| this.go_to_end(true, cx)))
            .on_action(cx.listener(|this, _: &super::RestoreMoment, _, cx| this.open_restore(cx)))
            .on_action(
                cx.listener(|this, _: &super::FocusRewindSearch, window, cx| {
                    this.focus_search(window, cx);
                }),
            )
            .size_full()
            .px(px(space::S4))
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().pt(px(space::S2)).child(stage))
            .child(self.render_timeline(&day, width, window, cx))
            .into_any_element()
    }

    fn render_stage(&self, day: &DayModel, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let panel_width = if width >= WIDE_PANEL_FROM { 400. } else { 360. };
        let with_capture = width >= CAPTURE_FROM;
        let panel = if self.rewind.searched.is_some() {
            self.render_hits(cx)
        } else {
            self.render_moment(day, cx)
        };
        let measured = self.rewind.stage.clone();
        div()
            .size_full()
            .relative()
            .flex()
            .gap(px(space::S8))
            .child(
                canvas(
                    move |bounds, window, _| {
                        let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                        if measured.get() != size {
                            measured.set(size);
                            window.refresh();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .when(with_capture, |stage| {
                let room = self.rewind.stage.get();
                stage.child(self.render_capture((room.0 - panel_width - space::S8, room.1)))
            })
            .child(
                div()
                    .when(with_capture, |panel| panel.w(px(panel_width)).flex_none())
                    .when(!with_capture, |panel| panel.flex_1())
                    .h_full()
                    .min_w_0()
                    .child(panel),
            )
            .into_any_element()
    }

    /// The page as it looked at the moment, as large as the room allows at
    /// its own shape. The last picture stays until the next one decodes.
    fn render_capture(&self, room: (f32, f32)) -> AnyElement {
        let theme = &self.data.theme;
        let visit = if self.rewind.searched.is_some() {
            self.rewind.hits.get(self.rewind.hit).map(|hit| hit.visit)
        } else {
            self.front_visit().map(|visit| visit.id)
        };
        let image: Option<Arc<RenderImage>> =
            match visit.and_then(|visit| self.rewind.capture(visit)) {
                Some(Some(image)) => Some(image.clone()),
                Some(None) => None,
                None => self.rewind.shown.clone(),
            };
        let aspect = image
            .as_ref()
            .map(|image| image.size(0))
            .filter(|size| size.height.0 > 0)
            .map_or(CAPTURE_ASPECT, |size| {
                size.width.0 as f32 / size.height.0 as f32
            });
        let (card_width, card_height) = card_size(room, aspect);
        let strip = self
            .rewind
            .searched
            .as_ref()
            .and_then(|_| self.rewind.hits.get(self.rewind.hit))
            .map(|hit| {
                div()
                    .absolute()
                    .left(px(space::S3))
                    .right(px(space::S3))
                    .bottom(px(space::S3))
                    .px(px(space::S3))
                    .py(px(space::S2))
                    .flex()
                    .gap(px(space::S2))
                    .rounded(px(radius::MEDIUM))
                    .bg(theme.menu)
                    .border_1()
                    .border_color(theme.glass_edge)
                    .shadow(theme.pop_shadow.clone())
                    .caption()
                    .text_color(theme.ink_2)
                    .child(
                        div()
                            .mt(px(1.))
                            .child(ui::icon(icons::DOCUMENT, theme.ink_3)),
                    )
                    .child(div().flex_1().min_w_0().line_clamp(2).child(marked_text(
                        &hit.excerpt,
                        &hit.marks,
                        theme.accent_fill,
                    )))
            });
        let fallback = visit.is_some() && image.is_none();
        div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .w(px(card_width))
                    .h(px(card_height))
                    .relative()
                    .overflow_hidden()
                    .rounded(px(radius::LARGE))
                    .bg(theme.surface_2)
                    .border_1()
                    .border_color(theme.card_outline)
                    .shadow(theme.raised_shadow.clone())
                    .when_some(image, |card, image| {
                        card.child(
                            img(ImageSource::Render(image))
                                .size_full()
                                .object_fit(ObjectFit::Cover),
                        )
                    })
                    .when(fallback, |card| {
                        card.flex().items_center().justify_center().child(
                            div()
                                .caption()
                                .text_color(theme.ink_3)
                                .child("No picture of this page"),
                        )
                    })
                    .children(strip),
            )
            .into_any_element()
    }

    fn render_first_day(&self) -> AnyElement {
        let theme = &self.data.theme;
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(EmptyState::new(
                icons::REWIND,
                "Rewind starts now",
                "Browse as you always do. Come back here to find anything you saw, or to bring \
                 back the tabs you had open at any moment.",
                theme,
            ))
            .child(self.render_promises(false))
            .into_any_element()
    }

    /// What Rewind keeps and what it never records, as lines with icons.
    fn render_promises(&self, deleting: bool) -> AnyElement {
        let theme = &self.data.theme;
        let line = |icon, text: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(space::S2))
                .caption()
                .text_color(theme.ink_2)
                .child(ui::icon(icon, theme.ink_3))
                .child(text)
        };
        div()
            .mt(-px(space::S8))
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .child(line(
                icons::LOCK,
                if self.data.rewind.ai {
                    "Kept on this computer. Your AI sees page titles, to name stretches"
                } else {
                    "Kept on this computer, never sent anywhere"
                },
            ))
            .child(line(
                icons::EYE_OFF,
                "Never records private windows, passwords, payments or what you type",
            ))
            .when(deleting, |lines| {
                lines.child(line(
                    icons::TRASH,
                    "Delete a stretch, a day or all of it at any time",
                ))
            })
            .into_any_element()
    }

    /// Rewind's own switch: off until you turn it on.
    fn render_rewind_off(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        div()
            .debug_selector(|| "rewind-off".into())
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .pb(px(space::S12))
            .child(EmptyState::new(
                icons::REWIND,
                "Rewind is off",
                "Turn it on to find anything you\u{2019}ve seen, and to bring back the tabs you \
                 had open at any moment.",
                theme,
            ))
            .child(self.render_promises(true))
            .child(
                div()
                    .mt(px(space::S6))
                    .flex()
                    .gap(px(space::S2))
                    .child(
                        Button::primary("rewind-turn-on", "Turn on Rewind", theme).on_click(
                            cx.listener(|this, _, _, cx| this.turn_rewind(RewindChange::On, cx)),
                        ),
                    )
                    .child(
                        Button::ghost("rewind-choose", "Choose what to record", theme).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.call(cx, |shell, cx| {
                                    shell.open_settings(
                                        crate::settings::Section::Rewind,
                                        String::new(),
                                        cx,
                                    );
                                });
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }
}

/// The largest card of the capture's shape that fits the room.
fn card_size(room: (f32, f32), aspect: f32) -> (f32, f32) {
    let width = room.0.min(room.1 * aspect).max(0.);
    (width, width / aspect)
}

#[cfg(test)]
mod tests {
    use super::card_size;

    #[test]
    fn the_capture_fills_the_width_or_the_height_at_its_own_shape() {
        assert_eq!(card_size((698., 1000.), 1.5), (698., 698. / 1.5));
        assert_eq!(card_size((2000., 400.), 1.5), (600., 400.));
        assert_eq!(card_size((-10., 400.), 1.5), (0., 0.));
    }
}
