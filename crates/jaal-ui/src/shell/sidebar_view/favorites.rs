//! The favorites: a grid of tiles fixed above the lists.

use crate::drag::{self, Dragged, Target};
use crate::icons;
use crate::menu::{Action, Entry};
use crate::motion;
use crate::shell::Shell;
use crate::shell::drag_view::{Mark, lifted_shadow};
use crate::sidebar::{self, Id, Place, Saved};
use crate::theme::radius;
use gpui::{AnimationExt, AnyElement, Context, div, prelude::*, px};
use std::collections::HashSet;

/// Favorites are big tiles, a step above a row so a site reads at a glance;
/// sidebar::favorite_columns says how many to a row.
const FAVORITE_HEIGHT: f32 = 52.;
/// A favorite's icon, larger than a row's so the tile doesn't look empty.
pub(in crate::shell) const FAVORITE_ICON: f32 = 20.;

impl Shell {
    fn favorite_menu(&self, saved: &Saved) -> Vec<Entry> {
        let mut entries = vec![
            Entry::item(
                Some(icons::LINK),
                "Copy link",
                Action::CopyLink(saved.url.clone()),
            ),
            Entry::item(
                Some(icons::STAR),
                "Remove from favorites",
                Action::RemoveFavorite(saved.id),
            ),
        ];
        if let Some(tab) = self.tab_for(Place::Favorite(saved.id)) {
            entries.push(Entry::Separator);
            entries.push(Entry::item(
                Some(icons::CLOSE),
                "Close tab",
                Action::CloseTab(tab),
            ));
            entries.extend(self.ask_menu_entry(tab));
        }
        entries
    }

    /// The favorites, fixed above the scrolling lists: equal tiles spread
    /// evenly over as few rows as fit the sidebar. Each row of tiles is its own flex row
    /// whose cells share its width, so a fraction of a pixel never wraps a
    /// tile onto the next row, as flex-wrap with computed widths did.
    pub(in crate::shell) fn render_favorites(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ids: Vec<Id> = self.layout.favorites.iter().map(|saved| saved.id).collect();
        let lifted: HashSet<Id> = self
            .lifted_rows()
            .into_iter()
            .filter_map(|row| match row {
                Dragged::Favorite(id) => Some(id),
                _ => None,
            })
            .collect();
        let tiles = drag::favorite_tiles(&ids, &lifted, self.drop_target());
        if tiles.is_empty() {
            return None;
        }
        let columns = sidebar::favorite_columns(self.sidebar_width() as f32 - 20., tiles.len());
        let mut cells = tiles.into_iter().map(|tile| match tile {
            Some(id) => self.render_favorite(id, cx),
            None => self.slide(
                Mark::TileGap,
                div()
                    .w_full()
                    .h(px(FAVORITE_HEIGHT))
                    .rounded(px(radius::LARGE))
                    .bg(self.theme.accent_fill)
                    .into_any_element(),
            ),
        });
        let mut rows = Vec::new();
        loop {
            let row: Vec<AnyElement> = cells.by_ref().take(columns).collect();
            if row.is_empty() {
                break;
            }
            let empty = columns - row.len();
            rows.push(
                div()
                    .flex()
                    .gap(px(sidebar::FAVORITE_GAP))
                    .children(
                        row.into_iter()
                            .map(|cell| div().flex_1().min_w_0().child(cell)),
                    )
                    .children((0..empty).map(|_| div().flex_1().min_w_0())),
            );
        }
        Some(
            div()
                .id("favorites")
                .relative()
                .flex_none()
                .mt(px(10.))
                .mb(px(2.))
                .flex()
                .flex_col()
                .gap(px(sidebar::FAVORITE_GAP))
                .children(rows)
                .child(self.measure(Mark::Favorites))
                .into_any_element(),
        )
    }

    fn render_favorite(&self, id: Id, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let Some(saved) = self.layout.favorites.iter().find(|saved| saved.id == id) else {
            return div().into_any_element();
        };
        let place = Place::Favorite(id);
        let tab = self.tab_for(place);
        let active = self.library_view.is_none() && tab.is_some() && tab == self.active;
        let live = tab.and_then(|tab| self.row_for(tab));
        let url = saved.url.clone();
        let row = Dragged::Favorite(id);
        let tile = div()
            .id(("favorite", id as usize))
            .w_full()
            .h(px(FAVORITE_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::LARGE))
            .when(active, |tile| {
                tile.bg(theme.raised).shadow(theme.raised_shadow.clone())
            })
            .when(!active, |tile| {
                tile.bg(theme.tile)
                    .border_1()
                    .border_color(theme.tile_edge)
                    .hover(|style| style.bg(theme.tile_hover))
            })
            .when_some(self.settle_lift(row), |tile, t| {
                tile.shadow(lifted_shadow(&theme, t))
            })
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if !this.click_row(row, event.modifiers(), cx) {
                    this.open_place(place, &url, cx)
                }
            }))
            .child(self.page_favicon("favorite", &saved.url, live, FAVORITE_ICON));
        let tile = self
            .interactive(tile, row, self.favorite_menu(saved), cx)
            .with_animation(("favorite-in", id as usize), motion::pop_in(), |tile, t| {
                let t = motion::pop(t);
                tile.opacity(t.clamp(0., 1.))
                    .relative()
                    .top(px(motion::mix(4., 0., t)))
            });
        self.slide(Mark::Row(row), tile.into_any_element())
    }

    /// With no favorites yet, a drag shows where to drop one: over the
    /// address field, so nothing in the lists moves under the pointer.
    pub(in crate::shell) fn render_favorite_drop(&self) -> Option<AnyElement> {
        if !self.layout.favorites.is_empty() || !self.dragging() || self.lifted_has_folder() {
            return None;
        }
        let theme = &self.theme;
        let over = self.drop_target().is_some_and(Target::is_favorites);
        Some(
            div()
                .absolute()
                .top(px(42.))
                .left(px(10.))
                .w(px(self.sidebar_width() as f32 - 20.))
                .h(px(32.))
                .flex()
                .flex_col()
                .justify_center()
                .bg(theme.chrome_top)
                .rounded(px(9.))
                .child(
                    div()
                        .id("favorites-drop")
                        .relative()
                        .h(px(30.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .border_1()
                        .border_dashed()
                        .border_color(if over {
                            theme.accent
                        } else {
                            theme.line_strong
                        })
                        .when(over, |zone| zone.bg(theme.accent_fill))
                        .text_size(px(12.))
                        .text_color(if over { theme.accent_ink } else { theme.ink_3 })
                        .child("Drop here to add a favorite")
                        .child(self.measure(Mark::Favorites)),
                )
                .into_any_element(),
        )
    }
}
