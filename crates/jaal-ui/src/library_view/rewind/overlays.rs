//! Rewind's frame: the page as a whole, its off and first-day states, the
//! Restore confirmation and the More menu.

use gpui::{
    AnimationExt, AnyElement, Context, Entity, Focusable, IntoElement, Window, deferred, div,
    prelude::*, px,
};

use super::{
    AskRestore, FirstVisit, FocusSearch, LastVisit, NextDay, Popover, PreviousDay, StepBack,
    StepForward, StretchBack, StretchForward, model, timeline,
};
use crate::icons;
use crate::library_view::LibraryView;
use crate::motion;
use crate::sidebar::FolderColor;
use crate::text_input::TextInput;
use crate::theme::{Theme, TypeScale, radius, size, space};
use crate::ui::{self, Button, EmptyState, MenuItem};

/// The bar above the body, as the Library draws it beside the search.
const BAR: f32 = 16. + 32. + 8.;

impl LibraryView {
    /// Library › Rewind's body, `width` wide.
    pub(in crate::library_view) fn render_rewind(
        &mut self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if std::mem::take(&mut self.rewind.refocus) || self.focus_handle.is_focused(window) {
            window.focus(&self.rewind.focus);
        }
        self.rewind_load(cx);
        if !self.rewind.info.enabled {
            return self.rewind_off(cx);
        }
        let height = f32::from(window.viewport_size().height) - BAR;
        let week = self.rewind.week;
        let first_day = self.rewind.first_visit.is_none() && self.rewind.loaded.is_some();
        let body = if week {
            self.rewind_week(width - 2. * space::S4, height, cx)
        } else {
            let stage = if first_day {
                self.rewind_first_day()
            } else {
                let stage_height = height - space::S2 - timeline::HEIGHT;
                self.rewind_stage(width, stage_height, window, cx)
            };
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(stage)
                .child(self.rewind_timeline(width - 2. * space::S4, window, cx))
                .into_any_element()
        };
        let body = div().size_full().relative().child(body).with_animation(
            ("rewind-mode", usize::from(week)),
            motion::SWITCH.animation(),
            |body, t| {
                let t = motion::SWITCH.ease(t);
                body.opacity(t).top(px(motion::mix(space::S1, 0., t)))
            },
        );
        let more = matches!(self.rewind.popover, Some(Popover::More)).then(|| self.rewind_more(week, cx));
        div()
            .key_context(super::CONTEXT)
            .track_focus(&self.rewind.focus)
            .on_action(cx.listener(|this, _: &StepBack, _, cx| this.rewind_step(-1, false, cx)))
            .on_action(cx.listener(|this, _: &StepForward, _, cx| this.rewind_step(1, false, cx)))
            .on_action(cx.listener(|this, _: &StretchBack, _, cx| this.rewind_step(-1, true, cx)))
            .on_action(cx.listener(|this, _: &StretchForward, _, cx| this.rewind_step(1, true, cx)))
            .on_action(cx.listener(|this, _: &PreviousDay, _, cx| this.rewind_page_day(-1, cx)))
            .on_action(cx.listener(|this, _: &NextDay, _, cx| this.rewind_page_day(1, cx)))
            .on_action(cx.listener(|this, _: &FirstVisit, _, cx| this.rewind_end(false, cx)))
            .on_action(cx.listener(|this, _: &LastVisit, _, cx| this.rewind_end(true, cx)))
            .on_action(cx.listener(|this, _: &AskRestore, window, cx| this.rewind_ask_restore(window, cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                window.focus(&this.query.focus_handle(cx));
            }))
            .size_full()
            .relative()
            .child(body)
            .children(more)
            .into_any_element()
    }

    /// Rewind is off: what it does and keeps, and its own switch.
    fn rewind_off(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let actions = div()
            .mt(px(space::S2))
            .flex()
            .gap(px(space::S2))
            .child(
                Button::primary("rewind-turn-on", "Turn on Rewind", theme).on_click(cx.listener(
                    |this, _, _, cx| this.call(cx, |shell, cx| shell.set_rewind_enabled(true, cx)),
                )),
            )
            .child(
                Button::ghost("rewind-choose", "Choose what to record", theme)
                    .on_click(cx.listener(|this, _, _, cx| this.call(cx, |shell, cx| shell.open_rewind_settings(cx)))),
            );
        centered(
            EmptyState::new(
                icons::REWIND,
                "Go back to any moment of your day",
                "Rewind keeps the pages you visit, their text and one picture of each. \
                 Search them, move through a day, and reopen the tabs you had.",
                theme,
            )
            .line(
                icons::LOCK,
                "Kept on this computer, in this profile. Nothing syncs, and AI doesn’t need to be on.",
            )
            .line(
                icons::EYE_OFF,
                "Never what you type, private windows, the Agent profile, or pages with a password or payment field.",
            )
            .line(icons::TRASH, "Delete a stretch, a day, a site or everything, whenever you like.")
            .action(actions),
        )
    }

    /// Rewind is on and has nothing yet.
    fn rewind_first_day(&self) -> AnyElement {
        let theme = &self.data.theme;
        centered(
            EmptyState::new(
                icons::REWIND,
                "Rewind starts now",
                "Each page you spend a few seconds on shows up here, with its text and a picture \
                 of how it looked. Come back later today to move through it.",
                theme,
            )
            .line(icons::LOCK, "Kept on this computer, in this profile. Nothing syncs.")
            .line(
                icons::EYE_OFF,
                "Never what you type, private windows, or pages with a password or payment field.",
            ),
        )
    }

    /// "Restore 7 tabs": where they go, the folder's name, and what loads.
    pub(super) fn rewind_confirm(
        &self,
        input: &Entity<TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let moment = page.moment();
        let tabs = moment.tabs.len();
        let front = moment.front.map(|front| &page.day.visits[front]);
        let gone_from = front.and_then(|visit| visit.space.clone()).filter(|name| page.space(Some(name)).is_none());
        let target = match &gone_from {
            Some(_) => page.info.spaces.iter().find(|space| space.id == page.info.active_space),
            None => page.space(front.and_then(|visit| visit.space.as_deref())),
        };
        let target_name = target.map_or_else(|| "this space".to_string(), |space| space.name.clone());
        let body = match gone_from {
            Some(old) => format!(
                "{old} no longer exists, so they open in a new folder in {target_name}, each where you left it. \
                 The tabs in your Today stay as they are."
            ),
            None => format!(
                "They open in a new folder in {target_name}, each where you left it. \
                 The tabs in your Today stay as they are."
            ),
        };
        let folder = theme.folder(nearest_folder(target.map_or(theme.hue, |space| space.hue)));
        let site = front.map(|visit| site_name(&visit.host())).unwrap_or_default();
        let focused = input.focus_handle(cx).is_focused(window);
        ui::menu(theme)
            .w(px(336.))
            .p(px(space::S4))
            .child(div().title().child(format!("Restore {}", model::count(tabs, "tab", "tabs"))))
            .child(div().mt(px(space::S1)).text_color(theme.ink_2).child(body))
            .child(
                div()
                    .mt(px(space::S4))
                    .h(px(size::CONTROL))
                    .px(px(11.))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .rounded(px(radius::MEDIUM))
                    .bg(theme.surface)
                    .border_2()
                    .border_color(if focused { theme.accent } else { theme.line_strong })
                    .child(ui::icon(icons::FOLDER, folder))
                    .child(div().flex_1().min_w_0().child(input.clone())),
            )
            .child(
                div()
                    .mt(px(space::S4))
                    .flex()
                    .gap(px(space::S2))
                    .child(Button::primary("rewind-confirm", "Restore", theme).on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Some(Popover::Restore { input, .. }) = &this.rewind.popover {
                                let name = input.read(cx).text().to_string();
                                this.rewind_restore(name, cx);
                            }
                        },
                    )))
                    .child(Button::ghost("rewind-cancel", "Cancel", theme).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.rewind.popover = None;
                            this.rewind.refocus = true;
                            cx.notify();
                        },
                    ))),
            )
            .child(
                div()
                    .mt(px(space::S4))
                    .mx(px(-space::S4))
                    .mb(px(-space::S4))
                    .px(px(space::S4))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(theme.line)
                    .caption()
                    .text_color(theme.ink_3)
                    .child(if tabs > 1 {
                        format!("Only the {site} tab loads now. The rest load when you open them.")
                    } else {
                        format!("The {site} tab loads now.")
                    }),
            )
            .with_animation("rewind-confirm-open", motion::OPEN.animation(), |pop, t| {
                pop.opacity(motion::ease_out(t)).mt(px(motion::mix(-space::S1, 0., motion::OPEN.ease(t))))
            })
            .into_any_element()
    }

    /// The More menu by its button: above the date row in Day, under it in
    /// Week.
    fn rewind_more(&self, week: bool, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.rewind;
        let theme = &self.data.theme;
        let stretch = page.current_stretch().map(|stretch| (stretch.start, stretch.end));
        let day = (page.day.start, page.day.end);
        let settings = |id: &'static str, label: &'static str| {
            MenuItem::new(id, label, theme).on_click(cx.listener(|this, _, _, cx| {
                this.rewind.popover = None;
                this.call(cx, |shell, cx| shell.open_rewind_settings(cx));
            }))
        };
        let menu = ui::menu(theme)
            .w(px(220.))
            .child(settings("rewind-recorded", "What’s recorded…"))
            .child(settings("rewind-skip", "Skip a site…"))
            .child(divider(theme))
            .when_some(stretch.filter(|_| !week), |menu, (start, end)| {
                menu.child(
                    MenuItem::new("rewind-delete-stretch", "Delete this stretch", theme)
                        .danger()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.rewind_delete(start, end, "stretch", cx)
                        })),
                )
            })
            .when(!week, |menu| {
                menu.child(
                    MenuItem::new("rewind-delete-day", "Delete this day", theme)
                        .danger()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.rewind_delete(day.0, day.1, "day", cx)
                        })),
                )
            })
            .child(settings("rewind-delete-site", "Delete a site…"))
            .child(divider(theme))
            .child(
                MenuItem::new("rewind-turn-off", "Turn off Rewind", theme).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.rewind.popover = None;
                        this.call(cx, |shell, cx| shell.set_rewind_enabled(false, cx));
                    },
                )),
            );
        let placed = div().absolute().right(px(space::S4));
        let placed = if week {
            placed.top(px(space::S2 + 32. + space::S1))
        } else {
            placed.bottom(px(timeline::HEIGHT - space::S4 + space::S1))
        };
        deferred(placed.child(menu).with_animation(
            "rewind-more-open",
            motion::OPEN.animation(),
            |menu, t| menu.opacity(motion::ease_out(t)),
        ))
        .with_priority(1)
        .into_any_element()
    }
}

impl LibraryView {
    /// "Paused" beside the Rewind section, so it shows from every section.
    pub(in crate::library_view) fn rewind_nav_chip(&self) -> Option<AnyElement> {
        let info = &self.data.rewind;
        let theme = &self.data.theme;
        (info.enabled && info.paused).then(|| {
            div()
                .h(px(size::CHIP))
                .px(px(space::S2))
                .flex()
                .items_center()
                .gap(px(space::S1))
                .rounded(px(radius::SMALL))
                .bg(theme.fill)
                .caption()
                .text_color(theme.ink_2)
                .child(timeline::svg_icon(icons::PAUSE, theme.ink_2, 12.))
                .child("Paused")
                .into_any_element()
        })
    }

    /// In Rewind the search shows "/" at rest, and "Ctrl ↵ Ask" while it
    /// has the keyboard with AI on.
    pub(in crate::library_view) fn rewind_field_hint(&self, focused: bool) -> Option<AnyElement> {
        if self.section != crate::library_view::Section::Rewind || !self.data.rewind.enabled {
            return None;
        }
        let theme = &self.data.theme;
        let key = |label: &'static str| {
            div()
                .min_w(px(20.))
                .h(px(20.))
                .px(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::SMALL))
                .bg(theme.fill)
                .caption()
                .text_color(theme.ink_3)
                .child(label)
        };
        match (focused, self.data.rewind.ai_on) {
            (false, _) if self.query_text.is_empty() => Some(
                key("/")
                    .relative()
                    .child(super::pointer::anchor("search", self.rewind.anchors.clone()))
                    .into_any_element(),
            ),
            (true, true) => Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S1))
                    .caption()
                    .text_color(theme.ink_3)
                    .child(key("Ctrl"))
                    .child(key("↵"))
                    .child("Ask")
                    .into_any_element(),
            ),
            _ => None,
        }
    }
}

fn centered(empty: EmptyState) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .items_center()
        .justify_center()
        .child(empty)
        .into_any_element()
}

fn divider(theme: &Theme) -> impl IntoElement {
    div().my(px(space::S1)).h(px(1.)).bg(theme.line)
}

/// The folder color closest to a space's accent, so the new folder reads
/// as that space's.
pub(crate) fn nearest_folder(hue: f32) -> FolderColor {
    let hues = [
        (FolderColor::Coral, 30.),
        (FolderColor::Amber, 75.),
        (FolderColor::Green, 155.),
        (FolderColor::Blue, 250.),
        (FolderColor::Violet, 295.),
    ];
    let distance = |a: f32, b: f32| {
        let d = (a - b).rem_euclid(360.);
        d.min(360. - d)
    };
    hues.into_iter()
        .min_by(|a, b| distance(a.1, hue).total_cmp(&distance(b.1, hue)))
        .map_or(FolderColor::Blue, |(color, _)| color)
}

/// "Wikipedia" for en.wikipedia.org, "YouTube" and so on: a site as people
/// name it, from its host.
fn site_name(host: &str) -> String {
    let parts: Vec<&str> = host.trim_start_matches("www.").split('.').collect();
    let name = match parts.as_slice() {
        [.., name, _] => *name,
        [name] => *name,
        [] => host,
    };
    match name {
        "youtube" => "YouTube".into(),
        "github" => "GitHub".into(),
        "stackoverflow" => "Stack Overflow".into(),
        other => {
            let mut chars = other.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_named_from_its_host() {
        assert_eq!(site_name("en.wikipedia.org"), "Wikipedia");
        assert_eq!(site_name("www.youtube.com"), "YouTube");
        assert_eq!(site_name("localhost"), "Localhost");
    }

    #[test]
    fn a_restored_folder_takes_the_color_nearest_its_space() {
        assert_eq!(nearest_folder(42.), FolderColor::Coral);
        assert_eq!(nearest_folder(250.), FolderColor::Blue);
        assert_eq!(nearest_folder(355.), FolderColor::Coral);
    }
}
