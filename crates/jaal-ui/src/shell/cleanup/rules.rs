use super::*;

pub(super) fn valid_folder(layout: &Layout, space: Id, folder: Id) -> bool {
    layout.space(space).is_some_and(|space| {
        crate::sidebar::folders(&space.pinned)
            .iter()
            .any(|(_, id, _)| *id == folder)
    })
}

pub(super) fn match_rule<'a>(
    candidate: &Candidate,
    layout: &Layout,
    rules: &'a [Rule],
    domains_only: bool,
) -> Option<&'a Rule> {
    rules.iter().find(|rule| {
        cleanup_space(layout, rule.space)
            && rule
                .folder
                .is_none_or(|id| valid_folder(layout, rule.space, id))
            && if domains_only {
                rule.matches_domain(&candidate.host)
            } else {
                rule.matches(&candidate.title, &candidate.host)
            }
    })
}

pub(super) fn rule_move(candidate: &Candidate, source: Id, rule: &Rule) -> Option<Move> {
    (rule.space != source || rule.folder.is_some()).then(|| Move {
        candidate: candidate.clone(),
        destination: rule.space,
        reason: rule.words.clone(),
        ask_first: rule.ask_first,
        folder: rule.folder.map(Folder::Existing),
    })
}

pub(super) fn space_name_move(
    candidate: &Candidate,
    source: Id,
    layout: &Layout,
    rules: &[Rule],
) -> Option<Move> {
    fn words(text: &str) -> String {
        text.to_lowercase()
            .split(|ch: char| !ch.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }
    let text = format!(" {} {} ", words(&candidate.title), words(&candidate.host));
    let mut spaces = layout.spaces.iter().filter(|space| {
        let name = words(&space.name);
        cleanup_space(layout, space.id)
            && !name.is_empty()
            && text.contains(&format!(" {name} "))
            && !rules
                .iter()
                .any(|rule| rule.space == space.id && rule.instruction && rule.folder.is_none())
    });
    let space = spaces.next()?;
    if space.id == source || spaces.next().is_some() {
        return None;
    }
    Some(Move {
        candidate: candidate.clone(),
        destination: space.id,
        folder: None,
        ask_first: false,
        reason: "Matches the space name".to_owned(),
    })
}

impl Shell {
    pub(in crate::shell) fn route_cleanup_tab(&mut self, tab: Tab) {
        if self.restoring.is_some() {
            return;
        }
        let Some(Place::Today(source)) =
            self.places.get(&tab).copied().filter(
                |place| matches!(place, Place::Today(id) if cleanup_space(&self.layout, *id)),
            )
        else {
            return;
        };
        let Some(candidate) = self.cleanup_candidate(tab) else {
            return;
        };
        let Some(rule) = match_rule(&candidate, &self.layout, &self.cleanup.prefs.rules, true)
        else {
            return;
        };
        if rule.domain.is_some()
            && !rule.ask_first
            && let Some(item) = rule_move(&candidate, source, rule)
        {
            let folder = rule.folder;
            self.place_cleanup_tab(&item, folder);
            self.save_layout();
        }
    }

    pub(in crate::shell) fn record_cleanup_move(
        &mut self,
        tab: Tab,
        space: Id,
        folder: Option<Id>,
    ) {
        let Some(candidate) = self.cleanup_candidate(tab) else {
            return;
        };
        self.cleanup.recent.retain(|item| item.tab != tab);
        self.cleanup.recent.push(ManualMove {
            tab,
            host: candidate.host.clone(),
            space,
            folder,
            title: candidate.title,
        });
        if self.cleanup.recent.len() > 30 {
            self.cleanup.recent.remove(0);
        }
        let examples: Vec<_> = self
            .cleanup
            .recent
            .iter()
            .rev()
            .filter(|item| {
                item.host == candidate.host && item.space == space && item.folder == folder
            })
            .take(4)
            .map(|item| item.title.clone())
            .collect();
        if examples.len() == 3
            && !self.cleanup.prefs.rules.iter().any(|rule| {
                rule.space == space
                    && rule.folder == folder
                    && rule.domain.as_deref() == Some(&candidate.host)
            })
        {
            self.cleanup.learned = Some((
                Rule {
                    words: format!("Keep {} here", candidate.host),
                    space,
                    folder,
                    ask_first: false,
                    instruction: false,
                    domain: Some(candidate.host),
                    keyword: None,
                },
                examples,
            ));
        }
    }

    pub(crate) fn cleanup_space_instruction(&self, space: Id) -> Option<&str> {
        self.cleanup
            .prefs
            .instructions
            .get(&space)
            .map(String::as_str)
    }

    pub(crate) fn open_cleanup_rule(
        &mut self,
        target: Option<(Id, Option<Id>)>,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let existing = target
            .and_then(|(space, folder)| {
                if let Some(folder) = folder {
                    self.cleanup
                        .prefs
                        .rules
                        .iter()
                        .rev()
                        .find(|rule| rule.space == space && rule.folder == Some(folder))
                        .map(|rule| rule.words.as_str())
                } else {
                    self.cleanup
                        .prefs
                        .instructions
                        .get(&space)
                        .map(String::as_str)
                }
            })
            .unwrap_or("")
            .to_owned();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(
                if target.is_some() {
                    "What goes here?"
                } else if self.settings.ai_enabled && self.ai.available() {
                    "Keep GitHub in Dev"
                } else {
                    "github.com"
                },
                self.theme.ink.into(),
                self.theme.ink_3.into(),
                self.theme.accent.into(),
                cx,
            );
            input.set_text(existing, cx);
            input
        });
        window.focus(&input.focus_handle(cx));
        self.cleanup.panel = Some(Panel::Edit(input, target));
        self.cleanup.status = None;
        cx.notify();
    }

    pub(crate) fn review_cleanup_rule(
        &mut self,
        words: &str,
        target: Option<(Id, Option<Id>)>,
        cx: &mut Context<Self>,
    ) {
        let words: String = words.trim().chars().take(500).collect();
        let words = words.as_str();
        if words.is_empty() {
            if let Some((space, folder)) = target {
                if folder.is_none() {
                    self.cleanup.prefs.instructions.remove(&space);
                }
                self.cleanup.prefs.rules.retain(|rule| {
                    !(rule.instruction && rule.space == space && rule.folder == folder)
                });
                self.cleanup.save();
                self.cleanup.panel = None;
                cx.notify();
            }
            return;
        }
        self.cleanup.status = None;
        let parsed = if target.is_none() {
            Rule::parse(words, &self.layout)
        } else {
            Rule::parse_for(words, &self.layout, target)
        };
        let use_model =
            self.settings.ai_enabled && self.ai.available() && self.cleanup.path.is_some();
        let needs_model = parsed.as_ref().is_none_or(|rule| {
            rule.domain.is_none()
                && (rule.words.split_whitespace().count() > 5 || rule.words.contains(','))
        });
        if !use_model || !needs_model {
            if let Some(rule) = parsed {
                self.cleanup.panel = Some(Panel::Confirm(rule));
            } else {
                self.cleanup.status =
                    Some("Try 'Keep GitHub in Dev' with an existing space.".into());
            }
        } else {
            let words = words.to_owned();
            let reply = self.ai.send(json!({
                "method": "cleanup", "task": "rule",
                "input": {"words": words, "spaces": self.cleanup_spaces(), "target": target},
            }));
            self.cleanup.panel = Some(Panel::Loading);
            cx.spawn(async move |this, cx| {
                let response = reply.await.ok().and_then(Result::ok);
                let _ = this.update(cx, |shell, cx| {
                    let interpreted =
                        response
                            .filter(|_| shell.settings.ai_enabled)
                            .and_then(|value| {
                                let (space, folder) = target.or_else(|| {
                                    value["space"].as_u64().map(|space| (space, None))
                                })?;
                                if !cleanup_space(&shell.layout, space) {
                                    return None;
                                }
                                let matcher = |name: &str| {
                                    value[name]
                                        .as_str()
                                        .map(str::trim)
                                        .filter(|text| !text.is_empty() && text.len() <= 160)
                                        .map(str::to_lowercase)
                                };
                                let domain = matcher("domain").filter(|host| {
                                    url::Host::parse(host).is_ok()
                                        && !host.contains(['/', ':', '@', ' '])
                                });
                                let keyword = matcher("keyword");
                                Some(Rule {
                                    words,
                                    space,
                                    folder,
                                    ask_first: false,
                                    instruction: target.is_some(),
                                    domain,
                                    keyword,
                                })
                            });
                    if !matches!(shell.cleanup.panel, Some(Panel::Loading)) {
                        return;
                    }
                    if let Some(rule) = interpreted.or(parsed) {
                        shell.cleanup.panel = Some(Panel::Confirm(rule));
                    } else {
                        shell.cleanup.panel = None;
                        shell.cleanup.status =
                            Some("Try 'Keep GitHub in Dev' with an existing space.".into());
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }
}
