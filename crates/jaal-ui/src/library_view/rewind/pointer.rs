//! The day track under the pointer: press or drag to move the playhead,
//! the wheel to step through visits; and the few shapes divs can't draw.

use gpui::{
    Bounds, BorderStyle, Context, Corners, Edges, Hsla, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Rgba, ScrollDelta, ScrollWheelEvent,
    Stateful, Div, Styled, Window, canvas, point, prelude::*, px,
};

use super::model;
use crate::library_view::LibraryView;

/// A press snaps to a visit's start this close, in DIPs.
const SNAP: f32 = 6.;

impl LibraryView {
    /// Makes `area` move the playhead: `track` is where the day's hours
    /// lie, from its last paint.
    pub(super) fn rewind_pointer(&self, area: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        area.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.rewind.dragging = true;
                this.rewind.popover = None;
                window.focus(&this.rewind.focus);
                this.rewind_point(event.position.x, cx);
            }),
        )
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
            if this.rewind.dragging && event.pressed_button == Some(MouseButton::Left) {
                this.rewind_point(event.position.x, cx);
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _: &MouseUpEvent, _, cx| this.rewind_release(cx)),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, _: &MouseUpEvent, _, cx| this.rewind_release(cx)),
        )
        .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
            this.rewind_wheel(event, cx);
        }))
    }

    fn rewind_point(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let page = &self.rewind;
        let track = page.track.get();
        let width = f32::from(track.size.width);
        if width <= 0. {
            return;
        }
        let range = model::hour_range(&[&page.day], super::now_ms());
        let x = f32::from(x - track.origin.x);
        let at = model::at_x(x, page.day.start, range, width);
        let within = model::at_x(SNAP, 0, range, width) - model::at_x(0., 0, range, width);
        let at = model::snap(&page.day, at, within).min(super::now_ms());
        self.rewind_move_to(at, false, cx);
    }

    fn rewind_release(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.rewind.dragging) {
            self.rewind_decode_near(cx);
        }
    }

    /// A wheel notch steps one visit; a trackpad's sideways scroll moves
    /// the playhead with the fingers.
    fn rewind_wheel(&mut self, event: &ScrollWheelEvent, cx: &mut Context<Self>) {
        match event.delta {
            ScrollDelta::Lines(lines) if lines.y != 0. => {
                // Down, toward the bottom of the page, is later.
                self.rewind_step(if lines.y < 0. { 1 } else { -1 }, false, cx);
            }
            ScrollDelta::Pixels(delta) if delta.x.abs() > delta.y.abs() => {
                let page = &self.rewind;
                let width = f32::from(page.track.get().size.width).max(1.);
                let range = model::hour_range(&[&page.day], super::now_ms());
                let per_px = model::at_x(1., 0, range, width) - model::at_x(0., 0, range, width);
                let at = page.playhead - (f32::from(delta.x) * per_px as f32) as i64;
                self.rewind_move_to(at.min(super::now_ms()), false, cx);
            }
            _ => {}
        }
    }
}

/// Where controls were drawn, by name, as last logged.
pub(super) type Anchors = std::rc::Rc<std::cell::RefCell<Vec<(&'static str, (i32, i32))>>>;

/// Logs the middle of the element it fills, in DIPs from the window's
/// corner, whenever it moves: "ui: rewind control week 652 612". Browser
/// checks press controls there, as GPUI has no accessibility tree.
pub(super) fn anchor(name: &'static str, anchors: Anchors) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            let center = bounds.center();
            let at = (f32::from(center.x).round() as i32, f32::from(center.y).round() as i32);
            let mut anchors = anchors.borrow_mut();
            match anchors.iter_mut().find(|(each, _)| *each == name) {
                Some((_, last)) if *last == at => return,
                Some((_, last)) => *last = at,
                None => anchors.push((name, at)),
            }
            crate::log(&format!("ui: rewind control {name} {} {}", at.0, at.1));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

/// Records its own bounds into `cell` each frame; laid over the track.
pub(super) fn measure(cell: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>) -> impl IntoElement {
    canvas(move |bounds, _, _| cell.set(bounds), |_, _, _, _| {})
        .absolute()
        .size_full()
}

/// Today after now: a dashed outline open on its left, on the surface.
pub(super) fn future(line: Rgba, ground: Rgba, radius: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window: &mut Window, _| {
            let r = px(radius);
            window.paint_quad(gpui::quad(
                bounds,
                Corners {
                    top_left: px(0.),
                    bottom_left: px(0.),
                    top_right: r,
                    bottom_right: r,
                },
                ground,
                Edges {
                    top: px(1.),
                    right: px(1.),
                    bottom: px(1.),
                    left: px(0.),
                },
                Hsla::from(line),
                BorderStyle::Dashed,
            ));
        },
    )
    .size_full()
}

/// The paused span's hatch: 1 px lines every 7 at 135°.
pub(super) fn hatch(line: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window: &mut Window, _| {
            let height = f32::from(bounds.size.height);
            let width = f32::from(bounds.size.width);
            let mut path = PathBuilder::stroke(px(1.));
            let mut x = -height;
            while x < width {
                path.move_to(bounds.origin + point(px(x), px(height)));
                path.line_to(bounds.origin + point(px(x + height), px(0.)));
                x += 7. * std::f32::consts::SQRT_2;
            }
            if let Ok(path) = path.build() {
                window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                    window.paint_path(path, line);
                });
            }
        },
    )
    .size_full()
}

/// A search match on the tick row: a 9 diamond in `ink` with a 1.5
/// `surface` ring.
pub(super) fn diamond(ink: Rgba, ring: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window: &mut Window, _| {
            let center = bounds.center();
            for (half, color) in [(6.4, ring), (4.6, ink)] {
                let mut path = PathBuilder::fill();
                path.move_to(center + point(px(0.), px(-half)));
                path.line_to(center + point(px(half), px(0.)));
                path.line_to(center + point(px(0.), px(half)));
                path.line_to(center + point(px(-half), px(0.)));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .size(px(13.))
}
