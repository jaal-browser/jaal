use super::*;

impl SpaceEditor {
    pub(super) fn render_cleanup_instruction(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let instruction = self.shell.upgrade().and_then(|shell| {
            shell
                .read(cx)
                .cleanup_space_instruction(self.space.id)
                .map(str::to_owned)
        });
        div()
            .id("space-cleanup-rule")
            .mb(px(8.))
            .px(px(6.))
            .py(px(4.))
            .rounded(px(5.))
            .cursor_pointer()
            .hover(move |style| style.bg(theme.fill_press))
            .child("What goes here")
            .children(instruction.map(|text| div().mt(px(2.)).text_color(theme.ink_2).child(text)))
            .on_click(cx.listener(|this, _, window, cx| {
                let space = this.space.id;
                let _ = this.shell.update(cx, |shell, cx| {
                    shell.close_space_editor(cx);
                    shell.open_cleanup_rule(Some((space, None)), window, cx);
                });
            }))
    }
}
