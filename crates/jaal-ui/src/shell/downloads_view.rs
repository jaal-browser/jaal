//! The downloads button at the left of the sidebar's foot, and the popover
//! it opens: the design's Downloads view. Like the sidebar's menus, the
//! popover draws inside the sidebar's own window, above the foot.

use super::Shell;
use super::sidebar_view::{DismissMenu, MENU_CONTEXT};
use crate::downloads::{self, SHOWN};
use crate::icons;
use crate::log;
use crate::motion;
use gpui::{
    AnimationExt, AnyElement, Context, Corner, FontWeight, SharedString, Window, anchored,
    deferred, div, point, prelude::*, px, svg,
};
use jaal_engine::{Download, DownloadAction, DownloadState};

/// Chrome's full list of downloads, behind "Show all".
const DOWNLOADS_URL: &str = "chrome://downloads";

impl Shell {
    /// Reads the list again from the engine.
    pub(super) fn refresh_downloads(&mut self, cx: &mut Context<Self>) {
        match self.engine.downloads(self.engine_window) {
            Ok(list) => {
                // The log says when a download's state changes, not each
                // step of its progress.
                let states = |list: &[Download]| {
                    list.iter()
                        .map(|download| format!("{} {:?}", download.name, download.state))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                if states(&list) != states(&self.downloads) {
                    log(&format!("ui: downloads: {}", states(&list)));
                }
                self.downloads = list;
                cx.notify();
            }
            Err(error) => log(&format!("ui: could not list downloads: {error}")),
        }
    }

    /// A download started in this window: show it, as Chrome opens its
    /// bubble, bringing a hidden sidebar out for it.
    pub(super) fn on_download_started(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_downloads(cx);
        log("ui: download started");
        self.open_downloads(window, cx);
        self.slide_sidebar_out(false, cx);
    }

    pub(super) fn open_downloads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(cx);
        self.close_space_editor(cx);
        self.downloads_open = true;
        window.focus(&self.downloads_focus);
        cx.notify();
    }

    pub(super) fn close_downloads(&mut self, cx: &mut Context<Self>) {
        if self.downloads_open {
            self.downloads_open = false;
            if self.sidebar_out {
                self.hide_sidebar_soon(cx);
            }
            cx.notify();
        }
    }

    fn act_on_download(&mut self, id: u32, action: DownloadAction, cx: &mut Context<Self>) {
        log(&format!("ui: download {id} {action:?}"));
        if let Err(error) = self.engine.act_on_download(self.engine_window, id, action) {
            log(&format!("ui: could not {action:?} download {id}: {error}"));
        }
        // The engine's change event brings the new state; this is sooner.
        self.refresh_downloads(cx);
    }

    /// The button at the left of the foot. While something downloads, it
    /// takes the accent and a bar under it shows how far all of it is.
    pub(super) fn render_download_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let running = downloads::any_running(&self.downloads);
        let (received, total) = self
            .downloads
            .iter()
            .filter(|download| download.state == DownloadState::InProgress && download.total > 0.)
            .fold((0., 0.), |(received, total), download| {
                (received + download.received, total + download.total)
            });
        div()
            .id("downloads")
            .relative()
            .size(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .when(self.downloads_open, |button| button.bg(theme.fill))
            .hover(|style| style.bg(theme.fill_hover))
            .on_click(cx.listener(|this, _, window, cx| {
                if this.downloads_open {
                    this.close_downloads(cx);
                } else {
                    this.refresh_downloads(cx);
                    this.open_downloads(window, cx);
                }
            }))
            .child(
                svg()
                    .path(icons::DOWNLOAD)
                    .size(px(16.))
                    .text_color(if running {
                        theme.accent_ink
                    } else {
                        theme.ink_2
                    }),
            )
            .when(running, |button| {
                let done = if total > 0. {
                    (received / total) as f32
                } else {
                    0.
                };
                button.child(
                    div()
                        .absolute()
                        .bottom(px(1.))
                        .left(px(5.))
                        .w(px(14.))
                        .h(px(2.))
                        .rounded(px(1.))
                        .bg(theme.line)
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(done))
                                .rounded(px(1.))
                                .bg(theme.accent),
                        ),
                )
            })
    }

    /// The popover over the foot: the last few downloads, newest first.
    pub(super) fn render_downloads(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let height: f32 = window.viewport_size().height.into();
        let rows: Vec<AnyElement> = self
            .downloads
            .iter()
            .take(SHOWN)
            .map(|download| self.render_download(download, cx))
            .collect();
        let empty = rows.is_empty();
        deferred(
            anchored()
                .anchor(Corner::BottomLeft)
                .position(point(px(8.), px(height - 42. - 4.)))
                .child(
                    div()
                        .id("downloads-popover")
                        .key_context(MENU_CONTEXT)
                        .track_focus(&self.downloads_focus)
                        .on_action(
                            cx.listener(|this, _: &DismissMenu, _, cx| this.close_downloads(cx)),
                        )
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_downloads(cx)))
                        // The sidebar's width, less 8 DIPs each side.
                        .w(px(self.sidebar_width() as f32 - 16.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .p(px(10.))
                        .rounded(px(13.))
                        .bg(theme.menu)
                        .border_1()
                        .border_color(theme.glass_edge)
                        .shadow(theme.glass_shadow.clone())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .pb(px(6.))
                                .child(
                                    div()
                                        .flex_1()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Downloads"),
                                )
                                .child(
                                    div()
                                        .id("downloads-all")
                                        .h(px(24.))
                                        .px(px(8.))
                                        .flex()
                                        .items_center()
                                        .rounded(px(7.))
                                        .text_size(px(12.5))
                                        .text_color(theme.ink_2)
                                        .hover(|style| style.bg(theme.fill))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.close_downloads(cx);
                                            this.open_tab(DOWNLOADS_URL, cx);
                                        }))
                                        .child("Show all"),
                                ),
                        )
                        .when(empty, |popover| {
                            popover.child(
                                div()
                                    .py(px(10.))
                                    .text_size(px(12.5))
                                    .text_color(theme.ink_3)
                                    .child("Files you download show here."),
                            )
                        })
                        .children(rows)
                        .with_animation("downloads-in", motion::pop_in(), |popover, t| {
                            popover
                                .opacity(t.clamp(0., 1.))
                                .relative()
                                .top(px(motion::mix(10., 0., t)))
                        }),
                ),
        )
        .with_priority(1)
        .into_any_element()
    }

    fn render_download(&self, download: &Download, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let id = download.id;
        let done = download.state == DownloadState::Complete && download.file_exists;
        let running = download.state == DownloadState::InProgress;
        let icon_button = |name: &'static str, icon: &'static str| {
            div()
                .id((name, id as usize))
                .size(px(24.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .hover(|style| style.bg(theme.fill))
                .child(svg().path(icon).size(px(14.)).text_color(theme.ink_2))
        };
        let text_button = |name: &'static str, label: &'static str, strong: bool| {
            div()
                .id((name, id as usize))
                .h(px(24.))
                .px(px(9.))
                .flex()
                .items_center()
                .rounded(px(7.))
                .text_size(px(12.5))
                .when(strong, |button| {
                    button.bg(theme.danger).text_color(theme.on_accent)
                })
                .when(!strong, |button| {
                    button.bg(theme.fill).hover(|style| style.bg(theme.line))
                })
                .child(label)
        };
        let row = div()
            .id(("download", id as usize))
            .min_h(px(44.))
            .px(px(4.))
            .py(px(4.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .when(done, |row| {
                row.hover(|style| style.bg(theme.fill_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.act_on_download(id, DownloadAction::Open, cx)
                    }))
            })
            .child(
                svg()
                    .path(icons::FILE)
                    .size(px(16.))
                    .flex_none()
                    .text_color(if download.dangerous {
                        theme.danger
                    } else {
                        theme.ink_2
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .child(SharedString::from(download.name.clone())),
                    )
                    .when_some(downloads::progress(download), |text, done| {
                        text.child(
                            div()
                                .mt(px(5.))
                                .mb(px(3.))
                                .h(px(4.))
                                .rounded(px(2.))
                                .bg(theme.fill)
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(done))
                                        .rounded(px(2.))
                                        .bg(theme.accent),
                                ),
                        )
                    })
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.5))
                            .text_color(if download.dangerous {
                                theme.danger
                            } else {
                                theme.ink_3
                            })
                            .child(downloads::status(download)),
                    )
                    .when(download.dangerous, |text| {
                        // Chrome holds the file until the user chooses.
                        text.child(
                            div()
                                .mt(px(6.))
                                .flex()
                                .gap(px(6.))
                                .child(text_button("download-discard", "Delete", true).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.act_on_download(id, DownloadAction::Discard, cx)
                                    }),
                                ))
                                .child(text_button("download-keep", "Keep", false).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.act_on_download(id, DownloadAction::Keep, cx)
                                    }),
                                )),
                        )
                    }),
            );
        let action = if running && !download.dangerous {
            Some(
                icon_button("download-cancel", icons::CLOSE).on_click(cx.listener(
                    move |this, _, _, cx| this.act_on_download(id, DownloadAction::Cancel, cx),
                )),
            )
        } else if done {
            Some(
                icon_button("download-folder", icons::FOLDER).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.act_on_download(id, DownloadAction::ShowInFolder, cx)
                    },
                )),
            )
        } else if download.state == DownloadState::Interrupted && download.can_resume {
            Some(
                icon_button("download-resume", icons::RELOAD).on_click(cx.listener(
                    move |this, _, _, cx| this.act_on_download(id, DownloadAction::Resume, cx),
                )),
            )
        } else {
            None
        };
        row.when_some(action, |row, action| row.child(action))
            .into_any_element()
    }
}
