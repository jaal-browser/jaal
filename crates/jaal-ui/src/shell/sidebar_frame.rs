use gpui::{
    Context, DispatchPhase, KeyDownEvent, MouseButton, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, MouseUpEvent, ScrollWheelEvent, Window, canvas, div, linear_color_stop,
    linear_gradient, prelude::*, px, uniform_list,
};
use jaal_engine::TabCommand;
use jaal_shared::bench::{frames_enabled, mark};

use super::sidebar_view::{NextSidebarControl, PreviousSidebarControl, SIDEBAR_CONTEXT};
use super::window_layout::SidebarReveal;
use super::{
    ClearBrowsingData, CloseTab, DevTools, DevToolsConsole, DevToolsInspect, EDGE, Find, FindNext,
    FindPrevious, FocusAddress, GoBack, GoForward, LayoutMode, NewTab, NextTab, OpenAsk,
    PreviousTab, Print, ROW_HEIGHT, Reload, ReloadHard, ReopenClosedTab, SelectLastTab, SelectTab1,
    SelectTab2, SelectTab3, SelectTab4, SelectTab5, SelectTab6, SelectTab7, SelectTab8, Shell,
    Shortcut, ShowHistory, TaskManager, ToggleCommandBar, ToggleFullscreen, ToggleSidebar,
    ViewSource, ZoomIn, ZoomOut, ZoomReset, bounds_to_rect,
};
use crate::{close_prompt, find_bar, log, overlay, theme};

impl Shell {
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn render_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        if self.bench_running && frames_enabled() {
            mark("frame");
        }
        // The acceptance run reads how far the list has scrolled.
        // Rows have one height, so the offset tells which row is at the top.
        let top = (-f32::from(self.scroll.0.borrow().base_handle.offset().y) / ROW_HEIGHT)
            .round()
            .max(0.) as usize;
        if top != self.last_logged_scroll {
            self.last_logged_scroll = top;
            log(&format!("ui: list top row {top}"));
        }

        if self.step_color_change() {
            window.request_animation_frame();
        }
        // The drag's clock, auto-scroll and hover beats, before the rows
        // are laid out and measure themselves again.
        self.drag_frame(window, cx);
        let theme = self.theme.clone();
        let rows = self.rows.clone();
        let row_ink = theme.ink_2;
        let row_hover = theme.fill_hover;
        let chrome = linear_gradient(
            180.,
            linear_color_stop(theme.chrome_top, 0.),
            linear_color_stop(theme.chrome_bottom, 1.),
        );

        if self.layout_mode == Some(LayoutMode::SidebarHidden) && !self.engine.is_mock() {
            // Only the strip of frame at the window's left edge. Touching it
            // brings the sidebar back.
            // The strip is this whole window, so any move in it counts.
            return div()
                .id("sidebar-edge")
                .size_full()
                .when(self.shared_overlay, |edge| {
                    edge.w(px(EDGE as f32))
                        .relative()
                        .child(overlay::body("sidebar-edge", 0., 0.))
                })
                .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| {
                    this.slide_sidebar_out(SidebarReveal::Pointer, cx)
                }))
                .into_any_element();
        }
        let out = self.layout_mode == Some(LayoutMode::SidebarOut);
        let (slide, sliding) = if out {
            self.slide_offset()
        } else {
            (0., false)
        };
        if sliding {
            window.request_animation_frame();
        }

        let sidebar = div()
            .id("sidebar")
            .when(out, |sidebar| {
                sidebar
                    .absolute()
                    .top_0()
                    .when(!self.layout.sidebar_right, |sidebar| {
                        sidebar.left(px(slide))
                    })
                    .when(self.layout.sidebar_right, |sidebar| {
                        sidebar.right(px(slide))
                    })
                    .w(px(self.sidebar_width() as f32))
                    .h_full()
                    .shadow(theme.pop_shadow.clone())
            })
            .when(
                !out && self.applied_reach == 0 && !self.shared_overlay,
                |sidebar| sidebar.size_full(),
            )
            .when(
                !out && (self.applied_reach > 0 || self.shared_overlay),
                |sidebar| sidebar.w(px(self.sidebar_width() as f32)).h_full(),
            )
            .relative()
            .when(self.shared_overlay, |sidebar| {
                sidebar.child(overlay::body("sidebar", 0., 0.))
            })
            .flex()
            .flex_col()
            .px(px(10.))
            // Beside the page the sidebar is clear: the engine's paint, over
            // the blurred desktop, shows through it and around the page as
            // one surface. Slid out over the page, it carries the paint as
            // solid colors, since the page under it isn't blurred.
            .when(out, |sidebar| sidebar.bg(chrome))
            .font_family(theme::FONT)
            .text_size(px(13.))
            .line_height(px(17.))
            .text_color(theme.ink)
            .key_context(SIDEBAR_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.sidebar_key(event, window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextSidebarControl, window, _| {
                if this.menu.is_none() && this.renaming.is_none() {
                    window.focus_next();
                }
            }))
            .on_action(cx.listener(|this, _: &PreviousSidebarControl, window, _| {
                if this.menu.is_none() && this.renaming.is_none() {
                    window.focus_prev();
                }
            }))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                this.run_shortcut(Shortcut::NewTab, window, cx)
            }))
            .on_action(cx.listener(|this, _: &super::OpenSettings, window, cx| {
                this.run_shortcut(Shortcut::OpenSettings, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.run_shortcut(Shortcut::CloseTab, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusAddress, window, cx| {
                this.run_shortcut(Shortcut::FocusAddress, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleCommandBar, window, cx| {
                this.run_shortcut(Shortcut::ToggleCommandBar, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ReopenClosedTab, window, cx| {
                this.run_shortcut(Shortcut::ReopenClosedTab, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowHistory, window, cx| {
                this.run_shortcut(Shortcut::ShowHistory, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::library_view::ShowRewind, window, cx| {
                    this.run_shortcut(Shortcut::ShowRewind, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &Find, window, cx| {
                this.run_shortcut(Shortcut::Find, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FindNext, window, cx| {
                this.run_shortcut(Shortcut::FindNext, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FindPrevious, window, cx| {
                this.run_shortcut(Shortcut::FindPrevious, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleFullscreen, window, cx| {
                this.run_shortcut(Shortcut::ToggleFullscreen, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, window, cx| {
                this.run_shortcut(Shortcut::ToggleSidebar, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Reload, window, cx| {
                this.run_shortcut(Shortcut::Reload, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ReloadHard, window, cx| {
                this.run_shortcut(Shortcut::ReloadHard, window, cx)
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| {
                this.run_shortcut(Shortcut::GoBack, window, cx)
            }))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| {
                this.run_shortcut(Shortcut::GoForward, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::ZoomIn), window, cx)
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::ZoomOut), window, cx)
            }))
            .on_action(cx.listener(|this, _: &ZoomReset, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::ZoomReset), window, cx)
            }))
            .on_action(cx.listener(|this, _: &Print, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::Print), window, cx)
            }))
            .on_action(cx.listener(|this, _: &DevTools, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::DevTools), window, cx)
            }))
            .on_action(cx.listener(|this, _: &DevToolsConsole, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::DevToolsConsole), window, cx)
            }))
            .on_action(cx.listener(|this, _: &DevToolsInspect, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::DevToolsInspect), window, cx)
            }))
            .on_action(cx.listener(|this, _: &ViewSource, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::ViewSource), window, cx)
            }))
            .on_action(cx.listener(|this, _: &TaskManager, window, cx| {
                this.run_shortcut(Shortcut::Command(TabCommand::TaskManager), window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::library_peek::TogglePeek, window, cx| {
                    this.toggle_peek(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &OpenAsk, window, cx| {
                this.run_shortcut(Shortcut::OpenAsk, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ClearBrowsingData, window, cx| {
                this.run_shortcut(Shortcut::ClearBrowsingData, window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.run_shortcut(Shortcut::NextTab, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                this.run_shortcut(Shortcut::PreviousTab, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab1, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(1), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab2, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(2), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab3, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(3), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab4, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(4), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab5, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(5), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab6, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(6), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab7, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(7), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTab8, window, cx| {
                this.run_shortcut(Shortcut::SelectTab(8), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectLastTab, window, cx| {
                this.run_shortcut(Shortcut::LastTab, window, cx)
            }))
            .child(self.render_top_row(cx))
            .child({
                // Chrome's prompts ("Save password?", a site asking for
                // notifications) hang from the address field, as they hang
                // from Chrome's address bar.
                let engine = self.engine;
                let engine_window = self.engine_window;
                let sent = self.prompt_anchor.clone();
                let origin_x = self.sidebar_origin_x(window);
                div()
                    .relative()
                    .flex_none()
                    .child(
                        match self
                            .render_settings_address(cx)
                            .or_else(|| self.render_library_address(cx))
                        {
                            Some(library) => library,
                            None => self.render_address(cx).into_any_element(),
                        },
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                let rect = bounds_to_rect(bounds, origin_x);
                                if sent.get() != Some(rect)
                                    && engine.set_prompt_anchor(engine_window, rect).is_ok()
                                {
                                    sent.set(Some(rect));
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
            })
            .children(self.render_favorites(cx))
            .child(self.render_lists(window, cx))
            .when(!rows.is_empty(), |sidebar| {
                sidebar
                    .child(
                        div()
                            .h(px(28.))
                            .flex_none()
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(11.))
                            .text_color(theme.ink_3)
                            .child("Test rows")
                            .child(div().flex_1().h(px(1.)).bg(theme.line)),
                    )
                    .child(
                        uniform_list("rows", rows.len(), move |range, _window, _cx| {
                            range
                                .map(|ix| {
                                    div()
                                        .id(ix)
                                        .h(px(ROW_HEIGHT))
                                        .px(px(9.))
                                        .flex()
                                        .items_center()
                                        .rounded(px(8.))
                                        .text_color(row_ink)
                                        .hover(|style| style.bg(row_hover))
                                        .child(rows[ix].clone())
                                })
                                .collect()
                        })
                        .track_scroll(self.scroll.clone())
                        .flex_1(),
                    )
            })
            .children(self.render_toast(cx))
            .children(self.render_media(cx))
            .children({
                #[cfg(windows)]
                let pending = self.pending_update.is_some();
                #[cfg(not(windows))]
                let pending = false;
                pending.then(|| {
                    div()
                        .id("restart-to-update")
                        .h(px(ROW_HEIGHT))
                        .flex_none()
                        .px(px(9.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .text_color(row_ink)
                        .hover(|style| style.bg(row_hover))
                        .cursor_pointer()
                        .on_click(cx.listener(|_this, _, _, _| {
                            #[cfg(windows)]
                            if let Some(update) = &_this.pending_update {
                                update.restart(_this.engine);
                            }
                        }))
                        .child("Restart to update")
                })
            })
            .child(self.render_foot(cx))
            .children(self.render_favorite_drop())
            .children(self.render_drag_layer(cx))
            .when(!self.native_modal, |sidebar| {
                sidebar.children(self.render_overlay(window, cx))
            })
            .child(self.render_resize_edge(cx))
            // The mouse's back and forward buttons, over the sidebar, move
            // between spaces; over the page they go back and forward.
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, _, _, cx| this.step_space(-1, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(|this, _, _, cx| this.step_space(1, cx)),
            )
            .when(
                !self.site_panel_open && self.space_editor.is_none(),
                |sidebar| {
                    // Heard before the lists scroll, so a sideways swipe doesn't
                    // also move them.
                    let shell = cx.entity().downgrade();
                    let width = self.sidebar_width() as f32;
                    let right = self.layout.sidebar_right;
                    sidebar.child(
                        canvas(
                            |_, _, _| {},
                            move |_, _, window, _| {
                                let shell = shell.clone();
                                window.on_mouse_event(
                                    move |event: &ScrollWheelEvent, phase, window, cx| {
                                        let x = f32::from(event.position.x);
                                        // Over the sidebar only, not where its
                                        // window reaches over the page.
                                        let view_width = f32::from(window.viewport_size().width);
                                        let over = if right {
                                            x >= view_width - width
                                        } else {
                                            x <= width
                                        };
                                        if phase != DispatchPhase::Capture || !over {
                                            return;
                                        }
                                        let delta = event.delta.pixel_delta(window.line_height());
                                        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
                                        let swiped = shell
                                            .update(cx, |this, cx| this.swipe_spaces(dx, dy, cx))
                                            .unwrap_or(false);
                                        if swiped {
                                            cx.stop_propagation();
                                        }
                                    },
                                );
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                },
            )
            .when(self.resizing.is_some(), |sidebar| {
                // GPUI captures the pointer on a press, so the drag goes on
                // over the page; these hear it anywhere in the window.
                let shell = cx.entity().downgrade();
                sidebar.child(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window, _| {
                            let moved = shell.clone();
                            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                                if phase == DispatchPhase::Capture {
                                    let _ = moved.update(cx, |this, cx| {
                                        if event.pressed_button == Some(MouseButton::Left) {
                                            this.resize_sidebar_to(f32::from(event.position.x), cx);
                                        } else {
                                            this.end_sidebar_resize(cx);
                                        }
                                    });
                                }
                            });
                            let released = shell.clone();
                            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                                if phase == DispatchPhase::Capture {
                                    let _ =
                                        released.update(cx, |this, cx| this.end_sidebar_resize(cx));
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_full(),
                )
            });
        #[cfg(feature = "mock")]
        if self.engine.is_mock() {
            return self.render_mock(sidebar.into_any_element(), chrome, cx);
        }
        if out {
            // The rest of the view is clear, over the page, for the shadow.
            // Whether the pointer is over the sidebar comes from the
            // window's own moves and its leaving: GPUI's hover listeners
            // don't hear the pointer leave the window.
            let shell = cx.entity().downgrade();
            let width = self.sidebar_width() as f32;
            let right = self.layout.sidebar_right;
            div()
                .size_full()
                .when(self.shared_overlay && right, |view| {
                    view.flex().justify_end()
                })
                .child(sidebar)
                .child(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window, _| {
                            let moved = shell.clone();
                            window.on_mouse_event(
                                move |event: &MouseMoveEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Bubble {
                                        let x = f32::from(event.position.x);
                                        let view_width = f32::from(window.viewport_size().width);
                                        let over = if right {
                                            x > view_width - width
                                        } else {
                                            x < width
                                        };
                                        let _ = moved.update(cx, |this, cx| {
                                            if over != this.sidebar_hovered {
                                                this.on_sidebar_hover(over, cx);
                                            }
                                        });
                                    }
                                },
                            );
                            let left = shell.clone();
                            window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                                if phase == DispatchPhase::Bubble {
                                    let _ = left
                                        .update(cx, |this, cx| this.on_sidebar_hover(false, cx));
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_full(),
                )
                .into_any_element()
        } else if self.applied_reach > 0 || self.shared_overlay {
            // Clear over the page, where the site panel reaches. With the
            // sidebar on the right the window reaches left of it.
            div()
                .size_full()
                .flex()
                .when(self.layout.sidebar_right, |view| view.justify_end())
                .child(sidebar)
                .into_any_element()
        } else {
            sidebar.into_any_element()
        }
    }
}

impl Render for Shell {
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.shared_overlay && !self.engine.is_mock() {
            return self.render_sidebar(window, cx);
        }
        let sidebar = if self.engine.is_mock() {
            Some(
                div()
                    .absolute()
                    .inset_0()
                    .child(self.render_sidebar(window, cx)),
            )
        } else {
            let mode = self.layout_mode;
            let hidden_at_right =
                mode == Some(LayoutMode::SidebarHidden) && self.layout.sidebar_right;
            (mode != Some(LayoutMode::PageAlone)).then(|| {
                let sidebar = self.render_sidebar(window, cx);
                div()
                    .absolute()
                    .inset_0()
                    .when(hidden_at_right, |view| view.flex().justify_end())
                    .child(sidebar)
            })
        };
        if self.native_modal {
            return div().size_full().children(sidebar).into_any_element();
        }
        let command_bar = self
            .command_bar
            .as_ref()
            .filter(|bar| bar.child.is_none())
            .map(|bar| {
                let placement = bar.entity.read(cx).placement();
                gpui::deferred(overlay::place(window, placement).child(bar.entity.clone()))
                    .with_priority(4)
            });
        let find_bar = self
            .find_bar
            .as_ref()
            .filter(|(bar, _)| bar.child.is_none())
            .map(|(bar, _)| {
                let placement = find_bar::view_options(self.page_right()).placement;
                gpui::deferred(overlay::place(window, placement).child(bar.entity.clone()))
                    .with_priority(3)
            });
        let peek = self.inline_peek(cx).map(|(peek, height)| {
            let placement =
                crate::library_peek::view_options(self.layout.sidebar_right, height).placement;
            gpui::deferred(overlay::place(window, placement).child(peek)).with_priority(3)
        });
        let vault_picker = self
            .thread_browser
            .picker
            .as_ref()
            .filter(|(picker, _)| picker.child.is_none())
            .map(|(picker, _)| {
                let pending = &picker.entity.read(cx).pending;
                let size = window.viewport_size();
                let placement = crate::vault_view::placement(
                    pending.field,
                    pending.accounts.len(),
                    self.page_left(),
                    (f32::from(size.width) as i32, f32::from(size.height) as i32),
                );
                gpui::deferred(overlay::place(window, placement).child(picker.entity.clone()))
                    .with_priority(3)
            });
        let library = self
            .library_view
            .as_ref()
            .or(self.library_leaving.as_ref())
            .filter(|view| view.child.is_none());
        let crash = self.crash_view.as_ref().filter(|view| view.child.is_none());
        let page_view = self
            .settings_view
            .as_ref()
            .filter(|view| view.child.is_none())
            .map(|view| gpui::AnyView::from(view.entity.clone()))
            .or_else(|| library.map(|view| gpui::AnyView::from(view.entity.clone())))
            .or_else(|| {
                self.thread_view
                    .as_ref()
                    .filter(|view| view.child.is_none())
                    .map(|view| gpui::AnyView::from(view.entity.clone()))
            })
            .or_else(|| crash.map(|view| gpui::AnyView::from(view.entity.clone())))
            .map(|view| overlay::place(window, self.page_placement).child(view));
        let prompt = self
            .close_prompt
            .as_ref()
            .filter(|view| view.child.is_none())
            .map(|view| {
                let placement =
                    close_prompt::view_options(self.page_left(), self.page_right()).placement;
                gpui::deferred(overlay::place(window, placement).child(view.entity.clone()))
                    .with_priority(6)
            });
        let prompt_scrim = prompt.is_some().then(|| {
            gpui::deferred(div().absolute().inset_0().occlude().child(overlay::body(
                "modal-scrim",
                0.,
                0.,
            )))
            .with_priority(5)
        });
        let dismiss = command_bar.is_some()
            || self.site_panel_open
            || self.menu.is_some()
            || self.peek_open()
            || self.space_editor.is_some();
        let outside = dismiss.then(|| {
            let dismiss = cx.listener(|this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.close_command_bar(true, cx);
                this.close_menu(cx);
                this.close_site_panel(cx);
                this.close_peek(false, cx);
                this.close_space_editor(cx);
            });
            overlay::place(window, self.page_placement)
                .id("overlay-dismiss")
                .block_mouse_except_scroll()
                .on_any_mouse_down(dismiss)
                .child(overlay::dismiss_area())
        });
        let (mock_content, sidebar) = if self.engine.is_mock() {
            (sidebar, None)
        } else {
            (None, sidebar)
        };
        div()
            .size_full()
            .relative()
            .children(mock_content)
            .children(page_view)
            .children(outside)
            .children(sidebar)
            .children(find_bar)
            .children(peek)
            .children(vault_picker)
            .children(command_bar)
            .children(prompt_scrim)
            .children(prompt)
            .into_any_element()
    }
}
