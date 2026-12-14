//! Chromium's suggestions and the Library's, folded into the bar's list.

use super::*;

impl CommandBar {
    pub fn set_suggestions(&mut self, suggestions: Suggestions, cx: &mut Context<Self>) {
        if self.asking || self.filtering_tabs() || suggestions.text != self.typed {
            return;
        }
        if suggestions.done {
            let kinds: Vec<String> = suggestions
                .matches
                .iter()
                .map(|found| format!("{} {}", found.kind, found.url))
                .collect();
            log(&format!(
                "ui: suggestions for \"{}\": {}",
                suggestions.text,
                kinds.join(", ")
            ));
        }
        self.suggestions = suggestions;
        if self.commands_mode || self.original_address_selected {
            return;
        }
        let chrome = bar_model::for_typed(
            &self.typed,
            &self.context.tabs,
            &self.suggestions,
            false,
            matches!(self.context.mode, BarMode::ThisTab | BarMode::Navigate),
        );
        let inline = bar_model::inline_completion(&self.typed, &self.suggestions);
        // Chrome can finish resolving a provisional fallback while Enter is
        // still on the default. Once the user moves, or has had time to read
        // the first row, only append new rows under it. An answer card goes
        // on top however late it comes: it is what a typed sum asked for,
        // and a slow Chrome must not turn it into a plain row.
        let answer = matches!(chrome.blocks.first(), Some(Block::Answer(_)));
        if self.can_promote_chrome
            && !self.manual_selection
            && self.draft_route.is_none()
            && (answer || self.top_is_fresh())
        {
            let promote = match chrome.blocks.first() {
                Some(Block::Answer(_)) => true,
                Some(Block::TopHit(row)) if row.kind != "Search" => {
                    self.suggestions.done || !inline.is_empty()
                }
                _ => false,
            };
            if promote {
                let block = chrome.blocks[0].clone();
                if let Block::TopHit(_) = &block
                    && !self.prevent_inline
                    && !inline.is_empty()
                {
                    self.show_completion(inline, cx);
                }
                if self.results.blocks.is_empty() {
                    self.results.blocks.push(block);
                } else {
                    self.results.blocks[0] = block;
                }
                self.top_since = std::time::Instant::now();
            }
        }
        if self.suggestions.done {
            self.results.append_suggestions(chrome);
        }
        self.resize(cx);
        if self.suggestions.done
            && let Some(Block::Answer(row)) = self.results.blocks.first()
        {
            log(&format!(
                "ui: bar answer card {} = {}",
                row.detail, row.title
            ));
        }
        if self.suggestions.done
            && let Some(top) = self.results.top_hit()
        {
            log(&format!(
                "ui: bar top hit {} \"{}\" ({:?}), completion \"{}\"",
                top.kind, top.title, top.pick, self.completion
            ));
        }
    }

    pub(super) fn show_results(&mut self, cx: &mut Context<Self>) {
        let old_top = self.results.picks().first().map(|pick| (*pick).clone());
        let was_selected = self
            .selected
            .filter(|index| *index > 0)
            .and_then(|index| self.results.picks().get(index).map(|pick| (*pick).clone()));
        self.results = self.list();
        let picks = self.results.picks();
        if picks.first().copied() != old_top.as_ref() {
            self.top_since = std::time::Instant::now();
        }
        // A row below the top hit stays selected as Chrome's answers reorder
        // the list, so Enter opens what the user moved to.
        let draft = self.draft_route.and_then(|route| {
            (0..picks.len()).find(|index| self.results.kind_at(*index) == Some(route))
        });
        self.selected = draft.or(match was_selected {
            Some(pick) => Some(picks.iter().position(|p| **p == pick).unwrap_or(0)),
            None => self
                .selected
                .filter(|_| !picks.is_empty())
                .map(|index| index.min(picks.len() - 1)),
        });
        if self.commands_mode {
            let titles: Vec<String> = self
                .results
                .blocks
                .iter()
                .filter_map(|block| match block {
                    Block::Row(row) => Some(row.title.clone()),
                    _ => None,
                })
                .collect();
            let titles = titles.join(", ");
            if titles != self.logged_commands {
                log(&format!("ui: bar commands: {titles}"));
                self.logged_commands = titles;
            }
        }
        self.reveal_selected();
        self.resize(cx);
    }
}

impl Results {
    pub(super) fn append_suggestions(&mut self, extra: Results) {
        let library = match self.blocks.last() {
            Some(Block::Library(_)) => self.blocks.pop(),
            _ => None,
        };
        let shown: Vec<String> = self
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::TopHit(row) | Block::Row(row) => match &row.lead {
                    bar_model::Lead::Page { url, .. } => Some(url.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        for block in extra.blocks {
            if let Block::Row(row) | Block::TopHit(row) = &block {
                // Chrome returns a provider URL for the local query, so
                // comparing the actions alone would list the search twice.
                if row.kind == "Search" && self.picks().iter().any(|pick| {
                    matches!(pick, Pick::Search(query) if query.eq_ignore_ascii_case(&row.title))
                }) {
                    continue;
                }
                if let bar_model::Lead::Page { url, .. } = &row.lead
                    && shown.iter().any(|old| bar_model::same_page(old, url))
                {
                    continue;
                }
            }
            let block = match block {
                Block::TopHit(row) => Block::Row(row),
                other => other,
            };
            let unique = |pick: &Pick| !self.picks().into_iter().any(|old| old == pick);
            let append = match block {
                Block::Row(row) | Block::Answer(row) if unique(&row.pick) => Some(Block::Row(row)),
                Block::Chips(mut chips) => {
                    chips.retain(|chip| unique(&chip.pick));
                    (!chips.is_empty()).then_some(Block::Chips(chips))
                }
                _ => None,
            };
            if let Some(block) = append {
                self.blocks.push(block);
            }
        }
        self.blocks.extend(library);
    }
}
