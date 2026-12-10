use super::*;

fn count(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// The result card's title and the line under it: "Moved 4 tabs into 2
/// folders", "Archived 1 duplicate".
pub(super) fn summary(layout: &Layout, source: Id, moves: &[Move]) -> (String, Option<String>) {
    let away: Vec<&Move> = moves
        .iter()
        .filter(|item| !item.archive && item.destination != source)
        .collect();
    let filed: Vec<&Move> = moves
        .iter()
        .filter(|item| !item.archive && item.destination == source)
        .collect();
    let archived = moves.iter().filter(|item| item.archive).count();
    let mut lines = Vec::new();
    if !away.is_empty() {
        let spaces: std::collections::BTreeSet<_> =
            away.iter().map(|item| item.destination).collect();
        let tabs = count(away.len(), "tab", "tabs");
        lines.push(match spaces.first().and_then(|id| layout.space(*id)) {
            Some(space) if spaces.len() == 1 => format!("Moved {tabs} to {}", space.name),
            _ => format!("Moved {tabs} to {} spaces", spaces.len()),
        });
    }
    if !filed.is_empty() {
        let mut folders = Vec::new();
        for item in &filed {
            if !folders.contains(&&item.folder) {
                folders.push(&item.folder);
            }
        }
        let into = if folders.len() == 1 {
            "into a folder".to_owned()
        } else {
            format!("into {} folders", folders.len())
        };
        lines.push(format!(
            "Moved {} {into}",
            count(filed.len(), "tab", "tabs")
        ));
    }
    if archived > 0 {
        let copies = moves
            .iter()
            .filter(|item| item.archive && item.reason == tidy::DUPLICATE)
            .count();
        lines.push(if copies == archived {
            format!("Archived {}", count(copies, "duplicate", "duplicates"))
        } else {
            format!("Archived {}", count(archived, "tab", "tabs"))
        });
    }
    let mut lines = lines.into_iter();
    let title = lines.next().unwrap_or_default();
    let rest: Vec<String> = lines.collect();
    (title, (!rest.is_empty()).then(|| rest.join(" · ")))
}

pub(super) fn undo_moves(
    layout: &mut Layout,
    places: &mut std::collections::HashMap<Tab, Place>,
    undo: &Undo,
) {
    for (tab, applied) in &undo.applied {
        let destination = match applied {
            Place::Today(space) => Some(*space),
            Place::Pinned(id) => layout.space_of_node(*id),
            _ => None,
        };
        if destination.is_some_and(|space| cleanup_space(layout, space))
            && let Some(place) = places.get_mut(tab)
            && place == applied
        {
            *place = Place::Today(undo.source);
            if let Place::Pinned(id) = applied {
                layout.take_node(*id);
            }
        }
    }
    for &id in &undo.folders {
        if matches!(layout.node_mut(id), Some(Node::Folder { children, .. }) if children.is_empty())
        {
            layout.take_node(id);
        }
    }
    if layout.next_id == undo.next_id.end
        && undo.next_id.clone().all(|id| {
            layout.space(id).is_none()
                && layout.space_of_node(id).is_none()
                && layout.saved(id).is_none()
        })
    {
        layout.next_id = undo.next_id.start;
    }
}

impl Shell {
    pub(super) fn cleanup_move_is_current(&self, source: Id, item: &Move) -> bool {
        cleanup_space(&self.layout, source)
            && self.places.get(&item.candidate.tab) == Some(&Place::Today(source))
            && cleanup_space(&self.layout, item.destination)
            && match item.folder {
                Some(Folder::Existing(id)) => valid_folder(&self.layout, item.destination, id),
                _ => true,
            }
            && self
                .cleanup_candidate(item.candidate.tab)
                .is_some_and(|current| {
                    current.url == item.candidate.url && current.title == item.candidate.title
                })
    }

    /// The default cleanup's moves for `source`'s Today (tidy.rs).
    fn default_cleanup_moves(&self, source: Id) -> Vec<Move> {
        let now = crate::library::now();
        let tabs: Vec<(Candidate, String, bool, bool)> = self
            .today_tabs(source)
            .into_iter()
            .filter_map(|tab| {
                let candidate = self.cleanup_candidate(tab)?;
                let row = self.row_for(tab)?;
                let mut page = url::Url::parse(&row.url).ok()?;
                page.set_fragment(None);
                // The user's own auto-archive delay; Never archives nothing.
                let idle = self.settings.archive.seconds().is_some_and(|seconds| {
                    self.tracks
                        .get(&tab)
                        .is_some_and(|track| now - track.last_seen >= seconds)
                });
                let keep = Some(tab) == self.active || row.audible;
                Some((candidate, page.into(), idle, keep))
            })
            .collect();
        let pages: Vec<tidy::TidyTab> = tabs
            .iter()
            .map(|(candidate, page, idle, keep)| tidy::TidyTab {
                page,
                host: &candidate.host,
                title: &candidate.title,
                idle: *idle,
                keep: *keep,
            })
            .collect();
        let day = jiff::Zoned::now().strftime("%b %-d").to_string();
        tidy::plan(&pages, &day)
            .into_iter()
            .map(|(index, action)| {
                let (folder, reason, archive) = match action {
                    tidy::Tidy::Archive(reason) => (None, reason, true),
                    tidy::Tidy::Folder(name, reason) => (
                        Some(folder_named(&self.layout, source, &name)),
                        reason,
                        false,
                    ),
                };
                Move {
                    candidate: tabs[index].0.clone(),
                    destination: source,
                    reason: reason.to_owned(),
                    ask_first: false,
                    folder,
                    archive,
                }
            })
            .collect()
    }

    pub(super) fn show_cleanup_preview(
        &mut self,
        source: Id,
        mut moves: Vec<Move>,
        staged: bool,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        moves.retain(|item| self.cleanup_move_is_current(source, item));
        if !self.cleanup.prefs.explained {
            self.cleanup.hint = true;
            self.cleanup.prefs.explained = true;
            self.cleanup.save();
        }
        if moves.is_empty() && !staged && manual {
            moves = self.default_cleanup_moves(source);
            log(&format!("ui: cleanup default {} moves", moves.len()));
        }
        if moves.is_empty() {
            self.cleanup.panel = None;
            if self.cleanup.status.is_none() && !staged {
                let pages = self
                    .today_tabs(source)
                    .into_iter()
                    .filter(|tab| self.cleanup_candidate(*tab).is_some())
                    .count();
                self.cleanup.status = Some(Status {
                    title: "Today is tidy".into(),
                    detail: Some(
                        match pages {
                            _ if self.cleanup.ai_failed => "The model didn't answer",
                            0 => "No pages to sort",
                            1 => "One tab, nothing to sort",
                            _ => "Nothing needed moving",
                        }
                        .into(),
                    ),
                    done: true,
                });
                log("ui: cleanup found nothing");
            }
        } else if self.cleanup.prefs.show_first || moves.iter().any(|item| item.ask_first) {
            log(&format!(
                "ui: cleanup preview {} moves with reasons",
                moves.len()
            ));
            self.cleanup
                .preview_scroll
                .set_offset(point(px(0.), px(0.)));
            self.cleanup.panel = Some(Panel::Preview { source, moves });
        } else {
            self.apply_cleanup_moves(source, moves, staged, cx);
        }
        cx.notify();
    }

    pub(super) fn apply_cleanup(&mut self, cx: &mut Context<Self>) {
        if let Some(Panel::Preview { source, moves }) = self.cleanup.panel.take() {
            self.apply_cleanup_moves(source, moves, false, cx);
        }
        cx.notify();
    }

    pub(super) fn place_cleanup_tab(&mut self, item: &Move, folder: Option<Id>) -> Place {
        let tab = item.candidate.tab;
        let place = if let Some(folder) = folder {
            let saved = self.saved_from_tab(tab);
            let id = saved.id;
            let was_open = matches!(
                self.layout.node_mut(folder),
                Some(Node::Folder { open: true, .. })
            );
            self.layout
                .put_node(item.destination, Node::Item(saved), Spot::Into(folder));
            if let Some(Node::Folder { open, .. }) = self.layout.node_mut(folder) {
                *open = was_open;
            }
            Place::Pinned(id)
        } else {
            Place::Today(item.destination)
        };
        self.places.insert(tab, place);
        place
    }

    pub(super) fn apply_cleanup_moves(
        &mut self,
        source: Id,
        moves: Vec<Move>,
        staged: bool,
        cx: &mut Context<Self>,
    ) {
        self.cleanup.panel = None;
        if !moves
            .iter()
            .all(|item| self.cleanup_move_is_current(source, item))
        {
            self.cleanup.status = Some(Status::info("Today changed. Run Clean up again."));
            return;
        }
        let mut undo = Undo {
            source,
            moves,
            applied: Vec::new(),
            folders: Vec::new(),
            next_id: self.layout.next_id..self.layout.next_id,
            archived: Vec::new(),
        };
        let mut folders = std::collections::HashMap::new();
        for item in undo.moves.iter().filter(|item| !item.archive) {
            let folder = match &item.folder {
                Some(Folder::Existing(id)) => Some(*id),
                Some(Folder::New(name)) => {
                    Some(*folders.entry((item.destination, name)).or_insert_with(|| {
                        let id = self.layout.new_id();
                        self.layout.put_node(
                            item.destination,
                            Node::Folder {
                                id,
                                title: name.clone(),
                                open: true,
                                children: Vec::new(),
                                color: FolderColor::default(),
                            },
                            Spot::End,
                        );
                        undo.folders.push(id);
                        id
                    }))
                }
                None => None,
            };
            let place = self.place_cleanup_tab(item, folder);
            undo.applied.push((item.candidate.tab, place));
        }
        undo.next_id.end = self.layout.next_id;
        for item in undo.moves.iter().filter(|item| item.archive) {
            let tab = item.candidate.tab;
            if let Some(url) = self.row_for(tab).map(|row| row.url.clone()) {
                let task = self.archive_cleanup_tab(tab, cx);
                undo.archived.push((url, task));
            }
        }
        if staged && let Some(mut first) = self.cleanup.undo.take() {
            first.moves.extend(undo.moves);
            first.applied.extend(undo.applied);
            first.folders.extend(undo.folders);
            first.archived.extend(undo.archived);
            first.next_id.end = undo.next_id.end;
            undo = first;
        }
        let (title, detail) = summary(&self.layout, source, &undo.moves);
        self.cleanup.status = Some(Status {
            title,
            detail: detail.or_else(|| {
                self.cleanup
                    .ai_failed
                    .then(|| "The model didn't answer".to_owned())
            }),
            done: true,
        });
        log(&format!(
            "ui: cleanup applied {} moves, archived {}",
            undo.moves.len(),
            undo.archived.len()
        ));
        self.cleanup.undo = Some(undo);
        self.save_layout();
    }

    pub(super) fn undo_cleanup(&mut self, cx: &mut Context<Self>) {
        if let Some(undo) = self.cleanup.undo.take()
            && cleanup_space(&self.layout, undo.source)
        {
            undo_moves(&mut self.layout, &mut self.places, &undo);
            for (url, task) in &undo.archived {
                self.restore_cleanup_tab(undo.source, url, *task, cx);
            }
            self.save_layout();
            self.cleanup.panel = None;
            self.cleanup.hint = false;
            self.cleanup.status = Some(Status::info("Tabs are back in Today"));
            self.trace_cleanup_order("after undo", undo.source);
            log("ui: cleanup undone");
        }
        cx.notify();
    }
}
