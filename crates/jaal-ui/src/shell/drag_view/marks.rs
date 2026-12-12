//! Where each sidebar row was laid out and where its spring draws it.

use super::super::sidebar_view::ROW;
use super::fold::LIST_GAP;
use crate::drag::{Dragged, SETTLE_SECS, Slot, SlotKind, Spring, Tile};
use crate::sidebar::Id;
use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, ScrollHandle, Window, point, px, size,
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

    /// The room `mark` takes where it was laid out at `bounds`: a list row's
    /// whole height, though an opening row is drawn shorter.
    fn room(self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        match self {
            Mark::Row(Dragged::Tab(_) | Dragged::Node(_)) => {
                Bounds::new(bounds.origin, size(bounds.size.width, px(ROW)))
            }
            _ => bounds,
        }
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
    /// Where the card that carries a dropped row is, in window DIPs, and the
    /// frame it was set in: the row's spring starts there. Kept a couple of
    /// frames in case the row is first drawn a frame late.
    seeds: HashMap<Mark, Seed>,
    /// Dropped rows, until the motion goes quiet.
    seeded: HashSet<Mark>,
    /// Dropped rows whose flight the card draws, and when they were dropped,
    /// until their springs settle and the card has grown into their size.
    /// They are laid out, hit and clicked at their places from the drop on,
    /// so a click right after a drop finds the row where it landed.
    carried: HashMap<Mark, Instant>,
    /// Where each of those is on its flight and the room it lands in, in
    /// window DIPs, as last prepainted: the card reads it while the frame's
    /// marks are empty.
    flights: HashMap<Mark, Bounds<Pixels>>,
    /// A drop that adds more rows than the gap held room for.
    opening: Option<Opening>,
}

/// Rows opening their room in the lists after a drop. The layout has every
/// row in its place from the drop on. The rows that were there before are
/// drawn going from where they were to those places, all on one curve, and
/// the new ones grow from nothing between them, so no row is ever drawn over
/// another.
struct Opening {
    since: Instant,
    /// How much of its room a new row has this frame, 0 to 1.
    t: f32,
    /// Where each row was drawn at the drop, in the lists' coordinates.
    from: HashMap<Mark, Point<f32>>,
    /// Going down the lists in a frame: how far off its place the last row
    /// from before the drop is drawn, and the room of the new rows since.
    above: f32,
    room: f32,
}

impl Opening {
    /// Where to draw `mark`, whose place is `natural`.
    fn at(&mut self, mark: Mark, natural: Point<f32>) -> Point<f32> {
        if let Some(from) = self.from.get(&mark) {
            let at = point(
                crate::motion::mix(from.x, natural.x, self.t),
                crate::motion::mix(from.y, natural.y, self.t),
            );
            self.above = at.y - natural.y;
            self.room = 0.;
            return at;
        }
        let closed = (self.room + LIST_GAP) * (1. - self.t);
        self.room += ROW + LIST_GAP;
        point(natural.x, natural.y + self.above - closed)
    }
}

struct Seed {
    at: Point<Pixels>,
    frame: u64,
    since: Instant,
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
            self.carried.clear();
            self.flights.clear();
            self.opening = None;
        }
        let length = crate::motion::duration(crate::motion::REORDER.duration);
        self.opening
            .take_if(|opening| opening.since.elapsed() >= length);
        if let Some(opening) = &mut self.opening {
            let t = opening.since.elapsed().as_secs_f32() / length.as_secs_f32();
            opening.t = crate::motion::REORDER.ease(t.min(1.)).clamp(0., 1.);
            (opening.above, opening.room) = (0., 0.);
        }
        let frame = self.frame;
        // A row that went away mid-flight has nowhere to land.
        let springs = &self.springs;
        self.carried
            .retain(|mark, _| springs.get(mark).is_some_and(|slid| slid.seen + 1 >= frame));
        self.seeds.retain(|_, seed| seed.frame + 3 > frame);
        self.marks.clear();
        self.kinds.clear();
    }

    /// Starts a spring where each row was last laid out.
    pub(super) fn hold(&mut self) {
        let (scroll, frame) = (self.scroll.offset(), self.frame);
        for (mark, bounds) in &self.marks {
            let by = if mark.scrolls() {
                scroll
            } else {
                Point::default()
            };
            let at = (bounds.origin - by).map(f32::from);
            self.springs
                .entry(*mark)
                .or_insert_with(|| Slid::at(at, frame));
        }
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
        if let Some(seed) = self.seeds.remove(&mark) {
            let start = point(f32::from(seed.at.x) - sx, f32::from(seed.at.y) - sy);
            self.springs.insert(mark, Slid::at(start, frame));
            self.seeded.insert(mark);
            // Out of the lists' view there is nothing to see it fly to, and
            // the card isn't clipped to the lists.
            if !mark.scrolls() || self.scroll.bounds().intersects(&mark.room(bounds)) {
                self.carried.insert(mark, seed.since);
            }
        }
        let opened = self
            .opening
            .as_mut()
            .filter(|_| mark.scrolls())
            .map(|opening| opening.at(mark, natural))
            .filter(|_| !self.carried.contains_key(&mark));
        let slid = self
            .springs
            .entry(mark)
            .or_insert_with(|| Slid::at(natural, frame));
        let gap = matches!(mark, Mark::Gap | Mark::TileGap);
        if let Some(at) = opened {
            *slid = Slid::at(at, frame);
        } else if slid.seen + 1 < frame
            || (gap && (slid.y.position - natural.y).abs() > GAP_SLIDE_LIMIT)
        {
            // Not drawn last frame: it arrives where it is.
            *slid = Slid::at(natural, frame);
        } else {
            slid.x.step(natural.x, dt);
            slid.y.step(natural.y, dt);
        }
        slid.seen = frame;
        if slid.x.settled(natural.x) && slid.y.settled(natural.y) {
            *slid = Slid::at(natural, frame);
            // The card grows on the clock, but the spring steps at most 20 ms
            // a frame, so at a fast frame rate a short flight settles first.
            // The card waits at the place until it is the row's size, or the
            // row would snap to it.
            let growing = self
                .carried
                .get(&mark)
                .is_some_and(|since| since.elapsed().as_secs_f32() < SETTLE_SECS);
            if growing {
                window.request_animation_frame();
            } else if self.carried.remove(&mark).is_some() {
                // The row shows from the next frame on, so ask for one.
                self.flights.remove(&mark);
                window.request_animation_frame();
            }
        } else {
            window.request_animation_frame();
        }
        slid.offset = point(
            px(slid.x.position - natural.x),
            px(slid.y.position - natural.y),
        );
        if self.carried.contains_key(&mark) {
            let place = mark.room(bounds);
            self.flights
                .insert(mark, Bounds::new(place.origin + slid.offset, place.size));
            nudge
        } else {
            slid.offset + nudge
        }
    }

    /// The row the card carries, which the card dropped at `at`, a window
    /// position, at `since`: the row stays at its place, hidden, while the
    /// card flies along its spring from there (`flight`) and grows into the
    /// row's size from `since` on.
    pub(super) fn carry(&mut self, mark: Mark, at: Point<Pixels>, since: Instant) {
        self.seeded.remove(&mark);
        self.carried.remove(&mark);
        self.flights.remove(&mark);
        let frame = self.frame;
        self.seeds.insert(mark, Seed { at, frame, since });
    }

    /// A dropped row that shows at its place at once.
    pub(super) fn land(&mut self, mark: Mark) {
        self.carried.remove(&mark);
        self.flights.remove(&mark);
        self.seeded.insert(mark);
    }

    /// The rows this drop adds to the lists open their room as they land.
    /// Called before the next frame, while the marks are still the rows as
    /// they were.
    pub(super) fn open(&mut self) {
        let scroll = self.scroll.offset();
        let from = self
            .marks
            .iter()
            .filter(|(mark, _)| mark.scrolls())
            .filter_map(|(mark, _)| {
                let at = self.drawn(*mark)?.origin - scroll;
                Some((*mark, at.map(f32::from)))
            })
            .collect();
        self.opening = Some(Opening {
            since: Instant::now(),
            t: 0.,
            from,
            above: 0.,
            room: 0.,
        });
    }

    /// How much of its height a row that opens its room has, 0 to 1.
    pub(in crate::shell) fn opened(&self, mark: Mark) -> Option<f32> {
        let opening = self.opening.as_ref()?;
        (!opening.from.contains_key(&mark)).then_some(opening.t)
    }

    /// Whether rows are opening, so frames must keep coming.
    pub(super) fn opening(&self) -> bool {
        self.opening.is_some()
    }

    /// A new drag takes over from a landing: the rows go on from where they
    /// are drawn, on their own springs.
    pub(super) fn interrupt(&mut self) {
        self.seeds.clear();
        self.carried.clear();
        self.flights.clear();
        self.opening = None;
    }

    /// Whether `mark` is a dropped row, landed or about to be.
    pub(in crate::shell) fn landing(&self, mark: Mark) -> bool {
        self.seeded.contains(&mark) || self.seeds.contains_key(&mark)
    }

    /// Whether the card draws `mark` now, so the row itself is hidden: its
    /// flight hasn't started or the card hasn't landed.
    pub(in crate::shell) fn in_card(&self, mark: Mark) -> bool {
        self.carried.contains_key(&mark) || self.seeds.contains_key(&mark)
    }

    /// Where the card draws `mark` on its flight, and the size of the room
    /// it lands in. None until the flight starts, in the first frame after
    /// the drop.
    pub(super) fn flight(&self, mark: Mark) -> Option<Bounds<Pixels>> {
        self.flights.get(&mark).copied()
    }

    /// The row a press on `mark` picks up: where it was drawn last frame,
    /// or its place while the card still flies it in.
    pub(super) fn pressed(&self, mark: Mark) -> Option<Bounds<Pixels>> {
        let drawn = if self.carried.contains_key(&mark) {
            self.marks.iter().find(|(other, _)| *other == mark)?.1
        } else {
            self.drawn(mark)?
        };
        Some(mark.room(drawn))
    }

    /// Where `mark` was drawn last frame, its spring included.
    pub(in crate::shell) fn drawn(&self, mark: Mark) -> Option<Bounds<Pixels>> {
        let (_, bounds) = self.marks.iter().find(|(other, _)| *other == mark)?;
        let offset = self
            .springs
            .get(&mark)
            // Today's heading is only measured during a drag.
            .filter(|slid| slid.seen == self.frame)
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
