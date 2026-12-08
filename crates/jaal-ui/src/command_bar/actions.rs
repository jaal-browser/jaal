use super::*;

impl CommandBar {
    /// A new size or place after the window or the sidebar changed.
    pub(crate) fn set_fit(&mut self, fit: Fit, cx: &mut Context<Self>) {
        if fit == self.fit {
            return;
        }
        self.fit = fit;
        if !self.engine.is_mock()
            && let Some(view) = self.view
        {
            let _ = self.engine.update_view(
                self.engine_window,
                view,
                view_options(self.list_height(), fit),
            );
        }
        cx.notify();
    }

    pub(super) fn accept_cleanup_rule(&mut self, cx: &mut Context<Self>) -> bool {
        if self.context.ai_available
            && self.commands_mode
            && let Some(words) = self.typed.trim().strip_prefix("rule ")
        {
            let words = words.to_owned();
            self.close(true, cx);
            let _ = self
                .shell
                .update(cx, |shell, cx| shell.review_cleanup_rule(&words, None, cx));
            return true;
        }
        false
    }
    pub(crate) fn buffered_input(
        &mut self,
        text: &str,
        key: jaal_engine::Key,
        cx: &mut Context<Self>,
    ) -> bool {
        match key.code {
            13 => {
                let disposition = if key.ctrl {
                    Disposition::Ask
                } else if key.shift {
                    Disposition::Background
                } else if key.alt {
                    Disposition::NewTab
                } else {
                    Disposition::Current
                };
                self.accept(disposition, cx);
                true
            }
            27 => {
                self.cancel(cx);
                true
            }
            8 => {
                use unicode_segmentation::UnicodeSegmentation;
                let mut typed = self.typed.clone();
                if let Some((at, _)) = typed.grapheme_indices(true).next_back() {
                    typed.truncate(at);
                }
                self.input
                    .update(cx, |input, cx| input.set_text(typed.clone(), cx));
                self.on_typed(&typed, true, cx);
                false
            }
            _ if !text.is_empty() => {
                let typed = format!("{}{text}", self.typed);
                self.input
                    .update(cx, |input, cx| input.set_text(typed.clone(), cx));
                self.on_typed(&typed, false, cx);
                false
            }
            _ => false,
        }
    }

    pub(super) fn close(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
        self.suggest_task = None;
        let _ = self.engine.stop_suggesting(self.engine_window);
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.close_command_bar(refocus_page, cx));
    }

    /// Ctrl+T, Ctrl+L or Ctrl+S while the bar is open: the shell does what
    /// it does from the page, once this window's update is over.
    pub(super) fn hand_to_shell(
        &mut self,
        shortcut: crate::shell::Shortcut,
        cx: &mut Context<Self>,
    ) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            let _ = shell.update(cx, |shell, cx| shell.run_shortcut_later(shortcut, cx));
        });
    }
}

impl CommandBar {
    /// Esc leaves the model list or an `@` before it closes the bar.
    pub(super) fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.choosing_model {
            return self.choose_model(cx);
        }
        if self.needs_provider {
            self.needs_provider = false;
            return self.show_results(cx);
        }
        if self.mention.is_some() {
            let text = composer::without_mention(&self.typed);
            self.input
                .update(cx, |input, cx| input.set_text(text.clone(), cx));
            return self.on_typed(&text, true, cx);
        }
        self.close(true, cx);
    }

    pub(super) fn select(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.results.picks().is_empty() {
            return;
        }
        self.selected = Some(match self.selected {
            Some(index) => self.results.step(index, down),
            None => 0,
        });
        self.manual_selection = true;
        self.draft_route = match self.selected.and_then(|index| self.results.kind_at(index)) {
            Some("Ask") => Some("Ask"),
            Some("Search") => Some("Search"),
            _ => None,
        };
        self.reveal_selected();
        cx.notify();
    }

    pub(super) fn move_along_tiles(&mut self, right: bool, cx: &mut Context<Self>) {
        let tiles = self.results.tile_range();
        if let Some(index) = self.selected.filter(|index| tiles.contains(index)) {
            self.selected = Some(if right {
                (index + 1).min(tiles.end - 1)
            } else {
                index.saturating_sub(1).max(tiles.start)
            });
            cx.notify();
        }
    }

    pub(super) fn search_library(&mut self, cx: &mut Context<Self>) {
        let query = self.typed.trim().to_owned();
        let pick = self
            .results
            .blocks
            .iter()
            .find_map(|block| match block {
                // The Library search row for these words, not another
                // Library-block row such as Make default or Open the Library.
                Block::Library(row)
                    if !query.is_empty()
                        && matches!(&row.pick, Pick::OpenLibrary(_, words) if *words == query) =>
                {
                    Some(row.pick.clone())
                }
                _ => None,
            })
            .unwrap_or(Pick::OpenLibrary(
                crate::library_view::Section::History,
                query,
            ));
        self.finish(pick, cx);
    }
}
