//! Moving rows in the sidebar's lists: what a press picks up, which rows are
//! selected, where dragged rows would land under the pointer, and the spring
//! that slides every row to its new place. shell/drag_view.rs draws it.
//!
//! While rows are dragged they leave their lists, and a gap the size of one
//! row opens where they would land. The gap is part of the layout, so what
//! the pointer is over is always what was drawn: the target only changes
//! when the dragged row's middle reaches the middle of the row beside the
//! gap, and then that row slides into the gap's old place, as in Arc.

mod fold;

pub use fold::{FOLD_HOLD_SECS, FOLD_SLOP, fold_row};

use crate::sidebar::{Id, Node, Spot};
use jaal_engine::Tab;
use std::collections::HashSet;

/// A row that can be selected and dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dragged {
    /// A tab in Today.
    Tab(Tab),
    /// A pinned item or folder.
    Node(Id),
    Favorite(Id),
}

/// The lists a range can be selected in. Favorites are in every space and
/// aren't selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Pinned,
    Today,
    Favorites,
}

impl Dragged {
    pub fn section(self) -> Section {
        match self {
            Dragged::Tab(_) => Section::Today,
            Dragged::Node(_) => Section::Pinned,
            Dragged::Favorite(_) => Section::Favorites,
        }
    }
}

/// Where dragged rows land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Before this Today tab.
    TodayTab(Tab),
    TodayEnd,
    /// Into a pinned list: the folder `parent` (the space's own list when
    /// none), before `before` or at its end.
    Pinned {
        parent: Option<Id>,
        before: Option<Id>,
    },
    /// Into this folder, at its end.
    Into(Id),
    /// Before this favorite.
    Favorite(Id),
    FavoritesEnd,
    /// To the end of this space.
    Space(Id),
}

impl Target {
    /// The end of the active space's pinned list.
    pub const PINNED_END: Target = Target::Pinned {
        parent: None,
        before: None,
    };

    /// Where a pinned target puts a node.
    pub fn spot(self) -> Spot {
        match self {
            Target::Pinned {
                before: Some(before),
                ..
            } => Spot::Before(before),
            Target::Pinned {
                parent: Some(folder),
                before: None,
            }
            | Target::Into(folder) => Spot::Into(folder),
            _ => Spot::End,
        }
    }

    pub fn is_favorites(self) -> bool {
        matches!(self, Target::Favorite(_) | Target::FavoritesEnd)
    }
}

/// How far the pointer moves, in DIPs, before a press becomes a drag. Less
/// is a click that shook.
pub const THRESHOLD: f32 = 3.5;
/// The lifted row grows this much.
pub const LIFT_SCALE: f32 = 1.02;
/// And moves this far from where it was picked up, in DIPs.
pub const LIFT_SHIFT: (f32, f32) = (6., -2.);
/// How long the lift and the settle's shadow take, in seconds.
pub const LIFT_SECS: f32 = 0.11;
pub const SETTLE_SECS: f32 = 0.22;
/// Hovering a closed folder this long opens it; a space's button, shows the
/// space.
pub const FOLDER_OPEN_SECS: f32 = 0.5;
pub const SPACE_SWITCH_SECS: f32 = 0.6;
/// How deep each folder level indents its rows, in DIPs.
pub const INDENT: f32 = 16.;

// Selection --------------------------------------------------------------

/// The rows picked with Ctrl and Shift, as in Arc and Finder. `order` is
/// what the active space shows, top to bottom: its pinned rows (inside open
/// folders) then its Today tabs. A range never leaves its section; Ctrl
/// adds rows from either.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Selection {
    rows: Vec<Dragged>,
    /// Where a Shift range starts: the last row clicked.
    anchor: Option<Dragged>,
    /// The range's other end, which Shift+Up and Shift+Down move.
    cursor: Option<Dragged>,
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn contains(&self, row: Dragged) -> bool {
        self.rows.contains(&row)
    }

    /// The selected rows in the order shown.
    pub fn ordered(&self, order: &[Dragged]) -> Vec<Dragged> {
        order
            .iter()
            .copied()
            .filter(|row| self.rows.contains(row))
            .collect()
    }

    /// Esc: nothing selected.
    pub fn clear(&mut self) {
        self.rows.clear();
        self.cursor = None;
    }

    /// A plain click: nothing selected, and a later Shift range starts here.
    pub fn click(&mut self, row: Dragged) {
        self.rows.clear();
        self.anchor = Some(row);
        self.cursor = Some(row);
    }

    /// Ctrl+click.
    pub fn toggle(&mut self, row: Dragged) {
        if row.section() == Section::Favorites {
            return;
        }
        if let Some(index) = self.rows.iter().position(|other| *other == row) {
            self.rows.remove(index);
        } else {
            self.rows.push(row);
        }
        self.anchor = Some(row);
        self.cursor = Some(row);
    }

    /// Shift+click: the rows from the anchor (or the active row) to `row`.
    /// From another section the range starts again at `row`.
    pub fn extend(&mut self, row: Dragged, order: &[Dragged], active: Option<Dragged>) {
        if row.section() == Section::Favorites {
            return;
        }
        let anchor = self
            .anchor
            .or(active)
            .filter(|anchor| anchor.section() == row.section() && order.contains(anchor))
            .unwrap_or(row);
        self.anchor = Some(anchor);
        self.cursor = Some(row);
        self.rows = range(order, anchor, row);
    }

    /// Shift+Up (`down` false) and Shift+Down: moves the range's far end a
    /// row, within its section.
    pub fn step(&mut self, down: bool, order: &[Dragged], active: Option<Dragged>) {
        let Some(from) = self
            .cursor
            .or(self.anchor)
            .or(active)
            .filter(|row| order.contains(row) && row.section() != Section::Favorites)
        else {
            return;
        };
        if self.rows.is_empty() {
            self.anchor = Some(from);
        }
        let anchor = self.anchor.unwrap_or(from);
        let section: Vec<Dragged> = order
            .iter()
            .copied()
            .filter(|row| row.section() == from.section())
            .collect();
        let Some(at) = section.iter().position(|row| *row == from) else {
            return;
        };
        let to = if down {
            (at + 1).min(section.len() - 1)
        } else {
            at.saturating_sub(1)
        };
        let cursor = section[to];
        self.cursor = Some(cursor);
        self.rows = range(order, anchor, cursor);
    }

    /// Forgets rows that are no longer shown: closed, or in another space.
    pub fn retain(&mut self, order: &[Dragged]) {
        self.rows.retain(|row| order.contains(row));
        if self.anchor.is_some_and(|row| !order.contains(&row)) {
            self.anchor = None;
        }
        if self.cursor.is_some_and(|row| !order.contains(&row)) {
            self.cursor = None;
        }
    }

    /// Selects exactly these rows, as after they were dropped somewhere.
    pub fn set(&mut self, rows: Vec<Dragged>) {
        self.anchor = rows.first().copied();
        self.cursor = rows.last().copied();
        self.rows = rows;
    }
}

/// The rows of `order` from `a` to `b`, either way round.
fn range(order: &[Dragged], a: Dragged, b: Dragged) -> Vec<Dragged> {
    let (Some(a), Some(b)) = (
        order.iter().position(|row| *row == a),
        order.iter().position(|row| *row == b),
    ) else {
        return vec![b];
    };
    let (low, high) = if a <= b { (a, b) } else { (b, a) };
    order[low..=high].to_vec()
}

/// What a press on `pressed` picks up: the whole selection when it is one
/// of the selected rows, otherwise just itself. Rows inside a selected
/// folder go with the folder, so they aren't picked up twice.
pub fn picked_up(
    pressed: Dragged,
    selection: &Selection,
    order: &[Dragged],
    inside: impl Fn(Id) -> Vec<Id>,
) -> Vec<Dragged> {
    if !selection.contains(pressed) {
        return vec![pressed];
    }
    let rows = selection.ordered(order);
    let covered: HashSet<Id> = rows
        .iter()
        .filter_map(|row| match row {
            Dragged::Node(id) => Some(inside(*id)),
            _ => None,
        })
        .flatten()
        .collect();
    rows.into_iter()
        .filter(|row| !matches!(row, Dragged::Node(id) if covered.contains(id)))
        .collect()
}

// Lists while dragging ---------------------------------------------------

/// A row of a pinned list as drawn while dragging: an entry, or the gap
/// where the dragged rows would land.
#[derive(Debug, Clone, PartialEq)]
pub enum PinRow<'a> {
    Node {
        depth: usize,
        node: &'a Node,
        facts: PinFacts,
    },
    Gap {
        depth: usize,
    },
}

/// What a pinned row's place means for a drop beside it.
#[derive(Debug, Clone, PartialEq)]
pub struct PinFacts {
    pub folder: bool,
    /// A drop just above it.
    pub before: Target,
    /// A drop just below it, innermost first: below the last row of a
    /// folder, the pointer's distance from the left picks how many folders
    /// out the drop goes.
    pub after: Vec<Target>,
}

/// A pinned list's visible rows without the dragged ones, with the gap at
/// `target`. A closed folder hides what it holds.
pub fn pinned_rows<'a>(
    nodes: &'a [Node],
    dragged: &HashSet<Id>,
    target: Option<Target>,
) -> Vec<PinRow<'a>> {
    let gap = match target {
        Some(Target::Pinned { parent, before }) => Some((parent, before)),
        _ => None,
    };
    let mut out = Vec::new();
    walk_pinned(nodes, None, 0, &[], dragged, gap, &mut out);
    if gap == Some((None, None)) {
        out.push(PinRow::Gap { depth: 0 });
    }
    out
}

fn walk_pinned<'a>(
    nodes: &'a [Node],
    parent: Option<Id>,
    depth: usize,
    outer: &[Target],
    dragged: &HashSet<Id>,
    gap: Option<(Option<Id>, Option<Id>)>,
    out: &mut Vec<PinRow<'a>>,
) {
    let kept: Vec<&Node> = nodes
        .iter()
        .filter(|node| !dragged.contains(&node.id()))
        .collect();
    for (index, node) in kept.iter().enumerate() {
        let id = node.id();
        let next = kept.get(index + 1).map(|node| node.id());
        if gap == Some((parent, Some(id))) {
            out.push(PinRow::Gap { depth });
        }
        // Leaving this level below the last row goes on to the next row out.
        let exit: Vec<Target> = std::iter::once(Target::Pinned {
            parent,
            before: next,
        })
        .chain(next.is_none().then(|| outer.to_vec()).into_iter().flatten())
        .collect();
        let open_children = match node {
            Node::Folder {
                open: true,
                children,
                ..
            } => Some(children),
            _ => None,
        };
        let after = match open_children {
            Some(children) => {
                let first = children
                    .iter()
                    .map(|child| child.id())
                    .find(|child| !dragged.contains(child));
                let mut after = vec![Target::Pinned {
                    parent: Some(id),
                    before: first,
                }];
                if first.is_none() {
                    after.extend(exit.clone());
                }
                after
            }
            None => exit.clone(),
        };
        out.push(PinRow::Node {
            depth,
            node,
            facts: PinFacts {
                folder: matches!(node, Node::Folder { .. }),
                before: Target::Pinned {
                    parent,
                    before: Some(id),
                },
                after,
            },
        });
        if let Some(children) = open_children {
            walk_pinned(children, Some(id), depth + 1, &exit, dragged, gap, out);
            if gap == Some((Some(id), None)) {
                out.push(PinRow::Gap { depth: depth + 1 });
            }
        }
    }
}

/// Today's tabs without the dragged ones; `None` is the gap at `target`.
pub fn today_rows(
    tabs: &[Tab],
    dragged: &HashSet<Tab>,
    target: Option<Target>,
) -> Vec<Option<Tab>> {
    let mut rows: Vec<Option<Tab>> = tabs
        .iter()
        .copied()
        .filter(|tab| !dragged.contains(tab))
        .map(Some)
        .collect();
    match target {
        Some(Target::TodayTab(before)) => {
            let index = rows
                .iter()
                .position(|row| *row == Some(before))
                .unwrap_or(rows.len());
            rows.insert(index, None);
        }
        Some(Target::TodayEnd) => rows.push(None),
        _ => {}
    }
    rows
}

/// The favorites without the dragged ones; `None` is the gap at `target`.
pub fn favorite_tiles(
    ids: &[Id],
    dragged: &HashSet<Id>,
    target: Option<Target>,
) -> Vec<Option<Id>> {
    let mut tiles: Vec<Option<Id>> = ids
        .iter()
        .copied()
        .filter(|id| !dragged.contains(id))
        .map(Some)
        .collect();
    match target {
        Some(Target::Favorite(before)) => {
            let index = tiles
                .iter()
                .position(|tile| *tile == Some(before))
                .unwrap_or(tiles.len());
            tiles.insert(index, None);
        }
        Some(Target::FavoritesEnd) => tiles.push(None),
        _ => {}
    }
    tiles
}

/// Where the rows were picked up from: the target that puts them back.
pub fn home(
    first: Dragged,
    today: &[Tab],
    pinned: &[Node],
    favorites: &[Id],
    dragged: &HashSet<Dragged>,
) -> Option<Target> {
    match first {
        Dragged::Tab(tab) => {
            let at = today.iter().position(|other| *other == tab)?;
            Some(
                today[at..]
                    .iter()
                    .find(|other| !dragged.contains(&Dragged::Tab(**other)))
                    .map(|other| Target::TodayTab(*other))
                    .unwrap_or(Target::TodayEnd),
            )
        }
        Dragged::Node(id) => {
            fn find(
                nodes: &[Node],
                parent: Option<Id>,
                id: Id,
            ) -> Option<(Option<Id>, &[Node], usize)> {
                if let Some(at) = nodes.iter().position(|node| node.id() == id) {
                    return Some((parent, nodes, at));
                }
                nodes.iter().find_map(|node| match node {
                    Node::Folder {
                        id: folder,
                        children,
                        ..
                    } => find(children, Some(*folder), id),
                    Node::Item(_) => None,
                })
            }
            let (parent, siblings, at) = find(pinned, None, id)?;
            let before = siblings[at..]
                .iter()
                .map(|node| node.id())
                .find(|other| !dragged.contains(&Dragged::Node(*other)));
            Some(Target::Pinned { parent, before })
        }
        Dragged::Favorite(id) => {
            let at = favorites.iter().position(|other| *other == id)?;
            Some(
                favorites[at..]
                    .iter()
                    .find(|other| !dragged.contains(&Dragged::Favorite(**other)))
                    .map(|other| Target::Favorite(*other))
                    .unwrap_or(Target::FavoritesEnd),
            )
        }
    }
}

// Targets under the pointer ----------------------------------------------

/// One row of the lists as the last frame laid it out, in window DIPs.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub kind: SlotKind,
    pub top: f32,
    pub bottom: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SlotKind {
    /// A Today tab and the one after it.
    Tab { tab: Tab, next: Option<Tab> },
    /// A pinned row.
    Node {
        id: Id,
        depth: usize,
        facts: PinFacts,
    },
    /// Where the dragged rows would land now.
    Gap,
    /// The space's name, above its pinned list.
    Label { first: Option<Id> },
    /// Today's heading and the New tab row: the top of Today.
    TodayTop { first: Option<Tab> },
    /// The room under the last Today tab.
    TodayEnd,
}

/// What the dragged rows can go into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allowed {
    /// A folder has no place in Today or the favorites.
    pub today: bool,
    pub pinned: bool,
}

/// The target in the lists for a dragged row whose middle is at `y`, with
/// the pointer `x` DIPs from the lists' left edge. `current` is where the
/// gap is now.
pub fn list_target(
    slots: &[Slot],
    y: f32,
    x: f32,
    current: Option<Target>,
    allowed: Allowed,
) -> Option<Target> {
    let index = slot_at(slots, y)?;
    let slot = &slots[index];
    let height = (slot.bottom - slot.top).max(1.);
    let r = ((y - slot.top) / height).clamp(0., 1.);
    let gap = slots.iter().position(|slot| slot.kind == SlotKind::Gap);
    // Beside the gap, reaching a row's middle is what moves the gap past it.
    let below_gap = gap.is_some_and(|gap| gap < index);
    let above_gap = gap.is_some_and(|gap| gap > index);
    let past_middle = if below_gap { r >= 0.5 } else { r > 0.5 };
    let before_middle = if above_gap { r <= 0.5 } else { r < 0.5 };
    let today = |target: Target| allowed.today.then_some(target);
    let pinned = |target: Target| allowed.pinned.then_some(target);
    match &slot.kind {
        SlotKind::Gap => {
            // Over the gap below the last row of a folder, moving left takes
            // the drop out of the folder.
            if let Some(SlotKind::Node { depth, facts, .. }) =
                index.checked_sub(1).map(|above| &slots[above].kind)
                && facts.after.len() > 1
                && current.is_some_and(|current| facts.after.contains(&current))
            {
                return Some(facts.after[level(*depth, x, facts.after.len())]);
            }
            current
        }
        SlotKind::Tab { tab, next } => {
            if before_middle {
                today(Target::TodayTab(*tab))
            } else if past_middle {
                today(next.map(Target::TodayTab).unwrap_or(Target::TodayEnd))
            } else {
                current
            }
        }
        SlotKind::Node { id, depth, facts } => {
            let (into_from, into_to) = if facts.folder {
                (0.25, 0.75)
            } else {
                (0.5, 0.5)
            };
            if facts.folder && r >= into_from && r <= into_to {
                pinned(Target::Into(*id))
            } else if r < into_from || (!facts.folder && before_middle) {
                pinned(facts.before)
            } else if r > into_to || (!facts.folder && past_middle) {
                pinned(facts.after[level(*depth, x, facts.after.len())])
            } else {
                current
            }
        }
        SlotKind::Label { first } => pinned(Target::Pinned {
            parent: None,
            before: *first,
        }),
        SlotKind::TodayTop { first } => {
            today(first.map(Target::TodayTab).unwrap_or(Target::TodayEnd))
        }
        SlotKind::TodayEnd => today(Target::TodayEnd),
    }
}

/// How many folders out a drop below a row at `depth` goes, from how far
/// left of the row's indent the pointer is.
fn level(depth: usize, x: f32, levels: usize) -> usize {
    let indent = depth as f32 * INDENT;
    let out = if x < indent {
        ((indent - x) / INDENT).ceil() as usize
    } else {
        0
    };
    out.min(levels.saturating_sub(1))
}

/// The slot `y` is in; between two slots, the nearer.
fn slot_at(slots: &[Slot], y: f32) -> Option<usize> {
    slots
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| distance(a, y).total_cmp(&distance(b, y)))
        .map(|(index, _)| index)
}

fn distance(slot: &Slot, y: f32) -> f32 {
    if y < slot.top {
        slot.top - y
    } else if y >= slot.bottom {
        y - slot.bottom + 0.01
    } else {
        0.
    }
}

/// A favorite tile as the last frame laid it out; `None` is the gap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    pub id: Option<Id>,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// The favorites target for the pointer at (`x`, `y`) over the grid: before
/// the tile it is on when on its left half, else after it.
pub fn favorite_target(tiles: &[Tile], x: f32, y: f32, current: Option<Target>) -> Target {
    let row: Vec<&Tile> = {
        let nearest = tiles
            .iter()
            .min_by(|a, b| {
                let da = (y - (a.top + a.bottom) / 2.).abs();
                let db = (y - (b.top + b.bottom) / 2.).abs();
                da.total_cmp(&db)
            })
            .map(|tile| tile.top);
        tiles
            .iter()
            .filter(|tile| Some(tile.top) == nearest)
            .collect()
    };
    let Some(tile) = row
        .iter()
        .find(|tile| x < tile.right)
        .or(row.last())
        .copied()
    else {
        return Target::FavoritesEnd;
    };
    let after = |tile: &Tile| {
        let next = tiles
            .iter()
            .skip_while(|other| *other != tile)
            .skip(1)
            .find_map(|other| other.id);
        next.map(Target::Favorite).unwrap_or(Target::FavoritesEnd)
    };
    match tile.id {
        None => current.unwrap_or(Target::FavoritesEnd),
        Some(id) if x < (tile.left + tile.right) / 2. => Target::Favorite(id),
        Some(_) => after(tile),
    }
}

/// How fast the lists scroll, in DIPs a second, with the pointer at `y` and
/// the lists from `top` to `bottom`: faster the nearer an edge, and fastest
/// past it. Negative is up.
pub fn scroll_speed(y: f32, top: f32, bottom: f32) -> f32 {
    const EDGE: f32 = 40.;
    const FASTEST: f32 = 900.;
    let near = |into: f32| {
        let t = ((EDGE - into) / EDGE).clamp(0., 1.);
        FASTEST * t * t
    };
    if bottom - top < EDGE * 3. {
        return 0.;
    }
    if y < top + EDGE {
        -near(y - top)
    } else if y > bottom - EDGE {
        near(bottom - y)
    } else {
        0.
    }
}

// The spring -------------------------------------------------------------

/// A critically damped-ish spring, as SwiftUI's: a response of 170 ms and a
/// damping ratio of 0.86 reaches its place in about 180 ms with a hair of
/// overshoot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub position: f32,
    pub velocity: f32,
}

pub const RESPONSE_SECS: f32 = 0.17;
pub const DAMPING: f32 = 0.86;

impl Spring {
    pub fn at(position: f32) -> Spring {
        Spring {
            position,
            velocity: 0.,
        }
    }

    /// Moves `dt` seconds toward `target`.
    pub fn step(&mut self, target: f32, dt: f32) {
        let omega = std::f32::consts::TAU / RESPONSE_SECS;
        let stiffness = omega * omega;
        let damping = 2. * DAMPING * omega;
        // Small fixed steps keep the integration stable on a slow frame.
        let mut left = dt.clamp(0., 0.05);
        while left > 0. {
            let h = left.min(1. / 240.);
            let force = -stiffness * (self.position - target) - damping * self.velocity;
            self.velocity += force * h;
            self.position += self.velocity * h;
            left -= h;
        }
    }

    /// Close enough to `target` to stop drawing frames for it.
    pub fn settled(&self, target: f32) -> bool {
        (self.position - target).abs() < 0.25 && self.velocity.abs() < 4.
    }
}

#[cfg(test)]
mod tests;
