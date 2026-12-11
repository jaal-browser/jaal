use super::*;
use crate::theme::{TypeScale, radius, size, space};

impl Shell {
    /// Today's rows, with the gap where held rows would land.
    pub(super) fn today_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let space = self.layout.active_space;
        let lifted: HashSet<Tab> = self
            .lifted_rows()
            .into_iter()
            .filter_map(|row| match row {
                Dragged::Tab(tab) => Some(tab),
                _ => None,
            })
            .collect();
        let today: Vec<_> = self
            .today_tabs(space)
            .into_iter()
            .filter(|tab| !self.is_agent_tab(*tab))
            .collect();
        let rows = drag::today_rows(&today, &lifted, self.drop_target());
        let first = rows.iter().flatten().next().copied();
        self.mark_kind(Mark::TodayTop, SlotKind::TodayTop { first });
        self.mark_kind(Mark::TodayEnd, SlotKind::TodayEnd);
        rows.iter()
            .enumerate()
            .filter_map(|(index, row)| match row {
                Some(tab) => {
                    let next = rows[index + 1..].iter().flatten().next().copied();
                    let row = self.row_for(*tab)?;
                    Some(self.render_today_tab(index, row, Some(next), cx))
                }
                None => Some(self.render_gap(0)),
            })
            .collect()
    }
    /// Today's heading and New tab, sliding as the pinned list above grows or
    /// shrinks. They stay still for a drag, which aims at them.
    pub(super) fn slide_today_top(&self, top: gpui::Div) -> AnyElement {
        let top = top.relative();
        if self.dragging() {
            return top.child(self.measure(Mark::TodayTop)).into_any_element();
        }
        self.slide(Mark::TodayTop, top.into_any_element())
    }

    /// Today's heading, with Clean up and Clear at its right end. Clean up
    /// takes the whole line while it works and to say what it did.
    pub(super) fn render_today_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let heading = div()
            .id("today")
            .h(px(28.))
            .flex_none()
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .caption()
            .text_color(theme.ink_3);
        if let Some(line) = self.render_cleanup_line(cx) {
            return heading.children(line);
        }
        heading
            .child("Today")
            .child(div().flex_1().h(px(1.)).bg(theme.line))
            .child(self.render_cleanup_button(cx))
            .child(
                self.today_action("clear-today", icons::TRASH, "Clear")
                    .on_click(cx.listener(|this, _, _, cx| this.clear_today(cx))),
            )
    }

    /// One of the heading's quiet actions: a small icon and its name.
    pub(in crate::shell) fn today_action(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = &self.theme;
        let (hover, ink) = (theme.fill_hover, theme.ink_2);
        div()
            .id(id)
            .group(id)
            .h(px(22.))
            .px(px(5.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S1))
            .rounded(px(radius::SMALL))
            .text_color(theme.ink_3)
            .hover(move |style| style.bg(hover).text_color(ink))
            .child(
                svg()
                    .path(icon)
                    .size(px(size::ICON_SMALL))
                    .flex_none()
                    .text_color(theme.ink_3)
                    .group_hover(id, move |style| style.text_color(ink)),
            )
            .child(label)
    }

    /// Empty room under Today takes drops too.
    pub(super) fn render_today_end(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("today-end")
            .relative()
            .flex_1()
            .min_h(px(30.))
            .rounded(px(8.))
            // Nothing here: it holds the window, as Arc's sidebar does,
            // and has the sidebar's own menu.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, _| {
                    this.grab_window(event, window)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    let entries = this.sidebar_menu();
                    this.open_menu(entries, event, window, cx)
                }),
            )
            .child(self.measure(Mark::TodayEnd))
    }
    /// A row that slides in and fades up the first time it shows: a new
    /// tab, a folder's rows as it opens, a space's lists as it becomes the
    /// active one (from the side the space's button is on).
    /// A dropped row isn't new: it lands from where it was carried, so it
    /// shows at once.
    pub(super) fn arrive(
        &self,
        row: gpui::Stateful<gpui::Div>,
        index: usize,
        dragged: Dragged,
    ) -> AnyElement {
        let key: gpui::ElementId = match dragged {
            Dragged::Tab(tab) => ("today-in", super::super::tab_element_id(tab)).into(),
            Dragged::Node(id) | Dragged::Favorite(id) => ("node-in", id as usize).into(),
        };
        let from = 14. * self.space_shift;
        let (landing, in_card, opened) = {
            let motion = self.drag.motion.borrow();
            let mark = Mark::Row(dragged);
            (
                motion.landing(mark),
                motion.in_card(mark),
                motion.opened(mark),
            )
        };
        row.with_animation(key, motion::arrive_row(index), move |row, t| {
            let t = if landing {
                1.
            } else {
                motion::row_progress(index, t)
            };
            // While the card flies it into place, the card is the row.
            let shown = if in_card { 0. } else { t.clamp(0., 1.) };
            // Rows that open their room are clipped to what they have of it,
            // and come in with it, so a half-open row's title stays faint.
            // The margin keeps the layout as it will be.
            let (row, shown) = match opened {
                Some(open) => (
                    row.h(px(ROW * open))
                        .mb(px(ROW * (1. - open)))
                        .overflow_hidden(),
                    shown * open * open,
                ),
                None => (row, shown),
            };
            row.opacity(shown)
                .relative()
                .left(px(motion::mix(from, 0., t)))
        })
        .into_any_element()
    }
}
