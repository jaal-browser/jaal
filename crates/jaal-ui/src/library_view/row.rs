//! The Library's own row, day heading and empty message. They draw on the
//! Library's glass, where ui::ListRow can't: it hides the title under its
//! actions with the surface's opaque color, which would show as a patch
//! over the blurred page. This row ends in a slot the time and the actions
//! share, so nothing has to be covered.

use std::ops::Range;

use gpui::{
    AnimationExt, AnyElement, App, ClickEvent, Div, ElementId, HighlightStyle, IntoElement,
    ParentElement, RenderOnce, Rgba, SharedString, Styled, StyledText, Window, div, prelude::*,
    px, relative, svg,
};

use crate::motion;
use crate::theme::{Theme, TypeScale, radius, size, space};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

const GROUP: &str = "library-row";
/// The square ui::IconButton fills, and the gap between two of them.
const ACTION: f32 = size::CONTROL - space::S1;
const ACTION_GAP: f32 = space::S1 / 2.;
/// The disc behind an empty section's icon.
const DISC: f32 = space::S12 + space::S2;
/// How many rows sweep in when a section opens; the rest are just there.
pub(super) const ARRIVING: usize = 14;
const DAY: i64 = 24 * 60 * 60;

/// The local day `when` (Unix seconds) falls on, counted from 1970.
pub(super) fn day_of(when: i64, offset: i64) -> i64 {
    (when + offset).div_euclid(DAY)
}

/// One line of the Library: icon, title, quiet detail, and at its end the
/// time, which gives its place to the row's actions under the pointer or
/// while the row is selected.
#[derive(IntoElement)]
pub(super) struct Row {
    id: ElementId,
    leading: Option<AnyElement>,
    title: SharedString,
    marks: Vec<Range<usize>>,
    detail: Option<SharedString>,
    chip: Option<AnyElement>,
    status: Vec<AnyElement>,
    meta: Option<SharedString>,
    actions: Vec<AnyElement>,
    end: Option<AnyElement>,
    selected: bool,
    gone: bool,
    ink: Rgba,
    quiet: Rgba,
    faint: Rgba,
    hover: Rgba,
    selected_fill: Rgba,
    mark: Rgba,
    on_click: Option<OnClick>,
}

impl Row {
    pub(super) fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        theme: &Theme,
    ) -> Self {
        Self {
            id: id.into(),
            leading: None,
            title: title.into(),
            marks: Vec::new(),
            detail: None,
            chip: None,
            status: Vec::new(),
            meta: None,
            actions: Vec::new(),
            end: None,
            selected: false,
            gone: false,
            ink: theme.ink,
            quiet: theme.ink_3,
            faint: theme.ink_4,
            hover: theme.fill_hover,
            selected_fill: theme.selected,
            mark: theme.accent_fill,
            on_click: None,
        }
    }

    /// A favicon or a 16 px icon.
    pub(super) fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    /// Marks the parts of the title that match the search.
    pub(super) fn matching(mut self, query: &str) -> Self {
        self.marks = matches(&self.title, query);
        self
    }

    /// Quiet text after the title, such as the site's host.
    pub(super) fn detail(mut self, text: impl Into<SharedString>) -> Self {
        self.detail = Some(text.into());
        self
    }

    /// A ui::chip after the title, such as "3 pages".
    pub(super) fn chip(mut self, chip: impl IntoElement) -> Self {
        self.chip = Some(chip.into_any_element());
        self
    }

    /// A small status icon before the time.
    pub(super) fn status(mut self, element: impl IntoElement) -> Self {
        self.status.push(element.into_any_element());
        self
    }

    /// Right-aligned quiet text, such as "4:40 PM".
    pub(super) fn meta(mut self, text: impl Into<SharedString>) -> Self {
        self.meta = Some(text.into());
        self
    }

    /// A ui::IconButton in the time's place, shown under the pointer or
    /// while the row is selected.
    pub(super) fn action(mut self, element: impl IntoElement) -> Self {
        self.actions.push(element.into_any_element());
        self
    }

    /// What stays at the row's very end, such as a group's chevron.
    pub(super) fn end(mut self, element: impl IntoElement) -> Self {
        self.end = Some(element.into_any_element());
        self
    }

    pub(super) fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// For a file that is no longer on disk: its name turns quiet.
    pub(super) fn gone(mut self, gone: bool) -> Self {
        self.gone = gone;
        self
    }

    pub(super) fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Row {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let hover = self.hover;
        let count = self.actions.len();
        let slot = count as f32 * ACTION + count.saturating_sub(1) as f32 * ACTION_GAP;
        let title: AnyElement = if self.marks.is_empty() {
            self.title.into_any_element()
        } else {
            let mark = HighlightStyle {
                background_color: Some(self.mark.into()),
                ..Default::default()
            };
            StyledText::new(self.title)
                .with_highlights(self.marks.into_iter().map(|range| (range, mark)))
                .into_any_element()
        };
        div()
            .id(self.id)
            .group(GROUP)
            .h(px(size::ROW))
            .flex_none()
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .rounded(px(radius::MEDIUM))
            .body()
            .text_color(if self.gone { self.faint } else { self.ink })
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
                    .items_center()
                    .gap(px(space::S2))
                    .child(div().min_w_0().truncate().child(title))
                    .children(self.detail.map(|detail| {
                        // A host reads only whole, so the title gives way
                        // first; only a detail over 40% of the row ellipsizes.
                        div()
                            .flex_none()
                            .max_w(relative(0.4))
                            .truncate()
                            .caption()
                            .text_color(self.quiet)
                            .child(detail)
                    }))
                    .children(self.chip),
            )
            .children(self.status)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h_full()
                    .min_w(px(slot))
                    .flex()
                    .items_center()
                    .justify_end()
                    .children(self.meta.map(|meta| {
                        div()
                            .caption()
                            .text_color(self.quiet)
                            .child(meta)
                            .when(count > 0 && self.selected, |meta| meta.invisible())
                            .when(count > 0, |meta| {
                                meta.group_hover(GROUP, |style| style.invisible())
                            })
                    }))
                    .when(count > 0, |slot| {
                        slot.child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right_0()
                                .flex()
                                .items_center()
                                .gap(px(ACTION_GAP))
                                .when(!self.selected, |actions| {
                                    actions
                                        .invisible()
                                        .group_hover(GROUP, |style| style.visible())
                                })
                                .children(self.actions),
                        )
                    }),
            )
            .children(self.end)
            .when_some(self.on_click, |row, handler| row.on_click(handler))
    }
}

/// Where the words of `query` are in `title`, as byte ranges in order,
/// joined where they touch. Case is ignored.
pub(super) fn matches(title: &str, query: &str) -> Vec<Range<usize>> {
    let words: Vec<Vec<char>> = query
        .split_whitespace()
        .map(|word| word.chars().flat_map(char::to_lowercase).collect())
        .collect();
    let mut found: Vec<Range<usize>> = Vec::new();
    for (start, _) in title.char_indices() {
        for word in &words {
            if let Some(length) = starts_with(&title[start..], word) {
                found.push(start..start + length);
            }
        }
    }
    found.sort_by_key(|range| range.start);
    let mut joined: Vec<Range<usize>> = Vec::new();
    for range in found {
        match joined.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }
    joined
}

/// How many bytes of `text` the lowercase `word` takes at its start, if
/// `text` starts with it in any case.
fn starts_with(text: &str, word: &[char]) -> Option<usize> {
    let mut wanted = word.iter();
    let mut next = wanted.next();
    for (at, letter) in text.char_indices() {
        if next.is_none() {
            return Some(at);
        }
        for lower in letter.to_lowercase() {
            if next != Some(&lower) {
                return None;
            }
            next = wanted.next();
        }
    }
    next.is_none().then_some(text.len())
}

/// A day's heading over its rows: the day as a title, its date beside it,
/// and what it holds at the right end ("38 pages").
pub(super) fn day_header(
    label: impl Into<SharedString>,
    date: Option<String>,
    count: Option<String>,
    theme: &Theme,
) -> Div {
    div()
        .flex_none()
        .pt(px(space::S6))
        .pb(px(space::S2))
        .px(px(space::S2))
        .flex()
        .items_baseline()
        .gap(px(space::S2))
        .child(div().title().text_color(theme.ink).child(label.into()))
        .children(date.map(|date| div().caption().text_color(theme.ink_3).child(date)))
        .child(div().flex_1())
        .children(count.map(|count| div().caption().text_color(theme.ink_3).child(count)))
}

/// "1 page", "38 pages".
pub(super) fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// What a section shows when it holds nothing: its icon on a soft disc,
/// why it's empty, what goes here, and at most one action.
pub(super) fn empty(
    icon: &'static str,
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    action: Option<AnyElement>,
    theme: &Theme,
) -> Div {
    div()
        .size_full()
        // A little above the middle, where the eye rests.
        .pb(px(space::S12 * 2.))
        .px(px(space::S6))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(px(DISC))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme.fill)
                .child(
                    svg()
                        .path(icon)
                        .size(px(size::ICON_LARGE))
                        .text_color(theme.ink_2),
                ),
        )
        .child(
            div()
                .mt(px(space::S4))
                .title()
                .text_color(theme.ink)
                .child(title.into()),
        )
        .child(
            div()
                .mt(px(space::S1))
                .max_w(px(360.))
                .text_center()
                .body()
                .text_color(theme.ink_2)
                .child(body.into()),
        )
        .children(action.map(|action| div().mt(px(space::S5)).child(action)))
}

/// A row `index` places down a list that just appeared: it rises into
/// place a moment after the one above. `list` names the list, so the sweep
/// plays again only when another list takes its place.
pub(super) fn arriving(row: AnyElement, list: usize, index: usize) -> AnyElement {
    if index >= ARRIVING {
        return row;
    }
    div()
        .relative()
        .flex_none()
        .child(row)
        .with_animation(
            ("library-arrive", list * ARRIVING + index),
            motion::arrive_row(index),
            move |row, t| {
                let t = motion::row_progress(index, t);
                row.opacity(t.clamp(0., 1.))
                    .top(px(motion::mix(space::S2, 0., t)))
            },
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_of_a_search_is_marked_whatever_its_case() {
        assert_eq!(
            matches("Show HN: a browser built on GPUI", "gpui show"),
            [0..4, 28..32]
        );
    }

    #[test]
    fn marks_that_touch_join_and_a_word_not_in_the_title_marks_nothing() {
        assert_eq!(matches("oklch() - CSS | MDN", "ok klch"), [0..5]);
        assert!(matches("Kolam - Wikipedia", "zed").is_empty());
        assert!(matches("Kolam - Wikipedia", "  ").is_empty());
    }

    #[test]
    fn marks_fall_on_letter_boundaries_in_other_scripts() {
        let title = "Café Zürich · カフェ";
        let found = matches(title, "ZÜR フ");
        assert_eq!(found.len(), 2);
        assert_eq!(&title[found[0].clone()], "Zür");
        assert_eq!(&title[found[1].clone()], "フ");
    }

    #[test]
    fn one_of_a_thing_is_not_plural() {
        assert_eq!(counted(1, "page", "pages"), "1 page");
        assert_eq!(counted(38, "page", "pages"), "38 pages");
    }
}
