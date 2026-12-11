use gpui::{
    ClickEvent, Context, Entity, IntoElement, Modifiers, MouseButton, Pixels, Point, Render,
    TestAppContext, VisualTestContext, Window, div, point, prelude::*, px,
};

use crate::icons;
use crate::look::{Dot, Look};
use crate::theme::{Theme, size};
use crate::ui::{IconButton, ListRow};

/// Rows that open on a click and whose one button removes them, as
/// History's do.
struct Pages {
    rows: Vec<&'static str>,
    opened: Vec<&'static str>,
}

impl Render for Pages {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::from_look(&Look::new(Dot(0.7, 0.55)), false);
        let rows: Vec<_> = self
            .rows
            .iter()
            .map(|&page| {
                let remove = cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                    this.rows.retain(|row| *row != page);
                    cx.notify();
                });
                ListRow::new(page, page, &theme)
                    .meta("14:02")
                    .action(
                        IconButton::new("remove", icons::TRASH, "Remove", &theme).on_click(remove),
                    )
                    .on_click(cx.listener(move |this, _, _, _| this.opened.push(page)))
            })
            .collect();
        div().size_full().flex().flex_col().children(rows)
    }
}

/// Three rows, and a point on the first one's button, at its right end.
fn pages(cx: &mut TestAppContext) -> (Entity<Pages>, Point<Pixels>, &mut VisualTestContext) {
    let (pages, cx) = cx.add_window_view(|_, _| Pages {
        rows: vec!["one", "two", "three"],
        opened: Vec::new(),
    });
    let width = cx.update(|window, _| window.viewport_size().width);
    let button = point(width - px(20.), px(size::ROW / 2.));
    (pages, button, cx)
}

#[gpui::test]
fn a_press_that_slips_on_a_rows_button_still_presses_the_button(cx: &mut TestAppContext) {
    let (pages, button, cx) = pages(cx);
    let slipped = button + point(px(1.), px(0.));
    let none = Modifiers::none();
    cx.simulate_mouse_move(button, None, none);
    cx.simulate_mouse_down(button, MouseButton::Left, none);
    cx.simulate_mouse_move(slipped, MouseButton::Left, none);
    cx.simulate_mouse_up(slipped, MouseButton::Left, none);
    pages.read_with(cx, |pages, _| {
        assert_eq!(pages.rows, ["two", "three"]);
        assert!(pages.opened.is_empty(), "opened {:?}", pages.opened);
    });
}

#[gpui::test]
fn the_row_that_slides_under_a_still_pointer_has_its_button(cx: &mut TestAppContext) {
    let (pages, button, cx) = pages(cx);
    cx.simulate_mouse_move(button, None, Modifiers::none());
    cx.simulate_click(button, Modifiers::none());
    cx.simulate_click(button, Modifiers::none());
    pages.read_with(cx, |pages, _| {
        assert_eq!(pages.rows, ["three"]);
        assert!(pages.opened.is_empty(), "opened {:?}", pages.opened);
    });
}
