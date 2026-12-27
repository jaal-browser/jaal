//! An agent's question over the tab it is about. A sign-in opens at the
//! page's login field; everything else sits low over the page, clear of the
//! controls at the top (agent_bar.rs).
//!
//! The card is jaal's own window over the page, so a page can't draw or
//! move it.

use std::rc::Rc;

use gpui::{App, Context, SharedString, WeakEntity, Window, WindowHandle, div, prelude::*, px};
use jaal_engine::{Engine, FieldBox, NativeView, Placement, Tab, ViewOptions};

use crate::agent_bar;
use crate::ask::{self, Around, Choose, Place, Waiting};
use crate::command_bar::child_window_options;
use crate::shell::Shell;
use crate::theme::{FONT, PAGE_FRAME, Theme, TypeScale, space};

/// Wide enough for the scopes and the answers on one line.
const WIDTH: i32 = 600;
/// Room around the card for its shadow.
const MARGIN: i32 = 32;
/// The card keeps this far from the field it points at.
const GAP: i32 = 6;
/// The line over the title that says who asks.
const FROM: f32 = 26.;

/// How tall the card is for its question.
pub fn card_height(waiting: &Waiting) -> i32 {
    (FROM + waiting.tab_height()).ceil() as i32
}

/// Near the foot of the page, centered. `sides` are
/// the page's distances from the window's left and right, and `foot` its bottom inset.
pub fn low_placement(tall: i32, sides: (i32, i32), foot: i32) -> Placement {
    Placement {
        left: Some(sides.0),
        right: Some(sides.1),
        bottom: Some((foot + 14 - MARGIN).max(0)),
        width: Some(WIDTH + 2 * MARGIN),
        height: Some(tall + 2 * MARGIN),
        ..Placement::default()
    }
}

/// At a login field: under it, or above it when the page has no room below.
/// `page_left` and the page's top are the card's edges in window DIPs;
/// `client` is the window's client size.
pub fn field_placement(
    field: FieldBox,
    tall: i32,
    page_left: i32,
    client: (i32, i32),
) -> Placement {
    let width = WIDTH + 2 * MARGIN;
    let x = page_left + field.x.round() as i32;
    let page_top = PAGE_FRAME + agent_bar::HEIGHT;
    let below = page_top + (field.y + field.height).round() as i32 + GAP;
    let above = page_top + field.y.round() as i32 - GAP - tall;
    let lowest = client.1 - PAGE_FRAME - tall;
    // Under the field, else over it, else as low as the page lets it sit
    // whole, covering the field rather than losing the buttons.
    let top = if below <= lowest {
        below
    } else if above >= page_top {
        above
    } else {
        lowest.max(page_top)
    };
    Placement {
        left: Some((x - MARGIN).clamp(0, (client.0 - width).max(0))),
        top: Some((top - MARGIN).max(0)),
        right: None,
        bottom: None,
        width: Some(width),
        height: Some(tall + 2 * MARGIN),
    }
}

pub(crate) struct TabAsk {
    pub shell: WeakEntity<Shell>,
    pub tab: Tab,
    pub waiting: Waiting,
    /// Who asks, as the user knows it: "Sol", "Claude Code".
    pub who: String,
    pub provider: String,
    /// The title of the thread that asks.
    pub session: String,
    pub theme: Theme,
    /// Drawn inside the browser window's own overlay (mock and shared
    /// mode), where it must claim its hit region.
    pub shared: bool,
}

impl TabAsk {
    /// Opens the card as an owned popup over the browser window.
    pub fn open(
        self,
        engine: Engine,
        browser: jaal_engine::Window,
        placement: Placement,
        cx: &mut App,
    ) -> Option<(WindowHandle<Self>, NativeView)> {
        open_popup(self, engine, browser, view_options(placement), cx)
    }
}

pub(crate) fn view_options(placement: Placement) -> ViewOptions {
    ViewOptions {
        placement,
        visible: true,
        backdrop_blur: 0.,
        backdrop_inset: MARGIN,
        backdrop_corner_radius: ask::RADIUS,
    }
}

/// Opens `view` as a popup the browser window owns, without taking focus.
pub(crate) fn open_popup<V: Render + 'static>(
    view: V,
    engine: Engine,
    browser: jaal_engine::Window,
    options: ViewOptions,
    cx: &mut App,
) -> Option<(WindowHandle<V>, NativeView)> {
    let width = options.placement.width.unwrap_or(WIDTH);
    let height = options.placement.height.unwrap_or(200);
    let popup = cx
        .open_window(child_window_options(width, height), |_, cx| {
            cx.new(|_| view)
        })
        .map_err(|error| crate::log(&format!("ui: agent popup window: {error}")))
        .ok()?;
    let native = popup
        .update(cx, |_, window, _| crate::native_view(window))
        .ok()?;
    if let Err(error) = engine.attach_overlay_popup(browser, native, options, false) {
        crate::log(&format!("ui: attach agent popup: {error}"));
        let _ = popup.update(cx, |_, window, _| window.remove_window());
        return None;
    }
    Some((popup, native))
}

impl Render for TabAsk {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let choose: Choose = {
            let (shell, tab, id) = (self.shell.clone(), self.tab, self.waiting.id.clone());
            Rc::new(move |answer, _, cx| {
                let _ = shell.update(cx, |shell, cx| {
                    shell.answer_tab_ask(tab, &id, answer, cx);
                });
            })
        };
        let from = div()
            .h(px(FROM))
            .flex_none()
            .flex()
            .items_start()
            .gap(px(space::S2))
            .caption()
            .text_color(theme.ink_3)
            .child(crate::agent_bar::mark(&self.provider, theme))
            .child(
                div()
                    .flex_none()
                    .strong()
                    .text_color(theme.ink_2)
                    .child(self.who.clone()),
            )
            .child(div().min_w_0().truncate().child(self.session.clone()));
        let around = Around {
            who: self.who.clone(),
            count: 1,
            place: Place::Tab,
            all_facts: false,
            on_more: Rc::new(|_, _| {}),
            from: Some(from.into_any_element()),
            sign_in_target: "vault-picker-sign-in",
        };
        div().size_full().p(px(MARGIN as f32)).child(
            // Opaque: the page's text must not show through a request for
            // the user's password.
            ask::panel(theme)
                .id(SharedString::from("tab-ask"))
                .relative()
                .h_full()
                .font_family(FONT)
                .when(self.shared, |card| {
                    card.occlude()
                        .child(crate::overlay::body("tab-ask", ask::RADIUS, 0.))
                })
                .child(self.waiting.render(around, theme, &choose)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TALL: i32 = 280;

    fn field(y: f32) -> FieldBox {
        FieldBox {
            x: 400.,
            y,
            width: 320.,
            height: 36.,
        }
    }

    /// The card's own top edge, inside the shadow margin.
    fn card_top(placement: &Placement) -> i32 {
        placement.top.unwrap() + MARGIN
    }

    #[test]
    fn the_card_opens_under_the_field_when_it_fits() {
        let placed = field_placement(field(100.), TALL, 300, (1400, 800));
        assert_eq!(
            card_top(&placed),
            PAGE_FRAME + agent_bar::HEIGHT + 136 + GAP
        );
        assert_eq!(placed.left, Some(300 + 400 - MARGIN));
    }

    #[test]
    fn the_card_opens_over_a_field_near_the_bottom() {
        let placed = field_placement(field(600.), TALL, 300, (1280, 800));
        assert_eq!(
            card_top(&placed) + TALL,
            PAGE_FRAME + agent_bar::HEIGHT + 600 - GAP
        );
    }

    #[test]
    fn a_short_window_keeps_the_whole_card_in_view() {
        let client = (900, 546);
        let placed = field_placement(field(236.), TALL, 244, client);
        assert_eq!(card_top(&placed) + TALL, client.1 - PAGE_FRAME);
        assert!(placed.left.unwrap() + WIDTH + 2 * MARGIN <= client.0);
    }
}
