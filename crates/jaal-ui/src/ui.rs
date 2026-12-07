//! jaal's shared components. New UI is built from these and the tokens in
//! theme.rs; .agents/skills/jaal-design/SKILL.md says when to use which.
//!
//! Each component copies the few colors it needs from the theme when it is
//! made, so a list of a thousand rows doesn't clone the theme a thousand
//! times.

use std::sync::Arc;

use gpui::{
    AnimationExt, AnyElement, App, ClickEvent, Div, ElementId, Entity, IntoElement, ParentElement,
    RenderImage, RenderOnce, Rgba, SharedString, Styled, Svg, Window, div, img, prelude::*, px,
    relative, svg,
};

use crate::icons;
use crate::motion;
use crate::text_input::TextInput;
use crate::theme::{Theme, TypeScale, radius, size, space};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type OnToggle = Box<dyn Fn(bool, &mut Window, &mut App) + 'static>;

/// A 16 px icon from icons.rs.
pub fn icon(path: &'static str, color: Rgba) -> Svg {
    svg()
        .path(path)
        .size(px(size::ICON))
        .flex_none()
        .text_color(color)
}

/// A page's icon: the site's own favicon, or a neutral globe while it has
/// none. Never a letter tile or a made-up color.
///
/// Some sites ship one-color icons that follow the system theme, and the
/// engine stores one variant: GitHub's white mark is invisible on a light
/// row. An icon that would barely show against this theme's background
/// sits on a small contrasting plate, as Arc and Chrome do.
pub fn favicon(image: Option<&Arc<RenderImage>>, side: f32, theme: &Theme) -> AnyElement {
    match image {
        Some(image) if needs_plate_cached(image, theme) => div()
            .size(px(side))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(side / 4.))
            .bg(theme.icon_plate)
            .child(img(image.clone()).size(px((side - 4.).max(10.))))
            .into_any_element(),
        Some(image) => img(image.clone())
            .size(px(side))
            .flex_none()
            .rounded(px(side / 4.))
            .into_any_element(),
        None => svg()
            .path(icons::space_icon("globe"))
            .size(px(side))
            .flex_none()
            .text_color(theme.ink_3)
            .into_any_element(),
    }
}

/// [`needs_plate`] for a decoded icon on `theme`'s surface, worked out once
/// per image and theme tone.
fn needs_plate_cached(image: &Arc<RenderImage>, theme: &Theme) -> bool {
    thread_local! {
        static DECIDED: std::cell::RefCell<std::collections::HashMap<(gpui::ImageId, bool), bool>> =
            Default::default();
    }
    let key = (image.id, theme.dark);
    if let Some(known) = DECIDED.with(|decided| decided.borrow().get(&key).copied()) {
        return known;
    }
    let background = [theme.surface.r, theme.surface.g, theme.surface.b];
    // GPUI keeps images as straight-alpha BGRA.
    let plate = image.as_bytes(0).is_some_and(|bytes| {
        let pixels: Vec<[u8; 4]> = bytes
            .chunks_exact(4)
            .map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        needs_plate(&pixels, background)
    });
    DECIDED.with(|decided| decided.borrow_mut().insert(key, plate));
    plate
}

/// Whether an icon (straight-alpha RGBA pixels) would barely show on
/// `background` (sRGB, 0 to 1): fewer than one in ten of its solid pixels
/// stand out from it by a contrast ratio of 1.8 or more. A white mark on
/// white fails; a black W on a white tile, or an orange square, passes.
pub(crate) fn needs_plate(pixels: &[[u8; 4]], background: [f32; 3]) -> bool {
    let linear = |c: f32| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = |rgb: [f32; 3]| {
        0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
    };
    let behind = luminance(background);
    let (mut solid, mut standing_out) = (0usize, 0usize);
    for &[r, g, b, a] in pixels {
        let alpha = a as f32 / 255.;
        if alpha < 0.5 {
            continue;
        }
        solid += 1;
        let over = |c: u8, back: f32| c as f32 / 255. * alpha + back * (1. - alpha);
        let shown = luminance([
            over(r, background[0]),
            over(g, background[1]),
            over(b, background[2]),
        ]);
        let (light, dark) = if shown > behind {
            (shown, behind)
        } else {
            (behind, shown)
        };
        if (light + 0.05) / (dark + 0.05) >= 1.8 {
            standing_out += 1;
        }
    }
    solid > 0 && standing_out * 10 < solid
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

/// One line in a list: icon, title, quiet detail, then a right-aligned
/// meta such as a time. The icon slot is always 16 px, so titles line up
/// whether or not a row has an icon yet.
#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    leading: Option<AnyElement>,
    title: SharedString,
    detail: Option<SharedString>,
    trailing: Vec<AnyElement>,
    meta: Option<SharedString>,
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
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let hover = self.hover;
        div()
            .id(self.id)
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
                        let mut detail_box = div().min_w_0().max_w(relative(0.4));
                        // When the row is short of room, the detail gives way
                        // long before the title does.
                        detail_box.style().flex_shrink = Some(16.);
                        detail_box
                            .truncate()
                            .caption()
                            .text_color(self.quiet)
                            .child(detail)
                    })),
            )
            .children(self.trailing)
            .children(self.meta.map(|meta| {
                div()
                    .flex_none()
                    .caption()
                    .text_color(self.quiet)
                    .child(meta)
            }))
            .when_some(self.on_click, |row, handler| row.on_click(handler))
    }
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
        div()
            .id(self.id)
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
            .children(self.icon.map(|path| icon(path, self.ink)))
            .child(self.label)
            .when(self.disabled, |button| button.opacity(0.45))
            .when(!self.disabled, |button| {
                button
                    // The accent has no darker step; a primary button
                    // answers the pointer by dimming a touch instead.
                    .when(primary, |button| button.hover(|style| style.opacity(0.9)))
                    .when(!primary, |button| button.hover(|style| style.bg(hover)))
                    .active(|style| style.opacity(0.8))
                    .when_some(self.on_click, |button, handler| button.on_click(handler))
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
/// Saved. The selected one takes the neutral selection, not the accent,
/// and keeps its weight so the row doesn't shift.
#[derive(IntoElement)]
pub struct NavItem {
    id: ElementId,
    label: SharedString,
    icon: Option<&'static str>,
    badge: Option<AnyElement>,
    selected: bool,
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
            .px(px(space::S3))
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

/// An on/off switch. The knob slides when the value changes; it doesn't
/// move on the first frame a switch is shown.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    on: bool,
    track_on: Rgba,
    track_off: Rgba,
    knob: Rgba,
    shadow: Vec<gpui::BoxShadow>,
    on_toggle: Option<OnToggle>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, on: bool, theme: &Theme) -> Self {
        Self {
            id: id.into(),
            on,
            track_on: theme.accent,
            track_off: theme.line_strong,
            knob: theme.raised,
            shadow: theme.raised_shadow.clone(),
            on_toggle: None,
        }
    }

    /// Called with the new value.
    pub fn on_toggle(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Box::new(handler));
        self
    }
}

const SWITCH_WIDTH: f32 = 32.;
const SWITCH_HEIGHT: f32 = 20.;
const KNOB: f32 = 16.;

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on = self.on;
        // What the switch showed last frame, to slide from it.
        let shown = window.use_keyed_state(self.id.clone(), cx, |_, _| on);
        let from = *shown.read(cx);
        if from != on {
            shown.update(cx, |shown, _| *shown = on);
        }
        let left = |on: bool| if on { SWITCH_WIDTH - KNOB - 2. } else { 2. };
        let (start, end) = (left(from), left(on));
        let knob = div()
            .absolute()
            .top(px(2.))
            .left(px(end))
            .size(px(KNOB))
            .rounded_full()
            .bg(self.knob)
            .shadow(self.shadow);
        let knob: AnyElement = if start == end {
            knob.into_any_element()
        } else {
            let id = ElementId::Name(format!("switch-knob-{on}").into());
            knob.with_animation(id, motion::TOGGLE.animation(), move |knob, t| {
                knob.left(px(motion::mix(start, end, motion::TOGGLE.ease(t))))
            })
            .into_any_element()
        };
        let toggle = self.on_toggle;
        div()
            .id(self.id)
            .relative()
            .w(px(SWITCH_WIDTH))
            .h(px(SWITCH_HEIGHT))
            .flex_none()
            .rounded_full()
            .bg(if on { self.track_on } else { self.track_off })
            .child(knob)
            .when_some(toggle, |switch, toggle| {
                switch.on_click(move |_, window, cx| toggle(!on, window, cx))
            })
    }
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

#[cfg(test)]
mod tests {
    use super::needs_plate;

    const WHITE: [f32; 3] = [1., 1., 1.];
    const DARK: [f32; 3] = [0.08, 0.08, 0.09];

    /// A 16 by 16 icon: `mark` on the pixels `inside` picks, `tile` elsewhere.
    fn icon(mark: [u8; 4], tile: [u8; 4], inside: impl Fn(usize, usize) -> bool) -> Vec<[u8; 4]> {
        (0..256)
            .map(|i| if inside(i % 16, i / 16) { mark } else { tile })
            .collect()
    }

    fn round_mark(x: usize, y: usize) -> bool {
        let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
        dx * dx + dy * dy < 49.
    }

    #[test]
    fn a_white_mark_gets_a_plate_on_light_rows_only() {
        let github_dark_variant = icon([255, 255, 255, 255], [0, 0, 0, 0], round_mark);
        assert!(needs_plate(&github_dark_variant, WHITE));
        assert!(!needs_plate(&github_dark_variant, DARK));
    }

    #[test]
    fn a_black_mark_gets_a_plate_on_dark_rows_only() {
        let github_light_variant = icon([24, 23, 23, 255], [0, 0, 0, 0], round_mark);
        assert!(needs_plate(&github_light_variant, DARK));
        assert!(!needs_plate(&github_light_variant, WHITE));
    }

    #[test]
    fn colored_icons_and_dark_letters_on_white_tiles_stand_on_their_own() {
        let orange_square = icon([255, 102, 0, 255], [255, 102, 0, 255], |_, _| true);
        assert!(!needs_plate(&orange_square, WHITE));
        assert!(!needs_plate(&orange_square, DARK));
        // Wikipedia: a black W on a white tile. A quarter of it is the W.
        let wikipedia = icon([0, 0, 0, 255], [255, 255, 255, 255], |x, _| x % 4 == 0);
        assert!(!needs_plate(&wikipedia, WHITE));
        assert!(!needs_plate(&wikipedia, DARK));
    }

    #[test]
    fn an_empty_icon_needs_nothing() {
        assert!(!needs_plate(&[[0, 0, 0, 0]; 4], WHITE));
    }
}
