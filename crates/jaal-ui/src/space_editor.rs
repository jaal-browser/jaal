//! The space editor has an icon picker, a name field and a pad
//! where up to three colors are dragged (left to right is the hue, top to
//! bottom how strong), auto, light or dark, presets with the galaxy first,
//! a wavy slider for grain and a dial for how opaque the chrome is over the
//! blurred desktop. Every change shows in the window behind it at once.
//!
//! The icon picker opens beside it, as in Zen: planets, emoji or icons.
//! With AI threads on, "Model" picks the space's own model in the same spot,
//! so a Work space can use a work account (docs/ai.md, section 1).
//!
//! Like the menus, it is drawn inside the sidebar's window (menu.rs says
//! why); while it is open that window reaches over the page for it.

use std::cell::Cell;
use std::rc::Rc;

use crate::ai::model_menu::{Menu, logo};
use crate::ai::providers::{self, Choice, Instance, ProviderList};
use crate::icons;
use crate::look::{Dot, Look, MAX_COLORS, MIN_OPACITY, Mode as LookMode, PRESETS};
use crate::settings::{AiSettings, ModelRef};
use crate::shell::Shell;
use crate::sidebar::{SPACE_ICONS, Space};
use crate::space_icon::{self, EMOJI, PLANETS};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{Theme, TypeScale, oklch, radius, space};
use gpui::{
    AnyElement, App, Bounds, BoxShadow, Context, DispatchPhase, Entity, FocusHandle, Focusable,
    FontWeight, Hsla, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathBuilder, Pixels, Rgba, Subscription, WeakEntity, Window, actions, canvas, div, fill,
    linear_color_stop, linear_gradient, point, prelude::*, px, size, svg,
};

pub const WIDTH: f32 = 312.;
pub const PICKER_WIDTH: f32 = 272.;
/// From the window's left edge, and the gap between the editor and the
/// picker.
pub const LEFT: f32 = 46.;
const GAP: f32 = 8.;
/// Above the window's bottom edge: clear of the sidebar's foot.
pub const BOTTOM: f32 = 50.;
const PADDING: f32 = 10.;
const RADIUS: f32 = 16.;
const PAD_WIDTH: f32 = WIDTH - 2. * PADDING;
const PAD_HEIGHT: f32 = 212.;
/// The pad's dot grid, every 12 DIPs.
const GRID: f32 = 12.;
const MAIN_DOT: f32 = 30.;
const DOT: f32 = 18.;
const PRESET: f32 = 24.;
const PRESETS_PER_PAGE: usize = 8;
const WAVE_HEIGHT: f32 = 44.;
const DIAL: f32 = 52.;
/// How far a drag on the dial moves it end to end.
const DIAL_TRAVEL: f32 = 160.;
const PICKER_COLUMNS: usize = 7;
/// Room right of the boxes for their shadow, inside the sidebar's window.
const SHADOW_ROOM: f32 = 30.;

/// How wide the sidebar's window must be while the editor is open.
pub fn reach(picker_open: bool) -> i32 {
    let right = LEFT + WIDTH + if picker_open { GAP + PICKER_WIDTH } else { 0. };
    (right + SHADOW_ROOM) as i32
}

actions!(space_editor, [Dismiss]);

const CONTEXT: &str = "SpaceEditor";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Dismiss, Some(CONTEXT))]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The space was made when the editor opened; Escape removes it.
    New,
    Edit,
}

/// What opens beside the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Icons,
    Model,
}

/// What the Model row needs: the app's AI choices, the checked accounts and
/// this space's own model. None while AI threads are off: the row is gone.
#[derive(Clone)]
pub struct SpaceAi {
    pub(crate) settings: AiSettings,
    pub(crate) providers: Option<ProviderList>,
    pub(crate) model: Option<ModelRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PickerTab {
    Planets,
    Emoji,
    Icons,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    Dot(usize),
    Grain,
    /// The dial: where the drag started and the opacity then.
    Dial {
        from_y: f32,
        from: f32,
    },
}

pub struct SpaceEditor {
    shell: WeakEntity<Shell>,
    space: Space,
    mode: Mode,
    name: Entity<TextInput>,
    /// Whether the system is dark: the space's own mode decides the rest.
    system_dark: bool,
    /// The sidebar is on the right: the picker opens left of the editor.
    sidebar_right: bool,
    theme: Theme,
    ai: Option<SpaceAi>,
    side: Option<Side>,
    picker_tab: PickerTab,
    preset_page: usize,
    drag: Option<Drag>,
    pad_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    wave_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl SpaceEditor {
    /// A new editor for `space`, with the keyboard in its name.
    pub fn new(
        shell: WeakEntity<Shell>,
        space: Space,
        mode: Mode,
        system_dark: bool,
        sidebar_right: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = Theme::of_space(&space, system_dark);
        let name = cx.new(|cx| {
            let mut input = TextInput::new(
                "Name",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            );
            input.set_text(space.name.clone(), cx);
            input.select_all_text(cx);
            input
        });
        window.focus(&name.focus_handle(cx));
        let subscriptions = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut Self, _, event, _, cx| match event {
                TextInputEvent::Changed(text) => {
                    let text = text.trim().to_string();
                    if !text.is_empty() {
                        this.edit(true, cx, |space| space.name = text);
                    }
                }
                TextInputEvent::Submit(_) => this.finish(false, cx),
                TextInputEvent::Cancel => this.finish(this.mode == Mode::New, cx),
            },
        )];
        let preset_page = PRESETS
            .iter()
            .position(|(galaxy, dots)| *galaxy == space.look.galaxy && space.look.colors == *dots)
            .map_or(0, |index| index / PRESETS_PER_PAGE);
        SpaceEditor {
            shell,
            space,
            mode,
            name,
            system_dark,
            sidebar_right,
            theme,
            ai: None,
            side: None,
            picker_tab: PickerTab::Planets,
            preset_page,
            drag: None,
            pad_bounds: Rc::default(),
            wave_bounds: Rc::default(),
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Changes the space here and in the window at once. `save` writes the
    /// sidebar's file; a drag saves once, when it ends.
    fn edit(&mut self, save: bool, cx: &mut Context<Self>, change: impl FnOnce(&mut Space)) {
        change(&mut self.space);
        let space = self.space.clone();
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.update_space(space, save, cx));
        // The editor follows the space's colors, as the window does.
        self.theme = Theme::of_space(&self.space, self.system_dark);
        cx.notify();
    }

    fn edit_look(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Look)) {
        let save = self.drag.is_none();
        self.edit(save, cx, |space| change(&mut space.look));
    }

    /// Closes the editor. `cancel` takes a new space away again.
    fn finish(&mut self, cancel: bool, cx: &mut Context<Self>) {
        let id = self.space.id;
        let remove = cancel && self.mode == Mode::New;
        let _ = self.shell.update(cx, |shell, cx| {
            shell.close_space_editor(cx);
            if remove {
                shell.delete_space(id, cx);
            }
        });
    }

    /// Adds the Model row. Without it the editor has no AI in it.
    pub fn with_ai(mut self, ai: Option<SpaceAi>) -> Self {
        self.ai = ai;
        self
    }

    /// Opens `side` beside the editor, or closes it when it is open.
    fn toggle_side(&mut self, side: Side, cx: &mut Context<Self>) {
        self.side = (self.side != Some(side)).then_some(side);
        let open = self.side.is_some();
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.space_editor_resized(open, cx));
        cx.notify();
    }

    fn pick_model(&mut self, model: Option<ModelRef>, cx: &mut Context<Self>) {
        let id = self.space.id;
        if let Some(ai) = &mut self.ai {
            ai.model = model.clone();
        }
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.set_space_model(id, model, cx));
        self.toggle_side(Side::Model, cx);
    }

    fn drag_to(&mut self, position: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else { return };
        let (x, y) = (f32::from(position.x), f32::from(position.y));
        match drag {
            Drag::Dot(index) => {
                let Some(pad) = self.pad_bounds.get() else {
                    return;
                };
                let dot = Dot(
                    ((x - f32::from(pad.origin.x)) / f32::from(pad.size.width)).clamp(0., 1.),
                    ((y - f32::from(pad.origin.y)) / f32::from(pad.size.height)).clamp(0., 1.),
                );
                self.edit_look(cx, |look| {
                    if let Some(slot) = look.colors.get_mut(index) {
                        *slot = dot;
                    }
                    // A dragged color is a color, not the galaxy.
                    look.galaxy = false;
                });
            }
            Drag::Grain => {
                let Some(wave) = self.wave_bounds.get() else {
                    return;
                };
                let grain = wave_value(x - f32::from(wave.origin.x), f32::from(wave.size.width));
                self.edit_look(cx, |look| look.grain = grain);
            }
            Drag::Dial { from_y, from } => {
                let opacity =
                    (from + (from_y - y) / DIAL_TRAVEL * (1. - MIN_OPACITY)).clamp(MIN_OPACITY, 1.);
                self.edit_look(cx, |look| look.opacity = opacity);
            }
        }
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            // Saves what the drag left.
            self.edit(true, cx, |_| {});
        }
    }
}

/// The grain for a point `x` DIPs into a wave `width` wide: its ends sit 4
/// DIPs in.
fn wave_value(x: f32, width: f32) -> f32 {
    ((x - 4.) / (width - 8.).max(1.)).clamp(0., 1.)
}

/// The colors of the pad: light or dark, as the space's chrome is.
struct PadColors {
    lightness: f32,
    chroma: f32,
    floor: Rgba,
    grid: Rgba,
}

fn pad_colors(dark: bool) -> PadColors {
    if dark {
        PadColors {
            lightness: 0.34,
            chroma: 0.08,
            floor: oklch(0.24, 0., 0., 0.95),
            grid: oklch(1., 0., 0., 0.13),
        }
    } else {
        PadColors {
            lightness: 0.92,
            chroma: 0.06,
            floor: oklch(0.93, 0., 0., 0.95),
            grid: oklch(0., 0., 0., 0.16),
        }
    }
}

fn soft_shadow(alpha: f32, y: f32, blur: f32) -> BoxShadow {
    BoxShadow {
        color: Hsla::from(oklch(0., 0., 0., alpha)),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur / 2.),
        spread_radius: px(0.),
    }
}

/// A round swatch with a white ring, as the pad's dots are drawn.
fn ringed(color: Rgba, diameter: f32, ring: f32) -> gpui::Div {
    div()
        .size(px(diameter + 2. * ring))
        .rounded_full()
        .bg(gpui::white())
        .shadow(vec![soft_shadow(0.35, ring, 10.)])
        .flex()
        .items_center()
        .justify_center()
        .child(div().size(px(diameter)).rounded_full().bg(color))
}

/// What a preset looks like: its colors, or a little night sky.
fn preset_swatch(galaxy: bool, dots: &[Dot]) -> gpui::Div {
    let swatch = div()
        .size(px(PRESET))
        .rounded_full()
        .overflow_hidden()
        .relative();
    if galaxy {
        let hue = dots[0].hue();
        let star = |x: f32, y: f32| {
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .size(px(1.4))
                .rounded_full()
                .bg(gpui::white())
        };
        return swatch
            .bg(linear_gradient(
                135.,
                linear_color_stop(oklch(0.45, 0.14, hue, 1.), 0.),
                linear_color_stop(oklch(0.15, 0.03, hue, 1.), 1.),
            ))
            .child(star(7., 7.))
            .child(star(15., 14.));
    }
    let color = |dot: Dot| oklch(0.74, dot.chroma(), dot.hue(), 1.);
    match dots {
        [one] => swatch.bg(color(*one)),
        [first, .., last] => swatch.bg(linear_gradient(
            135.,
            linear_color_stop(color(*first), 0.),
            linear_color_stop(color(*last), 1.),
        )),
        [] => swatch,
    }
}

impl Focusable for SpaceEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SpaceEditor {
    fn icon_button(
        &self,
        id: impl Into<gpui::ElementId>,
        icon: &'static str,
        on: bool,
        enabled: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = &self.theme;
        div()
            .id(id)
            .size(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(on, |button| {
                button.bg(theme.raised).shadow(theme.raised_shadow.clone())
            })
            .when(!on && enabled, |button| {
                button.hover(|style| style.bg(theme.fill))
            })
            .when(!enabled, |button| button.opacity(0.35))
            .child(svg().path(icon).size(px(16.)).text_color(if on {
                theme.ink
            } else {
                theme.ink_2
            }))
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn render_pad(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let look = &self.space.look;
        let colors = pad_colors(theme.dark);
        let (lightness, chroma) = (colors.lightness, colors.chroma);
        let grid = colors.grid;
        let bounds = self.pad_bounds.clone();
        let dots = look.colors.iter().enumerate().rev().map(|(index, dot)| {
            let main = index == 0;
            let (diameter, ring) = if main { (MAIN_DOT, 3.5) } else { (DOT, 2.5) };
            let half = diameter / 2. + ring;
            div()
                .id(("pad-dot", index))
                .absolute()
                .left(px(dot.0 * PAD_WIDTH - half))
                .top(px(dot.1 * PAD_HEIGHT - half))
                .cursor_grab()
                .child(ringed(dot.swatch(), diameter, ring))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        this.drag = Some(Drag::Dot(index));
                        cx.notify();
                        cx.stop_propagation();
                    }),
                )
        });
        let mode = |id: &'static str, icon: &'static str, mode: LookMode| {
            self.icon_button(id, icon, mode == look.mode && !look.galaxy, true)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.edit_look(cx, |look| {
                        look.mode = mode;
                        look.galaxy = false;
                    })
                }))
        };
        let can_add = look.colors.len() < MAX_COLORS;
        let can_remove = look.colors.len() > 1;
        div()
            .id("pad")
            .relative()
            .w(px(PAD_WIDTH))
            .h(px(PAD_HEIGHT))
            .flex_none()
            .rounded(px(12.))
            .overflow_hidden()
            .border_1()
            .border_color(theme.line)
            .child(
                canvas(
                    |_, _, _| {},
                    move |area, _, window, _| {
                        // GPUI's gradients take two stops: the hue wheel is
                        // eight of them, each a hair wider than its share so
                        // no seam shows between them.
                        let width = f32::from(area.size.width) / 8.;
                        for step in 0..8 {
                            let from = step as f32 * 45.;
                            let left = f32::from(area.origin.x) + step as f32 * width;
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(px(left), area.origin.y),
                                    size(px(width + 1.), area.size.height),
                                ),
                                linear_gradient(
                                    90.,
                                    linear_color_stop(oklch(lightness, chroma, from, 1.), 0.),
                                    linear_color_stop(oklch(lightness, chroma, from + 45., 1.), 1.),
                                ),
                            ));
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(div().absolute().size_full().bg(linear_gradient(
                180.,
                linear_color_stop(
                    Rgba {
                        a: 0.,
                        ..colors.floor
                    },
                    0.1,
                ),
                linear_color_stop(colors.floor, 0.96),
            )))
            .child(
                canvas(
                    move |area, _, _| bounds.set(Some(area)),
                    move |area, _, window, _| {
                        let (left, top) = (f32::from(area.origin.x), f32::from(area.origin.y));
                        let mut y = GRID / 2.;
                        while y < PAD_HEIGHT {
                            let mut x = GRID / 2.;
                            while x < PAD_WIDTH {
                                window.paint_quad(
                                    fill(
                                        Bounds::new(
                                            point(px(left + x - 0.9), px(top + y - 0.9)),
                                            size(px(1.8), px(1.8)),
                                        ),
                                        grid,
                                    )
                                    .corner_radii(px(0.9)),
                                );
                                x += GRID;
                            }
                            y += GRID;
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            // A press on the pad itself moves the first color there.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.drag = Some(Drag::Dot(0));
                    this.drag_to(event.position, cx);
                }),
            )
            .children(dots)
            .child(
                div()
                    .absolute()
                    .top(px(8.))
                    .w_full()
                    .flex()
                    .justify_center()
                    .gap(px(10.))
                    .child(mode("look-auto", icons::SPARKLE, LookMode::Auto))
                    .child(mode("look-light", icons::SUN, LookMode::Light))
                    .child(mode("look-dark", icons::MOON, LookMode::Dark)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(8.))
                    .w_full()
                    .flex()
                    .justify_center()
                    .gap(px(10.))
                    .child(
                        self.icon_button("look-add", icons::PLUS, false, can_add)
                            .when(can_add, |button| {
                                button.on_click(cx.listener(|this, _, _, cx| {
                                    this.edit_look(cx, |look| {
                                        look.add_color();
                                    })
                                }))
                            }),
                    )
                    .child(
                        self.icon_button("look-remove", icons::MINUS, false, can_remove)
                            .when(can_remove, |button| {
                                button.on_click(cx.listener(|this, _, _, cx| {
                                    this.edit_look(cx, |look| {
                                        look.remove_color();
                                    })
                                }))
                            }),
                    )
                    .child(
                        self.icon_button("look-harmony", icons::HARMONY, false, true)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.edit_look(cx, |look| {
                                    look.colors = look.harmony();
                                    look.galaxy = false;
                                })
                            })),
                    ),
            )
    }

    fn render_presets(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let pages = PRESETS.len().div_ceil(PRESETS_PER_PAGE);
        let page = self.preset_page.min(pages - 1);
        let swatches = PRESETS
            .iter()
            .enumerate()
            .skip(page * PRESETS_PER_PAGE)
            .take(PRESETS_PER_PAGE)
            .map(|(index, &(galaxy, dots))| {
                let on = self.space.look.galaxy == galaxy && self.space.look.colors == dots;
                div()
                    .id(("preset", index))
                    .size(px(PRESET + 6.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .when(on, |ring| ring.border_2().border_color(theme.ink_3))
                    .child(
                        preset_swatch(galaxy, dots).when(on, |swatch| swatch.size(px(PRESET - 4.))),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit_look(cx, |look| {
                            look.colors = dots.to_vec();
                            look.galaxy = galaxy;
                        })
                    }))
            });
        let step = |id: &'static str, icon: &'static str, delta: isize, enabled: bool| {
            div()
                .id(id)
                .size(px(22.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .when(!enabled, |button| button.opacity(0.35))
                .when(enabled, |button| {
                    button
                        .hover(|style| style.bg(theme.fill))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.preset_page = (this.preset_page as isize + delta).max(0) as usize;
                            cx.notify();
                        }))
                })
                .child(svg().path(icon).size(px(14.)).text_color(theme.ink_3))
        };
        div()
            .mt(px(10.))
            .mb(px(6.))
            .flex()
            .items_center()
            .gap(px(2.))
            .child(step("presets-back", icons::BACK, -1, page > 0))
            .child(div().flex_1().flex().justify_between().children(swatches))
            .child(step("presets-next", icons::FORWARD, 1, page + 1 < pages))
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn render_feel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let grain = self.space.look.grain;
        let opacity = self.space.look.opacity.clamp(MIN_OPACITY, 1.);
        let (dim, lit) = (theme.line_strong, theme.ink_3);
        let bounds = self.wave_bounds.clone();
        let wave = div()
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
                    .bg(if theme.dark {
                        gpui::white().into()
                    } else {
                        theme.raised
                    })
                    .shadow(vec![soft_shadow(0.2, 2., 6.)]),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.drag = Some(Drag::Grain);
                    this.drag_to(event.position, cx);
                }),
            );
        let ink = theme.ink;
        let ink_2 = theme.ink_2;
        let raised = theme.raised;
        let line = theme.line;
        let dial = div()
            .id("opacity")
            .size(px(DIAL))
            .flex_none()
            .cursor_ns_resize()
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
                    this.drag = Some(Drag::Dial {
                        from_y: f32::from(event.position.y),
                        from: opacity,
                    });
                    cx.notify();
                }),
            );
        let value = |name: &'static str, share: f32| {
            div().flex().gap(px(4.)).child(name).child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.ink_2)
                    .child(format!("{}%", (share * 100.).round())),
            )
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
                    .child(wave)
                    .child(dial),
            )
            .child(
                div()
                    .px(px(2.))
                    .flex()
                    .justify_between()
                    .text_size(px(11.5))
                    .text_color(theme.ink_3)
                    .child(value("Grain", grain))
                    .child(value("Opacity", opacity)),
            )
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn render_picker(&self, max_height: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let hue = self.space.look.accent_hue();
        let current = self.space.icon.clone();
        let tab = |id: &'static str, name: &'static str, which: PickerTab| {
            let on = self.picker_tab == which;
            div()
                .id(id)
                .h(px(24.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .text_size(px(12.))
                .when(on, |tab| {
                    tab.bg(theme.raised)
                        .shadow(theme.raised_shadow.clone())
                        .text_color(theme.ink)
                })
                .when(!on, |tab| tab.text_color(theme.ink_2))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.picker_tab = which;
                    cx.notify();
                }))
                .child(name)
        };
        let choices: Vec<String> = match self.picker_tab {
            PickerTab::Planets => PLANETS
                .iter()
                .map(|kind| format!("planet:{kind}"))
                .collect(),
            PickerTab::Emoji => EMOJI.iter().map(|emoji| format!("emoji:{emoji}")).collect(),
            PickerTab::Icons => SPACE_ICONS.iter().map(|name| name.to_string()).collect(),
        };
        let cells: Vec<AnyElement> = choices
            .into_iter()
            .enumerate()
            .map(|(index, icon)| {
                let on = icon == current;
                let size = match self.picker_tab {
                    PickerTab::Planets => 30.,
                    PickerTab::Emoji => 22.,
                    PickerTab::Icons => 21.,
                };
                div()
                    .id(("space-icon", index))
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .when(on, |cell| cell.bg(theme.accent_fill))
                    .when(!on, |cell| cell.hover(|style| style.bg(theme.fill)))
                    .child(space_icon::render(
                        &icon,
                        hue,
                        size,
                        if on { theme.accent_ink } else { theme.ink_2 },
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let icon = icon.clone();
                        this.edit(true, cx, |space| space.icon = icon);
                    }))
                    .into_any_element()
            })
            .collect();
        let mut rows = Vec::new();
        let mut cells = cells.into_iter().peekable();
        while cells.peek().is_some() {
            let row: Vec<AnyElement> = cells.by_ref().take(PICKER_COLUMNS).collect();
            let missing = PICKER_COLUMNS - row.len();
            rows.push(
                div()
                    .flex()
                    .gap(px(2.))
                    .children(row.into_iter().map(|cell| div().flex_1().child(cell)))
                    .children((0..missing).map(|_| div().flex_1())),
            );
        }
        div()
            .id("icon-picker")
            .occlude()
            .w(px(PICKER_WIDTH))
            .max_h(max_height)
            .overflow_y_scroll()
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .rounded(px(RADIUS))
            .relative()
            .child(crate::overlay::body("icon-picker", RADIUS, 0.))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.glass_edge)
            .shadow(theme.glass_shadow.clone())
            .child(
                div()
                    .mb(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .p(px(2.))
                            .flex()
                            .gap(px(2.))
                            .rounded(px(8.))
                            .bg(theme.fill)
                            .child(tab("picker-planets", "Planets", PickerTab::Planets))
                            .child(tab("picker-emoji", "Emoji", PickerTab::Emoji))
                            .child(tab("picker-icons", "Icons", PickerTab::Icons)),
                    )
                    .child(div().flex_1())
                    .child(
                        self.icon_button("icon-default", icons::TRASH, false, true)
                            .size(px(22.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.edit(true, cx, |space| {
                                    space.icon = space_icon::DEFAULT.to_string()
                                })
                            })),
                    ),
            )
            .children(rows)
    }
}

/// Logs where a control is drawn, for the browser checks (JAAL_UI_LOG).
fn trace(target: String) -> Option<AnyElement> {
    std::env::var_os("JAAL_UI_LOG")?;
    Some(
        canvas(
            move |bounds, window, _| {
                let pixel = |px| (f32::from(px) * window.scale_factor()).round() as i32;
                crate::log(&format!(
                    "ui: space editor target {target} {} {} {} {}",
                    pixel(bounds.left()),
                    pixel(bounds.top()),
                    pixel(bounds.right()),
                    pixel(bounds.bottom()),
                ));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .size_full()
        .into_any_element(),
    )
}

impl SpaceEditor {
    /// The accounts a space can pick from: signed in and turned on.
    fn usable(&self) -> Vec<&Instance> {
        self.ai
            .as_ref()
            .and_then(|ai| Some(ai.providers.as_ref()?.usable(&ai.settings).collect()))
            .unwrap_or_default()
    }

    /// "Model" and the space's pick, or "Default". Gone while AI threads are
    /// off or no account is signed in, so the editor closes up.
    fn render_model_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ai = self.ai.as_ref()?;
        let usable = self.usable();
        if usable.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let open = self.side == Some(Side::Model);
        let own = ai
            .model
            .as_ref()
            .map(|model| providers::choice(&ai.settings, ai.providers.as_ref(), Some(model)));
        let name = own.as_ref().map_or("Default".to_string(), |choice| {
            usable
                .iter()
                .find(|instance| instance.id == choice.provider)
                .and_then(|instance| {
                    instance
                        .models
                        .iter()
                        .find(|model| model.id == choice.model)
                })
                .map_or_else(|| "Provider default".into(), |model| model.name.clone())
        });
        Some(
            div()
                .mt(px(space::S3))
                .pt(px(space::S2))
                .border_t_1()
                .border_color(theme.line)
                .flex()
                .items_center()
                .gap(px(space::S2))
                .child(
                    div()
                        .flex_1()
                        .px(px(2.))
                        .caption()
                        .text_color(theme.ink_3)
                        .child("Model"),
                )
                .child(
                    div()
                        .id("space-model")
                        .h(px(crate::theme::size::CONTROL - 4.))
                        .px(px(space::S2))
                        .flex()
                        .items_center()
                        .gap(px(space::S2))
                        .rounded(px(radius::MEDIUM))
                        .bg(if open { theme.fill_press } else { theme.fill })
                        .hover(|style| style.bg(theme.fill_press))
                        .cursor_pointer()
                        .caption()
                        .text_color(theme.ink)
                        .children(
                            own.as_ref()
                                .map(|choice| logo(&choice.provider, theme.dark, 12.)),
                        )
                        .child(div().max_w(px(150.)).truncate().child(name))
                        .child(
                            svg()
                                .path(icons::CHEVRON_DOWN)
                                .size(px(12.))
                                .text_color(theme.ink_3),
                        )
                        .children(trace(format!(
                            "space-model-{}",
                            ai.model.as_ref().map_or("default".into(), |model| format!(
                                "{}-{}",
                                model.provider, model.model
                            ))
                        )))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_side(Side::Model, cx))),
                )
                .into_any_element(),
        )
    }

    /// The model list beside the editor, where the icon picker opens.
    fn render_models(&self, max_height: Pixels, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ai = self.ai.as_ref()?;
        let theme = &self.theme;
        let usable = self.usable();
        let current: Option<Choice> = ai.model.as_ref().map(|model| Choice {
            provider: model.provider.clone(),
            model: model.model.clone(),
        });
        let editor = cx.entity().downgrade();
        let rows = Menu {
            theme,
            usable: &usable,
            current: current.as_ref(),
            small: false,
            follow_default: true,
            prefix: "space-model-option",
            trace,
        }
        .rows(Rc::new(move |pick, _, cx| {
            let model = pick.map(|choice| ModelRef {
                provider: choice.provider,
                model: choice.model,
            });
            let _ = editor.update(cx, |this, cx| this.pick_model(model, cx));
        }));
        Some(
            div()
                .id("model-picker")
                .occlude()
                .w(px(PICKER_WIDTH))
                .max_h(max_height)
                .overflow_y_scroll()
                .p(px(space::S1))
                .flex()
                .flex_col()
                .rounded(px(RADIUS))
                .relative()
                .child(crate::overlay::body("model-picker", RADIUS, 0.))
                .bg(theme.menu)
                .border_1()
                .border_color(theme.glass_edge)
                .shadow(theme.glass_shadow.clone())
                .child(
                    div()
                        .px(px(space::S2))
                        .pt(px(space::S2))
                        .pb(px(space::S1))
                        .caption()
                        .text_color(theme.ink_2)
                        .child(format!("Threads in {} use", self.space.name)),
                )
                .children(rows)
                .into_any_element(),
        )
    }
}

impl Render for SpaceEditor {
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let editor = cx.entity().downgrade();
        let dragging = self.drag.is_some();
        let hue = self.space.look.accent_hue();
        let max_height = px((f32::from(window.viewport_size().height) - BOTTOM - 8.).max(0.));
        let head = div()
            .mb(px(10.))
            .flex()
            .gap(px(8.))
            .child(
                div()
                    .id("space-icon-button")
                    .size(px(36.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(10.))
                    .bg(if self.side == Some(Side::Icons) {
                        theme.fill_press
                    } else {
                        theme.fill
                    })
                    .when(self.side == Some(Side::Icons), |button| {
                        button.border_1().border_color(theme.accent)
                    })
                    .hover(|style| style.bg(theme.fill_press))
                    .child(space_icon::render(&self.space.icon, hue, 22., theme.ink_2))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_side(Side::Icons, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .h(px(36.))
                    .px(px(11.))
                    .flex()
                    .items_center()
                    .rounded(px(10.))
                    .bg(theme.fill)
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.name.clone()),
            );
        let editor_box = div()
            .id("space-editor")
            // What is under it in the sidebar (the room under Today, which
            // holds the window) must not take its clicks too.
            .occlude()
            .w(px(WIDTH))
            .max_h(max_height)
            .overflow_y_scroll()
            .flex_none()
            .flex()
            .flex_col()
            .rounded(px(RADIUS))
            .relative()
            .child(crate::overlay::body("space-editor", RADIUS, 0.))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.glass_edge)
            .shadow(theme.glass_shadow.clone())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .p(px(PADDING))
                    .child(head)
                    .child(self.render_pad(cx))
                    .child(self.render_presets(cx))
                    .child(self.render_feel(cx))
                    .children(self.render_model_row(cx)),
            );
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(
                cx.listener(|this, _: &Dismiss, _, cx| this.finish(this.mode == Mode::New, cx)),
            )
            // A click elsewhere keeps what was picked.
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.drag.is_none() {
                    this.finish(false, cx)
                }
            }))
            .flex()
            .when(self.sidebar_right, |row| row.flex_row_reverse())
            .items_start()
            .gap(px(GAP))
            .font_family(crate::theme::FONT)
            .text_size(px(13.))
            .line_height(px(17.))
            .text_color(theme.ink)
            .child(editor_box)
            .when(self.side == Some(Side::Icons), |row| {
                row.child(self.render_picker(max_height, cx))
            })
            .when(self.side == Some(Side::Model), |row| {
                row.children(self.render_models(max_height, cx))
            })
            .child(
                // A drag goes on wherever the pointer goes, until the button
                // comes up.
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        if !dragging {
                            return;
                        }
                        let moved = editor.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ =
                                    moved.update(cx, |this, cx| this.drag_to(event.position, cx));
                            }
                        });
                        let released = editor.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = released.update(cx, |this, cx| this.end_drag(cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_0(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_reaches_past_the_editor_and_the_picker() {
        assert!(reach(false) as f32 >= LEFT + WIDTH);
        assert!(reach(true) as f32 >= LEFT + WIDTH + GAP + PICKER_WIDTH);
    }

    #[test]
    fn the_wave_maps_its_ends_to_none_and_all() {
        assert_eq!(wave_value(0., 200.), 0.);
        assert_eq!(wave_value(4., 200.), 0.);
        assert_eq!(wave_value(196., 200.), 1.);
        assert!((wave_value(100., 200.) - 0.5).abs() < 0.001);
    }

    #[test]
    fn the_presets_come_in_pages_of_eight_with_the_galaxy_first() {
        assert!(PRESETS[0].0);
        assert_eq!(PRESETS.len().div_ceil(PRESETS_PER_PAGE), 2);
        // Eight swatches and two arrows fit across the pad.
        assert!(PRESETS_PER_PAGE as f32 * (PRESET + 6.) + 2. * 22. <= PAD_WIDTH);
    }
}
