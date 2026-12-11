//! jaal's shared components. New UI is built from these and the tokens in
//! theme.rs; .agents/skills/jaal-design/SKILL.md says when to use which.
//!
//! Each component copies the few colors it needs from the theme when it is
//! made, so a list of a thousand rows doesn't clone the theme a thousand
//! times.

use gpui::{
    AnimationExt, AnyElement, App, ClickEvent, Div, ElementId, Entity, HitboxBehavior, IntoElement,
    ParentElement, RenderOnce, Rgba, SharedString, Styled, Svg, Window, canvas, div, prelude::*,
    px, relative, svg,
};

use crate::text_input::TextInput;
use crate::theme::{Theme, TypeScale, radius, size, space};
use crate::{icons, motion};

mod icon_button;
mod marks;
mod switch;

pub(crate) use icon_button::{IconButton, TipColors};
pub(crate) use marks::needs_you;
pub(crate) use switch::switch_track;

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A 16 px icon from icons.rs.
pub fn icon(path: &'static str, color: Rgba) -> Svg {
    svg()
        .path(path)
        .size(px(size::ICON))
        .flex_none()
        .text_color(color)
}

/// A 16 px ring turning once every 900 ms: something is running. It
/// holds still when the system asks for less motion.
pub fn spinner(id: impl Into<ElementId>, color: Rgba) -> AnyElement {
    let ring = icon(icons::SPINNER, color);
    if motion::reduced() {
        return ring.into_any_element();
    }
    ring.with_animation(
        id,
        gpui::Animation::new(std::time::Duration::from_millis(900)).repeat(),
        |ring, turn| {
            ring.with_transformation(gpui::Transformation::rotate(gpui::radians(
                turn * std::f32::consts::TAU,
            )))
        },
    )
    .into_any_element()
}

/// A list's group label, such as "Today": quiet, small, strong, with more
/// space above than below so it reads with the rows under it.
pub fn section_header(label: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .pt(px(space::S4))
        .pb(px(space::S1))
        .px(px(space::S2))
        .caption()
        .strong()
        .text_color(theme.ink_3)
        .child(label.into())
}

pub(crate) fn excerpt_row(
    id: impl Into<ElementId>,
    leading: AnyElement,
    title: String,
    caption: String,
    excerpt: String,
    theme: &Theme,
    open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .tab_index(0)
        .flex()
        .items_start()
        .gap(px(space::S3))
        .p(px(space::S2))
        .rounded(px(radius::MEDIUM))
        .cursor_pointer()
        .hover(|style| style.bg(theme.fill_hover))
        .focus(|style| style.bg(theme.selected))
        .active(|style| style.bg(theme.selected))
        .on_click(open)
        .child(
            div()
                .flex_none()
                .size(px(size::ICON))
                .mt(px(space::S1))
                .child(leading),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .child(div().body().text_color(theme.ink).child(title))
                .child(div().caption().text_color(theme.ink_3).child(caption))
                .child(
                    div()
                        .mt(px(space::S2))
                        .px(px(space::S3))
                        .py(px(space::S2))
                        .rounded(px(radius::SMALL))
                        .bg(theme.surface_2)
                        .body()
                        .text_color(theme.ink_2)
                        .whitespace_normal()
                        .child(excerpt),
                ),
        )
        .into_any_element()
}

/// One line in a list: icon, title, quiet detail, then a right-aligned
/// meta such as a time. The icon slot is always 16 px, so titles line up
/// whether or not a row has an icon yet.
///
/// A row's [`IconButton`]s take the meta's place while the pointer is on
/// the row or the row is selected.
#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    leading: Option<AnyElement>,
    title: SharedString,
    detail: Option<SharedString>,
    trailing: Vec<AnyElement>,
    meta: Option<SharedString>,
    actions: Vec<AnyElement>,
    selected: bool,
    ink: Rgba,
    quiet: Rgba,
    hover: Rgba,
    selected_fill: Rgba,
    on_click: Option<OnClick>,
}

impl ListRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, theme: &Theme) -> Self {
        Self {
            id: id.into(),
            leading: None,
            title: title.into(),
            detail: None,
            trailing: Vec::new(),
            meta: None,
            actions: Vec::new(),
            selected: false,
            ink: theme.ink,
            quiet: theme.ink_3,
            hover: theme.fill_hover,
            selected_fill: theme.selected,
            on_click: None,
        }
    }

    /// A favicon or a 16 px icon.
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    /// Quiet text after the title, such as the site's host.
    pub fn detail(mut self, text: impl Into<SharedString>) -> Self {
        self.detail = Some(text.into());
        self
    }

    /// Small status icons before the meta.
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }

    /// Right-aligned quiet text, such as "14:02".
    pub fn meta(mut self, text: impl Into<SharedString>) -> Self {
        self.meta = Some(text.into());
        self
    }

    /// An [`IconButton`] at the row's right end, shown on hover or while
    /// the row is selected.
    pub fn action(mut self, element: impl IntoElement) -> Self {
        self.actions.push(element.into_any_element());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for ListRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = self.hover;
        // GPUI applies hover styles after layout, so a hover style can't
        // make room for the actions; the row keeps its own hover state and
        // lays the actions out beside the title, which then ends in an
        // ellipsis before them.
        let hovered = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
        let shown = !self.actions.is_empty() && (self.selected || *hovered.read(cx));
        div()
            .id(self.id)
            .relative()
            .h(px(size::ROW))
            .flex_none()
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .rounded(px(radius::MEDIUM))
            .body()
            .text_color(self.ink)
            .when(self.selected, |row| row.bg(self.selected_fill))
            .when(!self.selected, |row| row.hover(|style| style.bg(hover)))
            .child(watch_hover(hovered))
            .child(
                div()
                    .size(px(size::ICON))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(self.leading),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .gap(px(space::S2))
                    .child(div().min_w_0().truncate().child(self.title))
                    .children(self.detail.map(|detail| {
                        // A domain reads only whole, so the title gives way
                        // first; only a detail over 40% of the row ellipsizes.
                        div()
                            .flex_none()
                            .max_w(relative(0.4))
                            .truncate()
                            .caption()
                            .text_color(self.quiet)
                            .child(detail)
                    })),
            )
            .children(self.trailing)
            .when(!shown, |row| {
                row.children(self.meta.map(|meta| {
                    div()
                        .flex_none()
                        .caption()
                        .text_color(self.quiet)
                        .child(meta)
                }))
            })
            .when(shown, |row| {
                row.child(
                    div()
                        .flex_none()
                        .mr(px(space::S1 - space::S2))
                        .flex()
                        .items_center()
                        .gap(px(space::S1 / 2.))
                        .children(self.actions),
                )
            })
            .when_some(self.on_click, |row, handler| row.on_click(handler))
    }
}

/// Keeps `hovered` true while the pointer is on the parent, which must be
/// `relative`. It looks again each time the parent is drawn, as a hover
/// style does. `on_hover` hears only pointer moves, and calls a pressed row
/// not hovered: the row's actions would go from under a press that slips,
/// and stay away from a row that scrolls under a still pointer.
fn watch_hover(hovered: Entity<bool>) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, cx| {
            let now = hitbox.is_hovered(window);
            if now != *hovered.read(cx) {
                // GPUI drops a notify made while it draws.
                cx.defer(move |cx| {
                    hovered.update(cx, |hovered, cx| {
                        *hovered = now;
                        cx.notify();
                    });
                });
            }
        },
    )
    .absolute()
    .inset_0()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// The one main action of a view, filled with the accent.
    Primary,
    /// Other actions beside it.
    Secondary,
    /// Quiet actions, such as Forget, that shouldn't compete.
    Ghost,
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    icon: Option<&'static str>,
    kind: ButtonKind,
    disabled: bool,
    fill: Rgba,
    hover: Rgba,
    ink: Rgba,
    /// Ink and fill under the pointer, for a destructive action that stays
    /// quiet until then.
    danger: Option<(Rgba, Rgba)>,
    on_click: Option<OnClick>,
}

impl Button {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        kind: ButtonKind,
        theme: &Theme,
    ) -> Self {
        let (fill, hover, ink) = match kind {
            ButtonKind::Primary => (theme.accent, theme.accent, theme.on_accent),
            ButtonKind::Secondary => (theme.fill, theme.fill_press, theme.ink),
            ButtonKind::Ghost => (
                gpui::transparent_black().into(),
                theme.fill_hover,
                theme.ink_2,
            ),
        };
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            kind,
            disabled: false,
            fill,
            hover,
            ink,
            danger: None,
            on_click: None,
        }
    }

    pub fn primary(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        theme: &Theme,
    ) -> Self {
        Self::new(id, label, ButtonKind::Primary, theme)
    }

    pub fn secondary(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        theme: &Theme,
    ) -> Self {
        Self::new(id, label, ButtonKind::Secondary, theme)
    }

    pub fn ghost(id: impl Into<ElementId>, label: impl Into<SharedString>, theme: &Theme) -> Self {
        Self::new(id, label, ButtonKind::Ghost, theme)
    }

    pub fn icon(mut self, path: &'static str) -> Self {
        self.icon = Some(path);
        self
    }

    /// Turns the danger color only under the pointer, like Forget.
    pub fn danger_on_hover(mut self, theme: &Theme) -> Self {
        let fill = Rgba {
            a: 0.1,
            ..theme.danger
        };
        self.danger = Some((theme.danger, fill));
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let primary = self.kind == ButtonKind::Primary;
        let hover = self.hover;
        let danger = self.danger;
        div()
            .id(self.id)
            .group("jaal-button")
            .h(px(size::CONTROL))
            .flex_none()
            .px(px(space::S3))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .body()
            .bg(self.fill)
            .text_color(self.ink)
            .when(primary, |button| button.strong())
            .children(self.icon.map(|path| {
                icon(path, self.ink).when_some(danger, |icon, (ink, _)| {
                    icon.group_hover("jaal-button", move |style| style.text_color(ink))
                })
            }))
            .child(self.label)
            .when(self.disabled, |button| button.opacity(0.45))
            .when(!self.disabled, |button| {
                button
                    // The accent has no darker step; a primary button
                    // answers the pointer by dimming a touch instead.
                    .when(primary, |button| button.hover(|style| style.opacity(0.9)))
                    .when(!primary, |button| match danger {
                        Some((ink, fill)) => {
                            button.hover(move |style| style.bg(fill).text_color(ink))
                        }
                        None => button.hover(|style| style.bg(hover)),
                    })
                    .active(|style| style.opacity(0.8))
                    .when_some(self.on_click, |button, handler| {
                        // A button on a clickable row, such as Show in folder
                        // on a download, acts alone.
                        button.on_click(move |event, window, cx| {
                            cx.stop_propagation();
                            handler(event, window, cx);
                        })
                    })
            })
    }
}

/// A small label: a fact such as "4 pages", or "Soon" beside a section.
pub fn chip(label: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .h(px(size::CHIP))
        .flex_none()
        .px(px(space::S2))
        .flex()
        .items_center()
        .rounded(px(radius::SMALL))
        .bg(theme.fill)
        .caption()
        .text_color(theme.ink_2)
        .child(label.into())
}

/// A choice in a row of sections, such as the Library's History, Later and
/// Downloads. The selected one takes the neutral selection, not the accent,
/// and keeps its weight so the row doesn't shift.
#[derive(IntoElement)]
pub struct NavItem {
    id: ElementId,
    label: SharedString,
    icon: Option<&'static str>,
    badge: Option<AnyElement>,
    selected: bool,
    compact: bool,
    ink: Rgba,
    quiet: Rgba,
    hover: Rgba,
    selected_fill: Rgba,
    on_click: Option<OnClick>,
}

impl NavItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, theme: &Theme) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            badge: None,
            selected: false,
            compact: false,
            ink: theme.ink,
            quiet: theme.ink_2,
            hover: theme.fill_hover,
            selected_fill: theme.selected,
            on_click: None,
        }
    }

    pub fn icon(mut self, path: &'static str) -> Self {
        self.icon = Some(path);
        self
    }

    /// A count, or a chip such as "Soon", after the label.
    pub fn badge(mut self, badge: impl IntoElement) -> Self {
        self.badge = Some(badge.into_any_element());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Tighter sides, for a row of items in a narrow view.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for NavItem {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let hover = self.hover;
        let ink = if self.selected { self.ink } else { self.quiet };
        div()
            .id(self.id)
            .h(px(size::CONTROL))
            .flex_none()
            .px(px(if self.compact { space::S2 } else { space::S3 }))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .body()
            .text_color(ink)
            .when(self.selected, |item| item.bg(self.selected_fill))
            .when(!self.selected, |item| item.hover(|style| style.bg(hover)))
            .children(self.icon.map(|path| icon(path, ink)))
            .child(self.label)
            .children(self.badge)
            .when_some(self.on_click, |item, handler| item.on_click(handler))
    }
}

/// A quiet number after a label, such as Later's "2".
pub fn count(value: usize, theme: &Theme) -> Div {
    div()
        .caption()
        .text_color(theme.ink_3)
        .child(value.to_string())
}

/// A search box around a TextInput: a search icon, the field, and a 1 px
/// accent ring while it has the keyboard. The ring is always drawn,
/// transparent at rest, so focusing it doesn't move anything.
pub fn search_field(input: &Entity<TextInput>, focused: bool, theme: &Theme) -> Div {
    div()
        .h(px(size::CONTROL))
        // 12 px to the icon, counting the ring.
        .px(px(space::S3 - 1.))
        .flex()
        .items_center()
        .gap(px(space::S2))
        .rounded(px(radius::MEDIUM))
        .bg(theme.fill)
        .border_1()
        .border_color(if focused {
            theme.accent
        } else {
            gpui::transparent_black().into()
        })
        .body()
        .child(icon(icons::SEARCH, theme.ink_3))
        .child(div().flex_1().min_w_0().child(input.clone()))
}

/// What a view shows when it has nothing: an icon, why it's empty, what
/// goes here, and at most one action.
#[derive(IntoElement)]
pub struct EmptyState {
    icon: &'static str,
    title: SharedString,
    body: SharedString,
    action: Option<AnyElement>,
    ink: Rgba,
    quiet: Rgba,
    faint: Rgba,
}

impl EmptyState {
    pub fn new(
        icon: &'static str,
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
        theme: &Theme,
    ) -> Self {
        Self {
            icon,
            title: title.into(),
            body: body.into(),
            action: None,
            ink: theme.ink,
            quiet: theme.ink_2,
            faint: theme.ink_3,
        }
    }

    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.action = Some(button.into_any_element());
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .w_full()
            .py(px(space::S12))
            .px(px(space::S6))
            .flex()
            .flex_col()
            .items_center()
            .child(
                svg()
                    .path(self.icon)
                    .size(px(size::ICON_LARGE))
                    .text_color(self.faint),
            )
            .child(
                div()
                    .mt(px(space::S3))
                    .title()
                    .text_color(self.ink)
                    .child(self.title),
            )
            .child(
                div()
                    .mt(px(space::S1))
                    .max_w(px(360.))
                    .text_center()
                    .body()
                    .text_color(self.quiet)
                    .child(self.body),
            )
            .children(
                self.action
                    .map(|action| div().mt(px(space::S4)).child(action)),
            )
    }
}

/// A menu's box: the glass color, one hairline, the level-3 shadow. Its
/// items are [`MenuItem`]s.
pub fn menu(theme: &Theme) -> Div {
    div()
        .p(px(space::S1))
        .flex()
        .flex_col()
        .rounded(px(radius::LARGE))
        .bg(theme.menu)
        .border_1()
        .border_color(theme.glass_edge)
        .shadow(theme.glass_shadow.clone())
        .body()
        .text_color(theme.ink)
}

/// One choice in a [`menu`]: optional icon, label, and a quiet hint at the
/// right end (a shortcut, or when a snooze ends).
#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    label: SharedString,
    icon: Option<&'static str>,
    hint: Option<SharedString>,
    danger: bool,
    ink: Rgba,
    quiet: Rgba,
    danger_ink: Rgba,
    hover: Rgba,
    on_click: Option<OnClick>,
}

/// Menu items are a little shorter than buttons, as in the sidebar's menus.
pub const MENU_ITEM: f32 = 28.;

impl MenuItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, theme: &Theme) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            hint: None,
            danger: false,
            ink: theme.ink,
            quiet: theme.ink_3,
            danger_ink: theme.danger,
            hover: theme.fill,
            on_click: None,
        }
    }

    pub fn icon(mut self, path: &'static str) -> Self {
        self.icon = Some(path);
        self
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// For an action that destroys something, such as "Delete space".
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for MenuItem {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let hover = self.hover;
        let ink = if self.danger {
            self.danger_ink
        } else {
            self.ink
        };
        div()
            .id(self.id)
            .h(px(MENU_ITEM))
            .flex_none()
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .text_color(ink)
            .hover(|style| style.bg(hover))
            .children(self.icon.map(|path| icon(path, self.quiet)))
            .child(div().flex_1().min_w_0().truncate().child(self.label))
            .children(
                self.hint
                    .map(|hint| div().caption().text_color(self.quiet).child(hint)),
            )
            .when_some(self.on_click, |item, handler| item.on_click(handler))
    }
}

/// A key as a hint beside the action it runs: "Ctrl+H", "↵". Words in
/// `keys` are separate caps' labels joined the way the platform writes
/// them.
pub fn keycap(keys: &'static str, theme: &Theme) -> Div {
    div()
        .h(px(size::CHIP))
        .min_w(px(size::CHIP))
        .flex_none()
        .px(px(space::S1 + 2.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SMALL - 1.))
        .bg(theme.fill)
        .caption()
        .text_color(theme.ink_2)
        .child(crate::shortcut_label(keys).replace(' ', "+"))
}
