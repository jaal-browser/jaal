//! The Later button at the end of a row, and the snoozes it offers.

use gpui::{
    AnyElement, Context, Corner, ParentElement, Styled, anchored, deferred, div, prelude::*, px,
    relative,
};

use super::{LaterFor, LibraryView};
use crate::icons;
use crate::library::{self, SnoozeChoice};
use crate::theme::space;
use crate::ui::{self, IconButton, MenuItem};

impl LibraryView {
    /// The Later button; under it, while open, the snoozes to pick from.
    /// Opening it selects the row, so its actions stay in view while the
    /// pointer moves into the menu.
    /// `key` tells this row's button from the others'.
    pub(super) fn later_button(
        &self,
        target: LaterFor,
        key: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = match target {
            LaterFor::Task(_) => ("task-later", key),
            LaterFor::Page(_) => ("history-later", key),
        };
        let menu =
            (self.later_for.as_ref() == Some(&target)).then(|| self.later_menu(target.clone(), cx));
        div()
            .relative()
            .child(
                IconButton::new(id, icons::CLOCK, "Later", &self.data.theme).on_click(cx.listener(
                    move |this, _, _, cx| {
                        match &target {
                            LaterFor::Task(id) => this.selected = Some(*id),
                            LaterFor::Page(url) => this.picked_page = Some(url.clone()),
                        }
                        this.later_for = Some(target.clone());
                        cx.notify();
                    },
                )),
            )
            .children(menu)
            .into_any_element()
    }

    fn later_menu(&self, target: LaterFor, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let choices = library::snooze_choices(library::now(), library::local_offset());
        let items =
            choices
                .into_iter()
                .enumerate()
                .map(|(index, SnoozeChoice { label, wake, when })| {
                    let name = label.clone();
                    let target = target.clone();
                    MenuItem::new(("snooze-choice", index), label, theme)
                        .hint(when)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.later_for = None;
                            this.snooze(target.clone(), wake, name.clone(), cx);
                            cx.notify();
                        }))
                });
        // Deferred, so the menu draws over the rows below and outside the
        // list's clip; anchored at the button's bottom right, it flips up
        // near the window's foot.
        div()
            .absolute()
            .top(relative(1.))
            .right_0()
            .child(deferred(
                anchored()
                    .anchor(Corner::TopRight)
                    .snap_to_window_with_margin(px(space::S2))
                    .child(
                        ui::menu(theme)
                            .id("library-later-menu")
                            .mt(px(space::S1))
                            .w(px(crate::menu::WIDTH))
                            .occlude()
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                this.later_for = None;
                                cx.notify();
                            }))
                            .children(items),
                    ),
            ))
            .into_any_element()
    }

    fn snooze(&mut self, target: LaterFor, wake: i64, label: String, cx: &mut Context<Self>) {
        match target {
            LaterFor::Task(id) => {
                self.call(cx, move |shell, cx| shell.snooze_task(id, wake, &label, cx));
            }
            LaterFor::Page(url) => {
                let Some(visit) = self
                    .data
                    .history
                    .iter()
                    .find(|visit| visit.url == url)
                    .cloned()
                else {
                    return;
                };
                self.call(cx, move |shell, cx| {
                    shell.snooze_page(&visit.url, &visit.title, wake, &label, cx);
                });
            }
        }
    }
}
