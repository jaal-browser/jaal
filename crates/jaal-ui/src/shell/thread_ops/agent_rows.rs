use super::*;
use crate::theme::TypeScale;

impl Shell {
    pub(super) fn browser_thread_tabs(
        &self,
        thread: &str,
    ) -> Vec<crate::thread_browser_view::TabWork> {
        self.thread_browser
            .tabs
            .iter()
            .filter_map(|(&tab, owned)| {
                if owned.thread != thread {
                    return None;
                }
                let row = self.tabs().iter().find(|row| row.tab == tab);
                let page = row
                    .map(|row| (row.url.as_str(), row.title.as_ref()))
                    .or_else(|| {
                        owned
                            .page
                            .as_ref()
                            .filter(|(url, _)| url != "about:blank")
                            .map(|(url, title)| (url.as_str(), title.as_str()))
                    });
                // A page without a title shows its site, not a cut-off URL.
                let title = page.map_or_else(
                    || "Opening page".into(),
                    |(url, title)| match title {
                        "" => crate::shell::split_url(url).0,
                        title if title == url => crate::shell::split_url(url).0,
                        title => title.to_owned(),
                    },
                );
                Some(crate::thread_browser_view::TabWork {
                    tab,
                    title,
                    icon: row
                        .and_then(|row| row.favicon.as_ref().map(|(_, image)| image.clone()))
                        .or_else(|| page.and_then(|(url, _)| self.favicons.image(url))),
                    paused: owned.paused,
                    approvals: owned.approvals.clone(),
                    sign_in: owned.sign_in.clone(),
                })
            })
            .collect()
    }

    /// The sites open in a thread's tabs, which decide the skills limited to
    /// a site that it gets.
    pub(super) fn thread_hosts(&self, id: &str) -> Vec<String> {
        let related = self
            .ai
            .threads
            .iter()
            .find(|thread| thread.id == id)
            .map(|thread| self.owned_thread_tabs(thread))
            .unwrap_or_default();
        let mut hosts: Vec<String> = self
            .tabs()
            .iter()
            .filter(|row| {
                related.contains(&row.tab)
                    || self
                        .thread_browser
                        .tabs
                        .get(&row.tab)
                        .is_some_and(|owned| owned.thread == id)
            })
            .map(|row| crate::shell::split_url(&row.url).0)
            .collect();
        hosts.sort();
        hosts.dedup();
        hosts
    }

    pub(super) fn agent_tab_rows(
        &self,
        thread_id: &str,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.browser_thread_tabs(thread_id)
            .into_iter()
            .map(|work| {
                let tab = work.tab;
                let thread_id = thread_id.to_owned();
                let status = if work.sign_in.is_some() {
                    "Wants to sign in"
                } else if work.paused {
                    "You took over"
                } else if work.approvals.is_empty() {
                    "Agent tab"
                } else {
                    "Waiting for approval"
                };
                div()
                    .id(gpui::SharedString::from(format!(
                        "agent-tab-{}",
                        tab_element_id(tab)
                    )))
                    .relative()
                    .ml(px(18.))
                    .px(px(9.))
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .caption()
                    .text_color(self.theme.ink_2)
                    .hover(|row| row.bg(self.theme.fill_hover))
                    .child(crate::favicons::render(
                        work.icon.as_ref(),
                        crate::favicons::Ground::of(&self.theme),
                        14.,
                    ))
                    .child(div().truncate().flex_1().child(work.title))
                    .child(div().text_color(self.theme.ink_3).child(status))
                    .children(crate::thread_browser_view::fixture_target("agent-tab"))
                    .when(work.paused && work.approvals.is_empty(), |row| {
                        row.child(
                            div()
                                .id(gpui::SharedString::from(format!(
                                    "agent-tab-give-back-{}",
                                    tab_element_id(tab)
                                )))
                                .relative()
                                .px(px(4.))
                                .underline()
                                .child("Give back")
                                .children(crate::thread_browser_view::fixture_target("give-back"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.give_back_browser_tab(&thread_id, tab, cx);
                                })),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.activate_tab(tab, cx)))
                    .into_any_element()
            })
            .collect()
    }
}
