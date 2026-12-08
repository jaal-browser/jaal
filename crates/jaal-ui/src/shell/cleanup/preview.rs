use super::*;

impl Shell {
    fn cleanup_actions_above_moves(&self) -> bool {
        // A full move list and receipt can push its actions below the sidebar viewport.
        self.info.is_some_and(|window| window.client_height < 660)
    }

    pub(in crate::shell) fn render_cleanup_panel(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if matches!(self.cleanup.panel, Some(Panel::Menu | Panel::Schedule)) {
            return Some(self.render_cleanup_menu(cx));
        }
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(ui::GAP * 2.))
            .text_size(px(ui::BODY));
        if let Some(status) = &self.cleanup.status {
            body = body.child(
                div()
                    .text_size(px(ui::TITLE))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(status.clone()),
            );
        }
        if let Some(panel) = &self.cleanup.panel {
            body = match panel {
                Panel::Menu | Panel::Schedule => unreachable!(),
                Panel::Rules => self.render_cleanup_rule_list(body, cx),
                Panel::Edit(input, target) => {
                    self.render_cleanup_rule_edit(body, input, target, cx)
                }
                Panel::Confirm(rule) => self.render_cleanup_rule_confirm(body, rule, cx),
                Panel::Loading => body.child("Finding tabs to move..."),
                Panel::Preview { moves, .. } => self.render_cleanup_preview_body(body, moves, cx),
                Panel::Details if !self.cleanup_actions_above_moves() => {
                    self.render_cleanup_details(body, cx)
                }
                Panel::Details => body,
            };
        }
        if self.cleanup.hint {
            body = body.child(div().text_size(px(ui::CAPTION)).text_color(self.theme.ink_2)
                .child("Review the moves or use Undo to put tabs back. Add a rule to tell jaal what goes where."));
        }
        body = self.render_cleanup_receipt(body, cx);
        if self.cleanup_actions_above_moves() && matches!(self.cleanup.panel, Some(Panel::Details))
        {
            body = self.render_cleanup_details(body, cx);
        }
        body = self.render_cleanup_learning(body, cx);
        (self.cleanup.panel.is_some()
            || self.cleanup.status.is_some()
            || self.cleanup.undo.is_some()
            || self.cleanup.learned.is_some())
        .then(|| {
            let narrow = self.sidebar_width() <= 200;
            body.flex_none()
                .mx(px(if narrow { ui::GAP } else { ui::GAP * 2. }))
                .mb(px(ui::GAP))
                .p(px(if narrow { ui::GAP * 2. } else { ui::PADDING }))
                .rounded(px(menu::RADIUS))
                .bg(self.theme.menu)
                .border_1()
                .border_color(self.theme.glass_edge)
                .text_color(self.theme.ink)
                .into_any_element()
        })
    }

    fn render_cleanup_details(&self, body: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        body.children(
            self.cleanup
                .undo
                .as_ref()
                .map(|undo| self.render_cleanup_moves(&undo.moves, cx)),
        )
    }

    fn render_cleanup_preview_body(
        &self,
        body: gpui::Div,
        moves: &[Move],
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let footer = div()
            .flex()
            .justify_end()
            .items_center()
            .gap(px(ui::GAP * 2.))
            .child(
                self.cleanup_button("cleanup-cancel", "Cancel", cx, |shell, _, cx| {
                    shell.cleanup.panel = None;
                    shell.cleanup.hint = false;
                    cx.notify();
                }),
            )
            .when(!moves.is_empty(), |footer| {
                footer.child(self.cleanup_button_styled(
                    "cleanup-apply",
                    "Apply moves",
                    CleanupButtonStyle::Primary,
                    cx,
                    |shell, _, cx| shell.apply_cleanup(cx),
                ))
            });
        let moves = self.render_cleanup_moves(moves, cx);
        if self.cleanup_actions_above_moves() {
            body.child(footer).child(moves)
        } else {
            body.child(moves).child(footer)
        }
    }

    fn render_cleanup_receipt(&self, mut body: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        let receipt = self.cleanup.undo.is_some()
            && matches!(
                self.cleanup.panel,
                None | Some(Panel::Details | Panel::Loading)
            );
        if receipt || self.cleanup.hint {
            let mut footer =
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(if self.sidebar_width() <= 200 {
                        ui::GAP / 2.
                    } else {
                        ui::GAP
                    }));
            if receipt {
                footer = footer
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
                    .when(
                        !matches!(self.cleanup.panel, Some(Panel::Loading)),
                        |footer| {
                            footer.child(
                                self.cleanup_button_styled(
                                    "cleanup-details",
                                    if matches!(self.cleanup.panel, Some(Panel::Details)) {
                                        "Hide moves"
                                    } else {
                                        "See what moved"
                                    },
                                    CleanupButtonStyle::Secondary,
                                    cx,
                                    |shell, _, cx| {
                                        shell.cleanup.panel = if matches!(
                                            shell.cleanup.panel,
                                            Some(Panel::Details)
                                        ) {
                                            None
                                        } else {
                                            if let Some(undo) = &shell.cleanup.undo {
                                                log(&format!(
                                                    "ui: cleanup details {} moves with reasons",
                                                    undo.moves.len()
                                                ));
                                            }
                                            shell
                                                .cleanup
                                                .preview_scroll
                                                .set_offset(point(px(0.), px(0.)));
                                            Some(Panel::Details)
                                        };
                                        cx.notify();
                                    },
                                )
                                .flex_none(),
                            )
                        },
                    );
            }
            if self.cleanup.hint {
                footer = footer.child(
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
                );
            }
            body = body.child(footer);
        }
        body
    }

    fn render_cleanup_learning(&self, mut body: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        if let Some((_, examples)) = &self.cleanup.learned {
            body = body
                .child("Remember this?")
                .children(examples.iter().cloned())
                .child(
                    self.cleanup_button("cleanup-learn", "Review rule", cx, |shell, _, cx| {
                        if let Some((rule, _)) = shell.cleanup.learned.take() {
                            shell.cleanup.panel = Some(Panel::Confirm(rule));
                            cx.notify();
                        }
                    }),
                )
                .child(self.cleanup_button(
                    "cleanup-learn-dismiss",
                    "Not now",
                    cx,
                    |shell, _, cx| {
                        shell.cleanup.learned = None;
                        cx.notify();
                    },
                ));
        }
        body
    }
    fn cleanup_group_heading(&self, name: String, count: String) -> gpui::Div {
        let narrow = self.sidebar_width() <= 200;
        div().flex_none().flex().flex_col().child(
            div()
                .h(px(20.))
                .flex()
                .items_center()
                .gap(px(ui::GAP))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .when(narrow, |title| title.text_size(px(ui::CAPTION)))
                        .child(name),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(ui::CAPTION))
                        .text_color(self.theme.ink_2)
                        .child(count),
                ),
        )
    }

    fn cleanup_move_row(&self, item: &Move) -> gpui::Div {
        div()
            .h(px(ui::ROW_HEIGHT))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(ui::GAP * 2.))
            .child(self.page_favicon(
                "cleanup",
                &item.candidate.url,
                self.row_for(item.candidate.tab),
            ))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(item.candidate.title.clone()),
            )
    }

    fn render_cleanup_moves(&self, moves: &[Move], cx: &mut Context<Self>) -> impl IntoElement {
        let mut groups: Vec<(Id, Option<Folder>, Vec<&Move>)> = Vec::new();
        for item in moves {
            if let Some((_, _, entries)) = groups
                .iter_mut()
                .find(|(space, folder, _)| *space == item.destination && *folder == item.folder)
            {
                entries.push(item);
            } else {
                groups.push((item.destination, item.folder.clone(), vec![item]));
            }
        }
        let scroll = &self.cleanup.preview_scroll;
        let fold = ui::PREVIEW_HEIGHT - f32::from(scroll.offset().y);
        let mut y = 0.;
        let mut below = 0;
        let mut rows = div()
            .id("cleanup-moves")
            .max_h(px(ui::PREVIEW_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(scroll)
            .flex()
            .flex_col()
            .gap(px(ui::GAP * 2.))
            .on_scroll_wheel(cx.listener(|_, _: &gpui::ScrollWheelEvent, _, cx| cx.notify()));
        for (destination, folder, entries) in groups {
            let Some(space) = self.layout.space(destination) else {
                continue;
            };
            let folder = match folder {
                Some(Folder::New(name)) => Some(name),
                Some(Folder::Existing(id)) => crate::sidebar::folders(&space.pinned)
                    .into_iter()
                    .find(|(_, folder, _)| *folder == id)
                    .map(|(_, _, name)| name),
                None => None,
            };
            let name = folder.map_or_else(
                || space.name.clone(),
                |folder| format!("{} / {folder}", space.name),
            );
            let count = entries.len();
            let count = format!("{count} {}", if count == 1 { "tab" } else { "tabs" });
            let mut group = self.cleanup_group_heading(name, count);
            y += 20.;
            let mut reasons = std::collections::HashSet::new();
            for item in &entries {
                if reasons.insert(item.reason.as_str()) {
                    group = group.child(
                        div()
                            .h(px(16.))
                            .truncate()
                            .text_size(px(ui::CAPTION))
                            .text_color(self.theme.ink_2)
                            .child(item.reason.clone()),
                    );
                    y += 16.;
                }
            }
            for item in entries {
                y += ui::ROW_HEIGHT;
                below += usize::from(y > fold);
                group = group.child(self.cleanup_move_row(item));
            }
            y += ui::GAP * 2.;
            rows = rows.child(group);
        }
        div()
            .flex()
            .flex_col()
            .gap(px(ui::GAP))
            .child(rows)
            .when(moves.is_empty(), |list| list.child("No tabs to move."))
            .when(below > 0, |list| {
                list.child(
                    div()
                        .text_size(px(ui::CAPTION))
                        .text_color(self.theme.ink_2)
                        .child(format!("and {below} more")),
                )
            })
    }
}
