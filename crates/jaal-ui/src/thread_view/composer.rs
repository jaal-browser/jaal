//! The follow-up box under a thread, with its `@` list.

use super::*;

impl ThreadView {
    pub(super) fn mention_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let hover = theme.fill_hover;
        let mut pick_index = 0;
        let rows = self.mention_rows().into_iter().map(|block| match block {
            Block::Section(title) => ui::section_header(title, theme)
                .pt(px(space::S2))
                .into_any_element(),
            Block::Row(row) => {
                let index = pick_index;
                pick_index += 1;
                let selected = index == self.mention_index;
                let lead = match &row.lead {
                    Lead::Glyph(glyph) => ui::icon(glyph, theme.ink_3).into_any_element(),
                    Lead::Page { url, .. } => self.favicon(url, size::ICON),
                };
                let pick = row.pick.clone();
                div()
                    .id(SharedString::from(format!("thread-mention-{index}")))
                    .h(px(size::CONTROL))
                    .px(px(space::S2))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .rounded(px(radius::MEDIUM))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(theme.selected))
                    .hover(move |style| style.bg(hover))
                    .child(lead)
                    .child(div().flex_1().min_w_0().truncate().child(row.title.clone()))
                    .child(
                        div()
                            .max_w(relative_width())
                            .truncate()
                            .caption()
                            .text_color(theme.ink_3)
                            .child(row.detail.clone()),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.pick_mention(pick.clone(), cx)),
                    )
                    .into_any_element()
            }
            Block::Note(note) => div()
                .px(px(space::S2))
                .py(px(space::S2))
                .caption()
                .text_color(theme.ink_3)
                .child(note)
                .into_any_element(),
            _ => div().into_any_element(),
        });
        ui::menu(theme)
            .max_h(px(320.))
            .children(rows.collect::<Vec<_>>())
            .into_any_element()
    }

    pub(super) fn composer(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let ink = theme.ink;
        let running = self.running();
        let given: Vec<&OpenTab> = self
            .mentions
            .iter()
            .filter_map(|tab| self.context.tabs.iter().find(|open| open.tab == *tab))
            .collect();
        div()
            .flex_none()
            .w_full()
            .max_w(px(COLUMN + 2. * space::S6))
            .mx_auto()
            .px(px(space::S6))
            .pb(px(space::S6))
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .when(self.mention.is_some(), |box_| {
                box_.child(self.mention_list(cx))
            })
            .children(self.queued.iter().map(|text| {
                div()
                    .px(px(space::S4))
                    .caption()
                    .text_color(theme.ink_3)
                    .truncate()
                    .child(format!("Queued: {text}"))
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S2))
                    .px(px(space::S4))
                    .py(px(space::S3))
                    .rounded(px(radius::LARGE))
                    .border_1()
                    .border_color(theme.line_strong)
                    .bg(theme.surface)
                    .when(!given.is_empty(), |field| {
                        field.child(div().flex().flex_wrap().gap(px(space::S1)).children(
                            given.into_iter().map(|open| {
                                let tab = open.tab;
                                div()
                                    .id(SharedString::from(format!("thread-chip-{}", open.url)))
                                    .h(px(size::CHIP + space::S1))
                                    .pl(px(space::S2))
                                    .pr(px(space::S1))
                                    .flex()
                                    .items_center()
                                    .gap(px(space::S1))
                                    .rounded(px(radius::SMALL))
                                    .bg(theme.fill)
                                    .caption()
                                    .child(self.favicon(&open.url, 12.))
                                    .child(
                                        div().max_w(px(200.)).truncate().child(open.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "thread-chip-x-{}",
                                                open.url
                                            )))
                                            .cursor_pointer()
                                            .text_color(theme.ink_3)
                                            .hover(move |style| style.text_color(ink))
                                            .child(ui::icon(icons::CLOSE, theme.ink_3))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.mentions.retain(|given| *given != tab);
                                                cx.notify();
                                            })),
                                    )
                            }),
                        ))
                    })
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(space::S2))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .py(px(space::S1 + 2.))
                                    .body()
                                    .child(self.prompt.clone()),
                            )
                            .child(
                                Button::ghost("thread-at", "", theme)
                                    .icon(icons::AT)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let text = this.prompt.read(cx).text().to_owned();
                                        let text = if text.is_empty()
                                            || text.ends_with(char::is_whitespace)
                                        {
                                            format!("{text}@")
                                        } else {
                                            format!("{text} @")
                                        };
                                        this.prompt
                                            .update(cx, |input, cx| input.set_text(text, cx));
                                        this.mention = Some(String::new());
                                        window.focus(&this.prompt.focus_handle(cx));
                                        cx.notify();
                                    })),
                            )
                            .when(running, |row| {
                                row.child(
                                    Button::secondary("stop-ai", "Stop", theme)
                                        .icon(icons::STOP)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.request(json!({ "method": "interrupt" }), cx);
                                        })),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}
