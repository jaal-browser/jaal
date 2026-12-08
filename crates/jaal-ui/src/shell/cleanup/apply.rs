use super::*;

pub(super) fn moved_title(layout: &Layout, moves: &[Move]) -> String {
    let destinations: std::collections::BTreeSet<_> =
        moves.iter().map(|item| item.destination).collect();
    let count = moves.len();
    let tabs = if count == 1 { "tab" } else { "tabs" };
    if destinations.len() == 1
        && let Some(space) = destinations.first().and_then(|id| layout.space(*id))
    {
        format!("Moved {count} {tabs} to {}", space.name)
    } else {
        format!("Moved {count} {tabs} to {} spaces", destinations.len())
    }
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
    pub(in crate::shell) fn cleanup_move_is_current(&self, source: Id, item: &Move) -> bool {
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

    pub(in crate::shell) fn show_cleanup_preview(
        &mut self,
        source: Id,
        mut moves: Vec<Move>,
        staged: bool,
        cx: &mut Context<Self>,
    ) {
        moves.retain(|item| self.cleanup_move_is_current(source, item));
        if !self.cleanup.prefs.explained {
            self.cleanup.hint = true;
            self.cleanup.prefs.explained = true;
            self.cleanup.save();
        }
        if moves.is_empty() {
            self.cleanup.panel = None;
            if self.cleanup.status.is_none() && !staged {
                self.cleanup.status = Some("No tabs to move.".into());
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
            self.apply_cleanup_moves(source, moves, staged);
        }
        cx.notify();
    }

    pub(in crate::shell) fn apply_cleanup(&mut self, cx: &mut Context<Self>) {
        if let Some(Panel::Preview { source, moves }) = self.cleanup.panel.take() {
            self.apply_cleanup_moves(source, moves, false);
        }
        cx.notify();
    }

    pub(in crate::shell) fn place_cleanup_tab(&mut self, item: &Move, folder: Option<Id>) -> Place {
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

    pub(in crate::shell) fn apply_cleanup_moves(
        &mut self,
        source: Id,
        moves: Vec<Move>,
        staged: bool,
    ) {
        self.cleanup.panel = None;
        if !moves
            .iter()
            .all(|item| self.cleanup_move_is_current(source, item))
        {
            self.cleanup.status = Some("Today changed. Run Clean up again.".into());
            return;
        }
        let mut undo = Undo {
            source,
            moves,
            applied: Vec::new(),
            folders: Vec::new(),
            next_id: self.layout.next_id..self.layout.next_id,
        };
        let mut folders = std::collections::HashMap::new();
        for item in &undo.moves {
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
        if staged && let Some(mut first) = self.cleanup.undo.take() {
            first.moves.extend(undo.moves);
            first.applied.extend(undo.applied);
            first.folders.extend(undo.folders);
            first.next_id.end = undo.next_id.end;
            undo = first;
        }
        self.cleanup.status = Some(moved_title(&self.layout, &undo.moves));
        log(&format!("ui: cleanup applied {} moves", undo.moves.len()));
        self.cleanup.undo = Some(undo);
        self.save_layout();
    }

    pub(in crate::shell) fn undo_cleanup(&mut self, cx: &mut Context<Self>) {
        if let Some(undo) = self.cleanup.undo.take()
            && cleanup_space(&self.layout, undo.source)
        {
            undo_moves(&mut self.layout, &mut self.places, &undo);
            self.save_layout();
            self.cleanup.panel = None;
            self.cleanup.hint = false;
            self.cleanup.status = Some("Cleanup undone".into());
            self.trace_cleanup_order("after undo", undo.source);
            log("ui: cleanup undone");
        }
        cx.notify();
    }
}
