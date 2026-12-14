//! Dragging and selecting rows in the sidebar, drawn. drag.rs has the rules:
//! where rows land and which are selected.
//!
//! GPUI's own drag and drop draws a separate picture at the pointer and
//! leaves the lists still. This one moves the rows themselves: a press picks
//! the rows up, they leave their lists, the lists open a gap where they would
//! land, and every row slides to its place on a spring. A row learns where
//! the layout put it as it is prepainted (`Slide`), in the same frame, and is
//! drawn where its spring is, so a change of order never jumps. On a drop the
//! card flies the row it shows into its place, as Zen lands a dropped tab,
//! and fades over it. The row is there to click from the start.

mod card;
mod fold;
mod marks;
mod selection;

use card::Card;
use fold::Fold;
pub(super) use marks::Mark;
use marks::{Motion, Slide};

use super::Shell;
use crate::drag::{self, Allowed, Dragged, Section, SlotKind, Target};
use crate::log;
use crate::motion;
use crate::sidebar::{Id, Node, Place};
use gpui::{
    AnyElement, Bounds, BoxShadow, Context, DispatchPhase, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Size, Window, canvas, div, point,
    prelude::*, px,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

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
    /// A row the lifted rows rest on, to make a folder with.
    fold: Option<Fold>,
    /// While they rest there the gap holds still, but a drop before the
    /// folder arms lands where the row's middle says, as without folders.
    quick: Option<Target>,
    /// When the gap last appeared in a list, to fade it in rather than
    /// blink it there.
    gap_since: Instant,
    from_space: Id,
    card: Card,
}

#[derive(Default)]
pub(super) struct DragView {
    pub motion: Rc<RefCell<Motion>>,
    lift: Option<Lift>,
    /// Dropped rows put their lifted look down over a moment.
    settling: HashMap<Dragged, Instant>,
    /// The card after a drop, until it is gone.
    leaving: Option<card::Leaving>,
    /// A row that was armed for a folder, until its look fades.
    unfolded: Option<(Dragged, Instant)>,
    /// Where the card goes while the rows rest on that row, measured before
    /// a frame forgets where rows were.
    fold_place: Option<Point<Pixels>>,
    live_until: Option<Instant>,
    /// How far the lists were scrolled and where the favorites were, as
    /// last logged.
    logged: Option<(i32, Option<i32>)>,
    /// Threads with their tabs folded under their row.
    pub thread_groups: super::thread_ops::agent_rows::ThreadGroups,
}

/// How long rows keep sliding after a drop.
const SETTLE_TIME: Duration = Duration::from_millis(600);
/// How long the gap takes to fade in where it appears.
const GAP_FADE_SECS: f32 = 0.15;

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
            Place::Favorite(_) | Place::Thread { .. } => None,
        }
    }

    /// Call before a change that moves rows without a drag: they slide from
    /// where they are drawn now.
    pub(super) fn hold_rows(&mut self) {
        if crate::motion::reduced() {
            return;
        }
        self.drag.motion.borrow_mut().hold();
        self.drag.live_until = Some(Instant::now() + SETTLE_TIME);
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

    /// Where the lifted rows would land in a list: a row-sized slot tinted
    /// with the accent, at the depth of the folder it would land in.
    pub(super) fn render_gap(&self, depth: usize) -> AnyElement {
        // Held on a row for a folder, the rows won't land here.
        let mut fill = self.theme.accent_fill;
        let folded = self.folding().or(self.drag.unfolded.map(|(row, _)| row));
        if let Some(t) = folded.and_then(|row| self.fold_shown(row)) {
            fill.a *= 1. - t.clamp(0., 1.);
        }
        fill.a *= self.gap_shown();
        self.slide(
            Mark::Gap,
            div()
                .h(px(super::sidebar_view::ROW))
                .flex_none()
                .ml(px(drag::INDENT * depth as f32))
                .rounded(px(10.))
                .bg(fill)
                .into_any_element(),
        )
    }

    /// How far the gap has faded in where it last appeared, 0 to 1.
    pub(super) fn gap_shown(&self) -> f32 {
        let Some(lift) = &self.drag.lift else {
            return 1.;
        };
        let t = lift.gap_since.elapsed().as_secs_f32() / GAP_FADE_SECS;
        motion::ease_out(t.clamp(0., 1.))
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
            let rising = self.drag.lift.as_ref().is_some_and(|lift| {
                lift.lifted
                    .is_some_and(|at| at.elapsed().as_secs_f32() < drag::LIFT_SECS)
                    || lift.gap_since.elapsed().as_secs_f32() < GAP_FADE_SECS
            });
            if rising {
                window.request_animation_frame();
            }
        }
        self.fold_beat(window);
        self.drag
            .settling
            .retain(|_, at| at.elapsed().as_secs_f32() < drag::SETTLE_SECS);
        self.fly_card();
        if !self.drag.settling.is_empty()
            || self.drag.leaving.is_some()
            || self.drag.motion.borrow().opening()
        {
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
        self.drag.fold_place = self.fold_place();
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
            layer.push(self.render_card(lift, t, 1., self.card_bounds(lift, t)));
        }
        if let Some(leaving) = &self.drag.leaving {
            layer.push(self.render_leaving(leaving));
        }
        layer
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
        let drawn = self.drag.motion.borrow().pressed(Mark::Row(row));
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
            fold: None,
            quick: None,
            gap_since: Instant::now(),
            from_space: self.layout.active_space,
            card,
        });
        cx.notify();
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
        lift.gap_since = Instant::now();
        lift.target = drag::home(lift.rows[0], &today, &pinned, &favorites, &dragged);
        // Rows still landing from the last drop land on their own.
        self.drag.leaving = None;
        {
            let mut motion = self.drag.motion.borrow_mut();
            motion.nudge = None;
            motion.interrupt();
        }
        if !self.selection.contains(lift.pressed) {
            self.selection.clear();
        }
        log(&format!("ui: drag lifted {} rows", lift.rows.len()));
    }

    /// Where the lifted rows would land with the pointer where it is.
    fn retarget(&mut self) {
        let active = self.layout.active_space;
        let folders = self.lifted_has_folder();
        let folding = self.folding();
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
        let foldable = !folders
            && !lift
                .rows
                .iter()
                .any(|row| matches!(row, Dragged::Favorite(_)));
        let mut resting = None;
        lift.quick = None;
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
            let slots = motion.slots();
            resting = foldable
                .then(|| drag::fold_row(&slots, middle, folding))
                .flatten();
            let aimed = drag::list_target(&slots, middle, left, lift.target, allowed);
            lift.quick = resting.and(aimed);
            if resting.is_some() {
                // A folder's or a space's wait from before the rest doesn't
                // open or switch under it.
                lift.hover = None;
                lift.target
            } else {
                aimed
            }
        };
        if target != lift.target {
            if gap_list(target) != gap_list(lift.target) {
                lift.gap_since = Instant::now();
            }
            lift.hover = match target {
                Some(hit @ Target::Into(_)) => Some((hit, Instant::now())),
                Some(hit @ Target::Space(space)) if space != active => Some((hit, Instant::now())),
                _ => None,
            };
            lift.target = target;
        }
        drop(motion);
        self.aim_fold(resting);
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
        let Some(lifted) = lift.lifted else {
            return;
        };
        let risen = motion::ease_out(lifted.elapsed().as_secs_f32() / drag::LIFT_SECS);
        // The card and its row's flight share one clock, so the row waits
        // exactly as long as the card takes to grow into it.
        let dropped = Instant::now();
        self.drag.live_until = Some(dropped + SETTLE_TIME);
        let target = if drop {
            lift.quick.or(lift.target)
        } else {
            None
        };
        let fold = lift
            .fold
            .as_ref()
            .filter(|_| drop)
            .and_then(Fold::armed_row);
        let card = self.card_bounds(&lift, risen);
        self.settle_fold(lift.fold.as_ref(), fold.is_some());
        let landed: Vec<Option<Dragged>> = match (fold, target) {
            (Some(with), _) => {
                let landed = self.drop_fold(with, &lift.rows, cx);
                self.save_layout();
                landed
            }
            (None, Some(target)) => {
                log(&format!(
                    "ui: dropped {} rows on {target:?}",
                    lift.rows.len()
                ));
                let landed = lift
                    .rows
                    .iter()
                    .map(|row| self.drop_on(target, *row, cx))
                    .collect();
                self.save_layout();
                landed
            }
            (None, None) => {
                log("ui: drag cancelled");
                lift.rows.iter().copied().map(Some).collect()
            }
        };
        // The card lands as the row it shows, the pressed one.
        let pressed = lift.rows.iter().position(|row| *row == lift.pressed);
        let onto = pressed
            .and_then(|at| landed[at])
            .or_else(|| landed.iter().flatten().next().copied());
        let landed: Vec<Dragged> = landed.into_iter().flatten().collect();
        // A gap holds room for one row, and a new folder has none.
        let here = target.is_some() || self.layout.active_space == lift.from_space;
        let opens = fold.is_some() || (landed.len() > 1 && here && in_lists(target));
        self.land_rows(&landed, onto, card.origin, opens, dropped);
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
        if onto.is_some() && drop && fold.is_none() && landed.len() > 1 {
            let order = self.row_order();
            self.selection.set(
                landed
                    .into_iter()
                    .filter(|row| order.contains(row))
                    .collect(),
            );
        }
        if !motion::reduced() {
            self.drag.leaving = Some(card::Leaving::new(lift, card, onto, dropped));
        }
    }

    /// Dropped rows are in their places at once, so a click right after the
    /// drop finds them there. The card flies `onto` in from `card`, and the
    /// others show where they landed, opening their room when it `opens`.
    fn land_rows(
        &mut self,
        landed: &[Dragged],
        onto: Option<Dragged>,
        card: Point<Pixels>,
        opens: bool,
        now: Instant,
    ) {
        let mut motion = self.drag.motion.borrow_mut();
        if opens {
            motion.open();
        }
        for row in landed {
            self.drag.settling.insert(*row, now);
            if Some(*row) == onto {
                motion.carry(Mark::Row(*row), card, now);
            } else if !matches!(row, Dragged::Favorite(_)) {
                motion.land(Mark::Row(*row));
            }
        }
    }
}

/// Whether a drop on `target` puts the rows in the lists shown, as a
/// cancelled drag does.
fn in_lists(target: Option<Target>) -> bool {
    !target.is_some_and(|target| target.is_favorites() || matches!(target, Target::Space(_)))
}

/// The list the gap is in for `target`; none when there is no gap, over a
/// folder or a space.
fn gap_list(target: Option<Target>) -> Option<Section> {
    match target? {
        Target::TodayTab(_) | Target::TodayEnd => Some(Section::Today),
        Target::Pinned { .. } => Some(Section::Pinned),
        Target::Favorite(_) | Target::FavoritesEnd => Some(Section::Favorites),
        Target::Into(_) | Target::Space(_) => None,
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
