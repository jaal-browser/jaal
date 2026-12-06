//! Find in page: the design's glass bar at the top right of the page card.
//!
//! It is a see-through child window over the page, like the command bar,
//! and the engine blurs the page under it. Unlike the command bar it stays
//! open when the user clicks the page, as Chrome's does, and closes with
//! Esc, its close button or a switch to another tab.

use crate::command_bar::{child_window_options, glass_shadow};
use crate::icons;
use crate::log;
use crate::motion;
use crate::shell::Shell;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{self, PAGE_FRAME, Theme};
use gpui::AnimationExt;
#[cfg(any(target_os = "windows", feature = "mock"))]
use gpui::KeyBinding;
use gpui::{
    App, Context, Entity, Focusable, SharedString, Subscription, WeakEntity, Window, WindowHandle,
    actions, div, prelude::*, px, svg,
};
use jaal_engine::{Engine, NativeView, Placement, Tab, ViewOptions};

/// The bar, in DIPs, from docs/design/jaal.html's `.find`.
pub const WIDTH: i32 = 300;
pub const HEIGHT: i32 = 38;
/// From the page card's top and right edges.
const INSET: i32 = 10;
const RADIUS: f32 = 12.;
/// Room around the bar for its shadow (theme.pop_shadow). The window covers
/// it, so it also takes clicks meant for the page there.
const MARGIN: i32 = 24;
const BLUR: f32 = 28.;

actions!(find_bar, [FindPrevious, FindNext, FindAgain]);

const CONTEXT: &str = "FindBar";

#[cfg(any(target_os = "windows", feature = "mock"))]
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        // Enter is the text field's Submit, which finds the next match.
        KeyBinding::new("shift-enter", FindPrevious, Some(CONTEXT)),
        KeyBinding::new("f3", FindNext, Some(CONTEXT)),
        KeyBinding::new("shift-f3", FindPrevious, Some(CONTEXT)),
        KeyBinding::new("secondary-g", FindNext, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-g", FindPrevious, Some(CONTEXT)),
        KeyBinding::new("secondary-f", FindAgain, Some(CONTEXT)),
    ]);
}

/// `page_right`: how far the page's right edge is from the window's, a
/// sidebar's width when the sidebar is on the right.
pub(crate) fn view_options(page_right: i32) -> ViewOptions {
    ViewOptions {
        placement: Placement {
            left: None,
            right: Some(page_right + INSET - MARGIN),
            width: Some(WIDTH + 2 * MARGIN),
            top: Some(PAGE_FRAME + INSET - MARGIN),
            height: Some(HEIGHT + 2 * MARGIN),
            bottom: None,
        },
        visible: true,
        backdrop_blur: BLUR,
        backdrop_inset: MARGIN,
        backdrop_corner_radius: RADIUS,
    }
}

/// The count as the bar shows it: nothing before the first result, "No
/// matches", or "3 of 12".
pub fn count_label(query: &str, result: Option<(u32, u32)>) -> String {
    match result {
        _ if query.is_empty() => String::new(),
        None => String::new(),
        Some((0, _)) => "No matches".into(),
        Some((matches, active)) => format!("{} of {matches}", active.max(1)),
    }
}

pub struct FindBar {
    shell: WeakEntity<Shell>,
    engine: Engine,
    tab: Tab,
    shared: bool,
    input: Entity<TextInput>,
    query: String,
    /// The last count: matches, then the selected one.
    result: Option<(u32, u32)>,
    theme: Theme,
    _subscriptions: Vec<Subscription>,
}

impl FindBar {
    /// Opens the bar over `tab`'s page with `text` in it, selected, and
    /// gives it keyboard focus. A non-empty `text` is searched at once.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        tab: Tab,
        text: &str,
        theme: Theme,
        page_right: i32,
        cx: &mut App,
    ) -> Option<(WindowHandle<FindBar>, NativeView)> {
        let options = view_options(page_right);
        let text = text.to_string();
        let bar = cx
            .open_window(
                child_window_options(WIDTH + 2 * MARGIN, HEIGHT + 2 * MARGIN),
                |window, cx| {
                    cx.new(|cx| FindBar::new(shell, engine, tab, text, theme, false, window, cx))
                },
            )
            .map_err(|error| log(&format!("ui: find bar window: {error}")))
            .ok()?;
        let view = bar
            .update(cx, |bar, window, cx| {
                crate::activate(window);
                bar.search(true, cx);
                crate::native_view(window)
            })
            .ok()?;
        engine.attach_view(engine_window, view, options).ok()?;
        Some((bar, view))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        shell: WeakEntity<Shell>,
        engine: Engine,
        tab: Tab,
        text: String,
        theme: Theme,
        shared: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(
                "Find in page",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            );
            input.set_text(text.clone(), cx);
            input.select_all_text(cx);
            input
        });
        window.focus(&input.read(cx).focus_handle(cx));
        let subscriptions =
            vec![
                cx.subscribe_in(
                    &input,
                    window,
                    |this, _, event: &TextInputEvent, _, cx| match event {
                        TextInputEvent::Changed(text) => {
                            this.query = text.clone();
                            let _ = this.shell.update(cx, |shell, _| shell.set_last_find(text));
                            this.result = None;
                            this.search(true, cx);
                        }
                        TextInputEvent::Submit(_) => this.search(true, cx),
                        TextInputEvent::Cancel => this.close(cx),
                    },
                ),
            ];
        Self {
            shell,
            engine,
            tab,
            shared,
            input,
            query: text,
            result: None,
            theme,
            _subscriptions: subscriptions,
        }
    }

    /// Looks for the text again: the next match, or the previous one. New
    /// text starts from where the page is.
    pub(crate) fn search(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Err(error) = self.engine.find(self.tab, &self.query, forward, false) {
            log(&format!("ui: could not find in page: {error}"));
        }
        cx.notify();
    }

    /// The engine's count for this bar's search.
    pub fn set_result(&mut self, matches: u32, active: u32, cx: &mut Context<Self>) {
        self.result = Some((matches, active));
        cx.notify();
    }

    /// Ctrl+F again while the bar is open: focus it and select its text.
    pub fn refocus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::activate(window);
        window.focus(&self.input.read(cx).focus_handle(cx));
        self.input.update(cx, |input, cx| input.select_all_text(cx));
    }

    pub fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.search(forward, cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.close_find_bar(true, cx));
    }

    fn icon_button(
        &self,
        id: &'static str,
        icon: &'static str,
        cx: &mut Context<Self>,
        on_click: fn(&mut Self, &mut Context<Self>),
    ) -> impl IntoElement + use<> {
        let theme = &self.theme;
        div()
            .id(id)
            .size(px(26.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .hover(|style| style.bg(theme.fill))
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(svg().path(icon).size(px(16.)).text_color(theme.ink_2))
    }
}

impl Render for FindBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let count = count_label(&self.query, self.result);
        div()
            .size_full()
            .relative()
            .p(px(MARGIN as f32))
            .children(glass_shadow(
                MARGIN as f32,
                WIDTH as f32,
                HEIGHT as f32,
                RADIUS,
                theme.pop_shadow.clone(),
            ))
            .font_family(theme::FONT)
            .text_size(px(13.))
            .line_height(px(17.))
            .text_color(theme.ink)
            .child(
                div()
                    .key_context(CONTEXT)
                    .on_action(cx.listener(|this, _: &FindNext, _, cx| this.search(true, cx)))
                    .on_action(cx.listener(|this, _: &FindPrevious, _, cx| this.search(false, cx)))
                    .on_action(
                        cx.listener(|this, _: &FindAgain, window, cx| this.refocus(window, cx)),
                    )
                    .size_full()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(11.))
                    .pr(px(6.))
                    .rounded(px(RADIUS))
                    .when(self.shared, |bar| {
                        bar.occlude()
                            .relative()
                            .child(crate::overlay::body("find-bar", RADIUS, BLUR))
                    })
                    .bg(theme.glass)
                    .border_1()
                    .border_color(theme.glass_edge)
                    .child(
                        svg()
                            .path(icons::SEARCH)
                            .size(px(16.))
                            .flex_none()
                            .text_color(theme.ink_3),
                    )
                    .child(div().flex_1().min_w_0().child(self.input.clone()))
                    .when(!count.is_empty(), |bar| {
                        bar.child(
                            div()
                                .id("find-count")
                                .flex_none()
                                .pr(px(4.))
                                .text_size(px(12.))
                                .text_color(theme.ink_3)
                                .child(SharedString::from(count)),
                        )
                    })
                    .child(
                        self.icon_button("find-previous", icons::UP, cx, |this, cx| {
                            this.search(false, cx)
                        }),
                    )
                    .child(self.icon_button("find-next", icons::DOWN, cx, |this, cx| {
                        this.search(true, cx)
                    }))
                    .child(
                        self.icon_button("find-close", icons::CLOSE, cx, |this, cx| this.close(cx)),
                    ),
            )
            .with_animation("find-bar-in", motion::pop_in(), |bar, t| {
                let t = motion::pop(t);
                bar.opacity(t.clamp(0., 1.))
                    .relative()
                    .top(px(motion::mix(-6., 0., t)))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_reads_as_the_design_has_it() {
        assert_eq!(count_label("", Some((4, 1))), "");
        assert_eq!(count_label("dal", None), "");
        assert_eq!(count_label("dal", Some((0, 0))), "No matches");
        assert_eq!(count_label("dal", Some((12, 3))), "3 of 12");
        // Chrome counts before it selects: the first match is the one that
        // will be selected.
        assert_eq!(count_label("dal", Some((12, 0))), "1 of 12");
    }

    #[test]
    fn the_bar_sits_10_dips_inside_the_page_cards_top_right_corner() {
        let options = view_options(PAGE_FRAME);
        assert_eq!(options.placement.right, Some(PAGE_FRAME + 10 - MARGIN));
        // With the sidebar on the right, inside the page's corner still.
        assert_eq!(view_options(236).placement.right, Some(236 + 10 - MARGIN));
        assert_eq!(options.placement.top, Some(PAGE_FRAME + 10 - MARGIN));
        assert_eq!(options.placement.width, Some(300 + 2 * MARGIN));
        assert_eq!(options.placement.height, Some(38 + 2 * MARGIN));
        assert_eq!(options.backdrop_inset, MARGIN);
    }
}
