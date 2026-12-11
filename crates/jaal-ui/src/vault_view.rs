//! The sign-in question as it opens at the page's login field. The thread
//! page asks the same one in its prompt box (ask.rs).
//!
//! The picker is jaal's own window over the page, so a page can't draw or
//! move it.

use std::rc::Rc;

use gpui::{App, Context, WeakEntity, Window, WindowHandle, div, prelude::*, px};
use jaal_engine::{Engine, FieldBox, NativeView, Placement, Tab, ViewOptions};

use crate::ask::{self, Around, Ask, Choose, Waiting};
use crate::command_bar::child_window_options;
use crate::shell::Shell;
use crate::shell::vault_ops::PendingSignIn;
use crate::theme::{FONT, PAGE_FRAME, Theme};

/// Wide enough for the scopes and the three answers on one line.
pub const WIDTH: i32 = 540;
/// Room around the picker for its shadow.
const MARGIN: i32 = 32;
/// The picker keeps this far from the field it points at.
const GAP: i32 = 6;

/// The picker's height for `accounts` rows: the question's two lines, the
/// rows and the bar, as ask.rs draws them.
pub fn picker_height(accounts: usize) -> i32 {
    let rows = (accounts.max(1) as f32 * 48.).min(216.);
    (2. + 18. + 26. + 2. + 20. + 12. + rows + 4. + 12. + 50.).ceil() as i32
}

/// Where the picker goes: under the field, or above it when the page has
/// no room below. `page_left` and the page's top are the card's edges in
/// window DIPs; `client` is the window's client size.
pub fn placement(
    field: Option<FieldBox>,
    accounts: usize,
    page_left: i32,
    client: (i32, i32),
) -> Placement {
    let height = picker_height(accounts) + 2 * MARGIN;
    let width = WIDTH + 2 * MARGIN;
    let field = field.unwrap_or(FieldBox {
        x: 24.,
        y: 24.,
        width: WIDTH as f32,
        height: 0.,
    });
    let x = page_left + field.x.round() as i32;
    let tall = picker_height(accounts);
    let below = PAGE_FRAME + (field.y + field.height).round() as i32 + GAP;
    let above = PAGE_FRAME + field.y.round() as i32 - GAP - tall;
    let lowest = client.1 - PAGE_FRAME - tall;
    // Under the field, else over it, else as low as the page lets it sit
    // whole, covering the field rather than losing the buttons.
    let top = if below <= lowest {
        below
    } else if above >= PAGE_FRAME {
        above
    } else {
        lowest.max(PAGE_FRAME)
    };
    Placement {
        left: Some((x - MARGIN).clamp(0, (client.0 - width).max(0))),
        top: Some((top - MARGIN).max(0)),
        right: None,
        bottom: None,
        width: Some(width),
        height: Some(height),
    }
}

/// The account picker over the page.
pub(crate) struct VaultPicker {
    pub shell: WeakEntity<Shell>,
    pub thread: String,
    pub tab: Tab,
    pub pending: PendingSignIn,
    pub theme: Theme,
    /// Drawn inside the browser window's own overlay (mock and shared
    /// mode), where it must claim its hit region.
    pub shared: bool,
}

impl VaultPicker {
    pub fn update(&mut self, pending: PendingSignIn, theme: Theme, cx: &mut Context<Self>) {
        self.pending = pending;
        self.theme = theme;
        cx.notify();
    }

    /// Opens the picker as an owned popup over the browser window.
    #[expect(
        clippy::too_many_arguments,
        reason = "a popup window needs its owner, engine handle and the request it answers"
    )]
    pub fn open(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        thread: String,
        tab: Tab,
        pending: PendingSignIn,
        theme: Theme,
        placement: Placement,
        cx: &mut App,
    ) -> Option<(WindowHandle<VaultPicker>, NativeView)> {
        let width = placement.width.unwrap_or(WIDTH + 2 * MARGIN);
        let height = placement.height.unwrap_or(200);
        let picker = cx
            .open_window(child_window_options(width, height), |_, cx| {
                cx.new(|_| VaultPicker {
                    shell,
                    thread,
                    tab,
                    pending,
                    theme,
                    shared: false,
                })
            })
            .map_err(|error| crate::log(&format!("ui: vault picker window: {error}")))
            .ok()?;
        let view = picker
            .update(cx, |_, window, _| crate::native_view(window))
            .ok()?;
        let options = ViewOptions {
            placement,
            visible: true,
            backdrop_blur: 0.,
            backdrop_inset: MARGIN,
            backdrop_corner_radius: ask::RADIUS,
        };
        if let Err(error) = engine.attach_overlay_popup(engine_window, view, options, false) {
            crate::log(&format!("ui: attach vault picker: {error}"));
            let _ = picker.update(cx, |_, window, _| window.remove_window());
            return None;
        }
        Some((picker, view))
    }
}

impl Render for VaultPicker {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let waiting = Waiting {
            id: "picker".into(),
            tab: Some(self.tab),
            icon: self.pending.icon.clone(),
            picture: None,
            ask: Ask::SignIn(self.pending.clone()),
        };
        let choose: Choose = {
            let (shell, thread, tab) = (self.shell.clone(), self.thread.clone(), self.tab);
            let pending = self.pending.clone();
            Rc::new(move |answer, _, cx| {
                let waiting = Waiting {
                    id: "picker".into(),
                    tab: Some(tab),
                    icon: None,
                    picture: None,
                    ask: Ask::SignIn(pending.clone()),
                };
                let _ = shell.update(cx, |shell, cx| {
                    shell.answer_ask(&thread, &waiting, answer, cx);
                });
            })
        };
        let around = Around {
            who: self.pending.agent.clone(),
            count: 1,
            narrow: true,
            all_facts: false,
            on_more: Rc::new(|_, _| {}),
            from: None,
            sign_in_target: "vault-picker-sign-in",
        };
        div().size_full().p(px(MARGIN as f32)).child(
            // Opaque: the page's text must not show through a request for
            // the user's password.
            ask::panel(theme)
                .id("vault-picker")
                .relative()
                .font_family(FONT)
                .when(self.shared, |picker| {
                    picker
                        .occlude()
                        .child(crate::overlay::body("vault-picker", ask::RADIUS, 0.))
                })
                .child(waiting.render(around, theme, &choose)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(y: f32) -> Option<FieldBox> {
        Some(FieldBox {
            x: 400.,
            y,
            width: 320.,
            height: 36.,
        })
    }

    /// The card's own top edge, inside the shadow margin.
    fn card_top(placement: &Placement) -> i32 {
        placement.top.unwrap() + MARGIN
    }

    #[test]
    fn the_picker_opens_under_the_field_when_it_fits() {
        let placed = placement(field(100.), 2, 300, (1280, 800));
        assert_eq!(card_top(&placed), PAGE_FRAME + 136 + GAP);
        assert_eq!(placed.left, Some(300 + 400 - MARGIN));
    }

    #[test]
    fn the_picker_opens_over_a_field_near_the_bottom() {
        let placed = placement(field(600.), 2, 300, (1280, 800));
        assert_eq!(card_top(&placed) + picker_height(2), PAGE_FRAME + 600 - GAP);
    }

    #[test]
    fn a_short_window_keeps_the_whole_picker_in_view() {
        let client = (900, 546);
        let placed = placement(field(236.), 2, 244, client);
        assert_eq!(card_top(&placed) + picker_height(2), client.1 - PAGE_FRAME);
        assert!(placed.left.unwrap() + WIDTH + 2 * MARGIN <= client.0);
    }
}
