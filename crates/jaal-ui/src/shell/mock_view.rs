use std::time::Duration;

use gpui::{AnyElement, Background, Styled, div, prelude::*, px};
use jaal_engine::WindowState;

use super::{CommandBar, LayoutMode, Shell, Window, WindowInfo, theme};

impl Shell {
    pub(super) fn prepare_mock_window(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let engine = self.engine;
        let handle = self.engine_window;
        window.on_window_should_close(cx, move |_, _| engine.close_window(handle).is_err());
        window.focus(&self.focus_handle);
        self.mock_window_changed(window, cx);
    }

    pub(super) fn mock_window_changed(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let size = window.viewport_size();
        self.info = Some(WindowInfo {
            window: self.engine_window,
            state: if window.is_fullscreen() {
                WindowState::Fullscreen
            } else if window.is_maximized() {
                WindowState::Maximized
            } else {
                WindowState::Normal
            },
            active: window.is_window_active(),
            client_width: f32::from(size.width) as i32,
            client_height: f32::from(size.height) as i32,
            scale: window.scale_factor(),
        });
        self.apply_layout(cx);
    }

    pub(super) fn schedule_mock_loads(&mut self, cx: &mut gpui::Context<Self>) {
        let engine = self.engine;
        self.mock_loads = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(140))
                .await;
            let _ = engine.finish_mock_loads();
        }));
    }

    pub(super) fn render_mock(
        &self,
        sidebar: AnyElement,
        chrome: Background,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let left = self.page_left() as f32;
        let right = self.page_right() as f32;
        let width = px(self.sidebar_width() as f32);
        let frame = if self.layout_mode == Some(LayoutMode::PageAlone) {
            px(0.)
        } else {
            px(theme::PAGE_FRAME as f32)
        };
        let page_color = theme::oklch(
            if self.dark { 0.25 } else { 0.965 },
            0.014,
            self.theme.hue,
            1.,
        );
        let url = self
            .active_row()
            .map(|tab| tab.url.clone())
            .unwrap_or_default();
        let title = self
            .active_row()
            .map(|tab| tab.title.clone())
            .unwrap_or_default();
        let page = div()
            .id("mock-page")
            .absolute()
            .left(px(left))
            .right(px(right))
            .top(frame)
            .bottom(frame)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px_4()
            .gap_2()
            .rounded(px(theme::PAGE_RADIUS))
            .bg(page_color)
            .border_1()
            .border_color(self.theme.card_outline)
            .font_family(theme::FONT)
            .text_color(self.theme.ink)
            .child(div().text_xl().child(title))
            .child(
                div()
                    .truncate()
                    .text_sm()
                    .text_color(self.theme.ink_2)
                    .child(url),
            )
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.close_command_bar(false, cx);
                    window.focus(&this.focus_handle);
                }),
            );
        let sidebar = match self.layout_mode {
            Some(LayoutMode::PageAlone) => None,
            Some(LayoutMode::SidebarHidden) => Some(
                div()
                    .id("mock-sidebar-edge")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(px(super::EDGE as f32))
                    .when(self.layout.sidebar_right, |edge| edge.right_0())
                    .when(!self.layout.sidebar_right, |edge| edge.left_0())
                    .on_mouse_move(cx.listener(|this, _, _, cx| {
                        this.slide_sidebar_out(super::window_layout::SidebarReveal::Pointer, cx)
                    }))
                    .into_any_element(),
            ),
            _ => Some(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(width)
                    .when(self.layout.sidebar_right, |pane| pane.right_0())
                    .when(!self.layout.sidebar_right, |pane| pane.left_0())
                    .child(sidebar)
                    .into_any_element(),
            ),
        };
        let bar = self.command_bar.as_ref().map(|bar| {
            let (width, top) = CommandBar::inline_bounds();
            div()
                .absolute()
                .top(px(top as f32))
                .left(px(left))
                .right(px(right))
                .flex()
                .justify_center()
                .child(
                    div()
                        .w(px(width as f32))
                        .flex_none()
                        .child(bar.entity.clone()),
                )
        });
        div()
            .relative()
            .size_full()
            .bg(chrome)
            .child(page)
            .children(sidebar)
            .children(bar)
            .into_any_element()
    }
}
