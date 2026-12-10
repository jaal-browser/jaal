//! Dragged rows held on a Today tab or a pinned page make a folder with it
//! (drag/fold.rs has the rule). While they rest there the row arms: it rings
//! in the accent, its icon turns into the new folder's, and the carried card
//! glides into the place under it, one indent in, where a folder's rows sit.
//! A drop then makes the folder.

use super::{Mark, Shell};
use crate::drag::{self, Dragged, Target};
use crate::log;
use crate::motion::{self, Preset};
use crate::sidebar::Spot;
use gpui::{
    AnyElement, Bounds, Context, Div, Pixels, Point, Stateful, Window, div, point, prelude::*, px,
};
use std::time::Instant;

/// The armed row's ring, as the mockup's inset 1.5 px outline.
const RING: f32 = 1.5;
/// The radius of a sidebar row.
const ROW_RADIUS: f32 = 10.;
/// The room between two rows of a list.
const LIST_GAP: f32 = 2.;

/// Rows resting on `row`'s middle, since when and from where.
pub(in crate::shell) struct Fold {
    row: Dragged,
    since: Instant,
    at: Point<Pixels>,
    /// When the rest became long enough: a drop now makes the folder.
    armed: Option<Instant>,
}

impl Fold {
    /// The row a drop now makes a folder with, once the rest is long enough.
    pub(super) fn armed_row(&self) -> Option<Dragged> {
        self.armed.map(|_| self.row)
    }
}

/// How far `preset` has played since `at`, 0 to about 1.
fn played(at: Instant, preset: Preset) -> f32 {
    let length = motion::duration(preset.duration).as_secs_f32();
    preset.ease((at.elapsed().as_secs_f32() / length).clamp(0., 1.))
}

impl Shell {
    /// The row the carried rows now rest on, or none.
    pub(super) fn aim_fold(&mut self, row: Option<Dragged>) {
        let drag = &mut self.drag;
        let Some(lift) = &mut drag.lift else {
            return;
        };
        let pointer = lift.pointer;
        if let (Some(fold), Some(row)) = (&mut lift.fold, row)
            && fold.row == row
        {
            // Only a still pointer arms; drifting starts the wait again.
            let moved = pointer - fold.at;
            if fold.armed.is_none()
                && f32::from(moved.x).hypot(f32::from(moved.y)) > drag::FOLD_SLOP
            {
                fold.since = Instant::now();
                fold.at = pointer;
            }
            return;
        }
        if let Some(Fold {
            row: left,
            armed: Some(_),
            ..
        }) = lift.fold
        {
            drag.unfolded = Some((left, Instant::now()));
        }
        lift.fold = row.map(|row| Fold {
            row,
            since: Instant::now(),
            at: pointer,
            armed: None,
        });
    }

    /// Once a frame while carrying: arms a long enough rest, and keeps
    /// frames coming while the look moves.
    pub(super) fn fold_beat(&mut self, window: &mut Window) {
        if let Some(fold) = self.drag.lift.as_mut().and_then(|lift| lift.fold.as_mut())
            && fold.armed.is_none()
        {
            if fold.since.elapsed().as_secs_f32() >= drag::FOLD_HOLD_SECS {
                fold.armed = Some(Instant::now());
                log(&format!("ui: drag folds onto {:?}", fold.row));
            }
            window.request_animation_frame();
        }
        if self
            .drag
            .unfolded
            .is_some_and(|(_, at)| played(at, motion::CLOSE) >= 1.)
        {
            self.drag.unfolded = None;
        }
        let opening = self
            .drag
            .lift
            .as_ref()
            .and_then(|lift| lift.fold.as_ref()?.armed)
            .is_some_and(|at| at.elapsed() < motion::duration(motion::OPEN.duration));
        if opening || self.drag.unfolded.is_some() {
            window.request_animation_frame();
        }
    }

    /// At the end of a press: a drop on an armed row made its folder, and
    /// otherwise its armed look fades as when the rows move off it.
    pub(super) fn settle_fold(&mut self, fold: Option<&Fold>, folded: bool) {
        if folded {
            self.drag.unfolded = None;
        } else if let Some(Fold {
            row,
            armed: Some(_),
            ..
        }) = fold
        {
            self.drag.unfolded = Some((*row, Instant::now()));
        }
    }

    /// The row a drop now makes a folder with.
    pub(super) fn folding(&self) -> Option<Dragged> {
        self.drag.lift.as_ref()?.fold.as_ref()?.armed_row()
    }

    /// How much of the armed look `row` shows, 0 to about 1.
    pub(in crate::shell) fn fold_shown(&self, row: Dragged) -> Option<f32> {
        let armed = self
            .drag
            .lift
            .as_ref()
            .and_then(|lift| lift.fold.as_ref())
            .filter(|fold| fold.row == row)
            .and_then(|fold| fold.armed);
        if let Some(at) = armed {
            return Some(played(at, motion::OPEN));
        }
        let (_, at) = self.drag.unfolded.filter(|(left, _)| *left == row)?;
        Some(1. - played(at, motion::CLOSE))
    }

    /// How far, 0 to about 1, the carried card has stepped in.
    pub(super) fn fold_step(&self, fold: Option<&Fold>) -> f32 {
        match fold.and_then(|fold| fold.armed) {
            Some(at) => played(at, motion::OPEN),
            None => self
                .drag
                .unfolded
                .map(|(_, at)| 1. - played(at, motion::CLOSE))
                .unwrap_or(0.),
        }
    }

    /// Where the card goes while the rows rest on an armed row: into the
    /// place under it, one indent in, where they will land, so the row's
    /// ring, folder icon and title stay in sight. It reads where rows were
    /// drawn, which only holds from prepaint until the next frame starts.
    pub(super) fn fold_place(&self) -> Option<Point<Pixels>> {
        let armed = self.folding();
        let row = match armed {
            Some(row) => row,
            None => self.drag.unfolded?.0,
        };
        let bounds = self.drag.motion.borrow().drawn(Mark::Row(row))?;
        Some(point(
            bounds.left() + px(drag::INDENT),
            bounds.bottom() + px(LIST_GAP),
        ))
    }

    /// An armed row's surface: the accent's fill and a ring around it. The
    /// ring is a border on a layer over the row, not a spread shadow, which
    /// GPUI draws soft and faint at 1.5 DIPs.
    pub(in crate::shell) fn fold_surface(
        &self,
        element: Stateful<Div>,
        row: Dragged,
    ) -> Stateful<Div> {
        let Some(t) = self.fold_shown(row) else {
            return element;
        };
        let t = t.clamp(0., 1.);
        let (mut fill, mut ring) = (self.theme.accent_fill, self.theme.accent);
        fill.a *= t;
        ring.a *= t;
        element
            .relative()
            .bg(fill)
            .when(self.fold_inked(row), |row| {
                row.text_color(self.theme.accent_ink)
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(ROW_RADIUS))
                    .border(px(RING))
                    .border_color(ring),
            )
    }

    /// Whether `row`'s title takes the accent's ink: from halfway through
    /// the armed look, so it changes color once, under the fill.
    fn fold_inked(&self, row: Dragged) -> bool {
        self.fold_shown(row).is_some_and(|t| t >= 0.5)
    }

    /// The quieter title of a pinned page with no open tab, unless the row
    /// is armed.
    pub(in crate::shell) fn asleep_ink(
        &self,
        element: Stateful<Div>,
        row: Dragged,
    ) -> Stateful<Div> {
        if self.fold_inked(row) {
            element
        } else {
            element.text_color(self.theme.ink_2)
        }
    }

    /// A row's icon, which turns into the new folder's while the row is
    /// armed. A page with no open tab shows its icon `dim`, but not the
    /// folder's.
    pub(in crate::shell) fn fold_icon(
        &self,
        row: Dragged,
        icon: AnyElement,
        dim: bool,
    ) -> AnyElement {
        let rest = if dim { 0.45 } else { 1. };
        let t = self.fold_shown(row).unwrap_or(0.).clamp(0., 1.);
        let color = self.theme.folder(self.last_folder_color.next());
        div()
            .relative()
            .size(px(crate::theme::size::ICON))
            .flex_none()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(rest * (1. - t))
                    .child(icon),
            )
            .when(t > 0., |icon| {
                icon.child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(t)
                        .child(crate::space_icon::folder(
                            color,
                            true,
                            crate::theme::size::ICON,
                        )),
                )
            })
            .into_any_element()
    }

    /// The drop on an armed row: a new folder where it was, or at the end of
    /// the pinned list for a Today tab, holding it and then the carried rows.
    /// The row becomes the folder and the first row in it, both springing
    /// from where the row was drawn, `held_on`. Its name is ready to type
    /// over, as after New folder. Returns the carried rows' new rows.
    pub(super) fn drop_fold(
        &mut self,
        with: Dragged,
        rows: &[Dragged],
        held_on: Option<Bounds<Pixels>>,
        cx: &mut Context<Self>,
    ) -> Vec<Dragged> {
        let spot = match with {
            Dragged::Node(id) => Spot::Before(id),
            _ => Spot::End,
        };
        let (id, folder) = self.new_folder();
        self.layout.put_node(self.layout.active_space, folder, spot);
        let first = self.drop_on(Target::Into(id), with, cx);
        let landed = rows
            .iter()
            .filter_map(|row| self.drop_on(Target::Into(id), *row, cx))
            .collect();
        if let Some(bounds) = held_on {
            let mut motion = self.drag.motion.borrow_mut();
            motion.seed(Mark::Row(Dragged::Node(id)), bounds.origin);
            if let Some(first) = first {
                let indent = point(px(drag::INDENT), px(0.));
                motion.seed(Mark::Row(first), bounds.origin + indent);
            }
        }
        log(&format!(
            "ui: dropped {} rows into a new folder with {with:?}",
            rows.len()
        ));
        self.start_rename(id, cx);
        landed
    }
}
