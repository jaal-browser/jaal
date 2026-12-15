use std::time::Instant;

use gpui::{Context, MouseButton, MouseDownEvent, Window, div, prelude::*, px};
use jaal_engine::{Placement, ViewOptions, WindowState, WindowStyle};

use super::{EDGE, HIDE_AFTER, LayoutMode, SLIDE_SHADOW, Shell, sidebar_origin_x, site_panel};
use crate::theme::{
    self, PAGE_FRAME, PAGE_RADIUS, SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH, SIDEBAR_WIDTH,
};
use crate::{find_bar, log, motion};

// Windows can present the previous swap-chain frame at a child window's
// new origin before GPUI redraws it. Keep the right edge and the origin
// fixed across popovers. The native region exposes only the current reach.
fn sidebar_host_width(fixed: bool, width: i32, reach: i32) -> i32 {
    if fixed {
        let menu = SIDEBAR_MAX_WIDTH + crate::menu::SUBMENU_ROOM;
        menu.max(crate::space_editor::reach(true))
            .max(site_panel::reach())
    } else {
        width.max(reach)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SlideDirection {
    Show,
    Hide,
}

pub(super) struct SidebarSlide {
    direction: SlideDirection,
    started_at: Instant,
    frames: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SidebarReveal {
    Pointer,
    Downloads,
}

impl SidebarSlide {
    fn start(direction: SlideDirection) -> Self {
        Self {
            direction,
            started_at: Instant::now(),
            frames: 0,
        }
    }

    fn is_hiding(&self) -> bool {
        self.direction == SlideDirection::Hide
    }
}

impl Shell {
    pub(super) fn apply_window_style(&self) {
        let _ = self
            .engine
            .set_window_paint(self.engine_window, &self.theme.paint);
        let page_alone = self.layout_mode == Some(LayoutMode::PageAlone);
        let _ = self.engine.set_window_style(
            self.engine_window,
            WindowStyle {
                background_top: theme::argb(self.theme.chrome_top),
                background_bottom: theme::argb(self.theme.chrome_bottom),
                page_corner_radius: if page_alone { 0. } else { PAGE_RADIUS },
                page_shadow_color: theme::argb(self.theme.card_shadow),
                page_shadow_blur: 10.,
                page_shadow_offset_y: 2.,
                page_outline_color: theme::argb(self.theme.card_outline),
            },
        );
    }

    pub(super) fn apply_layout(&mut self, cx: &mut Context<Self>) {
        let Some(info) = self.info else { return };
        let mode = if info.state == WindowState::Fullscreen {
            LayoutMode::PageAlone
        } else if !self.layout.compact {
            LayoutMode::SidebarAndPage
        } else if self.sidebar_out {
            LayoutMode::SidebarOut
        } else {
            LayoutMode::SidebarHidden
        };
        let width = self.sidebar_width();
        // While the site panel is open the sidebar's window reaches over the
        // page for it; outside the sidebar it is clear.
        let reach = if self.site_panel_open {
            site_panel::reach()
        } else if self.space_editor.is_some() {
            crate::space_editor::reach(self.space_editor_picker)
        } else {
            self.menu_reach
        };
        let bar = self.agent_bar_room();
        let top = PAGE_FRAME + bar;
        let right = self.layout.sidebar_right;
        if self.layout_mode == Some(mode)
            && self.applied_width == width
            && self.applied_reach == reach
            && self.thread_browser.over.room == bar
            && self.applied_right == right
        {
            // The same layout in a resized window.
            self.place_over_tab(cx);
            self.refit_command_bar(cx);
            return;
        }
        self.applied_right = right;
        self.applied_reach = reach;
        self.thread_browser.over.room = bar;
        if self.layout_mode != Some(mode) {
            log(&format!("ui: layout {mode:?}"));
        }
        self.layout_mode = Some(mode);
        self.applied_width = width;
        let sidebar = |width: i32| Placement {
            left: (!right).then_some(0),
            right: right.then_some(0),
            top: Some(0),
            bottom: Some(0),
            width: Some(width),
            ..Placement::default()
        };
        let fixed = right && self.sidebar_overlay;
        let (view, page) = match mode {
            LayoutMode::SidebarAndPage => (
                ViewOptions::opaque(sidebar(sidebar_host_width(fixed, width, reach))),
                if right {
                    Placement::inset(PAGE_FRAME, top, width, PAGE_FRAME)
                } else {
                    Placement::inset(width, top, PAGE_FRAME, PAGE_FRAME)
                },
            ),
            LayoutMode::PageAlone => (
                ViewOptions {
                    visible: false,
                    ..ViewOptions::opaque(sidebar(width))
                },
                Placement::inset(0, if bar > 0 { top } else { 0 }, 0, 0),
            ),
            LayoutMode::SidebarHidden => (
                ViewOptions::opaque(sidebar(EDGE)),
                Placement::inset(PAGE_FRAME, top, PAGE_FRAME, PAGE_FRAME),
            ),
            // Over the page, with room for its shadow: the view's clear
            // pixels show the page through.
            LayoutMode::SidebarOut => (
                ViewOptions::opaque(sidebar(sidebar_host_width(
                    fixed,
                    width + SLIDE_SHADOW,
                    reach,
                ))),
                Placement::inset(PAGE_FRAME, top, PAGE_FRAME, PAGE_FRAME),
            ),
        };
        if !self.shared_overlay {
            let _ = self.engine.update_view(self.engine_window, self.view, view);
        }
        let _ = self.engine.set_page_placement(self.engine_window, page);
        self.place_library(page);
        self.place_find_bar();
        self.place_over_tab(cx);
        self.apply_window_style();
        if mode == LayoutMode::PageAlone {
            self.close_command_bar(false, cx);
        }
        self.refit_command_bar(cx);
        cx.notify();
    }

    fn place_find_bar(&self) {
        if let Some((bar, _)) = &self.find_bar
            && let Some((_, view)) = bar.child
        {
            let _ = self.engine.update_view(
                self.engine_window,
                view,
                find_bar::view_options(self.page_right(), self.agent_bar_room()),
            );
        }
    }

    pub(super) fn page_left(&self) -> i32 {
        match self.layout_mode {
            Some(LayoutMode::SidebarAndPage) | None if !self.layout.sidebar_right => {
                self.sidebar_width()
            }
            Some(LayoutMode::PageAlone) => 0,
            _ => PAGE_FRAME,
        }
    }

    pub(super) fn page_right(&self) -> i32 {
        match self.layout_mode {
            Some(LayoutMode::SidebarAndPage) | None if self.layout.sidebar_right => {
                self.sidebar_width()
            }
            Some(LayoutMode::PageAlone) => 0,
            _ => PAGE_FRAME,
        }
    }

    pub(super) fn sidebar_origin_x(&self, window: &Window) -> i32 {
        if self.shared_overlay {
            return 0;
        }
        self.info.map_or(0, |info| {
            sidebar_origin_x(
                self.layout.sidebar_right,
                info.client_width,
                window.viewport_size().width,
            )
        })
    }

    pub(super) fn set_sidebar_right(&mut self, right: bool, cx: &mut Context<Self>) {
        if self.layout.sidebar_right == right {
            return;
        }
        self.layout.sidebar_right = right;
        log(&format!(
            "ui: sidebar on the {}",
            if right { "right" } else { "left" }
        ));
        self.close_command_bar(false, cx);
        self.apply_layout(cx);
        self.save_layout();
    }

    pub(crate) fn sidebar_width(&self) -> i32 {
        // Cleanup's narrow screenshot exercises the layout below the normal
        // resize limit without changing the browser's supported width range.
        let minimum = if std::env::var_os("JAAL_UI_CHECK_CLEANUP_NARROW").is_some() {
            200
        } else {
            SIDEBAR_MIN_WIDTH
        };
        self.layout
            .sidebar_width
            .clamp(minimum, self.sidebar_max_width())
    }

    /// The saved width stays as the user dragged it; a narrow window only
    /// draws the sidebar narrower until the window grows again. A compact
    /// sidebar floats over the page and takes none of its width.
    fn sidebar_max_width(&self) -> i32 {
        match (self.layout_mode, self.info) {
            (Some(LayoutMode::SidebarAndPage) | None, Some(info)) => {
                theme::sidebar_max_width(info.client_width)
            }
            _ => SIDEBAR_MAX_WIDTH,
        }
    }

    pub(super) fn resize_sidebar_to(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some((start_x, start_width)) = self.resizing else {
            return;
        };
        let width = if self.layout.sidebar_right && (self.sidebar_overlay || self.engine.is_mock())
        {
            (start_width as f32 - (x - start_x)).round() as i32
        } else if self.layout.sidebar_right {
            // The sidebar's window grows to the left, so its own
            // coordinates move with it: `start_x` is where in the edge the
            // press was, and the edge follows the pointer.
            (self.sidebar_width() as f32 - (x - start_x)).round() as i32
        } else {
            (start_width as f32 + x - start_x).round() as i32
        };
        let width = width.clamp(SIDEBAR_MIN_WIDTH, self.sidebar_max_width());
        // Against the drawn width: pulling at a window-capped sidebar must
        // not replace the saved, wider width with the cap.
        if width != self.sidebar_width() {
            self.layout.sidebar_width = width;
            self.apply_layout(cx);
        }
    }

    pub(super) fn end_sidebar_resize(&mut self, cx: &mut Context<Self>) {
        if self.resizing.take().is_some() {
            log(&format!("ui: sidebar width {}", self.sidebar_width()));
            self.save_layout();
            cx.notify();
        }
    }

    /// The strip along the sidebar's inner edge (toward the page) that
    /// resizes it. A double click puts back the design's width.
    pub(super) fn render_resize_edge(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let right = self.layout.sidebar_right;
        div()
            .id("sidebar-resize")
            .absolute()
            .top_0()
            .bottom_0()
            .when(right, |edge| edge.left_0())
            .when(!right, |edge| edge.right_0())
            .w(px(6.))
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        this.resizing = None;
                        this.layout.sidebar_width = SIDEBAR_WIDTH;
                        this.apply_layout(cx);
                        this.save_layout();
                        log(&format!("ui: sidebar width {SIDEBAR_WIDTH}"));
                    } else {
                        this.resizing = Some((event.position.x.into(), this.sidebar_width()));
                    }
                }),
            )
    }

    pub(crate) fn grab_window(&mut self, event: &MouseDownEvent, window: &mut Window) {
        if self.engine.is_mock() && event.click_count != 2 {
            window.start_window_move();
            return;
        }
        if event.click_count == 2 {
            let maximized = self
                .info
                .is_some_and(|info| info.state == WindowState::Maximized);
            self.set_window_state(
                if maximized {
                    WindowState::Normal
                } else {
                    WindowState::Maximized
                },
                window,
            );
        } else {
            log("ui: window drag");
            let _ = self.engine.begin_window_drag(self.engine_window);
        }
    }

    pub(super) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.layout.compact = !self.layout.compact;
        self.sidebar_out = false;
        self.sidebar_hovered = false;
        self.hide_task = None;
        self.slide = None;
        log(&format!(
            "ui: sidebar {}",
            if self.layout.compact {
                "hidden"
            } else {
                "shown"
            }
        ));
        self.save_layout();
        self.apply_layout(cx);
    }

    pub(super) fn slide_sidebar_out(&mut self, trigger: SidebarReveal, cx: &mut Context<Self>) {
        if !self.layout.compact || self.sidebar_out {
            return;
        }
        self.sidebar_out = true;
        self.sidebar_hovered = trigger == SidebarReveal::Pointer;
        self.slide = Some(SidebarSlide::start(SlideDirection::Show));
        self.apply_layout(cx);
        if trigger == SidebarReveal::Downloads {
            self.hide_sidebar_soon(cx);
        }
    }

    pub(super) fn hide_sidebar_soon(&mut self, cx: &mut Context<Self>) {
        if self.slide.as_ref().is_some_and(SidebarSlide::is_hiding) {
            return;
        }
        self.hide_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HIDE_AFTER).await;
            let _ = this.update(cx, |this, cx| {
                let in_use = this.sidebar_hovered
                    || this.peek_open()
                    || this.site_panel_open
                    || this.menu.is_some()
                    || this.space_editor.is_some()
                    || this.renaming.is_some()
                    || cx.has_active_drag()
                    || this.dragging();
                if this.sidebar_out && !in_use {
                    this.slide_sidebar_away(cx);
                }
            });
        }));
    }

    pub(super) fn on_sidebar_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.sidebar_hovered = hovered;
        if hovered {
            self.hide_task = None;
            if self.slide.as_ref().is_some_and(SidebarSlide::is_hiding) {
                self.slide = None;
                cx.notify();
            }
        } else {
            self.hide_sidebar_soon(cx);
        }
    }

    fn slide_sidebar_away(&mut self, cx: &mut Context<Self>) {
        self.slide = Some(SidebarSlide::start(SlideDirection::Hide));
        cx.notify();
        self.hide_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(motion::duration(motion::GO))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.slide.as_ref().is_some_and(SidebarSlide::is_hiding) {
                    this.end_slide();
                    this.sidebar_out = false;
                    this.apply_layout(cx);
                }
            });
        }));
    }

    fn end_slide(&mut self) {
        if let Some(SidebarSlide {
            direction, frames, ..
        }) = self.slide.take()
        {
            let movement = match direction {
                SlideDirection::Show => "out",
                SlideDirection::Hide => "away",
            };
            log(&format!("ui: sidebar slid {movement} in {frames} frames"));
        }
    }

    /// Where the slid-out sidebar is now, in DIPs from its resting place,
    /// and whether it is still moving.
    pub(super) fn slide_offset(&mut self) -> (f32, bool) {
        let width = self.sidebar_width() as f32;
        let Some(slide) = self.slide.as_mut() else {
            return (0., false);
        };
        slide.frames += 1;
        let elapsed = slide.started_at.elapsed();
        if slide.direction == SlideDirection::Show {
            let length = motion::duration(motion::ARRIVE);
            if elapsed >= length {
                self.end_slide();
                return (0., false);
            }
            let t = elapsed.as_secs_f32() / length.as_secs_f32();
            (motion::mix(-width, 0., motion::spring(t)), true)
        } else {
            let length = motion::duration(motion::GO);
            let t = (elapsed.as_secs_f32() / length.as_secs_f32()).min(1.);
            (motion::mix(0., -width, motion::leave(t)), elapsed < length)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_right_sidebar_keeps_its_origin_across_popup_and_shadow_changes() {
        for width in [SIDEBAR_MIN_WIDTH, 336, SIDEBAR_MAX_WIDTH] {
            let idle = sidebar_host_width(true, width, 0);
            for reach in [
                width + crate::menu::SUBMENU_ROOM,
                crate::space_editor::reach(false),
                crate::space_editor::reach(true),
                site_panel::reach(),
            ] {
                assert!(idle >= reach);
                assert_eq!(sidebar_host_width(true, width, reach), idle);
                assert_eq!(sidebar_host_width(true, width + SLIDE_SHADOW, reach), idle);
                assert_eq!(sidebar_host_width(false, width, reach), width.max(reach));
            }
        }
    }
}
