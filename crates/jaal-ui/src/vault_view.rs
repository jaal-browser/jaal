//! The sign-in request a user approves: the account picker that opens at
//! the page's login field, and the same request as a card in the thread.
//!
//! The picker is jaal's own window over the page, so a page can't draw or
//! move it. Both read one [`PendingSignIn`] and send the same choices.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Div, FontWeight, SharedString, Stateful, WeakEntity, Window,
    WindowHandle, div, prelude::*, px,
};
use jaal_engine::{Engine, FieldBox, NativeView, Placement, Tab, ViewOptions};

use crate::command_bar::{child_window_options, glass_shadow};
use crate::shell::Shell;
use crate::shell::vault_ops::{PendingSignIn, SignInChoice};
use crate::theme::{self, PAGE_FRAME, Theme};
use crate::vault::{self, Scope};

/// The design's scales (jaal-design): 4 px steps, three type sizes.
const S1: f32 = 4.;
const S2: f32 = 8.;
const S3: f32 = 12.;
const CAPTION: f32 = 12.;
const CAPTION_LINE: f32 = 16.;
const BODY: f32 = 13.5;
const BODY_LINE: f32 = 20.;
const ROW: f32 = 36.;
const CONTROL: f32 = 32.;
const CHIP: f32 = 24.;
const ICON: f32 = 16.;
const RADIUS_SMALL: f32 = 6.;
const RADIUS_MEDIUM: f32 = 8.;
const RADIUS_LARGE: f32 = 12.;

pub const WIDTH: i32 = 336;
/// Room around the picker for its shadow.
const MARGIN: i32 = 24;
/// The picker keeps this far from the field it points at.
const GAP: i32 = 6;

/// Sends the user's choice to the shell.
pub(crate) type Choose = Rc<dyn Fn(SignInChoice, &mut App)>;

/// The picker's height for `accounts` rows.
pub fn picker_height(accounts: usize) -> i32 {
    let rows = accounts.clamp(1, 5) as f32;
    let header = S3 + BODY_LINE + CAPTION_LINE + S2;
    let list = rows * ROW + S2;
    let scope = CAPTION_LINE + S1 + CHIP + S3;
    let footer = CONTROL + S2 + CAPTION_LINE + S3;
    let border = 2.;
    (header + list + scope + footer + border).ceil() as i32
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

/// The request's content, shared by the picker and the card.
pub(crate) fn body(
    key: &str,
    pending: &PendingSignIn,
    icon: AnyElement,
    theme: &Theme,
    choose: Choose,
) -> Div {
    let site = vault::site_label(&pending.origin).to_owned();
    let rows = (0..pending.accounts.len())
        .map(|index| account_row(key, pending, index, theme, choose.clone()));
    let scopes = Scope::ALL
        .into_iter()
        .map(|scope| scope_chip(key, scope, scope == pending.scope, theme, choose.clone()));
    let button = |label: &'static str, choice: SignInChoice, primary: bool| {
        choice_button(key, label, choice, primary, theme, choose.clone())
    };
    let waiting = pending.confirming;
    div()
        .flex()
        .flex_col()
        .font_family(theme::FONT)
        .text_size(px(BODY))
        .line_height(px(BODY_LINE))
        .text_color(theme.ink)
        .child(
            div()
                .pt(px(S3))
                .px(px(S2))
                .pb(px(S2))
                .flex()
                .gap(px(S3))
                .child(div().pt(px(2.)).child(icon))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{} wants to sign in", pending.agent)),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(CAPTION))
                                .line_height(px(CAPTION_LINE))
                                .text_color(theme.ink_3)
                                .child(format!("to {site} · pick the account to use")),
                        ),
                ),
        )
        .child(div().pb(px(S2)).flex().flex_col().children(rows))
        .child(
            div()
                .px(px(S2))
                .pb(px(S3))
                .flex()
                .flex_col()
                .gap(px(S1))
                .child(
                    div()
                        .text_size(px(CAPTION))
                        .line_height(px(CAPTION_LINE))
                        .text_color(theme.ink_3)
                        .child("Allow"),
                )
                .child(div().flex().flex_wrap().gap(px(S1)).children(scopes)),
        )
        .child(
            div()
                .px(px(S2))
                .flex()
                .items_center()
                .gap(px(S2))
                .child(button("Deny", SignInChoice::Deny, false))
                .child(button("Take over", SignInChoice::TakeOver, false))
                .child(div().flex_1())
                .child(button(
                    if waiting { "Confirming…" } else { "Sign in" },
                    SignInChoice::Approve,
                    true,
                )),
        )
        .child(
            div()
                .px(px(S2))
                .pt(px(S2))
                .pb(px(S3))
                .text_size(px(CAPTION))
                .line_height(px(CAPTION_LINE))
                .text_color(theme.ink_3)
                .child(format!(
                    "jaal fills the password. {} never sees it.",
                    pending.agent
                )),
        )
}

/// The request as a card in the thread, under its agent tab.
pub(crate) fn thread_card(
    shell: &WeakEntity<Shell>,
    thread: &str,
    tab: Tab,
    pending: &PendingSignIn,
    theme: &Theme,
) -> AnyElement {
    let shell = shell.clone();
    let thread_id = thread.to_owned();
    let choose: Choose = Rc::new(move |choice, cx| {
        let _ = shell.update(cx, |shell, cx| {
            shell.choose_sign_in(&thread_id, tab, choice, cx)
        });
    });
    let raw = tab.raw();
    let key = format!("sign-in-{}-{}", raw.slot, raw.generation);
    card(&key, pending, icon(pending, theme), theme, choose).into_any_element()
}

fn account_row(
    key: &str,
    pending: &PendingSignIn,
    index: usize,
    theme: &Theme,
    choose: Choose,
) -> Stateful<Div> {
    let account = &pending.accounts[index];
    let selected = index == pending.selected;
    div()
        .id(SharedString::from(format!("{key}-account-{index}")))
        .h(px(ROW))
        .px(px(S2))
        .flex()
        .items_center()
        .gap(px(S2))
        .rounded(px(RADIUS_MEDIUM))
        .cursor_pointer()
        .when(selected, |row| row.bg(theme.fill_press))
        .when(!selected, |row| {
            row.hover(|style| style.bg(theme.fill_hover))
        })
        .child(radio(selected, theme))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme.ink)
                .child(account.username.clone()),
        )
        .child(
            div()
                .flex_none()
                .max_w(px(120.))
                .truncate()
                .text_size(px(CAPTION))
                .text_color(theme.ink_3)
                .child(account.label.clone()),
        )
        .on_click(move |_, _, cx| choose(SignInChoice::Select(index), cx))
}

fn scope_chip(key: &str, scope: Scope, on: bool, theme: &Theme, choose: Choose) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("{key}-scope-{scope:?}")))
        .h(px(CHIP))
        .px(px(S2))
        .flex()
        .items_center()
        .rounded(px(RADIUS_SMALL))
        .text_size(px(CAPTION))
        .cursor_pointer()
        .when(on, |chip| {
            chip.bg(theme.accent_fill)
                .text_color(theme.accent_ink)
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!on, |chip| {
            chip.text_color(theme.ink_2)
                .hover(|style| style.bg(theme.fill_hover))
        })
        .child(scope.label())
        .on_click(move |_, _, cx| choose(SignInChoice::Scope(scope), cx))
}

fn choice_button(
    key: &str,
    label: &'static str,
    choice: SignInChoice,
    primary: bool,
    theme: &Theme,
    choose: Choose,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("{key}-{label}")))
        .h(px(CONTROL))
        .px(px(S3))
        .flex()
        .items_center()
        .rounded(px(RADIUS_MEDIUM))
        .cursor_pointer()
        .when(primary, |button| {
            button
                .bg(theme.accent)
                .text_color(theme.on_accent)
                .font_weight(FontWeight::SEMIBOLD)
                .hover(|style| style.opacity(0.92))
        })
        .when(!primary, |button| {
            button
                .bg(theme.fill)
                .text_color(theme.ink)
                .hover(|style| style.bg(theme.fill_hover))
        })
        .active(|style| style.opacity(0.8))
        .child(label)
        .when(choice == SignInChoice::Approve, |button| {
            let target = if key == "picker" {
                "vault-picker-sign-in"
            } else {
                "vault-card-sign-in"
            };
            button
                .relative()
                .children(crate::thread_browser_view::fixture_target(target))
        })
        .on_click(move |_, _, cx| choose(choice, cx))
}

fn radio(on: bool, theme: &Theme) -> Div {
    let ring = div()
        .size(px(ICON))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1();
    if on {
        ring.border_color(theme.accent)
            .child(div().size(px(8.)).rounded_full().bg(theme.accent))
    } else {
        ring.border_color(theme.line_strong)
    }
}

/// The thread page's card for a waiting sign-in.
pub(crate) fn card(
    key: &str,
    pending: &PendingSignIn,
    icon: AnyElement,
    theme: &Theme,
    choose: Choose,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("{key}-card")))
        .max_w(px(480.))
        .px(px(S1))
        .rounded(px(RADIUS_LARGE))
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
        .child(body(key, pending, icon, theme, choose))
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
            backdrop_corner_radius: RADIUS_LARGE,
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let height = picker_height(self.pending.accounts.len()) as f32;
        let shell = self.shell.clone();
        let thread = self.thread.clone();
        let tab = self.tab;
        let choose: Choose = Rc::new(move |choice, cx| {
            let thread = thread.clone();
            let _ = shell.update(cx, |shell, cx| {
                shell.choose_sign_in(&thread, tab, choice, cx)
            });
        });
        let icon = icon(&self.pending, &theme);
        let _ = cx;
        div()
            .size_full()
            .relative()
            .p(px(MARGIN as f32))
            .children(glass_shadow(
                MARGIN as f32,
                WIDTH as f32,
                height,
                RADIUS_LARGE,
                theme.pop_shadow.clone(),
            ))
            .child(
                div()
                    .id("vault-picker")
                    .size_full()
                    .relative()
                    .px(px(S1))
                    .rounded(px(RADIUS_LARGE))
                    .when(self.shared, |picker| {
                        picker.occlude().child(crate::overlay::body(
                            "vault-picker",
                            RADIUS_LARGE,
                            0.,
                        ))
                    })
                    // Opaque: the page's text must not show through a
                    // request for the user's password.
                    .bg(gpui::Rgba {
                        a: 1.,
                        ..theme.menu
                    })
                    .border_1()
                    .border_color(theme.glass_edge)
                    .child(body("picker", &self.pending, icon, &theme, choose)),
            )
    }
}

/// The site's real favicon, or the neutral globe while it has none.
pub(crate) fn icon(pending: &PendingSignIn, theme: &Theme) -> AnyElement {
    crate::favicons::render(
        pending.icon.as_ref(),
        crate::favicons::Ground::of(theme),
        ICON,
    )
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
