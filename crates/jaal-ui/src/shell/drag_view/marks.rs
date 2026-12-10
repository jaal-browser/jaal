//! Where each sidebar row was laid out and where its spring draws it.

use crate::drag::{Dragged, Slot, SlotKind, Spring, Tile};
use crate::sidebar::Id;
use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, ScrollHandle, Window, point, px,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

/// Something in the sidebar whose place the last frame measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::shell) enum Mark {
    Row(Dragged),
    /// The gap in the pinned list or in Today.
    Gap,
    /// The gap among the favorites.
    TileGap,
    /// The space's name above its pinned list.
    Label,
    /// Today's heading and the New tab row.
    TodayTop,
    /// The room under Today's last tab.
    TodayEnd,
    /// The favorites' grid, or the drop zone that stands in for it.
    Favorites,
    /// A space's button in the foot.
    Space(Id),
}

impl Mark {
    /// In the scrolling lists. The favorites stay put above them.
    pub(super) fn scrolls(self) -> bool {
        matches!(
            self,
            Mark::Row(Dragged::Tab(_) | Dragged::Node(_))
                | Mark::Gap
                | Mark::Label
                | Mark::TodayTop
                | Mark::TodayEnd
        )
    }
}

/// Where each row sits, frame to frame, and where it is drawn.
#[derive(Default)]
pub(in crate::shell) struct Motion {
    frame: u64,
    last: Option<Instant>,
    /// Seconds since the last frame, for the springs.
    pub(super) dt: f32,
    /// Rows slide only while something is dragged and a moment after, so a
    /// sidebar resize or a scroll never lags behind the pointer.
    live: bool,
    springs: HashMap<Mark, Slid>,
    /// This frame's layout, in window DIPs, in the order prepainted.
    pub(super) marks: Vec<(Mark, Bounds<Pixels>)>,
    /// What each list row's place means for a drop beside it.
    pub(super) kinds: HashMap<Mark, SlotKind>,
    /// The lists' scroll. Springs in the lists work in the lists' own
    /// coordinates, so a scroll moves every row at once instead of springing
    /// them.
    pub scroll: ScrollHandle,
    /// The pressed row follows the pointer before the press becomes a drag.
    pub(super) nudge: Option<(Mark, Point<Pixels>)>,
    /// Where a dropped row starts its spring, in window DIPs: where the card
    /// carrying it was, so the row itself lands, as in Zen. Kept a couple of
    /// frames in case the row is first drawn a frame late.
    seeds: HashMap<Mark, (Point<Pixels>, u64)>,
    /// Dropped rows that started from a seed, until the motion goes quiet.
    seeded: HashSet<Mark>,
}

struct Slid {
    x: Spring,
    y: Spring,
    seen: u64,
    offset: Point<Pixels>,
}

impl Slid {
    pub(super) fn at(at: Point<f32>, frame: u64) -> Slid {
        Slid {
            x: Spring::at(at.x),
            y: Spring::at(at.y),
            seen: frame,
            offset: Point::default(),
        }
    }
}

/// How far the gap may jump and still slide: further, between lists, it
/// just appears.
const GAP_SLIDE_LIMIT: f32 = 120.;

impl Motion {
    pub(super) fn begin_frame(&mut self, live: bool) {
        let now = Instant::now();
        // The first frame after a quiet spell is one frame, not the spell.
        self.dt = self
            .last
            .map(|last| (now - last).as_secs_f32())
            .unwrap_or(0.)
            .min(0.02);
        self.last = Some(now);
        self.frame += 1;
        self.live = live && !crate::motion::reduced();
        if !self.live {
            self.springs.clear();
            self.seeds.clear();
            self.seeded.clear();
        }
        let frame = self.frame;
        self.seeds.retain(|_, (_, set)| *set + 3 > frame);
        self.marks.clear();
        self.kinds.clear();
    }

    /// Records where the layout put `mark` and returns how far from there it
    /// is drawn.
    pub(super) fn place(
        &mut self,
        mark: Mark,
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) -> Point<Pixels> {
        self.marks.push((mark, bounds));
        let nudge = match self.nudge {
            Some((pressed, by)) if pressed == mark => by,
            _ => Point::default(),
        };
        if !self.live {
            return nudge;
        }
        let scroll = if mark.scrolls() {
            self.scroll.offset()
        } else {
            Point::default()
        };
        let (sx, sy) = (f32::from(scroll.x), f32::from(scroll.y));
        let natural = point(
            f32::from(bounds.origin.x) - sx,
            f32::from(bounds.origin.y) - sy,
        );
        let (frame, dt) = (self.frame, self.dt);
        if let Some((seed, _)) = self.seeds.remove(&mark) {
            let start = point(f32::from(seed.x) - sx, f32::from(seed.y) - sy);
            self.springs.insert(mark, Slid::at(start, frame));
            self.seeded.insert(mark);
        }
        let slid = self
            .springs
            .entry(mark)
            .or_insert_with(|| Slid::at(natural, frame));
        let gap = matches!(mark, Mark::Gap | Mark::TileGap);
        if slid.seen + 1 < frame || (gap && (slid.y.position - natural.y).abs() > GAP_SLIDE_LIMIT) {
            // Not drawn last frame: it arrives where it is.
            *slid = Slid::at(natural, frame);
        } else {
            slid.x.step(natural.x, dt);
            slid.y.step(natural.y, dt);
        }
        slid.seen = frame;
        if slid.x.settled(natural.x) && slid.y.settled(natural.y) {
            *slid = Slid::at(natural, frame);
        } else {
            window.request_animation_frame();
        }
        slid.offset = point(
            px(slid.x.position - natural.x),
            px(slid.y.position - natural.y),
        );
        slid.offset + nudge
    }

    /// Starts `mark`'s spring at `at`, a window position, when it is next
    /// drawn.
    pub(super) fn seed(&mut self, mark: Mark, at: Point<Pixels>) {
        self.seeded.remove(&mark);
        self.seeds.insert(mark, (at, self.frame));
    }

    /// Whether `mark` was drawn from its seed: a dropped row that landed.
    pub(super) fn landed(&self, mark: Mark) -> bool {
        self.seeded.contains(&mark)
    }

    /// Whether `mark` is a dropped row, landed or about to be.
    pub(in crate::shell) fn landing(&self, mark: Mark) -> bool {
        self.seeded.contains(&mark) || self.seeds.contains_key(&mark)
    }

    /// Where `mark` was drawn last frame, its spring included.
    pub(in crate::shell) fn drawn(&self, mark: Mark) -> Option<Bounds<Pixels>> {
        let (_, bounds) = self.marks.iter().find(|(other, _)| *other == mark)?;
        let offset = self
            .springs
            .get(&mark)
            .map(|slid| slid.offset)
            .unwrap_or_default();
        Some(Bounds::new(bounds.origin + offset, bounds.size))
    }

    pub(super) fn mark_at(&self, at: Point<Pixels>, which: impl Fn(Mark) -> bool) -> Option<Mark> {
        self.marks
            .iter()
            .find(|(mark, bounds)| which(*mark) && bounds.contains(&at))
            .map(|(mark, _)| *mark)
    }

    /// The lists' rows top to bottom, for `drag::list_target`.
    pub(super) fn slots(&self) -> Vec<Slot> {
        let mut slots: Vec<Slot> = self
            .marks
            .iter()
            .filter_map(|(mark, bounds)| {
                let kind = match mark {
                    Mark::Gap => SlotKind::Gap,
                    Mark::Row(Dragged::Tab(_) | Dragged::Node(_))
                    | Mark::Label
                    | Mark::TodayTop
                    | Mark::TodayEnd => self.kinds.get(mark)?.clone(),
                    _ => return None,
                };
                Some(Slot {
                    kind,
                    top: bounds.top().into(),
                    bottom: bounds.bottom().into(),
                })
            })
            .collect();
        slots.sort_by(|a, b| a.top.total_cmp(&b.top));
        slots
    }

    pub(super) fn tiles(&self) -> Vec<Tile> {
        self.marks
            .iter()
            .filter_map(|(mark, bounds)| {
                let id = match mark {
                    Mark::Row(Dragged::Favorite(id)) => Some(*id),
                    Mark::TileGap => None,
                    _ => return None,
                };
                Some(Tile {
                    id,
                    left: bounds.left().into(),
                    top: bounds.top().into(),
                    right: bounds.right().into(),
                    bottom: bounds.bottom().into(),
                })
            })
            .collect()
    }
}

/// Draws its child where `Motion` says, and tells it where the layout put
/// the child.
pub(in crate::shell) struct Slide {
    pub(super) mark: Mark,
    pub(super) motion: Rc<RefCell<Motion>>,
    pub(super) child: AnyElement,
}

impl IntoElement for Slide {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Slide {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        // The child's own layout is this element's: Slide takes no room.
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let offset = self.motion.borrow_mut().place(self.mark, bounds, window);
        // The offset moves the child's hitboxes too, so the pointer meets
        // rows where they are drawn.
        window.with_element_offset(offset, |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}
