//! The sidebar's rows: the space's name, its pinned items and folders,
//! the Today line and its tabs.

use super::*;

impl Shell {
    /// Press (which may become a drag) and right-click for one sidebar row.
    /// A right-click on a row of a selection opens the selection's menu.
    pub(super) fn interactive(
        &self,
        element: gpui::Stateful<gpui::Div>,
        row: Dragged,
        menu: Vec<Entry>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        element
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.press_row(row, event, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let entries = if this.selection.len() > 1 && this.selection.contains(row) {
                        this.selection_menu()
                    } else {
                        menu.clone()
                    };
                    this.open_menu(entries, event, window, cx)
                }),
            )
    }

    /// The shape every row in the lists shares: one height, one inset, one
    /// corner, body text.
    fn list_row(&self, id: impl Into<gpui::ElementId>) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .h(px(ROW))
            .flex_none()
            .px(px(ROW_INSET))
            .flex()
            .items_center()
            .gap(px(ROW_INSET))
            .rounded(px(radius::MEDIUM))
            .body()
    }

    /// A list row's surface: raised when its tab is the active one, tinted
    /// when selected, and, just after a drop, still a little lifted.
    fn row_surface(
        &self,
        element: gpui::Stateful<gpui::Div>,
        row: Dragged,
        active: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = &self.theme;
        let selected = self.selection.contains(row);
        let settle = self.settle_lift(row);
        let (raised, raised_shadow, fill_hover) =
            (theme.raised, theme.raised_shadow.clone(), theme.fill_hover);
        element
            .when(active, |row| row.bg(raised).shadow(raised_shadow))
            .when(selected, |row| row.bg(theme.selected))
            .when(!active && !selected, |row| {
                row.hover(move |style| style.bg(fill_hover))
            })
            .when_some(settle.filter(|_| !active && !selected), |row, t| {
                let mut surface = raised;
                surface.a *= t;
                row.bg(surface)
            })
            .when_some(settle, |row, t| row.shadow(lifted_shadow(theme, t)))
    }

    fn render_space_label(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let space = self.layout.active();
        let id = space.id;
        let lifted = self.lifted_rows();
        let first = space
            .pinned
            .iter()
            .map(|node| node.id())
            .find(|id| !lifted.contains(&Dragged::Node(*id)));
        self.mark_kind(Mark::Label, SlotKind::Label { first });
        // With nothing pinned there is no list to drop into: while a tab is
        // dragged, the name says it takes one.
        let drop_hint = space.pinned.is_empty() && self.dragging();
        div()
            .id("space-label")
            .relative()
            .mt(px(14.))
            .h(px(24.))
            .flex_none()
            .px(px(ROW_INSET))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::SMALL))
            .caption()
            .strong()
            .text_color(theme.ink_2)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let entries = this.space_menu(id);
                    this.open_menu(entries, event, window, cx)
                }),
            )
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    if event.click_count() >= 2 {
                        this.open_space_editor(id, Mode::Edit, window, cx);
                    }
                }),
            )
            .child(crate::space_icon::render(
                &space.icon,
                space.look.accent_hue(),
                size::ICON,
                theme.accent,
            ))
            .child(space.name.clone())
            .when(drop_hint, |label| {
                label.child(
                    div()
                        .ml_auto()
                        .regular()
                        .text_color(theme.ink_3)
                        .child("Drop to pin"),
                )
            })
            .child(self.measure(Mark::Label))
    }

    /// The active space's pinned list, without the lifted rows, with a gap
    /// where they would land.
    fn render_pinned(&self, cx: &mut Context<Self>) -> AnyElement {
        let space = self.layout.active();
        let lifted: HashSet<Id> = self
            .lifted_rows()
            .into_iter()
            .filter_map(|row| match row {
                Dragged::Node(id) => Some(id),
                _ => None,
            })
            .collect();
        let rows = drag::pinned_rows(&space.pinned, &lifted, self.drop_target());
        if rows.is_empty() {
            // Nothing pinned takes no room, as in Arc and Zen. The space's
            // name above is where a tab drops to be pinned.
            return div().into_any_element();
        }
        let rows: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(index, row)| match row {
                PinRow::Node { depth, node, facts } => {
                    let id = node.id();
                    self.mark_kind(
                        Mark::Row(Dragged::Node(id)),
                        SlotKind::Node { id, depth, facts },
                    );
                    self.render_node(index, depth, node, cx)
                }
                PinRow::Gap { depth } => self.render_gap(depth),
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(rows)
            .into_any_element()
    }

    fn render_node(
        &self,
        index: usize,
        depth: usize,
        node: &Node,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let id = node.id();
        let dragged = Dragged::Node(id);
        let row = self
            .list_row(("node", id as usize))
            .group("node")
            .ml(px(drag::INDENT * depth as f32));
        let element = match node {
            Node::Folder { .. } => self.folder_row(row, node, cx),
            Node::Item(saved) => {
                let place = Place::Pinned(id);
                let tab = self.tab_for(place);
                let live = tab.and_then(|tab| self.row_for(tab));
                let active = self.library_view.is_none() && tab.is_some() && tab == self.active;
                let title = live
                    .map(|row| row.title.clone())
                    .unwrap_or_else(|| saved.title.clone().into());
                let url = saved.url.clone();
                self.row_surface(row, dragged, active)
                    .when(tab.is_none(), |row| row.text_color(theme.ink_2))
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                        if !this.click_row(dragged, event.modifiers(), cx) {
                            this.open_place(place, &url, cx)
                        }
                    }))
                    .child(
                        div()
                            .flex_none()
                            .when(tab.is_none(), |icon| icon.opacity(0.45))
                            .child(self.page_favicon("pinned", &saved.url, live, size::ICON)),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .child(self.close_button(
                        ("close-node", id as usize),
                        active,
                        "node",
                        move |this, cx| this.close_pin(id, cx),
                        cx,
                    ))
            }
        };
        let row = self.interactive(element, dragged, self.node_menu(node), cx);
        self.slide(
            Mark::Row(dragged),
            self.arrive(row, ("node-in", id as usize), index),
        )
    }

    /// A folder's row: its icon opens while rows are held over it.
    fn folder_row(
        &self,
        row: gpui::Stateful<gpui::Div>,
        node: &Node,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = self.theme.clone();
        let id = node.id();
        let dragged = Dragged::Node(id);
        let Node::Folder {
            title: name,
            children,
            open,
            color,
            ..
        } = node
        else {
            return row;
        };
        let (open, color) = (*open, *color);
        let title: SharedString = name.clone().into();
        let renaming = self
            .renaming
            .as_ref()
            .filter(|(renamed, ..)| *renamed == id)
            .map(|(_, input, _)| input.clone());
        // Rows held over a folder's middle go into it.
        let into = self.drop_target() == Some(Target::Into(id));
        self.row_surface(row, dragged, false)
            .when(into, |row| row.bg(theme.accent_fill))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if this.click_row(dragged, event.modifiers(), cx) {
                    return;
                }
                if let Some(Node::Folder { open, .. }) = this.layout.node_mut(id) {
                    *open = !*open;
                }
                this.save_layout();
                this.schedule_tab_strip_sync(cx);
                cx.notify();
            }))
            .text_color(if into { theme.accent_ink } else { theme.ink })
            .child(crate::space_icon::folder(
                theme.folder(color),
                open || into,
                size::ICON,
            ))
            .child(match renaming {
                Some(input) => div().flex_1().child(input).into_any_element(),
                None => div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(title)
                    .into_any_element(),
            })
            // Closed, a folder says how many pages it holds.
            .when(!open, |row| {
                row.child(
                    div()
                        .flex_none()
                        .caption()
                        .text_color(theme.ink_3)
                        .child(sidebar::item_count(children).to_string()),
                )
            })
    }

    /// The cross that closes a row's tab. It shows on the active row and on
    /// hover; its hit area is larger than the cross.
    fn close_button(
        &self,
        id: impl Into<gpui::ElementId>,
        active: bool,
        group: &'static str,
        close: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .id(id)
            .size(px(22.))
            .mr(px(-4.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(radius::SMALL))
            .focusable()
            .tab_stop(true)
            // GPUI skips hidden elements when collecting tab stops.
            .when(!active, |close| {
                close
                    .opacity(0.)
                    .group_hover(group, |style| style.opacity(1.))
            })
            .focus(|style| style.opacity(1.).border_1().border_color(theme.accent))
            .hover(|style| style.bg(theme.fill))
            .active(|style| style.bg(theme.fill_press))
            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&this.focus_handle);
                close(this, cx);
            }))
            .child(
                svg()
                    .path(icons::CLOSE)
                    .size(px(size::ICON))
                    .text_color(theme.ink_3),
            )
    }

    fn render_today_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .id("today")
            .h(px(DIVIDER))
            .flex_none()
            .pl(px(ROW_INSET))
            .pr(px(space::S1))
            .flex()
            .items_center()
            .gap(px(2.))
            // No "Today" word: the line and its two actions say where the
            // pinned list ends, as in Arc and on the landing page.
            .child(crate::ui::hairline(theme).flex_1().mr(px(space::S2)))
            .child(self.render_cleanup_button(cx))
            .child(
                self.divider_action("clear-today", icons::TRASH, "Clear")
                    .on_click(cx.listener(|this, _, _, cx| this.clear_today(cx))),
            )
    }

    /// A tab's row. `slot` is the tab shown below it, past any gap, when
    /// the row is a place in Today; a thread's tabs have none.
    pub(in crate::shell) fn render_today_tab(
        &self,
        index: usize,
        row: &TabRow,
        slot: Option<Option<Tab>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let tab = row.tab;
        let dragged = Dragged::Tab(tab);
        if let Some(next) = slot {
            self.mark_kind(Mark::Row(dragged), SlotKind::Tab { tab, next });
        }
        let active = self.library_view.is_none() && Some(tab) == self.active;
        let element = self.list_row(("tab", tab_element_id(tab))).group("tab");
        let element = self
            .row_surface(element, dragged, active)
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if !this.click_row(dragged, event.modifiers(), cx) {
                    this.activate_tab(tab, cx)
                }
            }))
            .child(self.page_favicon("today", &row.url, Some(row), size::ICON))
            .child(div().flex_1().min_w_0().truncate().child(row.title.clone()))
            // Back from Later: an accent mark until it is looked at.
            .when(self.woke.contains(&tab), |row| {
                row.child(
                    div()
                        .size(px(7.))
                        .flex_none()
                        .rounded_full()
                        .bg(theme.accent),
                )
            })
            .child(self.close_button(
                ("close", tab_element_id(tab)),
                active,
                "tab",
                move |this, _| this.close_tab_in_place(tab),
                cx,
            ));
        let element = self.interactive(element, dragged, self.tab_menu(tab), cx);
        let element = self.arrive(element, ("today-in", tab_element_id(tab)), index);
        match slot {
            Some(_) => self.slide(Mark::Row(dragged), element),
            None => element,
        }
    }

    /// The space's pinned list and Today, in one scrolling list under the
    /// favorites.
    pub(in crate::shell) fn render_lists(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // A new rename field takes the keyboard once it is in the tree.
        if self.focus_rename
            && let Some((_, input, _)) = &self.renaming
        {
            window.focus(&input.focus_handle(cx));
            self.focus_rename = false;
        }
        let theme = self.theme.clone();
        let today = self.today_rows(cx);
        let scroll = self.drag.motion.borrow().scroll.clone();
        // Once the lists scroll under the favorites, a hairline marks where
        // they go under.
        let scrolled = -f32::from(scroll.offset().y);
        let under = !self.layout.favorites.is_empty() && scrolled > 0.5;
        // And one where they go under the foot, so the last row doesn't end
        // in a hard cut.
        let more = scrolled < f32::from(scroll.max_offset().height) - 0.5;
        let cleanup = self.render_cleanup_panel(cx);
        let (inline, docked) = if self.cleanup_result_docked() {
            (None, cleanup)
        } else {
            (cleanup, None)
        };
        let lists = div()
            .id("lists")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .flex()
            .flex_col()
            .child(self.render_space_label(cx))
            .child(self.render_pinned(cx))
            .children(self.render_archived_line(cx))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .child(self.render_today_header(cx))
                    .children(inline)
                    .child(
                        self.list_row("new-tab")
                            .group("new-tab")
                            .text_color(theme.ink_2)
                            .hover(|style| style.bg(theme.fill_hover))
                            .active(|style| style.bg(theme.fill_press))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_command_bar(BarMode::NewTab, cx)
                            }))
                            .child(
                                svg()
                                    .path(icons::PLUS)
                                    .size(px(size::ICON))
                                    .flex_none()
                                    .text_color(theme.ink_2),
                            )
                            .child(div().flex_1().child("New tab"))
                            .child(
                                div()
                                    .flex_none()
                                    .pr(px(space::S1))
                                    .caption()
                                    .text_color(theme.ink_3)
                                    .opacity(0.)
                                    .group_hover("new-tab", |style| style.opacity(1.))
                                    .child(crate::shortcut_label("Ctrl+T")),
                            ),
                    )
                    .children(self.sidebar_agent_rows(cx))
                    .child(self.measure(Mark::TodayTop)),
            )
            .child(div().flex().flex_col().gap(px(2.)).children(today))
            .child(self.render_today_end(cx));
        let edge = || {
            crate::ui::hairline(&theme)
                .absolute()
                .left(px(space::S1))
                .right(px(space::S1))
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(lists)
                    .when(under, |wrap| wrap.child(edge().top_0()))
                    .when(more, |wrap| wrap.child(edge().bottom_0())),
            )
            .children(docked)
    }
}
