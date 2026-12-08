//! The chips beside the field: the tabs an Ask carries and its model.

use super::*;

/// A mention chip's title stops here with an ellipsis. The width goes on
/// the text itself: GPUI clips a shrunk flex child without one.
const CHIP_TITLE: f32 = 100.;

/// A page title without the site's own name, so "GitHub - zed-industries/zed"
/// reads "zed-industries/zed".
pub(crate) fn short_title(title: &str, host: &str) -> String {
    let site: String = host
        .split('.')
        .next()
        .unwrap_or(host)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let named = |part: &str| {
        let plain: String = part.chars().filter(char::is_ascii_alphanumeric).collect();
        !site.is_empty() && plain.eq_ignore_ascii_case(&site)
    };
    let parts = [" | ", " · ", " — ", " – "]
        .iter()
        .fold(title.to_owned(), |title, separator| {
            title.replace(separator, " - ")
        });
    parts
        .split(" - ")
        .map(str::trim)
        .find(|part| !part.is_empty() && !named(part))
        .unwrap_or(title)
        .to_owned()
}

impl CommandBar {
    /// The tabs this Ask takes, as chips at the field's right end: the
    /// This tab chip, then each `@` tab, two at most and a count for more.
    pub(super) fn context_chips(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = &self.theme;
        let mut tabs: Vec<(Tab, String, String)> = Vec::new();
        if let Some(tab) = self.context.ask_tab {
            let url = self
                .context
                .close_targets
                .iter()
                .find(|open| open.tab == tab)
                .map(|open| open.url.clone())
                .unwrap_or_default();
            tabs.push((tab, "This tab".into(), url));
        }
        tabs.extend(self.mentions.iter().map(|open| {
            let host = crate::shell::split_url(&open.url).0;
            let title = if open.title.is_empty() {
                host
            } else {
                short_title(&open.title, &host)
            };
            (open.tab, title, open.url.clone())
        }));
        let more = tabs.len().saturating_sub(2);
        let mut chips: Vec<AnyElement> = tabs
            .into_iter()
            .take(2)
            .map(|(tab, title, url)| {
                div()
                    .id(("context-chip", tab.raw().slot as usize))
                    .h(px(24.))
                    .flex_none()
                    .pl(px(space::S1 + 2.))
                    .pr(px(space::S1 / 2.))
                    .flex()
                    .items_center()
                    .gap(px(space::S1 + 2.))
                    .rounded(px(radius::SMALL))
                    .bg(theme.fill)
                    .caption()
                    .text_color(theme.ink_2)
                    .child(self.page_icon("composer-chip", &url, Some(tab), 14.))
                    .child(div().max_w(px(CHIP_TITLE)).truncate().child(title))
                    .child(
                        div()
                            .id(("remove-context", tab.raw().slot as usize))
                            .size(px(18.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(radius::SMALL - 2.))
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.fill_press))
                            .child(
                                svg()
                                    .path(icons::CLOSE)
                                    .size(px(12.))
                                    .text_color(theme.ink_3),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.remove_context(tab, cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        if more > 0 {
            chips.push(
                ui::chip(format!("+{more}"), theme)
                    .h(px(24.))
                    .into_any_element(),
            );
        }
        chips
    }

    /// The model this thread will use; a click or Ctrl+Shift+M lists the
    /// others.
    pub(super) fn model_chip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = &self.theme;
        let choice = self.current_model();
        if self.no_provider() {
            return None;
        }
        let choosable = self.choices().len() > 1;
        Some(
            div()
                .id("model-chip")
                .h(px(24.))
                .flex_none()
                .px(px(space::S2))
                .flex()
                .items_center()
                .gap(px(space::S1 + 2.))
                .rounded(px(radius::SMALL))
                .caption()
                .text_color(theme.ink_2)
                .when(self.choosing_model, |chip| chip.bg(theme.selected))
                .when(choosable, |chip| {
                    chip.cursor_pointer()
                        .hover(|style| style.bg(theme.fill_hover))
                        .on_click(cx.listener(|this, _, _, cx| this.choose_model(cx)))
                })
                .child(crate::ai::model_menu::logo(
                    &choice.provider,
                    theme.dark,
                    14.,
                ))
                .child(self.model_name(&choice))
                .when(choosable, |chip| {
                    chip.child(
                        svg()
                            .path(icons::DOWN)
                            .size(px(12.))
                            .text_color(theme.ink_3),
                    )
                })
                .into_any_element(),
        )
    }

    /// The model list's rows, from the menu Settings › AI uses too.
    pub(super) fn model_menu_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let usable: Vec<&crate::ai::providers::Instance> = self.context.providers.iter().collect();
        let current = self.current_model();
        let bar = cx.entity().downgrade();
        crate::ai::model_menu::Menu {
            theme: &self.theme,
            usable: &usable,
            current: Some(&current),
            small: false,
            follow_default: false,
            prefix: "composer-model",
            trace: |_| None,
        }
        .rows(std::rc::Rc::new(move |pick, _, cx| {
            if let Some(choice) = pick {
                let _ = bar.update(cx, |bar, cx| bar.pick_model(choice, cx));
            }
        }))
    }
}
