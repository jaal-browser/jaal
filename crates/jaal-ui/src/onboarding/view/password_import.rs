use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use super::super::steps::PasswordStage;
use super::super::{Setup, plural};
use super::{Palette, icon, shadow, spinner, switch};
use crate::theme::oklch;

impl Setup {
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    pub(super) fn passwords_screen(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let flow = &self.flow;
        let browser = flow.password_browser();
        let name = browser.map_or("Your browser".to_string(), |b| b.name.clone());
        let gecko = browser.is_some_and(|browser| browser.is_gecko());
        let app_bound = browser
            .into_iter()
            .flat_map(|browser| flow.chosen_profiles(browser))
            .filter_map(|profile| profile.app_bound_password_count)
            .map(|count| count.max(0))
            .sum::<i64>();
        let export_hint = if app_bound > 0 {
            let saved = plural(app_bound, "saved password uses", "saved passwords use");
            format!(
                "{saved} app-bound encryption. Export a password CSV from {name} to bring them over."
            )
        } else {
            format!("Export a password CSV from {name}, then import it here.")
        };
        let export_label = if gecko {
            "Open the three-dot menu and export passwords."
        } else {
            "Click Download file, under Export passwords."
        };
        let export_detail = if gecko {
            "Enter your Primary Password if the browser asks."
        } else if cfg!(target_os = "macos") {
            "Your browser may ask you to authenticate."
        } else {
            "Windows may ask for your PIN."
        };
        let stage = flow.password_stage;
        let current = match stage {
            PasswordStage::Start => 1,
            PasswordStage::Opened => 2,
            PasswordStage::Found | PasswordStage::Importing => 3,
            PasswordStage::Done => 0,
        };
        let csv_rows = self.csv().map_or(0, |(_, rows)| *rows);
        let step =
            |n: usize, title: String, detail: Option<AnyElement>, action: Option<AnyElement>| {
                let done = stage == PasswordStage::Done || n < current;
                let is_current = n == current;
                let later =
                    current > 0 && n > current && !(stage == PasswordStage::Opened && n == 3);
                div()
                    .flex()
                    .items_start()
                    .gap(px(12.))
                    .px(px(12.))
                    .py(px(11.))
                    .rounded(px(10.))
                    .bg(p.tile)
                    .border_1()
                    .border_color(if is_current { p.accent } else { p.tile_edge })
                    .when(later, |d| d.opacity(0.55))
                    .child(
                        div()
                            .size(px(22.))
                            .flex_none()
                            .rounded_full()
                            .bg(if done { p.ok } else { p.fill })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.ink_2)
                            .child(if done {
                                icon("setup/check.svg", 12., gpui::rgb(0xffffff)).into_any_element()
                            } else {
                                div().child(n.to_string()).into_any_element()
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.ink)
                                    .child(title),
                            )
                            .children(detail),
                    )
                    .children(action)
            };
        let small = |text: String| {
            div()
                .text_size(px(12.))
                .text_color(p.ink_3)
                .child(text)
                .into_any_element()
        };
        let open_button = (stage == PasswordStage::Start && !gecko).then(|| {
            div()
                .id("pw-open")
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(9.))
                .bg(p.raised)
                .border_1()
                .border_color(p.raised_edge)
                .shadow(vec![shadow(oklch(0.3, 0.03, p.h, 0.12), 1., 3., 0.)])
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.ink)
                .cursor_pointer()
                .map(|el| self.act(el, false, cx, |this, cx| this.open_password_page(cx)))
                .child("Open")
                .into_any_element()
        });
        let third_detail: AnyElement = match stage {
            PasswordStage::Start if gecko => self
                .link("pw-file", p, "Choose the exported CSV", 12.)
                .map(|el| self.act(el, false, cx, |this, cx| this.choose_csv(cx)))
                .into_any_element(),
            PasswordStage::Start => small("From Downloads, by itself.".into()),
            PasswordStage::Opened => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .mt(px(6.))
                .text_size(px(12.))
                .text_color(p.ink_2)
                .child(spinner(p, self.entered))
                .child("Watching Downloads…")
                .child(
                    self.link("pw-file", p, "or choose the file", 12.)
                        .map(|el| self.act(el, false, cx, |this, cx| this.choose_csv(cx))),
                )
                .into_any_element(),
            PasswordStage::Found | PasswordStage::Importing | PasswordStage::Done => {
                let file_name = self
                    .csv()
                    .and_then(|(path, _)| path.file_name())
                    .map_or(format!("{name} Passwords.csv"), |n| {
                        n.to_string_lossy().into_owned()
                    });
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .mt(px(6.))
                            .h(px(46.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .rounded(px(9.))
                            .bg(p.raised)
                            .border_1()
                            .border_color(p.raised_edge)
                            .shadow(vec![shadow(oklch(0.3, 0.03, p.h, 0.12), 1., 3., 0.)])
                            .child(
                                div()
                                    .w(px(24.))
                                    .h(px(28.))
                                    .rounded(px(4.))
                                    .bg(oklch(0.56, 0.09, 140., 1.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(7.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(gpui::rgb(0xffffff))
                                    .child("CSV"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .text_size(px(12.5))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.ink)
                                            .child(file_name),
                                    )
                                    .child(div().text_size(px(11.5)).text_color(p.ink_3).child(
                                        format!(
                                            "{} · in Downloads",
                                            plural(csv_rows, "password", "passwords")
                                        ),
                                    )),
                            ),
                    )
                    .when_some(self.csv_error.clone(), |d, error| {
                        d.child(
                            div()
                                .mt(px(6.))
                                .text_size(px(12.))
                                .text_color(p.warn_ink)
                                .child(error),
                        )
                    })
                    .when(stage == PasswordStage::Importing, |d| {
                        d.child(
                            div()
                                .mt(px(6.))
                                .text_size(px(12.))
                                .text_color(p.ink_3)
                                .child(if self.csv_queued {
                                    "Waiting for the browser import to finish…"
                                } else {
                                    "Importing passwords…"
                                }),
                        )
                    })
                    .when(stage == PasswordStage::Done, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .mt(px(6.))
                                .text_color(p.ok)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(13.))
                                .child(icon("setup/check.svg", 16., p.ok))
                                .child(format!(
                                    "{} are in.{}",
                                    plural(flow.passwords_in, "password", "passwords"),
                                    if self.csv_recycled() {
                                        format!(
                                            " The file is in the {}.",
                                            super::super::system::TRASH_NAME
                                        )
                                    } else {
                                        String::new()
                                    }
                                )),
                        )
                    })
                    .into_any_element()
            }
        };
        let more_locked = flow.locked().len() > 1 && flow.password_index + 1 < flow.locked().len();
        let later_label = if more_locked {
            format!("Skip {name}")
        } else {
            "Do this later".into()
        };
        let mut buttons = Vec::new();
        if stage == PasswordStage::Done {
            buttons.push(
                self.button("pw-next", p, "Continue".into(), true, true)
                    .map(|el| self.act(el, true, cx, |this, cx| this.password_continue(cx)))
                    .into_any_element(),
            );
        } else {
            buttons.push(
                self.button("pw-later", p, later_label, false, !self.csv_importing)
                    .map(|el| self.act(el, false, cx, |this, cx| this.password_continue(cx)))
                    .into_any_element(),
            );
            let found = stage == PasswordStage::Found;
            let label = if found {
                format!("Import {}", plural(csv_rows, "password", "passwords"))
            } else {
                "Import passwords".into()
            };
            buttons.push(
                self.button("pw-import", p, label, true, found)
                    .map(|el| {
                        self.act(el, true, cx, move |this, cx| {
                            if found {
                                this.import_csv(cx)
                            }
                        })
                    })
                    .into_any_element(),
            );
        }
        let delete = flow.delete_csv;
        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(self.head(
                p,
                format!("{name}'s passwords take one more step"),
                Some(export_hint),
            ))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(step(1, format!("Open {name}'s password settings"), Some(small(
                        if gecko { format!("In {name}, go to about:logins.") } else { format!("jaal opens {name} at Settings › Passwords.") },
                    )), open_button))
                    .child(step(2, export_label.into(), Some(small(export_detail.into())), None))
                    .child(step(3, "Import the exported file".into(), Some(third_detail), None))
                    .child(
                        div()
                            .id("pw-delete")
                            .flex()
                            .items_start()
                            .gap(px(10.))
                            .mt(px(8.))
                            .mx(px(4.))
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .text_color(p.ink_2)
                            .map(|el| self.act(el, false, cx, |this, cx| this.toggle_delete_csv(cx)))
                            .child(div().mt(px(1.)).child(switch(p, delete)))
                            .child("Delete the file after importing. It holds every password as plain text."),
                    ),
            )
            .child(Self::buttons(buttons))
            .into_any_element()
    }
}
