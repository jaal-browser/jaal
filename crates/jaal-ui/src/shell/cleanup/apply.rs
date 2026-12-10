use super::*;

/// Today's line: "Moved 3, archived 1", or "Move 3, archive 1" for moves
/// that wait for a go. Tabs that all leave for one space name it.
pub(super) fn summary<'a>(
    layout: &Layout,
    source: Id,
    moves: impl Iterator<Item = &'a Move>,
    done: bool,
) -> String {
    let (archived, moved): (Vec<&Move>, Vec<&Move>) = moves.partition(|item| item.archive);
    let mut parts = Vec::new();
    if let Some(first) = moved.first() {
        let verb = if done { "Moved" } else { "Move" };
        let together = moved
            .iter()
            .all(|item| item.destination == first.destination);
        parts.push(match layout.space(first.destination) {
            Some(space) if together && space.id != source => {
                format!("{verb} {} to {}", moved.len(), space.name)
            }
            _ => format!("{verb} {}", moved.len()),
        });
    }
    if !archived.is_empty() {
        let verb = match (parts.is_empty(), done) {
            (true, true) => "Archived",
            (true, false) => "Archive",
            (false, true) => "archived",
            (false, false) => "archive",
        };
        parts.push(format!("{verb} {}", archived.len()));
    }
    if parts.is_empty() {
        return "Nothing ticked".to_owned();
    }
    parts.join(", ")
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
        cx: &mut Context<Self>,
    ) {
        moves.retain(|item| self.cleanup_move_is_current(source, item));
        if !self.cleanup.prefs.explained {
            self.cleanup.prefs.explained = true;
            self.cleanup.save();
        }
        if moves.is_empty() && !staged && self.cleanup.manual {
            moves = self.default_cleanup_moves(source);
            log(&format!("ui: cleanup default {} moves", moves.len()));
        }
        if moves.is_empty() {
            self.cleanup.panel = None;
            if staged {
                // The rules' moves stand, however long the model took.
                self.show_receipt(cx);
            } else if self.cleanup.status.is_none() {
                let pages = self
                    .today_tabs(source)
                    .into_iter()
                    .filter(|tab| self.cleanup_candidate(*tab).is_some())
                    .count();
                let note = match pages {
                    _ if self.cleanup.ai_failed => "The model didn't answer",
                    0 => "No pages to sort",
                    1 => "One tab, nothing to sort",
                    _ => "Today is tidy",
                };
                self.note_cleanup(note, cx);
                log("ui: cleanup found nothing");
            }
        } else if self.cleanup.prefs.show_first || moves.iter().any(|item| item.ask_first) {
            log(&format!("ui: cleanup preview {} moves", moves.len()));
            self.open_cleanup_list();
            self.hold_rows();
            self.cleanup.panel = Some(Panel::Preview {
                source,
                moves,
                skip: HashSet::new(),
            });
        } else {
            self.apply_cleanup_moves(source, moves, staged, cx);
        }
        cx.notify();
    }

    pub(crate) fn apply_cleanup(&mut self, cx: &mut Context<Self>) {
        if let Some(Panel::Preview {
            source,
            mut moves,
            skip,
        }) = self.cleanup.panel.take()
        {
            moves.retain(|item| !skip.contains(&item.candidate.tab));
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
            self.note_cleanup("Today changed, try again", cx);
            return;
        }
        self.start_cleanup_flight(source, &moves);
        let mut undo = Undo {
            source,
            moves,
            applied: Vec::new(),
            folders: Vec::new(),
            next_id: self.layout.next_id..self.layout.next_id,
            archived: Vec::new(),
        };
        let mut folders = std::collections::HashMap::new();
        for item in undo.moves.iter_mut().filter(|item| !item.archive) {
            let folder = match &item.folder {
                Some(Folder::Existing(id)) => Some(*id),
                Some(Folder::New(name)) => {
                    let key = (item.destination, name.clone());
                    Some(*folders.entry(key).or_insert_with(|| {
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
            // A later batch of this run finds the new folder by its id.
            item.folder = folder.map(Folder::Existing);
            let place = self.place_cleanup_tab(item, folder);
            undo.applied.push((item.candidate.tab, place));
        }
        undo.next_id.end = self.layout.next_id;
        for item in undo.moves.iter().filter(|item| item.archive) {
            let tab = item.candidate.tab;
            if let Some(url) = self.row_for(tab).map(|row| row.url.clone()) {
                let task = self.archive_cleanup_tab(tab, cx);
                undo.archived.push(Archived { tab, url, task });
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
        log(&format!(
            "ui: cleanup applied {} moves, archived {}",
            undo.moves.len(),
            undo.archived.len()
        ));
        self.cleanup.undo = Some(undo);
        self.show_receipt(cx);
        self.save_layout();
    }

    pub(crate) fn undo_cleanup(&mut self, cx: &mut Context<Self>) {
        if let Some(undo) = self.cleanup.undo.take()
            && cleanup_space(&self.layout, undo.source)
        {
            self.take_back(&undo, cx);
            self.cleanup.panel = None;
            self.clear_receipt();
            self.trace_cleanup_order("after undo", undo.source);
            log("ui: cleanup undone");
        }
        cx.notify();
    }

    /// Undoes one tab's move and leaves the others.
    pub(super) fn put_cleanup_tab_back(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let Some(undo) = &mut self.cleanup.undo else {
            return;
        };
        let one = undo.split_off(tab, self.layout.next_id);
        if undo.moves.is_empty() {
            self.cleanup.undo = None;
            self.cleanup.panel = None;
            self.clear_receipt();
        }
        self.take_back(&one, cx);
        log("ui: cleanup put one tab back");
        cx.notify();
    }

    fn take_back(&mut self, undo: &Undo, cx: &mut Context<Self>) {
        self.hold_rows();
        undo_moves(&mut self.layout, &mut self.places, undo);
        for page in &undo.archived {
            self.restore_cleanup_tab(undo.source, &page.url, page.task, cx);
        }
        self.save_layout();
    }
}

impl Undo {
    /// Takes one tab's part out. New folders stay listed in both parts,
    /// since either may be the one that leaves them empty.
    pub(super) fn split_off(&mut self, tab: Tab, next_id: Id) -> Undo {
        Undo {
            source: self.source,
            moves: self
                .moves
                .extract_if(.., |item| item.candidate.tab == tab)
                .collect(),
            applied: self
                .applied
                .extract_if(.., |(moved, _)| *moved == tab)
                .collect(),
            archived: self
                .archived
                .extract_if(.., |page| page.tab == tab)
                .collect(),
            folders: self.folders.clone(),
            next_id: next_id..next_id,
        }
    }
}
