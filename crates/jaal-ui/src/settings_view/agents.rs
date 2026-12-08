use super::*;

#[cfg(windows)]
#[derive(Clone)]
pub(crate) struct ConnectedAgent {
    pub id: String,
    pub name: String,
    pub access: &'static str,
}

impl SettingsView {
    #[cfg(windows)]
    pub(super) fn connected_agents(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.data.agents.is_empty() {
            return None;
        }
        let theme = &self.data.theme;
        Some(
            div()
                .pt(px(12.))
                .pb(px(4.))
                .child("Connected agents")
                .children(self.data.agents.iter().map(|agent| {
                    let id = agent.id.clone();
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .py(px(6.))
                        .child(div().flex_1().truncate().child(agent.name.clone()))
                        .child(div().text_color(theme.ink_3).child(agent.access))
                        .child(
                            div()
                                .id(SharedString::from(format!("revoke-agent-{}", agent.id)))
                                .cursor_pointer()
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .bg(theme.fill)
                                .hover(|style| style.bg(theme.fill_hover))
                                .child("Revoke")
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    let id = id.clone();
                                    view.call(cx, move |shell, cx| {
                                        shell.revoke_outside_agent(&id, cx)
                                    });
                                })),
                        )
                }))
                .into_any_element(),
        )
    }

    #[cfg(not(windows))]
    pub(super) fn connected_agents(&self, _cx: &mut Context<Self>) -> Option<AnyElement> {
        None
    }
}
