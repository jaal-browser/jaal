//! The media player above the sidebar's foot shows the playing tab's icon,
//! title and site with pause and next buttons. It stays after pausing, with a
//! play button, until the tab closes or its sound starts elsewhere. A click
//! on it shows the tab.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::*, px, svg};
use jaal_engine::{MediaAction, Tab};

use super::{Shell, split_url};
use crate::icons;
use crate::log;
use crate::theme::{TypeScale, radius, size};

/// The tab the player shows, and whether the player paused it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Media {
    pub tab: Tab,
    pub paused: bool,
}

/// What the player shows after a tab's sound changes: the newest sound
/// wins, and a tab that falls silent on its own leaves the player.
fn media_after(
    current: Option<Media>,
    tab: Tab,
    audible: bool,
    fallback: impl FnOnce() -> Option<Media>,
) -> Option<Media> {
    match current {
        _ if audible => Some(Media { tab, paused: false }),
        Some(media) if media.tab == tab && !media.paused => fallback(),
        other => other,
    }
}

impl Shell {
    pub(super) fn audible_fallback(&self) -> Option<Media> {
        self.tabs.iter().find(|row| row.audible).map(|row| Media {
            tab: row.tab,
            paused: false,
        })
    }

    /// A tab's sound changed.
    pub(super) fn on_tab_audio(&mut self, tab: Tab, audible: bool) {
        let next = media_after(self.media, tab, audible, || self.audible_fallback());
        if next != self.media {
            log(&format!(
                "ui: media {}",
                if next.is_some() { "shown" } else { "gone" }
            ));
        }
        self.media = next;
    }

    fn media_act(&mut self, action: MediaAction, cx: &mut Context<Self>) {
        let Some(media) = self.media.as_mut() else {
            return;
        };
        log(&format!("ui: media {action:?}"));
        if let Err(error) = self.engine.tab_media(media.tab, action) {
            log(&format!("ui: media {action:?} failed: {error}"));
            return;
        }
        match action {
            MediaAction::Pause => media.paused = true,
            MediaAction::Play => media.paused = false,
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn render_media(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let media = self.media?;
        let row = self.row_for(media.tab)?;
        let theme = &self.theme;
        let (host, _) = split_url(&row.url);
        let button = |id: &'static str, icon: &'static str| {
            div()
                .id(id)
                .size(px(26.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::MEDIUM))
                .hover(|style| style.bg(theme.fill))
                .active(|style| style.bg(theme.fill_press))
                .child(
                    svg()
                        .path(icon)
                        .size(px(size::ICON))
                        .text_color(theme.ink_2),
                )
        };
        let sub = if row.muted {
            format!("{host} · Muted")
        } else if media.paused {
            format!("{host} · Paused")
        } else {
            host.to_string()
        };
        let tab = media.tab;
        Some(
            div()
                .id("media")
                .mt(px(6.))
                .h(px(44.))
                .flex_none()
                .pl(px(10.))
                .pr(px(4.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(radius::LARGE))
                .bg(theme.tile)
                .border_1()
                .border_color(theme.tile_edge)
                .on_click(cx.listener(move |this, _, _, cx| this.activate_tab(tab, cx)))
                .child(self.page_favicon("media", &row.url, Some(row), size::ICON))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .caption()
                                .strong()
                                .text_color(theme.ink)
                                .child(row.title.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .caption()
                                .text_color(theme.ink_3)
                                .child(sub),
                        ),
                )
                .child(if media.paused {
                    button("media-play", icons::PLAY).on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.media_act(MediaAction::Play, cx)
                    }))
                } else {
                    button("media-pause", icons::PAUSE).on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.media_act(MediaAction::Pause, cx)
                    }))
                })
                .child(
                    button("media-next", icons::NEXT).on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.media_act(MediaAction::Next, cx)
                    })),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jaal_engine::sys::jaal_handle;

    fn tab(slot: u32) -> Tab {
        Tab::from_raw(jaal_handle {
            slot,
            generation: 1,
        })
    }

    #[test]
    fn the_newest_sound_takes_the_player_and_silence_takes_it_away() {
        let playing = media_after(None, tab(1), true, || None);
        assert_eq!(
            playing,
            Some(Media {
                tab: tab(1),
                paused: false
            })
        );
        // Another tab starts playing: it takes over.
        let other = media_after(playing, tab(2), true, || None);
        assert_eq!(other.unwrap().tab, tab(2));
        // The first tab falling silent changes nothing now.
        assert_eq!(media_after(other, tab(1), false, || None), other);
        // The shown tab falling silent on its own: the player goes.
        assert_eq!(media_after(other, tab(2), false, || None), None);
    }

    #[test]
    fn the_player_returns_to_a_tab_that_is_still_playing() {
        let first = media_after(None, tab(1), true, || None);
        let second = media_after(first, tab(2), true, || first);
        assert_eq!(media_after(second, tab(2), false, || first), first);
    }

    #[test]
    fn a_tab_the_player_paused_stays_with_a_play_button() {
        let paused = Some(Media {
            tab: tab(1),
            paused: true,
        });
        assert_eq!(media_after(paused, tab(1), false, || None), paused);
        assert_eq!(
            media_after(paused, tab(1), true, || None),
            Some(Media {
                tab: tab(1),
                paused: false
            })
        );
    }
}
