//! What the lifted card shows: the pressed row's title and icon.

use super::Shell;
use crate::drag::Dragged;
use crate::sidebar::{Node, Place};
use gpui::{RenderImage, SharedString};
use std::sync::Arc;

/// What the lifted card shows.
#[derive(Clone)]
pub(in crate::shell) struct Card {
    pub(super) title: SharedString,
    pub(super) url: String,
    pub(super) image: Option<Arc<RenderImage>>,
    /// A folder's color, for a folder's icon.
    pub(super) folder: Option<crate::sidebar::FolderColor>,
    /// A favorite's tile rather than a row.
    pub(super) tile: bool,
}

impl Shell {
    pub(super) fn card_for(&self, row: Dragged) -> Option<Card> {
        let (title, url, image, folder) = match row {
            Dragged::Tab(tab) => {
                let live = self.row_for(tab)?;
                (
                    live.title.clone(),
                    live.url.clone(),
                    live.favicon.as_ref().map(|(_, image)| image.clone()),
                    None,
                )
            }
            Dragged::Node(id) | Dragged::Favorite(id) => {
                let place = match row {
                    Dragged::Node(_) => Place::Pinned(id),
                    _ => Place::Favorite(id),
                };
                let live = self.tab_for(place).and_then(|tab| self.row_for(tab));
                let image =
                    live.and_then(|row| row.favicon.as_ref().map(|(_, image)| image.clone()));
                match self.layout.node(id) {
                    Some(Node::Folder { title, color, .. }) => {
                        (title.clone().into(), String::new(), None, Some(*color))
                    }
                    _ => {
                        let saved = self.layout.saved(id)?;
                        let title = live
                            .map(|row| row.title.clone())
                            .unwrap_or_else(|| saved.title.clone().into());
                        (title, saved.url.clone(), image, None)
                    }
                }
            }
        };
        // A page that isn't open shows the icon its history has, as its
        // row does.
        let image = image.or_else(|| self.favicons.image(&url));
        Some(Card {
            title,
            url,
            image,
            folder,
            tile: matches!(row, Dragged::Favorite(_)),
        })
    }
}
