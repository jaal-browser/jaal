//! What Settings › Clean up shows and changes. The Clean up menu in Today
//! changes the same preferences through these.
use super::{rules::valid_folder, *};
use crate::settings_view::cleanup::{AUTO_CLEAN, CleanupRule, CleanupSnapshot};

/// A rule read from words: at once, or once the small model has read them.
pub(super) enum RuleRead {
    Now(Option<Rule>),
    Later(gpui::Task<Option<Rule>>),
}

impl Shell {
    pub(crate) fn cleanup_snapshot(&self) -> CleanupSnapshot {
        let auto = match self.cleanup.prefs.schedule {
            Schedule::Off => AUTO_CLEAN[0].0,
            Schedule::Threshold => AUTO_CLEAN[1].0,
            Schedule::Evening => AUTO_CLEAN[2].0,
        };
        let today: Vec<Candidate> = self
            .tabs()
            .iter()
            .filter(|row| matches!(self.places.get(&row.tab), Some(Place::Today(_))))
            .filter_map(|row| self.cleanup_candidate(row.tab))
            .collect();
        let rules = (self.cleanup.prefs.rules.iter().enumerate())
            // A space's "What goes here" line is edited in its space editor.
            .filter(|(_, rule)| !rule.instruction)
            .map(|(index, rule)| CleanupRule {
                index,
                words: rule.words.clone(),
                place: self.cleanup_place(rule.space, rule.folder),
                matches: today
                    .iter()
                    .filter(|tab| rule.matches(&tab.title, &tab.host))
                    .count(),
            })
            .collect();
        CleanupSnapshot {
            auto,
            show_first: self.cleanup.prefs.show_first,
            rules,
        }
    }

    fn cleanup_place(&self, space: Id, folder: Option<Id>) -> String {
        let Some(space) = self.layout.space(space) else {
            return "a space that is gone".into();
        };
        let folder = folder.and_then(|folder| {
            crate::sidebar::folders(&space.pinned)
                .into_iter()
                .find(|(_, id, _)| *id == folder)
                .map(|(_, _, title)| title)
        });
        match folder {
            Some(folder) => format!("{} › {folder}", space.name),
            None => space.name.clone(),
        }
    }

    /// `value` is an [`AUTO_CLEAN`] key.
    pub(crate) fn set_cleanup_schedule(&mut self, value: &str, cx: &mut Context<Self>) {
        self.cleanup.prefs.schedule = match value {
            "tabs" => Schedule::Threshold,
            "evening" => Schedule::Evening,
            _ => Schedule::Off,
        };
        self.cleanup.above_threshold.clear();
        self.cleanup.save();
        self.start_cleanup_clock(cx);
        self.refresh_settings(cx);
        cx.notify();
    }

    pub(crate) fn set_cleanup_show_first(&mut self, on: bool, cx: &mut Context<Self>) {
        self.cleanup.prefs.show_first = on;
        self.cleanup.save();
        log("ui: cleanup preview setting changed");
        self.refresh_settings(cx);
        cx.notify();
    }

    pub(crate) fn remove_cleanup_rule(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.cleanup.prefs.rules.len() {
            self.cleanup.prefs.rules.remove(index);
            self.cleanup.save();
            log("ui: cleanup rule removed");
        }
        self.refresh_settings(cx);
        cx.notify();
    }

    /// Saves the rule `words` describe, over the one at `index` when there
    /// is one. Empty words remove that rule.
    pub(crate) fn save_cleanup_rule(
        &mut self,
        index: Option<usize>,
        words: String,
        cx: &mut Context<Self>,
        done: impl FnOnce(bool, &mut Context<Self>) + 'static,
    ) {
        let words: String = words.trim().chars().take(500).collect();
        if words.is_empty() {
            if let Some(index) = index {
                self.remove_cleanup_rule(index, cx);
            }
            done(true, cx);
            return;
        }
        let original = index.and_then(|index| {
            self.cleanup
                .prefs
                .rules
                .get(index)
                .filter(|rule| !rule.instruction)
                .cloned()
        });
        if index.is_some() && original.is_none() {
            self.settings_status = Some("The rule changed. Open it again to edit it.".into());
            self.refresh_settings(cx);
            done(false, cx);
            return;
        }
        let (matcher, target) = match (&original, words.rsplit_once(' ')) {
            (Some(rule), Some((matcher, tail))) if tail.eq_ignore_ascii_case("here") => {
                (matcher, Some((rule.space, rule.folder)))
            }
            _ => (words.as_str(), None),
        };
        match self.read_cleanup_rule(matcher, target, cx) {
            RuleRead::Now(rule) => {
                let saved = self.store_cleanup_rule(index.zip(original), words, rule, cx);
                done(saved, cx);
            }
            RuleRead::Later(read) => {
                self.settings_status = Some("Reading the rule…".into());
                self.refresh_settings(cx);
                cx.spawn(async move |this, cx| {
                    let rule = read.await;
                    let _ = this.update(cx, |shell, cx| {
                        let saved = shell.store_cleanup_rule(index.zip(original), words, rule, cx);
                        done(saved, cx);
                    });
                })
                .detach();
            }
        }
    }

    fn store_cleanup_rule(
        &mut self,
        edit: Option<(usize, Rule)>,
        words: String,
        rule: Option<Rule>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.settings_status = None;
        let rule = rule.and_then(|mut rule| {
            rule.words = words;
            rule.instruction = false;
            if let Some((_, original)) = &edit
                && original.space == rule.space
                && rule.folder.is_none()
            {
                rule.folder = original.folder;
            }
            (cleanup_space(&self.layout, rule.space)
                && rule
                    .folder
                    .is_none_or(|folder| valid_folder(&self.layout, rule.space, folder)))
            .then_some(rule)
        });
        let rules = &mut self.cleanup.prefs.rules;
        match (rule, edit) {
            (Some(mut rule), Some((index, original))) if rules.get(index) == Some(&original) => {
                rule.ask_first = original.ask_first;
                rules[index] = rule;
            }
            (Some(_), Some(_)) => {
                self.settings_status = Some("The rule changed. Open it again to edit it.".into());
            }
            (Some(rule), None) => rules.push(rule),
            (None, _) => {
                self.settings_status =
                    Some("Name one of your spaces, as in \"Keep GitHub in Dev\".".into());
            }
        }
        let saved = self.settings_status.is_none();
        if saved {
            self.cleanup.save();
            log("ui: cleanup rule saved");
        }
        self.refresh_settings(cx);
        cx.notify();
        saved
    }

    /// The rule `words` describe. Words that name a space are read here;
    /// longer ones go to the small model when Clean up may use it.
    pub(super) fn read_cleanup_rule(
        &mut self,
        words: &str,
        target: Option<(Id, Option<Id>)>,
        cx: &mut Context<Self>,
    ) -> RuleRead {
        let parsed = if target.is_none() {
            Rule::parse(words, &self.layout)
        } else {
            Rule::parse_for(words, &self.layout, target)
        };
        let use_model =
            self.settings.ai.cleanup_on() && self.ai.available() && self.cleanup.path.is_some();
        let needs_model = parsed.as_ref().is_none_or(|rule| {
            rule.domain.is_none()
                && (rule.words.split_whitespace().count() > 5 || rule.words.contains(','))
        });
        if !use_model || !needs_model {
            return RuleRead::Now(parsed);
        }
        let words = words.to_owned();
        let reply = self.ai.send(self.cleanup_request(
            "rule",
            json!({"words": words, "spaces": self.cleanup_spaces(), "target": target}),
        ));
        RuleRead::Later(cx.spawn(async move |this, cx| {
            let response = reply.await.ok().and_then(Result::ok);
            let interpreted = this
                .update(cx, |shell, _| {
                    response
                        .filter(|_| shell.settings.ai.cleanup_on())
                        .and_then(|value| shell.interpret_cleanup_rule(value, words, target))
                })
                .ok()
                .flatten();
            interpreted.or(parsed)
        }))
    }
}
