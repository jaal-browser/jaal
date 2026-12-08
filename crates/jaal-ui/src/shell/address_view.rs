use super::*;

impl Shell {
    pub(super) fn render_address(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let field = div()
            .id("address")
            .h(px(32.))
            .flex_none()
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(9.))
            .text_size(px(12.5))
            .line_height(px(18.))
            .overflow_hidden();
        let (host, path) = self
            .active_row()
            .map(|row| split_url(&row.url))
            .unwrap_or_default();
        let loading = self.active_row().is_some_and(|row| row.loading);
        field
            .relative()
            .when(loading, |field| {
                // The design's loading mark: an accent line along the
                // field's bottom edge.
                field.child(
                    div()
                        .absolute()
                        .left_0()
                        .bottom_0()
                        .h(px(2.))
                        .w(gpui::relative(0.55))
                        .bg(theme.accent),
                )
            })
            .bg(theme.fill)
            .hover(|style| style.bg(theme.line))
            .on_click(cx.listener(|this, _, _, cx| this.edit_address(cx)))
            .child(if host.is_empty() {
                div()
                    .flex_1()
                    .truncate()
                    .text_color(theme.ink_3)
                    .child("Search or enter address")
            } else {
                div()
                    .flex_1()
                    .flex()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.ink)
                            .child(host),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.ink_2)
                            .child(path),
                    )
            })
            // Pinned extensions, after the address as in Chrome's toolbar and
            // Zen's.
            .children(
                self.extensions
                    .iter()
                    .filter(|row| row.info.pinned)
                    .map(|row| self.render_extension_button(row, cx).into_any_element())
                    .collect::<Vec<_>>(),
            )
            // The site panel's button at the right end, as in Zen.
            .child({
                let site_button = self.site_button.clone();
                div()
                    .id("site-controls")
                    .relative()
                    .size(px(22.))
                    .mr(px(-3.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .when(self.site_panel_open, |button| button.bg(theme.line))
                    .hover(|style| style.bg(theme.line))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.toggle_site_panel(window, cx);
                    }))
                    .child(
                        canvas(move |bounds, _, _| site_button.set(bounds), |_, _, _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(
                        svg()
                            .path(icons::SITE)
                            .size(px(16.))
                            .flex_none()
                            .text_color(theme.ink_2),
                    )
            })
    }
}
