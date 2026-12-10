use super::*;
use crate::theme::space;

/// A row in the list of what moved: a 14 px favicon and the title.
const MOVE_ROW: f32 = 24.;
const MOVE_HEADING: f32 = 24.;
/// Why the tabs under a heading moved, one line per distinct reason.
const MOVE_REASON: f32 = 16.;

impl Shell {
    pub(in crate::shell) fn cleanup_result_docked(&self) -> bool {
        match self.cleanup.panel {
            Some(Panel::Preview { .. } | Panel::Details) => true,
            None | Some(Panel::Loading(_)) => self.cleanup.undo.is_some() || self.cleanup.hint,
            _ => false,
        }
    }

    /// The card's line: the run's own words, else what the last run moved.
    fn cleanup_status(&self) -> Option<Status> {
        self.cleanup.status.clone().or_else(|| {
            self.cleanup.undo.as_ref().map(|undo| {
                let (title, detail) = apply::summary(&self.layout, undo.source, &undo.moves);
                Status {
                    title,
                    detail,
                    done: true,
                }
            })
        })
    }

    pub(in crate::shell) fn render_cleanup_panel(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if matches!(self.cleanup.panel, Some(Panel::Menu | Panel::Schedule)) {
            return Some(self.render_cleanup_menu(cx));
        }
        let status = self.cleanup_status();
        if self.cleanup.panel.is_none() && status.is_none() && self.cleanup.learned.is_none() {
            return None;
        }
        let body = div().flex().flex_col().gap(px(space::S2)).body();
        let mut body = match &self.cleanup.panel {
            Some(Panel::Rules) => self.render_cleanup_rule_list(body, cx),
            Some(Panel::Edit(input, target, picked)) => {
                self.render_cleanup_rule_edit(body, input, *target, *picked, cx)
            }
            Some(Panel::Confirm(rule, index)) => {
                self.render_cleanup_rule_confirm(body, rule, *index, cx)
            }
            // Rule moves already made stay undoable while the model works.
            Some(Panel::Loading(working)) => {
                let body = body.child(self.render_cleanup_working(*working));
                self.render_cleanup_receipt(body, cx)
            }
            Some(Panel::Preview { source, moves }) => body
                .child(
                    self.cleanup_head(
                        self.cleanup_tile().bg(self.theme.fill).child(
                            svg()
                                .path(icons::BROOM)
                                .size(px(18.))
                                .text_color(self.theme.ink_2),
                        ),
                        "Check these moves".into(),
                        Some(apply::summary(&self.layout, *source, moves).0),
                    ),
                )
                .child(self.render_cleanup_moves(*source, moves, cx))
                .child(self.render_cleanup_preview_actions(!moves.is_empty(), cx)),
            Some(Panel::Details) => {
                let body =
                    body.children(status.map(|status| self.render_cleanup_status(&status, cx)));
                let body = body.children(
                    self.cleanup
                        .undo
                        .as_ref()
                        .map(|undo| self.render_cleanup_moves(undo.source, &undo.moves, cx)),
                );
                self.render_cleanup_receipt(body, cx)
            }
            Some(Panel::Menu | Panel::Schedule) | None => {
                let body =
                    body.children(status.map(|status| self.render_cleanup_status(&status, cx)));
                let body = self.render_cleanup_learning(body, cx);
                self.render_cleanup_receipt(body, cx)
            }
        };
        if self.cleanup.hint {
            body = body.child(
                div()
                    .flex_none()
                    .caption()
                    .text_color(self.theme.ink_2)
                    .child("Use Undo to put tabs back. Add a rule to tell jaal what goes where."),
            );
        }
        let narrow = self.sidebar_width() <= 200;
        let docked = self.cleanup_result_docked();
        Some(
            body.when(docked, |panel| panel.min_h_0().max_h(gpui::relative(1.)))
                .when(!docked, |panel| panel.flex_none())
                .mx(px(if narrow { ui::GAP } else { ui::GAP * 2. }))
                .mb(px(ui::GAP))
                .p(px(if narrow { ui::GAP * 2. } else { ui::PADDING }))
                .rounded(px(crate::theme::radius::LARGE))
                .bg(self.theme.menu)
                .border_1()
                .border_color(self.theme.glass_edge)
                .shadow(self.theme.pop_shadow.clone())
                .text_color(self.theme.ink)
                .into_any_element(),
        )
    }

    /// The status line inside a rule panel: why the last step stopped.
    pub(super) fn cleanup_panel_note(&self) -> Option<gpui::Div> {
        self.cleanup.status.as_ref().map(|status| {
            div()
                .caption()
                .text_color(self.theme.danger)
                .child(status.title.clone())
        })
    }

    fn render_cleanup_preview_actions(&self, can_apply: bool, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_none()
            .justify_end()
            .items_center()
            .gap(px(ui::GAP * 1.5))
            .child(
                self.cleanup_button("cleanup-cancel", "Cancel", cx, |shell, _, cx| {
                    shell.cleanup.panel = None;
                    shell.cleanup.hint = false;
                    cx.notify();
                }),
            )
            .when(can_apply, |footer| {
                footer.child(self.cleanup_button_styled(
                    "cleanup-apply",
                    "Apply moves",
                    CleanupButtonStyle::Primary,
                    cx,
                    |shell, _, cx| shell.apply_cleanup(cx),
                ))
            })
    }

    fn render_cleanup_receipt(&self, body: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        let receipt = self.cleanup.undo.is_some();
        if !receipt && !self.cleanup.hint {
            return body;
        }
        let details = matches!(self.cleanup.panel, Some(Panel::Details));
        // Opening the list while the model works would end the run.
        let working = matches!(self.cleanup.panel, Some(Panel::Loading(_)));
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap(px(ui::GAP * 1.5))
            .when(receipt, |footer| {
                footer
                    .when(!working, |footer| {
                        footer.child(
                            self.cleanup_button(
                                "cleanup-details",
                                if details {
                                    "Hide moves"
                                } else {
                                    "See what moved"
                                },
                                cx,
                                |shell, _, cx| shell.toggle_cleanup_details(cx),
                            )
                            .flex_none(),
                        )
                    })
                    .child(
                        self.cleanup_button_styled(
                            "cleanup-undo",
                            "Undo",
                            CleanupButtonStyle::Secondary,
                            cx,
                            |shell, _, cx| shell.undo_cleanup(cx),
                        )
                        .flex_none(),
                    )
            })
            .when(self.cleanup.hint, |footer| {
                footer.child(
                    self.cleanup_button_styled(
                        "cleanup-hint-dismiss",
                        "Got it",
                        CleanupButtonStyle::Primary,
                        cx,
                        |shell, _, cx| {
                            shell.cleanup.hint = false;
                            cx.notify();
                        },
                    )
                    .flex_none(),
                )
            });
        body.child(footer)
    }

    fn toggle_cleanup_details(&mut self, cx: &mut Context<Self>) {
        self.cleanup.panel = if matches!(self.cleanup.panel, Some(Panel::Details)) {
            None
        } else {
            if let Some(undo) = &self.cleanup.undo {
                log(&format!(
                    "ui: cleanup details {} moves with reasons",
                    undo.moves.len()
                ));
            }
            self.cleanup
                .preview_scroll
                .set_offset(point(px(0.), px(0.)));
            Some(Panel::Details)
        };
        cx.notify();
    }

    fn render_cleanup_learning(&self, mut body: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        let Some((rule, examples)) = &self.cleanup.learned else {
            return body;
        };
        body = body.child(
            self.cleanup_head(
                self.cleanup_tile().bg(self.theme.fill).child(
                    svg()
                        .path(icons::BROOM)
                        .size(px(18.))
                        .text_color(self.theme.ink_2),
                ),
                "Remember this?".into(),
                Some(rule.words.clone()),
            ),
        );
        for example in examples {
            body = body.child(
                div()
                    .caption()
                    .text_color(self.theme.ink_2)
                    .truncate()
                    .child(example.clone()),
            );
        }
        body.child(
            div()
                .flex()
                .justify_end()
                .gap(px(ui::GAP * 1.5))
                .child(self.cleanup_button(
                    "cleanup-learn-dismiss",
                    "Not now",
                    cx,
                    |shell, _, cx| {
                        shell.cleanup.learned = None;
                        cx.notify();
                    },
                ))
                .child(self.cleanup_button_styled(
                    "cleanup-learn",
                    "Review rule",
                    CleanupButtonStyle::Secondary,
                    cx,
                    |shell, _, cx| {
                        if let Some((rule, _)) = shell.cleanup.learned.take() {
                            shell.cleanup.panel = Some(Panel::Confirm(rule, None));
                            cx.notify();
                        }
                    },
                )),
        )
    }

    fn cleanup_group_heading(&self, icon: &'static str, name: String, count: usize) -> gpui::Div {
        div()
            .h(px(MOVE_HEADING))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S2))
            .caption()
            .child(
                svg()
                    .path(icon)
                    .size(px(14.))
                    .flex_none()
                    .text_color(self.theme.ink_3),
            )
            .child(div().min_w_0().flex_1().truncate().strong().child(name))
            .child(
                div()
                    .flex_none()
                    .text_color(self.theme.ink_3)
                    .child(format!(
                        "{count} {}",
                        if count == 1 { "tab" } else { "tabs" }
                    )),
            )
    }

    fn cleanup_move_row(&self, item: &Move) -> gpui::Div {
        div()
            .h(px(MOVE_ROW))
            .pl(px(22.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S2))
            .caption()
            .text_color(self.theme.ink_2)
            .child(self.page_favicon(
                "cleanup",
                &item.candidate.url,
                self.row_for(item.candidate.tab),
                14.,
            ))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(item.candidate.title.clone()),
            )
    }

    fn cleanup_scroll_area(&self, rows: Stateful<gpui::Div>, more_below: bool) -> gpui::Div {
        let fill = gpui::Hsla::from(self.theme.menu);
        div()
            .relative()
            .min_h_0()
            .flex()
            .flex_col()
            .child(rows)
            .when(more_below, |list| {
                list.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(ui::LIST_FADE_HEIGHT))
                        .bg(gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(fill.opacity(0.), 0.),
                            gpui::linear_color_stop(fill, 1.),
                        )),
                )
            })
    }

    /// A group's icon and name: a folder, the Archive, or another space.
    fn cleanup_group_name(
        &self,
        source: Id,
        destination: Id,
        folder: Option<&Folder>,
        archive: bool,
    ) -> Option<(&'static str, String)> {
        let space = self.layout.space(destination)?;
        let folder = match folder {
            Some(Folder::New(name)) => Some(name.clone()),
            Some(Folder::Existing(id)) => crate::sidebar::folders(&space.pinned)
                .into_iter()
                .find(|(_, folder, _)| folder == id)
                .map(|(_, _, name)| name),
            None => None,
        };
        Some(match (archive, folder) {
            (true, _) => (icons::ARCHIVE, "Archive".to_owned()),
            (false, Some(folder)) if destination == source => (icons::FOLDER, folder),
            (false, Some(folder)) => (icons::FOLDER, format!("{} / {folder}", space.name)),
            (false, None) => (icons::SPACES, space.name.clone()),
        })
    }

    fn render_cleanup_moves(
        &self,
        source: Id,
        moves: &[Move],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut groups: Vec<(Id, Option<&Folder>, bool, Vec<&Move>)> = Vec::new();
        for item in moves {
            let key = (item.destination, item.folder.as_ref(), item.archive);
            match groups
                .iter_mut()
                .find(|(space, folder, archive, _)| (*space, *folder, *archive) == key)
            {
                Some((.., entries)) => entries.push(item),
                None => groups.push((key.0, key.1, key.2, vec![item])),
            }
        }
        let scroll = &self.cleanup.preview_scroll;
        let measured_height = f32::from(scroll.bounds().size.height);
        let viewport_height = if measured_height > 0. {
            measured_height
        } else {
            ui::PREVIEW_HEIGHT
        };
        let fold = viewport_height - f32::from(scroll.offset().y);
        let mut y = 0.;
        let mut below = 0;
        let mut rows = div()
            .id("cleanup-moves")
            .max_h(px(ui::PREVIEW_HEIGHT))
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(scroll)
            .flex()
            .flex_col()
            .on_scroll_wheel(cx.listener(|_, _: &gpui::ScrollWheelEvent, _, cx| cx.notify()));
        for (destination, folder, archive, entries) in groups {
            let Some((icon, name)) = self.cleanup_group_name(source, destination, folder, archive)
            else {
                continue;
            };
            rows = rows.child(self.cleanup_group_heading(icon, name, entries.len()));
            y += MOVE_HEADING;
            let mut reasons: Vec<&str> = Vec::new();
            for item in &entries {
                if !reasons.contains(&item.reason.as_str()) {
                    reasons.push(&item.reason);
                }
            }
            for reason in reasons {
                rows = rows.child(
                    div()
                        .h(px(MOVE_REASON))
                        .flex_none()
                        .pl(px(22.))
                        .caption()
                        .text_color(self.theme.ink_3)
                        .truncate()
                        .child(reason.to_owned()),
                );
                y += MOVE_REASON;
            }
            for item in entries {
                y += MOVE_ROW;
                below += usize::from(y > fold);
                rows = rows.child(self.cleanup_move_row(item));
            }
        }
        div()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(ui::GAP))
            .child(self.cleanup_scroll_area(rows, below > 0))
            .when(below > 0, |list| {
                list.child(
                    div()
                        .caption()
                        .text_color(self.theme.ink_3)
                        .child(format!("and {below} more")),
                )
            })
    }
}
