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
            9 if !key.ctrl && !key.alt && !key.meta => {
                if key.shift {
                    self.accept_completion(cx);
                } else {
                    self.on_tab(cx);
                }
                false
            }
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
                if self.restored_selected(cx) {
                    typed.clear();
                } else if let Some((at, _)) = typed.grapheme_indices(true).next_back() {
                    typed.truncate(at);
                }
                self.input
                    .update(cx, |input, cx| input.set_text(typed.clone(), cx));
                self.on_typed(&typed, true, cx);
                false
            }
            _ if !text.is_empty() => {
                // Text brought back on reopening is selected: a key replaces it.
                let kept = if self.restored_selected(cx) {
                    ""
                } else {
                    self.typed.as_str()
                };
                let typed = format!("{kept}{text}");
                self.input
                    .update(cx, |input, cx| input.set_text(typed.clone(), cx));
                self.on_typed(&typed, false, cx);
                false
            }
            _ => false,
        }
    }

    /// Closes without a pick: Esc on an empty field, a click outside, or
    /// Ctrl+T again. What was typed waits for the next bar for a moment.
    pub(super) fn close(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
        self.suggest_task = None;
        let _ = self.engine.stop_suggesting(self.engine_window);
        let typed = (!self.asking && !self.commands_mode && !self.original_address_selected)
            .then(|| self.typed.trim().to_owned())
            .filter(|typed| !typed.is_empty());
        let mode = self.context.mode;
        let _ = self.shell.update(cx, |shell, cx| {
            shell.keep_composer_text(mode, typed);
            shell.close_command_bar(refocus_page, cx);
        });
    }

    /// The bar opened moments after one closed with words in it: they come
    /// back selected, so typing replaces them and Enter still goes.
    pub(super) fn restore(&mut self, text: String, cx: &mut Context<Self>) {
        let all = 0..text.len();
        self.input.update(cx, |input, cx| {
            input.set_text_selecting(text.clone(), all, cx)
        });
        log(&format!("ui: bar restored \"{text}\""));
        self.on_typed(&text, true, cx);
    }

    fn restored_selected(&self, cx: &App) -> bool {
        let input = self.input.read(cx);
        !self.typed.is_empty() && input.selected_range() == (0..self.typed.len())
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
    pub(super) fn escape_closes(&self) -> bool {
        self.typed.is_empty() || self.context.mode == BarMode::ThisTab
    }

    /// Esc clears the words first, then closes the bar.
    pub(super) fn cancel(&mut self, cx: &mut Context<Self>) {
        // Ctrl+L edits this tab's address; Esc leaves it as it was.
        if self.escape_closes() {
            return self.close(true, cx);
        }
        log("ui: bar cleared");
        self.input.update(cx, |input, cx| input.set_text("", cx));
        self.on_typed("", true, cx);
    }

    pub(super) fn select(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.results.picks().is_empty() {
            return;
        }
        let at = match self.selected {
            Some(index) => self.results.step(index, down),
            None => 0,
        };
        self.select_at(at, cx);
    }

    /// The pointer moved over a row: it becomes the one highlight. A list
    /// that moves under a still pointer selects nothing.
    pub(super) fn point_at(
        &mut self,
        at: usize,
        position: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        let moved = self
            .pointer
            .replace(position)
            .is_some_and(|old| old != position);
        if moved && self.selected != Some(at) {
            self.select_at(at, cx);
        }
    }

    fn select_at(&mut self, at: usize, cx: &mut Context<Self>) {
        self.selected = Some(at);
        self.manual_selection = true;
        self.draft_route = match self.selected.and_then(|index| self.results.kind_at(index)) {
            Some("Ask") => Some("Ask"),
            Some("Search") => Some("Search"),
            _ => None,
        };
        self.reveal_selected();
        cx.notify();
    }

    pub(super) fn search_library(&mut self, cx: &mut Context<Self>) {
        let query = self.typed.trim().to_owned();
        // The Library search row for these words names its section.
        let section = self
            .results
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Library(bar_model::Row {
                    pick: Pick::OpenLibrary(section, words),
                    ..
                }) if !query.is_empty() && *words == query => Some(*section),
                _ => None,
            })
            .unwrap_or(crate::library_view::Section::History);
        self.open_library(section, query, cx);
    }
}
