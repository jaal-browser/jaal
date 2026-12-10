//! The moves under Today's line, by where the tabs go: after a run, each
//! with Put back; before one that asks first, each with a tick.

use gpui::{AnimationExt, canvas};

use super::*;
use crate::{
    motion,
    theme::{radius, space},
};

const HEADING: f32 = 24.;
const ROW: f32 = crate::ui::MENU_ITEM;
/// The footer: the Ask first switch, or Cancel and Clean up.
const FOOTER: f32 = 40.;
const NOTE: f32 = 24.;
const ICON: f32 = 14.;
/// Today's heading above the list, which stays in view as the list opens.
const LINE: f32 = 32.;

/// Where a move goes. Two folders can share a name, as can a folder and a
/// space.
type Destination<'a> = (Id, Option<&'a Folder>, Option<&'a str>);

struct Group<'a> {
    to: Destination<'a>,
    icon: &'static str,
    name: String,
    moves: Vec<&'a Move>,
}

impl Shell {
    /// The open list, with the room it takes under the line.
    pub(in crate::shell) fn render_cleanup_list(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let here = |source| source == self.layout.active_space;
        let (groups, skip, footer) = match &self.cleanup.panel {
            Some(Panel::Preview {
                source,
                moves,
                skip,
            }) if here(*source) => (
                self.cleanup_groups(*source, moves, false),
                Some(skip),
                self.render_cleanup_choice(skip.len() < moves.len(), cx),
            ),
            Some(Panel::Details) => {
                let undo = self.cleanup.undo.as_ref();
                let undo = undo.filter(|undo| here(undo.source))?;
                (
                    self.cleanup_groups(undo.source, &undo.moves, true),
                    None,
                    self.render_cleanup_ask_first(cx),
                )
            }
            _ => return None,
        };
        let rows: f32 = groups
            .iter()
            .map(|group| HEADING + ROW * group.moves.len() as f32)
            .sum();
        let failed = skip.is_none() && self.cleanup.ai_failed;
        let shown = rows.min(ui::PREVIEW_HEIGHT);
        let height = shown + FOOTER + space::S2 + if failed { NOTE } else { 0. };
        let mut list = div()
            .id("cleanup-moves")
            .h(px(shown))
            .flex_none()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.cleanup.list_scroll)
            // A list that scrolls keeps the sidebar behind it still.
            .when(rows > shown, |list| list.occlude());
        for group in groups {
            list = list.child(self.render_cleanup_group(&group));
            for item in group.moves {
                list = list.child(match skip {
                    Some(skip) => self.render_proposed_move(item, skip, cx),
                    None => self.render_made_move(item, cx),
                });
            }
        }
        let theme = &self.theme;
        let panel = div()
            .h(px(height))
            .p(px(space::S1))
            .flex()
            .flex_col()
            .rounded(px(radius::LARGE))
            .bg(theme.fill)
            .child(list)
            .when(failed, |panel| {
                panel.child(
                    div()
                        .h(px(NOTE))
                        .flex_none()
                        .px(px(space::S2))
                        .flex()
                        .items_center()
                        .caption()
                        .text_color(theme.ink_3)
                        .child("The model didn't answer this time"),
                )
            })
            .child(footer);
        Some(
            div()
                .relative()
                .flex_none()
                .overflow_hidden()
                .mb(px(space::S2))
                .child(panel)
                .child(self.reveal_cleanup_list(height))
                .with_animation(
                    "cleanup-list",
                    motion::SWITCH.animation(),
                    move |list, t| {
                        let t = motion::SWITCH.ease(t);
                        list.h(px(height * t)).opacity(t)
                    },
                )
                .into_any_element(),
        )
    }

    pub(super) fn open_cleanup_list(&self) {
        self.cleanup.list_scroll.set_offset(point(px(0.), px(0.)));
        self.cleanup.reveal.set(true);
    }

    /// Scrolls the sidebar along as the list opens, so its buttons are in
    /// view in a short window too, and the line above it stays.
    fn reveal_cleanup_list(&self, height: f32) -> impl IntoElement {
        let scroll = self.drag.motion.borrow().scroll.clone();
        let reveal = self.cleanup.reveal.clone();
        canvas(
            move |bounds, window, _| {
                if !reveal.get() {
                    return;
                }
                let view = scroll.bounds();
                let below = bounds.bottom() + px(space::S2) - view.bottom();
                let room = bounds.top() - px(LINE) - view.top();
                let by = below.min(room);
                if by > px(0.5) {
                    let offset = scroll.offset();
                    scroll.set_offset(point(offset.x, offset.y - by));
                    window.request_animation_frame();
                } else if bounds.size.height >= px(height - 0.5) {
                    reveal.set(false);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    /// `moves` by where they go, in the order each place first comes up.
    fn cleanup_groups<'a>(&self, source: Id, moves: &'a [Move], done: bool) -> Vec<Group<'a>> {
        let mut groups: Vec<Group> = Vec::new();
        for item in moves {
            let to = (
                item.destination,
                item.folder.as_ref(),
                item.archive.then_some(item.reason.as_str()),
            );
            if let Some(group) = groups.iter_mut().find(|group| group.to == to) {
                group.moves.push(item);
                continue;
            }
            let (icon, name) = self.cleanup_group_name(source, item, done);
            groups.push(Group {
                to,
                icon,
                name,
                moves: vec![item],
            });
        }
        groups
    }

    /// Where a move goes: a folder, the Archive and why, or another space.
    fn cleanup_group_name(&self, source: Id, item: &Move, done: bool) -> (&'static str, String) {
        if item.archive {
            let verb = if done { "Archived" } else { "Archive" };
            return (icons::ARCHIVE, format!("{verb}, {}", item.reason));
        }
        let Some(space) = self.layout.space(item.destination) else {
            return (icons::SPACES, "A deleted space".to_owned());
        };
        let folder = match &item.folder {
            Some(Folder::New(name)) => Some(name.clone()),
            Some(Folder::Existing(id)) => crate::sidebar::folders(&space.pinned)
                .into_iter()
                .find(|(_, folder, _)| folder == id)
                .map(|(_, _, name)| name),
            None => None,
        };
        match folder {
            Some(folder) if item.destination == source => (icons::FOLDER, folder),
            Some(folder) => (icons::FOLDER, format!("{} / {folder}", space.name)),
            None => (icons::SPACES, space.name.clone()),
        }
    }

    fn render_cleanup_group(&self, group: &Group) -> gpui::Div {
        let theme = &self.theme;
        div()
            .h(px(HEADING))
            .flex_none()
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .caption()
            .text_color(theme.ink_3)
            .child(
                svg()
                    .path(group.icon)
                    .size(px(ICON))
                    .flex_none()
                    .text_color(theme.ink_3),
            )
            .child(div().min_w_0().truncate().child(group.name.clone()))
    }

    /// A move's row: the page's icon and title.
    fn cleanup_move_row(&self, item: &Move, dim: bool) -> Stateful<gpui::Div> {
        let theme = &self.theme;
        let tab = item.candidate.tab;
        let icon = self.page_favicon("cleanup", &item.candidate.url, self.row_for(tab), ICON);
        div()
            .id(("cleanup-move", crate::shell::tab_element_id(tab)))
            .relative()
            .h(px(ROW))
            .flex_none()
            .pl(px(space::S2))
            .pr(px(space::S1))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .caption()
            .text_color(if dim { theme.ink_3 } else { theme.ink })
            .hover(|row| row.bg(theme.fill_hover))
            .child(
                div()
                    .flex_none()
                    .when(dim, |icon| icon.opacity(0.5))
                    .child(icon),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(item.candidate.title.clone()),
            )
    }

    fn render_made_move(&self, item: &Move, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let tab = item.candidate.tab;
        let group: gpui::SharedString = format!("cleanup-move-{tab:?}").into();
        let back = div()
            .id("put-back")
            .h(px(crate::theme::size::CHIP))
            .px(px(6.))
            .flex()
            .items_center()
            .rounded(px(radius::SMALL))
            .bg(theme.lifted)
            .shadow(theme.raised_shadow.clone())
            .child("Put back");
        let back = self.cleanup_control(
            back,
            format!("Put back {}", item.candidate.title).into(),
            cx,
            move |shell, _, cx| shell.put_cleanup_tab_back(tab, cx),
        );
        // Over the title's end, so a title never moves under the pointer.
        self.cleanup_move_row(item, false)
            .group(group.clone())
            .child(
                div().absolute().right(px(space::S1)).child(
                    back.opacity(0.)
                        .group_hover(group, |button| button.opacity(1.))
                        .focus(|button| button.opacity(1.)),
                ),
            )
            .into_any_element()
    }

    fn render_proposed_move(
        &self,
        item: &Move,
        skip: &HashSet<Tab>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let tab = item.candidate.tab;
        let on = !skip.contains(&tab);
        let mark = div()
            .size(px(ICON))
            .mr(px(space::S1))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .when(on, |mark| {
                mark.bg(theme.accent).child(
                    svg()
                        .path(icons::CHECK)
                        .size(px(10.))
                        .text_color(theme.on_accent),
                )
            })
            .when(!on, |mark| mark.border_1().border_color(theme.line_strong));
        let row = self.cleanup_move_row(item, !on).child(mark);
        let label = format!("Tick {}", item.candidate.title);
        self.cleanup_control(row, label.into(), cx, move |shell, _, cx| {
            if let Some(Panel::Preview { skip, .. }) = &mut shell.cleanup.panel {
                if !skip.remove(&tab) {
                    skip.insert(tab);
                }
                cx.notify();
            }
        })
        .into_any_element()
    }

    fn cleanup_footer(&self) -> gpui::Div {
        div()
            .h(px(FOOTER - space::S1))
            .mt(px(space::S1))
            .flex_none()
            .flex()
            .items_center()
            .border_t_1()
            .border_color(self.theme.line)
            .caption()
            .text_color(self.theme.ink_2)
    }

    fn render_cleanup_choice(&self, any: bool, cx: &mut Context<Self>) -> AnyElement {
        self.cleanup_footer()
            .justify_end()
            .gap(px(space::S1))
            .child(
                self.cleanup_button("cleanup-cancel", "Cancel", cx, |shell, _, cx| {
                    shell.cleanup.panel = None;
                    shell.hold_rows();
                    cx.notify();
                })
                .px(px(space::S3)),
            )
            .when(any, |footer| {
                footer.child(
                    self.cleanup_button_styled(
                        "cleanup-apply",
                        "Clean up",
                        CleanupButtonStyle::Primary,
                        cx,
                        |shell, _, cx| shell.apply_cleanup(cx),
                    )
                    .px(px(space::S3)),
                )
            })
            .into_any_element()
    }

    /// The setting, offered where a run that surprised you ends.
    fn render_cleanup_ask_first(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let row = div()
            .id("cleanup-ask-first-next")
            .size_full()
            .px(px(space::S2))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(radius::MEDIUM))
            .hover(|row| row.text_color(theme.ink))
            .child("Ask first next time")
            .child(self.cleanup_switch(self.cleanup.prefs.show_first));
        let row = self.cleanup_control(row, "Ask first next time".into(), cx, |shell, _, cx| {
            shell.toggle_cleanup_ask_first(cx)
        });
        self.cleanup_footer().child(row).into_any_element()
    }
}
