//! What the sidebar holds besides the open tabs: favorites (Zen calls them
//! essentials), spaces, and each space's pinned tabs and folders
//! (docs/design/jaal.html). It is saved as JSON in the profile's folder.
//!
//! Chrome keeps the open tabs and brings them back after a restart, but it
//! has no idea which space or pinned item a tab belongs to. So the file also
//! keeps each open tab's place, in the window's tab order: Chrome restores
//! tabs in that order, and the sidebar reads the places back by position.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub type Id = u64;

/// The 12 icons a space can take, as named in the design.
pub const SPACE_ICONS: [&str; 36] = [
    "code",
    "book",
    "home",
    "star",
    "heart",
    "music",
    "bag",
    "plane",
    "leaf",
    "briefcase",
    "flask",
    "moon",
    "globe",
    "camera",
    "game",
    "coffee",
    "mail",
    "calendar",
    "chart",
    "cloud",
    "bolt",
    "sun",
    "mountain",
    "palette",
    "pen",
    "film",
    "cart",
    "school",
    "dumbbell",
    "paw",
    "rocket",
    "gift",
    "people",
    "terminal",
    "map",
    "fire",
];

/// The colors a space can take: a hue for the chrome and one for the accent,
/// in degrees. Only the first uses two different hues.
pub const SPACE_HUES: [(f32, f32); 16] = [
    (75., 42.),
    (45., 45.),
    (95., 85.),
    (120., 120.),
    (155., 155.),
    (180., 180.),
    (200., 200.),
    (225., 225.),
    (255., 255.),
    (275., 275.),
    (300., 300.),
    (325., 325.),
    (350., 350.),
    (5., 5.),
    (20., 20.),
    (60., 60.),
];

/// How strongly a space's color tints the window, from none (grey) to vivid.
pub const SPACE_STRENGTHS: [(f32, &str); 4] =
    [(0., "None"), (1., "Soft"), (2.5, "Medium"), (4.5, "Vivid")];

/// A page the sidebar keeps whether or not it is open: a favorite or a
/// pinned tab.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Saved {
    pub id: Id,
    pub url: String,
    pub title: String,
}

/// One entry of a space's pinned list.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Node {
    Item(Saved),
    Folder {
        id: Id,
        title: String,
        open: bool,
        children: Vec<Node>,
    },
}

impl Node {
    pub fn id(&self) -> Id {
        match self {
            Node::Item(saved) => saved.id,
            Node::Folder { id, .. } => *id,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Space {
    pub id: Id,
    pub name: String,
    pub icon: String,
    pub hue: f32,
    pub accent_hue: f32,
    /// A second hue the window's chrome fades to, top to bottom.
    #[serde(default)]
    pub gradient_hue: Option<f32>,
    /// How strongly the color tints the chrome (SPACE_STRENGTHS).
    #[serde(default = "default_strength")]
    pub strength: f32,
    pub pinned: Vec<Node>,
}

fn default_strength() -> f32 {
    1.
}

/// Where an open tab belongs.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Place {
    /// The open page of a favorite.
    Favorite(Id),
    /// The open page of a pinned item.
    Pinned(Id),
    /// A tab in a space's Today list.
    Today(Id),
}

/// Where a dragged entry lands in a list: before an entry, inside a folder,
/// or at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Before(Id),
    Into(Id),
    End,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Layout {
    pub version: u32,
    pub next_id: Id,
    pub favorites: Vec<Saved>,
    pub spaces: Vec<Space>,
    pub active_space: Id,
    /// Each open tab's place, in the window's tab order when last saved.
    pub tabs: Vec<Place>,
    /// The sidebar hides and slides back over the page at the window's left
    /// edge (the design's "No sidebar" view). Files from before it have none.
    #[serde(default)]
    pub compact: bool,
    /// The sidebar's width in DIPs, as the user dragged it. Files from
    /// before it have none and get the design's.
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: i32,
}

fn default_sidebar_width() -> i32 {
    crate::theme::SIDEBAR_WIDTH
}

const VERSION: u32 = 1;
const FILE: &str = "jaal-sidebar.json";

impl Default for Layout {
    /// A first start: one space, nothing pinned.
    fn default() -> Self {
        let (hue, accent_hue) = SPACE_HUES[0];
        Layout {
            version: VERSION,
            next_id: 2,
            favorites: Vec::new(),
            spaces: vec![Space {
                id: 1,
                name: "Personal".into(),
                icon: "home".into(),
                hue,
                accent_hue,
                gradient_hue: None,
                strength: default_strength(),
                pinned: Vec::new(),
            }],
            active_space: 1,
            tabs: Vec::new(),
            compact: false,
            sidebar_width: default_sidebar_width(),
        }
    }
}

impl Layout {
    pub fn path(profile_dir: &Path) -> PathBuf {
        profile_dir.join(FILE)
    }

    /// The saved layout, or a first start's when there is none or it can't
    /// be read. A file from a newer jaal is left alone and not read.
    pub fn load(path: &Path) -> Layout {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Layout::default();
        };
        match serde_json::from_str::<Layout>(&text) {
            Ok(layout) if layout.version == VERSION && !layout.spaces.is_empty() => {
                let mut layout = layout;
                if layout.space(layout.active_space).is_none() {
                    layout.active_space = layout.spaces[0].id;
                }
                layout
            }
            _ => Layout::default(),
        }
    }

    /// Writes the file whole: to a temporary name first, so a crash never
    /// leaves half a file.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, text)?;
        std::fs::rename(&temporary, path)
    }

    pub fn new_id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn space(&self, id: Id) -> Option<&Space> {
        self.spaces.iter().find(|space| space.id == id)
    }

    pub fn space_mut(&mut self, id: Id) -> Option<&mut Space> {
        self.spaces.iter_mut().find(|space| space.id == id)
    }

    pub fn active(&self) -> &Space {
        self.space(self.active_space)
            .unwrap_or_else(|| &self.spaces[0])
    }

    /// A new, empty space after the others, with the first icon and color
    /// no other space uses yet.
    pub fn add_space(&mut self) -> Id {
        let id = self.new_id();
        let icon = SPACE_ICONS
            .iter()
            .find(|icon| !self.spaces.iter().any(|space| space.icon == **icon))
            .unwrap_or(&SPACE_ICONS[0]);
        let (hue, accent_hue) = SPACE_HUES
            .iter()
            .copied()
            .find(|(_, accent)| !self.spaces.iter().any(|space| space.accent_hue == *accent))
            .unwrap_or(SPACE_HUES[0]);
        self.spaces.push(Space {
            id,
            name: format!("Space {}", self.spaces.len() + 1),
            icon: (*icon).into(),
            hue,
            accent_hue,
            gradient_hue: None,
            strength: default_strength(),
            pinned: Vec::new(),
        });
        id
    }

    /// Removes a space and returns its pinned items, or None for the last
    /// space, which stays.
    pub fn remove_space(&mut self, id: Id) -> Option<Space> {
        if self.spaces.len() < 2 {
            return None;
        }
        let index = self.spaces.iter().position(|space| space.id == id)?;
        let space = self.spaces.remove(index);
        if self.active_space == id {
            self.active_space = self.spaces[index.min(self.spaces.len() - 1)].id;
        }
        Some(space)
    }

    /// The favorite or pinned item with this ID.
    pub fn saved(&self, id: Id) -> Option<&Saved> {
        if let Some(favorite) = self.favorites.iter().find(|saved| saved.id == id) {
            return Some(favorite);
        }
        self.spaces
            .iter()
            .find_map(|space| find(&space.pinned, id))
            .and_then(|node| match node {
                Node::Item(saved) => Some(saved),
                Node::Folder { .. } => None,
            })
    }

    /// The space whose pinned list holds `id`, at any depth.
    pub fn space_of_node(&self, id: Id) -> Option<Id> {
        self.spaces
            .iter()
            .find(|space| find(&space.pinned, id).is_some())
            .map(|space| space.id)
    }

    pub fn node_mut(&mut self, id: Id) -> Option<&mut Node> {
        self.spaces
            .iter_mut()
            .find_map(|space| find_mut(&mut space.pinned, id))
    }

    /// Takes a pinned entry out of whichever space holds it.
    pub fn take_node(&mut self, id: Id) -> Option<Node> {
        self.spaces
            .iter_mut()
            .find_map(|space| take(&mut space.pinned, id))
    }

    /// Puts a pinned entry into `space` at `spot`. A spot that names nothing
    /// in that space means the end. Folders can't go inside themselves: the
    /// caller took the node out first, so its own ID is no longer there.
    pub fn put_node(&mut self, space: Id, node: Node, spot: Spot) {
        let Some(space) = self.space_mut(space) else {
            return;
        };
        if let Err(node) = insert(&mut space.pinned, node, spot) {
            space.pinned.push(node);
        }
    }

    pub fn take_favorite(&mut self, id: Id) -> Option<Saved> {
        let index = self.favorites.iter().position(|saved| saved.id == id)?;
        Some(self.favorites.remove(index))
    }

    /// Puts a favorite before `before`, or at the end.
    pub fn put_favorite(&mut self, saved: Saved, before: Option<Id>) {
        let index = before
            .and_then(|id| self.favorites.iter().position(|other| other.id == id))
            .unwrap_or(self.favorites.len());
        self.favorites.insert(index, saved);
    }

    /// Removes a folder and puts what it held where it was.
    pub fn dissolve_folder(&mut self, id: Id) {
        for space in &mut self.spaces {
            if dissolve(&mut space.pinned, id) {
                return;
            }
        }
    }
}

/// The pages a folder holds, at any depth.
pub fn item_count(children: &[Node]) -> usize {
    children
        .iter()
        .map(|node| match node {
            Node::Item(_) => 1,
            Node::Folder { children, .. } => item_count(children),
        })
        .sum()
}

/// The entries a pinned list shows, with their depth: a closed folder hides
/// what it holds.
pub fn visible(nodes: &[Node]) -> Vec<(usize, &Node)> {
    fn walk<'a>(nodes: &'a [Node], depth: usize, out: &mut Vec<(usize, &'a Node)>) {
        for node in nodes {
            out.push((depth, node));
            if let Node::Folder {
                open: true,
                children,
                ..
            } = node
            {
                walk(children, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(nodes, 0, &mut out);
    out
}

fn find(nodes: &[Node], id: Id) -> Option<&Node> {
    nodes.iter().find_map(|node| {
        if node.id() == id {
            return Some(node);
        }
        match node {
            Node::Folder { children, .. } => find(children, id),
            Node::Item(_) => None,
        }
    })
}

fn find_mut(nodes: &mut [Node], id: Id) -> Option<&mut Node> {
    for node in nodes.iter_mut() {
        if node.id() == id {
            return Some(node);
        }
        if let Node::Folder { children, .. } = node
            && let Some(found) = find_mut(children, id)
        {
            return Some(found);
        }
    }
    None
}

fn take(nodes: &mut Vec<Node>, id: Id) -> Option<Node> {
    if let Some(index) = nodes.iter().position(|node| node.id() == id) {
        return Some(nodes.remove(index));
    }
    nodes.iter_mut().find_map(|node| match node {
        Node::Folder { children, .. } => take(children, id),
        Node::Item(_) => None,
    })
}

/// Inserts at `spot`, or hands the node back when the spot isn't in
/// `nodes`.
fn insert(nodes: &mut Vec<Node>, node: Node, spot: Spot) -> Result<(), Node> {
    match spot {
        Spot::End => {
            nodes.push(node);
            Ok(())
        }
        Spot::Before(target) => {
            if let Some(index) = nodes.iter().position(|other| other.id() == target) {
                nodes.insert(index, node);
                return Ok(());
            }
            let mut node = node;
            for other in nodes.iter_mut() {
                if let Node::Folder { children, .. } = other {
                    match insert(children, node, spot) {
                        Ok(()) => return Ok(()),
                        Err(back) => node = back,
                    }
                }
            }
            Err(node)
        }
        Spot::Into(target) => {
            let mut node = node;
            for other in nodes.iter_mut() {
                if let Node::Folder {
                    id, children, open, ..
                } = other
                {
                    if *id == target {
                        children.push(node);
                        *open = true;
                        return Ok(());
                    }
                    match insert(children, node, spot) {
                        Ok(()) => return Ok(()),
                        Err(back) => node = back,
                    }
                }
            }
            Err(node)
        }
    }
}

fn dissolve(nodes: &mut Vec<Node>, id: Id) -> bool {
    if let Some(index) = nodes.iter().position(|node| node.id() == id) {
        if let Node::Folder { children, .. } = nodes.remove(index) {
            for (offset, child) in children.into_iter().enumerate() {
                nodes.insert(index + offset, child);
            }
        }
        return true;
    }
    nodes.iter_mut().any(|node| match node {
        Node::Folder { children, .. } => dissolve(children, id),
        Node::Item(_) => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: Id) -> Node {
        Node::Item(Saved {
            id,
            url: format!("https://example.com/{id}"),
            title: format!("Page {id}"),
        })
    }

    fn folder(id: Id, open: bool, children: Vec<Node>) -> Node {
        Node::Folder {
            id,
            title: format!("Folder {id}"),
            open,
            children,
        }
    }

    fn ids(nodes: &[(usize, &Node)]) -> Vec<(usize, Id)> {
        nodes
            .iter()
            .map(|(depth, node)| (*depth, node.id()))
            .collect()
    }

    fn layout_with(pinned: Vec<Node>) -> Layout {
        let mut layout = Layout {
            next_id: 100,
            ..Layout::default()
        };
        layout.spaces[0].pinned = pinned;
        layout
    }

    #[test]
    fn an_open_folder_shows_what_it_holds_one_level_deeper_and_a_closed_one_hides_it() {
        let pinned = vec![
            item(2),
            folder(3, true, vec![item(4), folder(5, false, vec![item(6)])]),
            item(7),
        ];
        assert_eq!(
            ids(&visible(&pinned)),
            vec![(0, 2), (0, 3), (1, 4), (1, 5), (0, 7)]
        );
        assert_eq!(item_count(&pinned), 4);
    }

    #[test]
    fn a_node_moves_before_another_at_any_depth_and_into_a_folder_which_opens() {
        let mut layout = layout_with(vec![
            item(2),
            folder(3, true, vec![item(4)]),
            folder(5, false, Vec::new()),
        ]);
        let space = layout.active_space;

        let node = layout.take_node(2).unwrap();
        layout.put_node(space, node, Spot::Before(4));
        let node = layout.take_node(3).unwrap();
        layout.put_node(space, node, Spot::Into(5));

        assert_eq!(
            layout.spaces[0].pinned,
            vec![folder(
                5,
                true,
                vec![folder(3, true, vec![item(2), item(4)])]
            )]
        );
    }

    #[test]
    fn a_spot_that_names_nothing_puts_the_node_at_the_end() {
        let mut layout = layout_with(vec![item(2)]);
        let space = layout.active_space;
        layout.put_node(space, item(9), Spot::Before(404));
        assert_eq!(layout.spaces[0].pinned, vec![item(2), item(9)]);
    }

    #[test]
    fn dissolving_a_folder_leaves_its_contents_in_its_place() {
        let mut layout = layout_with(vec![
            item(2),
            folder(3, false, vec![item(4), item(5)]),
            item(6),
        ]);
        layout.dissolve_folder(3);
        assert_eq!(
            layout.spaces[0].pinned,
            vec![item(2), item(4), item(5), item(6)]
        );
    }

    #[test]
    fn a_new_space_takes_an_unused_icon_and_color_and_the_last_space_stays() {
        let mut layout = Layout::default();
        let first = layout.active_space;
        assert_eq!(layout.remove_space(first), None);

        let second = layout.add_space();
        let space = layout.space(second).unwrap();
        assert_eq!(space.name, "Space 2");
        assert_eq!(space.icon, "code");
        assert_eq!((space.hue, space.accent_hue), SPACE_HUES[1]);

        layout.active_space = second;
        assert!(layout.remove_space(second).is_some());
        assert_eq!(layout.active_space, first);
    }

    #[test]
    fn saved_finds_favorites_and_pinned_items_but_not_folders() {
        let mut layout = layout_with(vec![folder(3, false, vec![item(4)])]);
        layout.favorites.push(Saved {
            id: 8,
            url: "https://mail.example.com/".into(),
            title: "Mail".into(),
        });
        assert_eq!(layout.saved(8).unwrap().title, "Mail");
        assert_eq!(layout.saved(4).unwrap().title, "Page 4");
        assert!(layout.saved(3).is_none());
        assert_eq!(layout.space_of_node(4), Some(layout.active_space));
    }

    #[test]
    fn a_layout_survives_saving_and_loading_and_a_bad_file_gives_a_first_start() {
        let dir = std::env::temp_dir().join(format!("jaal-sidebar-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = Layout::path(&dir);

        let mut layout = layout_with(vec![item(2), folder(3, true, vec![item(4)])]);
        layout.tabs = vec![Place::Today(1), Place::Pinned(2)];
        layout.save(&path).unwrap();
        assert_eq!(Layout::load(&path), layout);

        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Layout::load(&path), Layout::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
