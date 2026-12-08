//! Dragging and selecting rows in the sidebar, drawn. drag.rs has the rules:
//! where rows land and which are selected.
//!
//! GPUI's own drag and drop draws a separate picture at the pointer and
//! leaves the lists still. This one moves the rows themselves: a press picks
//! the rows up, they leave their lists, the lists open a gap where they would
//! land, and every row slides to its place on a spring. A row learns where
//! the layout put it as it is prepainted (`Slide`), in the same frame, and is
//! drawn where its spring is, so a change of order never jumps.

use super::Shell;
use super::library_ops::ToastAction;
use crate::drag::{self, Allowed, Dragged, Slot, SlotKind, Spring, Target, Tile};
use crate::log;
use crate::menu::{Action, Entry};
use crate::sidebar::{Id, Node, Place, Spot};
use crate::{icons, motion};
use gpui::{
    AnyElement, App, Bounds, BoxShadow, Context, DispatchPhase, Element, ElementId, FontWeight,
    GlobalElementId, InspectorElementId, IntoElement, KeyDownEvent, LayoutId, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage,
    ScrollHandle, SharedString, Size, Window, anchored, canvas, deferred, div, point, prelude::*,
    px,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something in the sidebar whose place the last frame measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Mark {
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
    fn scrolls(self) -> bool {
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
pub(super) struct Motion {
    frame: u64,
    last: Option<Instant>,
    /// Seconds since the last frame, for the springs.
    dt: f32,
    /// Rows slide only while something is dragged and a moment after, so a
    /// sidebar resize or a scroll never lags behind the pointer.
    live: bool,
    springs: HashMap<Mark, Slid>,
    /// Where rows about to appear start from, in window DIPs: the dropped
    /// card.
    seeds: HashMap<Mark, (Point<f32>, Instant)>,
    /// This frame's layout, in window DIPs, in the order prepainted.
    marks: Vec<(Mark, Bounds<Pixels>)>,
    /// What each list row's place means for a drop beside it.
    kinds: HashMap<Mark, SlotKind>,
    /// The lists' scroll. Springs in the lists work in the lists' own
    /// coordinates, so a scroll moves every row at once instead of springing
    /// them.
    pub scroll: ScrollHandle,
    /// The pressed row follows the pointer before the press becomes a drag.
    nudge: Option<(Mark, Point<Pixels>)>,
}

struct Slid {
    x: Spring,
    y: Spring,
    seen: u64,
    offset: Point<Pixels>,
}

impl Slid {
    fn at(at: Point<f32>, frame: u64) -> Slid {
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
    fn begin_frame(&mut self, live: bool) {
        let now = Instant::now();
        // The first frame after a quiet spell is one frame, not the spell.
        self.dt = self
            .last
            .map(|last| (now - last).as_secs_f32())
            .unwrap_or(0.)
            .min(0.02);
        self.last = Some(now);
        self.frame += 1;
        self.live = live;
        if !live {
            self.springs.clear();
        }
        self.seeds
            .retain(|_, (_, at)| at.elapsed() < Duration::from_secs(1));
        self.marks.clear();
        self.kinds.clear();
    }

    /// Records where the layout put `mark` and returns how far from there it
    /// is drawn.
    fn place(&mut self, mark: Mark, bounds: Bounds<Pixels>, window: &mut Window) -> Point<Pixels> {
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
        let seed = self
            .seeds
            .remove(&mark)
            .map(|(at, _)| point(at.x - sx, at.y - sy));
        let slid = self
            .springs
            .entry(mark)
            .or_insert_with(|| Slid::at(natural, frame));
        let gap = matches!(mark, Mark::Gap | Mark::TileGap);
        if let Some(seed) = seed {
            *slid = Slid::at(seed, frame);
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
        } else {
            window.request_animation_frame();
        }
        slid.offset = point(
            px(slid.x.position - natural.x),
            px(slid.y.position - natural.y),
        );
        slid.offset + nudge
    }

    fn seed(&mut self, mark: Mark, at: Point<f32>) {
        self.seeds.insert(mark, (at, Instant::now()));
    }

    /// Where `mark` was drawn last frame, its spring included.
    fn drawn(&self, mark: Mark) -> Option<Bounds<Pixels>> {
        let (_, bounds) = self.marks.iter().find(|(other, _)| *other == mark)?;
        let offset = self
            .springs
            .get(&mark)
            .map(|slid| slid.offset)
            .unwrap_or_default();
        Some(Bounds::new(bounds.origin + offset, bounds.size))
    }

    fn mark_at(&self, at: Point<Pixels>, which: impl Fn(Mark) -> bool) -> Option<Mark> {
        self.marks
            .iter()
            .find(|(mark, bounds)| which(*mark) && bounds.contains(&at))
            .map(|(mark, _)| *mark)
    }

    /// The lists' rows top to bottom, for `drag::list_target`.
    fn slots(&self) -> Vec<Slot> {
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

    fn tiles(&self) -> Vec<Tile> {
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
pub(super) struct Slide {
    mark: Mark,
    motion: Rc<RefCell<Motion>>,
    child: AnyElement,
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

/// What the lifted card shows.
#[derive(Clone)]
pub(super) struct Card {
    title: SharedString,
    url: String,
    image: Option<Arc<RenderImage>>,
    /// A folder's color, for a folder's icon.
    folder: Option<crate::sidebar::FolderColor>,
    /// A favorite's tile rather than a row.
    tile: bool,
}

/// A press on a row, and the drag it becomes once the pointer moves.
pub(super) struct Lift {
    pressed: Dragged,
    /// What moves, in the order shown.
    rows: Vec<Dragged>,
    start: Point<Pixels>,
    pointer: Point<Pixels>,
    /// The pointer's place on the pressed row.
    grab: Point<Pixels>,
    size: Size<Pixels>,
    lifted: Option<Instant>,
    target: Option<Target>,
    /// A closed folder or another space under the pointer, since when.
    hover: Option<(Target, Instant)>,
    from_space: Id,
    card: Card,
}

#[derive(Default)]
pub(super) struct DragView {
    pub motion: Rc<RefCell<Motion>>,
    lift: Option<Lift>,
    /// Dropped rows put their lifted look down over a moment.
    settling: HashMap<Dragged, Instant>,
    /// The card fading out after its rows went to another space.
    leaving: Option<(Lift, Instant)>,
    live_until: Option<Instant>,
    /// How far the lists were scrolled and where the favorites were, as
    /// last logged.
    logged: Option<(i32, Option<i32>)>,
}

/// How long rows keep sliding after a drop.
const SETTLE_TIME: Duration = Duration::from_millis(600);
const LEAVE_SECS: f32 = 0.16;

impl Shell {
    // State -------------------------------------------------------------

    /// Rows are lifted and the lists show where they would land.
    pub(super) fn dragging(&self) -> bool {
        self.drag
            .lift
            .as_ref()
            .is_some_and(|lift| lift.lifted.is_some())
    }

    /// The lifted rows; empty while nothing is.
    pub(super) fn lifted_rows(&self) -> HashSet<Dragged> {
        match &self.drag.lift {
            Some(lift) if lift.lifted.is_some() => lift.rows.iter().copied().collect(),
            _ => HashSet::new(),
        }
    }

    pub(super) fn drop_target(&self) -> Option<Target> {
        self.drag
            .lift
            .as_ref()
            .filter(|lift| lift.lifted.is_some())
            .and_then(|lift| lift.target)
    }

    /// How lifted a just-dropped row still looks, 1 down to 0.
    pub(super) fn settle_lift(&self, row: Dragged) -> Option<f32> {
        let at = self.drag.settling.get(&row)?;
        let t = at.elapsed().as_secs_f32() / drag::SETTLE_SECS;
        (t < 1.).then(|| 1. - motion::ease_out(t))
    }

    /// The rows of the active space in the order shown: pinned (inside open
    /// folders), then Today.
    pub(super) fn row_order(&self) -> Vec<Dragged> {
        let space = self.layout.active();
        crate::sidebar::visible(&space.pinned)
            .into_iter()
            .map(|(_, node)| Dragged::Node(node.id()))
            .chain(self.today_tabs(space.id).into_iter().map(Dragged::Tab))
            .collect()
    }

    /// The active tab's row, where a Shift range starts when nothing was
    /// clicked.
    fn active_selectable(&self) -> Option<Dragged> {
        let tab = self.active?;
        match self.places.get(&tab)? {
            Place::Today(_) => Some(Dragged::Tab(tab)),
            Place::Pinned(id) => Some(Dragged::Node(*id)),
            Place::Favorite(_) => None,
        }
    }

    // Rendering ---------------------------------------------------------

    /// A list row that slides to its place.
    pub(super) fn slide(&self, mark: Mark, child: AnyElement) -> AnyElement {
        Slide {
            mark,
            motion: self.drag.motion.clone(),
            child,
        }
        .into_any_element()
    }

    /// What a drop beside `mark` means, for this frame's hit tests.
    pub(super) fn mark_kind(&self, mark: Mark, kind: SlotKind) {
        self.drag.motion.borrow_mut().kinds.insert(mark, kind);
    }

    /// Records where its parent is drawn. The parent must be `relative`.
    pub(super) fn measure(&self, mark: Mark) -> impl IntoElement {
        let motion = self.drag.motion.clone();
        canvas(
            move |bounds, _, _| motion.borrow_mut().marks.push((mark, bounds)),
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Once a frame, before the lists: the springs' clock, the scroll near
    /// an edge, and the beats that open a folder or show a space.
    pub(super) fn drag_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let dt = self.drag.motion.borrow().dt.max(1. / 120.);
        if self.dragging() {
            self.auto_scroll(dt, window);
            self.hover_beat(now, window, cx);
            if self
                .drag
                .lift
                .as_ref()
                .and_then(|lift| lift.lifted)
                .is_some_and(|at| at.elapsed().as_secs_f32() < drag::LIFT_SECS)
            {
                window.request_animation_frame();
            }
        }
        self.drag
            .settling
            .retain(|_, at| at.elapsed().as_secs_f32() < drag::SETTLE_SECS);
        if self
            .drag
            .leaving
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed().as_secs_f32() >= LEAVE_SECS)
        {
            self.drag.leaving = None;
        }
        if !self.drag.settling.is_empty() || self.drag.leaving.is_some() {
            window.request_animation_frame();
        }
        // The sidebar checks read that the favorites stay put while the
        // lists scroll under them.
        let placed = {
            let motion = self.drag.motion.borrow();
            let scrolled = (-f32::from(motion.scroll.offset().y)).round() as i32;
            let favorites = motion
                .marks
                .iter()
                .find(|(mark, _)| *mark == Mark::Favorites)
                .map(|(_, bounds)| f32::from(bounds.top()).round() as i32);
            (scrolled, favorites)
        };
        if self.drag.logged != Some(placed) {
            self.drag.logged = Some(placed);
            log(&format!(
                "ui: lists scrolled {}, favorites at {:?}",
                placed.0, placed.1
            ));
        }
        let live =
            self.drag.lift.is_some() || self.drag.live_until.is_some_and(|until| now < until);
        self.drag.motion.borrow_mut().begin_frame(live);
        if !self.selection.is_empty() {
            let order = self.row_order();
            self.selection.retain(&order);
        }
    }

    fn auto_scroll(&mut self, dt: f32, window: &mut Window) {
        let Some(lift) = &self.drag.lift else {
            return;
        };
        let scroll = self.drag.motion.borrow().scroll.clone();
        let viewport = scroll.bounds();
        let speed = drag::scroll_speed(
            lift.pointer.y.into(),
            viewport.top().into(),
            viewport.bottom().into(),
        );
        if speed == 0. {
            return;
        }
        let offset = scroll.offset();
        let lowest = -f32::from(scroll.max_offset().height);
        let y = (f32::from(offset.y) - speed * dt).clamp(lowest, 0.);
        if y != f32::from(offset.y) {
            scroll.set_offset(point(offset.x, px(y)));
            self.retarget();
            window.request_animation_frame();
        }
    }

    fn hover_beat(&mut self, now: Instant, window: &mut Window, cx: &mut Context<Self>) {
        let Some((target, since)) = self.drag.lift.as_ref().and_then(|lift| lift.hover) else {
            return;
        };
        let waited = (now - since).as_secs_f32();
        match target {
            Target::Into(folder) if waited >= drag::FOLDER_OPEN_SECS => {
                if let Some(Node::Folder { open, .. }) = self.layout.node_mut(folder)
                    && !*open
                {
                    log(&format!("ui: drag opens folder {folder}"));
                    *open = true;
                }
                self.end_hover();
            }
            Target::Space(space) if waited >= drag::SPACE_SWITCH_SECS => {
                log(&format!("ui: drag shows space {space}"));
                self.set_active_space(space, false, cx);
                self.end_hover();
            }
            _ => window.request_animation_frame(),
        }
    }

    fn end_hover(&mut self) {
        if let Some(lift) = &mut self.drag.lift {
            lift.hover = None;
        }
    }

    /// The listeners that follow the pointer anywhere once a row is
    /// pressed, and the lifted card.
    pub(super) fn render_drag_layer(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut layer = Vec::new();
        {
            // Registered every frame, not only once a row is pressed: a quick
            // click's button-up can arrive before the frame after the press
            // is painted, and would leave the press hanging.
            let shell = cx.entity().downgrade();
            layer.push(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        // Window-wide, so the drag goes on outside the row
                        // and, with Windows' capture, outside the sidebar.
                        let moves = shell.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = moves.update(cx, |this, cx| this.drag_moved(event, cx));
                            }
                        });
                        let ups = shell.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture && event.button == MouseButton::Left
                            {
                                let _ = ups.update(cx, |this, cx| this.drag_released(cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_0()
                .into_any_element(),
            );
        }
        if let Some(lift) = self.drag.lift.as_ref().filter(|lift| lift.lifted.is_some()) {
            let t = lift
                .lifted
                .map(|at| motion::ease_out(at.elapsed().as_secs_f32() / drag::LIFT_SECS))
                .unwrap_or(0.);
            layer.push(self.render_card(lift, t, 1.));
        }
        if let Some((lift, at)) = &self.drag.leaving {
            let t = (at.elapsed().as_secs_f32() / LEAVE_SECS).clamp(0., 1.);
            layer.push(self.render_card(lift, 1. - t * 0.6, 1. - motion::ease_out(t)));
        }
        layer
    }

    /// The lifted rows: the pressed one on top of the others, with how many
    /// there are. `lift` runs 0 to 1 as it rises.
    fn render_card(&self, lift: &Lift, lift_t: f32, opacity: f32) -> AnyElement {
        let theme = &self.theme;
        let scale = 1. + (drag::LIFT_SCALE - 1.) * lift_t.clamp(0., 1.);
        let width = f32::from(lift.size.width) * scale;
        let height = f32::from(lift.size.height) * scale;
        // It rises off the row a little to the right and up, as the
        // design's `.row.drag` does, so the row's place shows under it.
        let t = lift_t.clamp(0., 1.);
        let origin = point(
            lift.pointer.x - lift.grab.x * scale + px(drag::LIFT_SHIFT.0 * t),
            lift.pointer.y - lift.grab.y * scale + px(drag::LIFT_SHIFT.1 * t),
        );
        let card = &lift.card;
        let count = lift.rows.len();
        let face = div()
            .absolute()
            .top_0()
            .left_0()
            .w(px(width))
            .h(px(height))
            .flex()
            .items_center()
            .when(card.tile, |face| face.justify_center().rounded(px(11.)))
            .when(!card.tile, |face| {
                face.px(px(9.)).gap(px(9.)).rounded(px(10.))
            })
            .bg(theme.raised)
            .shadow(lifted_shadow(theme, lift_t))
            .font_family(crate::theme::FONT)
            .text_size(px(super::sidebar_view::ROW_TEXT))
            .text_color(theme.ink)
            .child(match card.folder {
                Some(color) => {
                    crate::space_icon::folder(theme.folder(color), false, 16.).into_any_element()
                }
                None => self.favicons.render_page(
                    "drag",
                    &card.url,
                    card.image.as_ref(),
                    theme.ink_3,
                    16.,
                ),
            })
            .when(!card.tile, |face| {
                face.child(div().flex_1().truncate().child(card.title.clone()))
            })
            .when(count > 1, |face| {
                face.child(
                    div()
                        .flex_none()
                        .min_w(px(18.))
                        .h(px(18.))
                        .px(px(5.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(theme.accent)
                        .text_color(theme.on_accent)
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(count.to_string()),
                )
            });
        // Behind it, the edges of the others, as a stack.
        let behind = (1..count.min(3)).rev().map(|depth| {
            let inset = 5. * depth as f32;
            div()
                .absolute()
                .top(px(3. * depth as f32))
                .left(px(inset))
                .w(px(width - inset * 2.))
                .h(px(height))
                .rounded(px(10.))
                .bg(theme.raised)
                .opacity(1. - 0.3 * depth as f32)
                .shadow(theme.raised_shadow.clone())
                .into_any_element()
        });
        deferred(
            anchored().position(origin).snap_to_window().child(
                div()
                    .relative()
                    .w(px(width))
                    .h(px(height))
                    .opacity(opacity)
                    .children(behind)
                    .child(face),
            ),
        )
        .with_priority(2)
        .into_any_element()
    }

    // Pointer -----------------------------------------------------------

    /// A left press on a row: it may become a click or a drag.
    pub(super) fn press_row(
        &mut self,
        row: Dragged,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A rename stays open until Enter or Esc, so only the row being
        // renamed is held: its name field takes the press.
        let renamed = self
            .renaming
            .as_ref()
            .is_some_and(|(id, _, _)| row == Dragged::Node(*id));
        if self.dragging() || renamed {
            return;
        }
        // Esc and Shift+arrows reach the sidebar from here on.
        if !self.focus_handle.is_focused(window) {
            window.focus(&self.focus_handle);
        }
        let drawn = self.drag.motion.borrow().drawn(Mark::Row(row));
        let bounds = drawn.unwrap_or(Bounds::new(
            event.position,
            gpui::size(px(180.), px(super::sidebar_view::ROW)),
        ));
        let order = self.row_order();
        let rows = drag::picked_up(row, &self.selection, &order, |id| {
            self.layout.descendants(id)
        });
        let Some(card) = self.card_for(row) else {
            return;
        };
        self.drag.lift = Some(Lift {
            pressed: row,
            rows,
            start: event.position,
            pointer: event.position,
            grab: event.position - bounds.origin,
            size: bounds.size,
            lifted: None,
            target: None,
            hover: None,
            from_space: self.layout.active_space,
            card,
        });
        cx.notify();
    }

    fn card_for(&self, row: Dragged) -> Option<Card> {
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

    fn drag_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(lift) = &mut self.drag.lift else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            // The button went up where no one saw it.
            self.finish_drag(false, cx);
            return;
        }
        lift.pointer = event.position;
        if lift.lifted.is_none() {
            let moved = event.position - lift.start;
            if f32::from(moved.x).hypot(f32::from(moved.y)) < drag::THRESHOLD {
                self.drag.motion.borrow_mut().nudge = Some((Mark::Row(lift.pressed), moved));
                cx.notify();
                return;
            }
            self.lift_rows();
        }
        self.retarget();
        // Nothing under the pointer reacts while rows are carried.
        cx.stop_propagation();
        cx.notify();
    }

    fn lift_rows(&mut self) {
        let today = self.today_tabs(self.layout.active_space);
        let favorites: Vec<Id> = self.layout.favorites.iter().map(|saved| saved.id).collect();
        let pinned = self.layout.active().pinned.clone();
        let Some(lift) = &mut self.drag.lift else {
            return;
        };
        let dragged: HashSet<Dragged> = lift.rows.iter().copied().collect();
        lift.lifted = Some(Instant::now());
        lift.target = drag::home(lift.rows[0], &today, &pinned, &favorites, &dragged);
        self.drag.motion.borrow_mut().nudge = None;
        if !self.selection.contains(lift.pressed) {
            self.selection.clear();
        }
        log(&format!("ui: drag lifted {} rows", lift.rows.len()));
    }

    /// Where the lifted rows would land with the pointer where it is.
    fn retarget(&mut self) {
        let active = self.layout.active_space;
        let folders = self.lifted_has_folder();
        let Some(lift) = &mut self.drag.lift else {
            return;
        };
        let motion = self.drag.motion.borrow();
        let pointer = lift.pointer;
        let favorites_only = lift
            .rows
            .iter()
            .all(|row| matches!(row, Dragged::Favorite(_)));
        let allowed = Allowed {
            today: !folders,
            pinned: true,
        };
        let target = if let Some(Mark::Space(space)) =
            motion.mark_at(pointer, |mark| matches!(mark, Mark::Space(_)))
        {
            (!favorites_only).then_some(Target::Space(space))
        } else if motion
            .mark_at(pointer, |mark| mark == Mark::Favorites)
            .is_some()
        {
            (!folders).then(|| {
                drag::favorite_target(
                    &motion.tiles(),
                    pointer.x.into(),
                    pointer.y.into(),
                    lift.target.filter(|target| target.is_favorites()),
                )
            })
        } else {
            let middle = f32::from(pointer.y - lift.grab.y) + f32::from(lift.size.height) / 2.;
            let left = f32::from(pointer.x - motion.scroll.bounds().left());
            drag::list_target(&motion.slots(), middle, left, lift.target, allowed)
        };
        if target != lift.target {
            lift.hover = match target {
                Some(Target::Into(_)) => Some((target.unwrap(), Instant::now())),
                Some(Target::Space(space)) if space != active => {
                    Some((target.unwrap(), Instant::now()))
                }
                _ => None,
            };
            lift.target = target;
        }
    }

    pub(super) fn lifted_has_folder(&self) -> bool {
        self.drag.lift.as_ref().is_some_and(|lift| {
            lift.rows.iter().any(|row| {
                matches!(row, Dragged::Node(id) if matches!(self.layout.node(*id), Some(Node::Folder { .. })))
            })
        })
    }

    fn drag_released(&mut self, cx: &mut Context<Self>) {
        let lifted = self.dragging();
        self.finish_drag(true, cx);
        if lifted {
            // The release is the drop, not a click on the row under it.
            cx.stop_propagation();
        }
    }

    /// Ends a press. Lifted rows land on the target when `drop`, or go back
    /// where they were.
    pub(super) fn finish_drag(&mut self, drop: bool, cx: &mut Context<Self>) {
        let Some(lift) = self.drag.lift.take() else {
            return;
        };
        self.drag.motion.borrow_mut().nudge = None;
        cx.notify();
        if lift.lifted.is_none() {
            return;
        }
        let now = Instant::now();
        self.drag.live_until = Some(now + SETTLE_TIME);
        let target = if drop { lift.target } else { None };
        let landed: Vec<Dragged> = match target {
            Some(target) => {
                log(&format!(
                    "ui: dropped {} rows on {target:?}",
                    lift.rows.len()
                ));
                let landed = lift
                    .rows
                    .iter()
                    .filter_map(|row| self.drop_on(target, *row, cx))
                    .collect();
                self.save_layout();
                landed
            }
            None => {
                log("ui: drag cancelled");
                lift.rows.clone()
            }
        };
        // The rows come down from where the card was, each to its place.
        let at = point(
            f32::from(lift.pointer.x - lift.grab.x),
            f32::from(lift.pointer.y - lift.grab.y),
        );
        {
            let mut motion = self.drag.motion.borrow_mut();
            for row in &landed {
                motion.seed(Mark::Row(*row), at);
                self.drag.settling.insert(*row, now);
            }
        }
        if self.layout.active_space != lift.from_space {
            if target.is_none() {
                self.set_active_space(lift.from_space, false, cx);
            } else if self
                .active
                .and_then(|tab| self.places.get(&tab).copied())
                .and_then(|place| self.space_of(place))
                .is_some_and(|space| space != self.layout.active_space)
            {
                // The page follows the space the rows were carried to.
                let space = self.layout.active_space;
                self.set_active_space(space, true, cx);
            }
        }
        if matches!(target, Some(Target::Space(_))) {
            self.drag.leaving = Some((lift, now));
        } else if drop && landed.len() > 1 {
            let order = self.row_order();
            self.selection.set(
                landed
                    .into_iter()
                    .filter(|row| order.contains(row))
                    .collect(),
            );
        }
    }

    // Selection ---------------------------------------------------------

    /// A click on a row with Ctrl or Shift selects; a plain click clears the
    /// selection and is the row's own click. True when it selected.
    pub(super) fn click_row(
        &mut self,
        row: Dragged,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        if modifiers.secondary() && row.section() != drag::Section::Favorites {
            self.selection.toggle(row);
        } else if modifiers.shift && row.section() != drag::Section::Favorites {
            let order = self.row_order();
            let active = self.active_selectable();
            self.selection.extend(row, &order, active);
        } else {
            if !self.selection.is_empty() {
                cx.notify();
            }
            self.selection.click(row);
            return false;
        }
        log(&format!("ui: {} rows selected", self.selection.len()));
        cx.notify();
        true
    }

    /// Esc, and Shift+Up and Shift+Down while the sidebar has the keyboard.
    pub(super) fn sidebar_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        if key == "escape" {
            if self.dragging() {
                self.finish_drag(false, cx);
                cx.stop_propagation();
            } else if !self.selection.is_empty() && self.focus_handle.is_focused(window) {
                self.selection.clear();
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        let plain_shift =
            modifiers.shift && !modifiers.control && !modifiers.alt && !modifiers.platform;
        if (key == "up" || key == "down") && plain_shift && self.focus_handle.is_focused(window) {
            let order = self.row_order();
            let active = self.active_selectable();
            self.selection.step(key == "down", &order, active);
            log(&format!("ui: {} rows selected", self.selection.len()));
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// The selected rows, a folder's own rows left to the folder.
    fn selected_rows(&self) -> Vec<Dragged> {
        let order = self.row_order();
        let Some(first) = self.selection.ordered(&order).first().copied() else {
            return Vec::new();
        };
        drag::picked_up(first, &self.selection, &order, |id| {
            self.layout.descendants(id)
        })
    }

    /// The menu for a right-click on a row that is part of a selection.
    pub(super) fn selection_menu(&self) -> Vec<Entry> {
        let rows = self.selected_rows();
        let count = rows.len();
        let today = rows.iter().any(|row| matches!(row, Dragged::Tab(_)));
        let mut entries = vec![Entry::item(
            Some(icons::FOLDER),
            format!("New folder with {count} tabs"),
            Action::FolderFromSelection,
        )];
        let space = self.layout.active_space;
        let others: Vec<Entry> = self
            .layout
            .spaces
            .iter()
            .filter(|other| other.id != space)
            .map(|other| {
                Entry::item(
                    Some(crate::space_icon::menu_icon(&other.icon)),
                    other.name.clone(),
                    Action::MoveSelectionToSpace(other.id),
                )
            })
            .collect();
        if !others.is_empty() {
            entries.push(Entry::submenu(Some(icons::SPACES), "Move to space", others));
        }
        entries.push(if today {
            Entry::item(Some(icons::PIN), "Pin", Action::PinSelection)
        } else {
            Entry::item(Some(icons::PIN), "Unpin", Action::UnpinSelection)
        });
        entries.push(Entry::item(
            Some(icons::STAR),
            "Add to favorites",
            Action::FavoriteSelection,
        ));
        entries.push(Entry::Separator);
        entries.push(Entry::item(
            Some(icons::LINK),
            "Copy links",
            Action::CopyLink(self.selection_links()),
        ));
        entries.push(
            Entry::item(
                Some(icons::CLOSE),
                format!("Close {count} tabs"),
                Action::CloseSelection,
            )
            .with_shortcut(crate::shortcut_label("Ctrl+W")),
        );
        entries
    }

    fn selection_links(&self) -> String {
        self.selected_rows()
            .into_iter()
            .filter_map(|row| match row {
                Dragged::Tab(tab) => self.row_for(tab).map(|row| row.url.clone()),
                Dragged::Node(id) | Dragged::Favorite(id) => {
                    self.layout.saved(id).map(|saved| saved.url.clone())
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Carries out a selection menu item: each row is dropped where the
    /// item says, in the order shown.
    pub(super) fn run_selection_action(&mut self, action: &Action, cx: &mut Context<Self>) {
        let rows = self.selected_rows();
        match action {
            Action::FolderFromSelection => {
                let (id, folder) = self.new_folder();
                let space = self.layout.active_space;
                // Where the first pinned row was, or the end of the list.
                let spot = rows
                    .iter()
                    .find_map(|row| match row {
                        Dragged::Node(id) => Some(Spot::Before(*id)),
                        _ => None,
                    })
                    .unwrap_or(Spot::End);
                self.layout.put_node(space, folder, spot);
                for row in &rows {
                    self.drop_on(Target::Into(id), *row, cx);
                }
                log(&format!("ui: new folder with {} rows", rows.len()));
                self.start_rename(id, cx);
            }
            Action::MoveSelectionToSpace(space) => {
                for row in &rows {
                    self.drop_on(Target::Space(*space), *row, cx);
                }
            }
            Action::PinSelection => {
                for row in rows.iter().filter(|row| matches!(row, Dragged::Tab(_))) {
                    self.drop_on(Target::PINNED_END, *row, cx);
                }
            }
            Action::UnpinSelection => {
                for row in &rows {
                    if let Dragged::Node(id) = row
                        && matches!(self.layout.node(*id), Some(Node::Item(_)))
                    {
                        self.drop_on(Target::TodayEnd, *row, cx);
                    }
                }
            }
            Action::FavoriteSelection => {
                for row in &rows {
                    if !matches!(row, Dragged::Node(id) if matches!(self.layout.node(*id), Some(Node::Folder { .. })))
                    {
                        self.drop_on(Target::FavoritesEnd, *row, cx);
                    }
                }
            }
            Action::CloseSelection => self.close_selection(cx),
            _ => {}
        }
        self.selection.clear();
    }

    /// Closes the selected rows' tabs. Today's go to the Library, and a
    /// toast can bring them back.
    pub(super) fn close_selection(&mut self, cx: &mut Context<Self>) {
        let rows = self.selected_rows();
        let mut today = Vec::new();
        let mut pinned = Vec::new();
        for row in rows {
            match row {
                Dragged::Tab(tab) => today.push(tab),
                Dragged::Node(id) if matches!(self.layout.node(id), Some(Node::Item(_))) => {
                    pinned.push(id)
                }
                Dragged::Node(_) | Dragged::Favorite(_) => {}
            }
        }
        let count = today.len() + pinned.len();
        log(&format!("ui: close {count} selected tabs"));
        // Pinned ones close into the Library as the row's X does. Undo
        // reopens the last closes, pins included, as Ctrl+Shift+T does.
        for id in pinned {
            self.close_pin(id, cx);
        }
        for tab in today {
            self.close_tab_in_place(tab);
        }
        self.selection.clear();
        if count > 0 {
            self.show_toast(
                if count == 1 {
                    "Closed a tab".into()
                } else {
                    format!("Closed {count} tabs")
                },
                Some(("Undo", ToastAction::Reopen(count))),
                cx,
            );
        }
        cx.notify();
    }

    /// While the sidebar has the keyboard, not a text field.
    pub(super) fn typing(&self, window: &Window, cx: &App) -> bool {
        window.is_window_active()
            && window
                .focused(cx)
                .is_some_and(|focused| focused != self.focus_handle && focused != self.menu_focus)
    }
}

/// The design's lifted row (`.row.drag`): the raised surface's own shadow
/// and a soft one under it, at `t` of its strength.
pub(super) fn lifted_shadow(theme: &crate::theme::Theme, t: f32) -> Vec<BoxShadow> {
    let t = t.clamp(0., 1.);
    let under = if theme.dark {
        crate::theme::oklch(0., 0., 0., 0.45 * t)
    } else {
        crate::theme::oklch(0.2, 0.03, theme.hue, 0.25 * t)
    };
    let mut shadows = vec![BoxShadow {
        color: under.into(),
        offset: point(px(0.), px(8. * t)),
        // GPUI's blur radius is CSS's 20 px over two (theme.rs).
        blur_radius: px(10.),
        spread_radius: px(0.),
    }];
    shadows.extend(theme.raised_shadow.iter().cloned());
    shadows
}
