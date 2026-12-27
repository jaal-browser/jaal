use super::*;
use crate::theme::TypeScale;

impl SpaceEditor {
    fn transparency_off(&self, cx: &App) -> bool {
        self.shell
            .upgrade()
            .is_some_and(|shell| shell.read(cx).transparency_off())
    }

    fn grain_wave(&self, grain: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let (dim, lit) = (theme.line_strong, theme.ink_3);
        let bounds = self.wave_bounds.clone();
        div()
            .id("grain")
            .relative()
            .flex_1()
            .h(px(WAVE_HEIGHT))
            .cursor_ew_resize()
            .child(
                canvas(
                    move |area, _, _| bounds.set(Some(area)),
                    move |area, _, window, _| {
                        let width = f32::from(area.size.width);
                        let (left, top) = (f32::from(area.origin.x), f32::from(area.origin.y));
                        let at = 4. + grain * (width - 8.);
                        let point_at = |x: f32| {
                            let y = WAVE_HEIGHT / 2. + 8. * (x / 22. * std::f32::consts::TAU).sin();
                            point(px(left + x), px(top + y))
                        };
                        let path = |from: f32, to: f32| {
                            let mut builder = PathBuilder::stroke(px(3.));
                            builder.move_to(point_at(from));
                            let mut x = from;
                            while x < to {
                                x = (x + 2.).min(to);
                                builder.line_to(point_at(x));
                            }
                            builder.build().ok()
                        };
                        if let Some(path) = path(4., width - 4.) {
                            window.paint_path(path, dim);
                        }
                        if at > 4.5
                            && let Some(path) = path(4., at)
                        {
                            window.paint_path(path, lit);
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                // The thumb, placed by its share of the wave's width.
                div()
                    .absolute()
                    .top(px(6.))
                    .left(gpui::relative(grain.clamp(0., 1.)))
                    .ml(px(-7. + 4. - 8. * grain.clamp(0., 1.)))
                    .w(px(14.))
                    .h(px(32.))
                    .rounded(px(7.))
                    .bg(if theme.dark { theme.ink } else { theme.raised })
                    .shadow(vec![soft_shadow(0.2, 2., 6.)]),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.drag = Some(Drag::Grain);
                    this.drag_to(event.position, cx);
                }),
            )
    }

    fn opacity_dial(&self, opacity: f32, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let theme = &self.theme;
        let dim = theme.line_strong;
        let ink = theme.ink;
        let ink_2 = theme.ink_2;
        let raised = theme.raised;
        let line = theme.line;
        div()
            .id("opacity")
            .size(px(DIAL))
            .flex_none()
            .when(!self.transparency_off(cx), |dial| dial.cursor_ns_resize())
            .child(
                canvas(
                    |_, _, _| {},
                    move |area, _, window, _| {
                        let (cx0, cy0) = (
                            f32::from(area.origin.x) + DIAL / 2.,
                            f32::from(area.origin.y) + DIAL / 2.,
                        );
                        let t = (opacity - MIN_OPACITY) / (1. - MIN_OPACITY);
                        let at = |angle: f32, radius: f32| {
                            let a = angle.to_radians();
                            point(px(cx0 + radius * a.sin()), px(cy0 - radius * a.cos()))
                        };
                        // 17 ticks over 270 degrees; the lit ones show the value.
                        for index in 0..17 {
                            let angle = -135. + index as f32 * (270. / 16.);
                            let on = index as f32 / 16. <= t + 1e-6;
                            let mut builder = PathBuilder::stroke(px(if on { 1.8 } else { 1.4 }));
                            builder.move_to(at(angle, 21.));
                            builder.line_to(at(angle, 24.5));
                            if let Ok(path) = builder.build() {
                                window.paint_path(path, if on { ink_2 } else { dim });
                            }
                        }
                        let knob = Bounds::new(
                            point(px(cx0 - 15.5), px(cy0 - 15.5)),
                            size(px(31.), px(31.)),
                        );
                        window.paint_quad(
                            fill(knob, raised)
                                .corner_radii(px(15.5))
                                .border_widths(px(0.8))
                                .border_color(line),
                        );
                        let angle = -135. + t * 270.;
                        let mut builder = PathBuilder::stroke(px(2.));
                        builder.move_to(at(angle, 7.));
                        builder.line_to(at(angle, 12.5));
                        if let Ok(path) = builder.build() {
                            window.paint_path(path, ink);
                        }
                    },
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if this.transparency_off(cx) {
                        return;
                    }
                    this.drag = Some(Drag::Dial {
                        from_y: f32::from(event.position.y),
                        from: opacity,
                    });
                    cx.notify();
                }),
            )
    }

    pub(super) fn render_feel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let grain = self.space.look.grain;
        let opacity = self.space.look.opacity.clamp(MIN_OPACITY, 1.);
        let opaque = self.transparency_off(cx);
        let value = |name: &'static str, value: String| {
            div()
                .flex()
                .gap(px(4.))
                .child(name)
                .child(div().strong().text_color(theme.ink_2).child(value))
        };
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(2.))
                    .pt(px(2.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(self.grain_wave(grain, cx))
                    .child(
                        self.opacity_dial(opacity, cx)
                            .when(opaque, |dial| dial.opacity(0.35)),
                    ),
            )
            .child(
                div()
                    .px(px(2.))
                    .flex()
                    .justify_between()
                    .caption()
                    .text_color(theme.ink_3)
                    .child(value("Grain", percent(grain)))
                    .child(value(
                        "Opacity",
                        if opaque {
                            "Solid".into()
                        } else {
                            crate::look::opacity_label(opacity)
                        },
                    )),
            )
            .when(opaque, |panel| {
                panel.child(
                    div()
                        .id("enable-transparency")
                        .mt(px(6.))
                        .caption()
                        .cursor_pointer()
                        .text_color(theme.ink_2)
                        .hover(|s| s.underline())
                        .child("Turn on transparency for all spaces")
                        .on_click(cx.listener(|this, _, _, cx| {
                            let _ = this.shell.update(cx, |shell, cx| {
                                shell.change_setting(
                                    crate::settings::Setting::Transparency,
                                    "true",
                                    cx,
                                );
                            });
                            cx.notify();
                        })),
                )
            })
    }
}
