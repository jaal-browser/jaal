use super::*;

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
    pub(super) fn arrive(
        &self,
        row: gpui::Stateful<gpui::Div>,
        key: impl Into<gpui::ElementId>,
        index: usize,
    ) -> AnyElement {
        let from = 14. * self.space_shift;
        row.with_animation(key, motion::arrive_row(index), move |row, t| {
            let t = motion::row_progress(index, t);
            row.opacity(t.clamp(0., 1.))
                .relative()
                .left(px(motion::mix(from, 0., t)))
        })
        .into_any_element()
    }
}
