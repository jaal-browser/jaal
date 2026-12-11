//! What Settings › AI and its two pages are drawn from
//! (docs/design/2026-12-11/ai-tools.html): the page head, groups, boxed
//! rows, switches, small buttons and the part that opens under a row.
use gpui::{
    AnyElement, ClickEvent, Context, Corner, Div, Entity, SharedString, Stateful, Window, anchored,
    deferred, div, prelude::*, px, relative, svg,
};

use super::{SettingsView, ai_pages::AiPage, controls::Kind, trace};
use crate::{
    icons,
    settings::Section,
    text_input::TextInput,
    theme::{TypeScale, radius, size, space},
};

/// A row's tile, for an icon or a site's own.
const LEAD: f32 = 28.;
/// Where a box's rows start, inside its hairline.
const ROW_INSET: f32 = 14.;

/// What a row says about its state: the second line, then a status and the
/// controls at its right end.
pub(super) struct RowState {
    pub detail: AnyElement,
    pub status: Option<Div>,
    pub controls: Vec<AnyElement>,
}

/// A control's click, kept from the row under it, which opens on a click.
fn alone(
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static {
    move |event, window, cx| {
        cx.stop_propagation();
        on_click(event, window, cx);
    }
}

impl SettingsView {
    /// The page's name, one line about it, and its actions. A page under AI
    /// starts with "AI ›", which goes back.
    pub(super) fn page_head(
        &self,
        page: Option<AiPage>,
        detail: &'static str,
        actions: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.data.theme;
        let back = div()
            .id("ai-page-back")
            .pb(px(2.))
            .flex()
            .items_center()
            .gap(px(space::S1))
            .caption()
            .text_color(theme.ink_3)
            .cursor_pointer()
            .hover(|style| style.text_color(theme.accent_ink))
            .child("AI")
            .child(
                svg()
                    .path(icons::CHEVRON)
                    .size(px(size::ICON_SMALL))
                    .text_color(theme.ink_3),
            )
            .on_click(cx.listener(|this, _, _, cx| this.select_section(Section::Ai, cx)));
        div()
            .pb(px(space::S1))
            .flex()
            .items_end()
            .gap(px(space::S3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .when(page.is_some(), |head| head.child(back))
                    .child(div().title().child(page.map_or("AI", AiPage::label)))
                    .child(
                        div()
                            .mt(px(2.))
                            .max_w(px(470.))
                            .note()
                            .text_color(theme.ink_2)
                            .child(detail),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(space::S2))
                    .children(actions),
            )
    }

    /// A group's label, with an optional note at its right.
    pub(super) fn group_head(&self, label: &'static str, note: Option<AnyElement>) -> Div {
        div()
            .pt(px(22.))
            .pb(px(6.))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .caption()
            .strong()
            .text_color(self.data.theme.ink_3)
            .child(div().flex_1().child(label))
            .children(note.map(|note| div().flex_none().regular().child(note)))
    }

    /// Rows in one rounded box, a hairline between them.
    ///
    /// What wraps a row is a flex column, never a plain div: taffy's block
    /// layout writes its children's sizes even while it is only being
    /// measured, so a later measure left rows as narrow as their words.
    pub(super) fn boxed(&self, id: &'static str, rows: Vec<AnyElement>) -> Stateful<Div> {
        let theme = &self.data.theme;
        div()
            .id(id)
            .rounded(px(radius::LARGE - 2.))
            .border_1()
            .border_color(theme.line)
            .overflow_hidden()
            .flex()
            .flex_col()
            .children(rows.into_iter().enumerate().map(|(index, row)| {
                div()
                    .flex()
                    .flex_col()
                    .when(index > 0, |row| row.border_t_1().border_color(theme.line))
                    .child(row)
            }))
    }

    /// A box row: its tile, its words, then its status and controls.
    pub(super) fn page_row(
        &self,
        lead: Option<Div>,
        label: Div,
        status: Option<Div>,
        controls: Vec<AnyElement>,
    ) -> Div {
        div()
            .min_h(px(52.))
            .pl(px(ROW_INSET))
            .pr(px(space::S3))
            .py(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .children(lead)
            .child(label)
            .children(status)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .children(controls),
            )
    }

    /// Words alone in a box, such as why a list is empty.
    pub(super) fn note_row(&self, text: impl Into<SharedString>) -> AnyElement {
        div()
            .px(px(ROW_INSET))
            .py(px(space::S3))
            .caption()
            .text_color(self.data.theme.ink_3)
            .child(text.into())
            .into_any_element()
    }

    /// A row's tile for its icon or the site's own.
    pub(super) fn lead(&self, child: AnyElement) -> Div {
        let theme = &self.data.theme;
        div()
            .size(px(LEAD))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::MEDIUM))
            .bg(theme.surface)
            .shadow(theme.raised_shadow.clone())
            // GPUI draws the shadow's half-pixel ring too faint to see on a
            // dark page, so the tile takes a hairline there instead.
            .when(theme.dark, |tile| tile.border_1().border_color(theme.line))
            .child(child)
    }

    pub(super) fn icon_lead(&self, icon: &'static str) -> Div {
        self.lead(
            svg()
                .path(icon)
                .size(px(size::ICON))
                .text_color(self.data.theme.ink_2)
                .into_any_element(),
        )
    }

    pub(super) fn site_icon(&self, url: &str, size: f32) -> AnyElement {
        let image = self.data.favicons.image(url);
        crate::favicons::render(
            image.as_ref(),
            crate::favicons::Ground::of(&self.data.theme),
            size,
        )
    }

    /// A name with tags beside it and one line under it.
    pub(super) fn label_lines(
        &self,
        name: AnyElement,
        tags: Vec<SharedString>,
        detail: AnyElement,
    ) -> Div {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(1.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(name)
                    .children(tags.into_iter().map(|tag| self.tag(tag))),
            )
            .child(detail)
    }

    /// A row's name in the page's own type.
    pub(super) fn name(&self, text: impl Into<SharedString>) -> AnyElement {
        div()
            .body()
            .medium()
            .truncate()
            .child(text.into())
            .into_any_element()
    }

    pub(super) fn tag(&self, text: impl Into<SharedString>) -> Div {
        let theme = &self.data.theme;
        div()
            .flex_none()
            .h(px(18.))
            .px(px(6.))
            .flex()
            .items_center()
            .rounded(px(radius::SMALL - 1.))
            .bg(theme.fill)
            .tag()
            .text_color(theme.ink_2)
            .child(text.into())
    }

    pub(super) fn caption_line(&self, text: impl Into<SharedString>) -> AnyElement {
        div()
            .caption()
            .text_color(self.data.theme.ink_3)
            .truncate()
            .child(text.into())
            .into_any_element()
    }

    /// An address or path as code, then " · " and what is true of it. The
    /// aside takes the accent when it asks for something.
    pub(super) fn code_line(
        &self,
        code: impl Into<SharedString>,
        aside: Option<SharedString>,
        asks: bool,
    ) -> AnyElement {
        let theme = &self.data.theme;
        div()
            .flex()
            .items_center()
            .gap(px(space::S1))
            .overflow_hidden()
            .caption()
            .text_color(theme.ink_3)
            .child(
                div()
                    .min_w_0()
                    .code()
                    .text_color(theme.ink_2)
                    .truncate()
                    .child(code.into()),
            )
            .children(aside.map(|aside| {
                div().min_w_0().flex().gap(px(space::S1)).child("·").child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when(asks, |aside| aside.text_color(theme.accent_ink))
                        .child(aside),
                )
            }))
            .into_any_element()
    }

    /// A status: a colored dot and a short word.
    pub(super) fn status(&self, ready: bool, text: impl Into<SharedString>) -> Div {
        let theme = &self.data.theme;
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .caption()
            .text_color(theme.ink_3)
            .child(div().size(px(7.)).rounded(px(3.5)).bg(if ready {
                theme.ok
            } else {
                theme.ink_4
            }))
            .child(text.into())
    }

    /// The agent a server or skill was found in: its logo and its name.
    pub(super) fn found_from(&self, agent: &str, name: SharedString) -> Div {
        let theme = &self.data.theme;
        div()
            .w(px(112.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .when(matches!(agent, "claude" | "codex"), |from| {
                from.child(crate::ai::model_menu::logo(agent, theme.dark, 14.))
            })
            .child(self.caption_line(name))
    }

    /// A switch for something that isn't a Setting row: a server, a space, a skill.
    pub(super) fn toggle(
        &self,
        id: impl Into<SharedString>,
        on: bool,
        small: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        let id: SharedString = id.into();
        self.switch_shape(on, small)
            .id(id.clone())
            .tab_index(0)
            .when(self.keyboard, |button| {
                button.focus(|s| s.border_1().border_color(self.data.theme.accent_ink))
            })
            .cursor_pointer()
            .children(trace(format!("{id}-{on}")))
            .on_click(alone(on_click))
    }

    /// A small labeled button on a row; `Kind::Primary` is the accent one.
    pub(super) fn row_button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        icon: Option<&'static str>,
        kind: Kind,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        let theme = &self.data.theme;
        let (id, label): (SharedString, SharedString) = (id.into(), label.into());
        let hover = theme.fill_hover;
        let (bg, ink, icon_ink) = match kind {
            Kind::Primary => (Some(theme.accent), theme.on_accent, theme.on_accent),
            Kind::Secondary => (Some(theme.fill), theme.ink, theme.ink_2),
            Kind::Raised => (Some(theme.raised), theme.ink, theme.ink_2),
            Kind::Tinted => (Some(theme.accent_fill), theme.accent_ink, theme.accent_ink),
            Kind::Ghost => (None, theme.ink_2, theme.ink_2),
            Kind::Danger => (None, theme.danger, theme.danger),
        };
        div()
            .id(id.clone())
            .flex_none()
            .h(px(LEAD))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded(px(radius::MEDIUM - 1.))
            .note()
            .medium()
            .text_color(ink)
            .when(label.is_empty(), |button| button.w(px(LEAD)))
            .when(!label.is_empty(), |button| button.px(px(10.)))
            .when_some(bg, |button, bg| button.bg(bg))
            .when(kind == Kind::Primary, |button| {
                button.strong().shadow(theme.accent_shadow())
            })
            .when(kind == Kind::Raised, |button| {
                button.shadow(theme.raised_shadow.clone())
            })
            .tab_index(0)
            .when(self.keyboard, |button| {
                button.focus(|s| s.border_1().border_color(theme.accent))
            })
            .cursor_pointer()
            .hover(move |style| match kind {
                Kind::Primary | Kind::Raised | Kind::Tinted => style.opacity(0.9),
                _ => style.bg(hover),
            })
            .active(|style| style.opacity(0.8))
            .children(icon.map(|icon| svg().path(icon).size(px(14.)).text_color(icon_ink)))
            .when(!label.is_empty(), |button| button.child(label))
            .children(trace(id.to_string()))
            .on_click(alone(on_click))
    }

    /// A row button at a page head's or a dialog's size.
    pub(super) fn large(button: Stateful<Div>) -> Stateful<Div> {
        button
            .h(px(size::CONTROL))
            .px(px(space::S3))
            .rounded(px(radius::MEDIUM))
            .body()
    }

    /// A button with the menu it opens under its right end.
    pub(super) fn dropdown(
        &self,
        button: impl IntoElement,
        menu: Option<AnyElement>,
    ) -> AnyElement {
        // `anchored()` pins the menu's top-right corner to its own layout
        // origin, so it sits in a zero-width box at the button's bottom-right
        // corner. It still moves the menu back inside the window.
        div()
            .relative()
            .flex()
            .child(button)
            .children(menu.map(|menu| {
                div().absolute().top(relative(1.)).right_0().w_0().child(
                    deferred(
                        anchored()
                            .anchor(Corner::TopRight)
                            .snap_to_window_with_margin(px(space::S2))
                            .child(menu),
                    )
                    .with_priority(1),
                )
            }))
            .into_any_element()
    }

    /// The facts and actions under an open row, lined up with its name.
    pub(super) fn row_more(
        &self,
        facts: Vec<(SharedString, AnyElement)>,
        actions: Vec<AnyElement>,
    ) -> Div {
        let theme = &self.data.theme;
        div()
            .pl(px(ROW_INSET + LEAD + space::S3))
            .pr(px(ROW_INSET))
            .pt(px(space::S1))
            .pb(px(ROW_INSET))
            .bg(theme.fill_hover)
            .flex()
            .flex_col()
            .gap(px(space::S3))
            .note()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S2))
                    .children(facts.into_iter().map(|(label, value)| {
                        div()
                            .flex()
                            .items_start()
                            .gap(px(space::S3))
                            .child(
                                div()
                                    .w(px(112.))
                                    .flex_none()
                                    .h(px(24.))
                                    .flex()
                                    .items_center()
                                    .text_color(theme.ink_3)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h(px(24.))
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .text_color(theme.ink_2)
                                    .child(value),
                            )
                    })),
            )
            .when(!actions.is_empty(), |more| {
                more.child(div().flex().gap(px(6.)).ml(px(-10.)).children(actions))
            })
    }

    /// Words with one name in them set as code: "Header `Authorization`, kept…".
    pub(super) fn naming(
        &self,
        before: &'static str,
        code: String,
        after: &'static str,
    ) -> AnyElement {
        div()
            .flex()
            .items_center()
            .child(div().pr(px(space::S1)).child(before))
            .child(div().code().child(code))
            .child(after)
            .into_any_element()
    }

    /// One line to type into, with the accent around it while it has the
    /// keyboard.
    pub(super) fn input_box(
        &self,
        id: String,
        input: &Entity<TextInput>,
        focused: bool,
        leading: Option<AnyElement>,
    ) -> Div {
        let theme = &self.data.theme;
        div()
            .h(px(34.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .bg(theme.surface)
            .border_1()
            .border_color(if focused {
                theme.accent
            } else {
                theme.line_strong
            })
            .when(focused, |field| field.shadow(theme.halo()))
            .body()
            .children(leading)
            .child(div().flex_1().min_w_0().child(input.clone()))
            .children(trace(id))
    }
}
