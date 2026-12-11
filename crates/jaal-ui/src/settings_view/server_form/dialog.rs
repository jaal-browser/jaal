//! How the Add server dialog is drawn, over the page it belongs to.
use gpui::{
    AnyElement, Context, Div, Entity, Focusable, Rgba, SharedString, Window, div, prelude::*, px,
    svg,
};

use super::super::{SettingsView, controls::Kind, trace};
use super::{ServerForm, ValueRow};
use crate::{
    icons,
    text_input::TextInput,
    theme::{TypeScale, radius, size, space},
};

impl SettingsView {
    fn form_field(
        &self,
        label: &'static str,
        hint: Option<&'static str>,
        field: AnyElement,
    ) -> Div {
        let theme = &self.data.theme;
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .note()
                    .medium()
                    .text_color(theme.ink_2)
                    .child(label)
                    .children(hint.map(|hint| {
                        div()
                            .ml_auto()
                            .caption()
                            .regular()
                            .text_color(theme.ink_3)
                            .child(hint)
                    })),
            )
            .child(field)
    }

    fn form_input(
        &self,
        id: String,
        input: &Entity<TextInput>,
        leading: Option<AnyElement>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let focused = input.focus_handle(cx).is_focused(window);
        self.input_box(id, input, focused, leading)
    }

    /// URL or Command, the current one raised.
    fn form_segment(
        &self,
        id: &'static str,
        label: &'static str,
        icon: &'static str,
        command: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let theme = &self.data.theme;
        let on = self
            .pages
            .form
            .as_ref()
            .is_some_and(|form| form.command == command);
        div()
            .id(id)
            .h(px(28.))
            .px(px(space::S3))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(radius::SMALL))
            .note()
            .text_color(if on { theme.ink } else { theme.ink_2 })
            .when(on, |seg| {
                seg.medium()
                    .bg(theme.raised)
                    .shadow(theme.raised_shadow.clone())
            })
            .cursor_pointer()
            .child(svg().path(icon).size(px(13.)).text_color(theme.ink_2))
            .child(label)
            .children(trace(format!("{id}-{on}")))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(form) = this.pages.form.as_mut() {
                    form.command = command;
                }
                cx.notify();
            }))
    }

    /// One header or variable: its name, its value, Secret or Plain, and remove.
    fn form_value_row(
        &self,
        index: usize,
        row: &ValueRow,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (label, icon, kind) = if row.secret {
            ("Secret", Some(icons::LOCK), Kind::Tinted)
        } else {
            ("Plain", None, Kind::Ghost)
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                self.form_input(format!("ai-form-key-{index}"), &row.key, None, window, cx)
                    .code_name()
                    .w(px(150.))
                    .flex_none(),
            )
            .child(
                self.form_input(
                    format!("ai-form-value-{index}"),
                    &row.value,
                    None,
                    window,
                    cx,
                )
                .code_name()
                .flex_1()
                .min_w_0(),
            )
            .child(
                self.row_button(
                    format!("ai-form-secret-{index}"),
                    label,
                    icon,
                    kind,
                    cx.listener(move |this, _, _, cx| this.toggle_secret(index, cx)),
                )
                .px(px(space::S2)),
            )
            .child(self.row_button(
                format!("ai-form-remove-{index}"),
                "",
                Some(icons::CLOSE),
                Kind::Ghost,
                cx.listener(move |this, _, _, cx| {
                    if let Some(form) = this.pages.form.as_mut()
                        && index < form.rows.len()
                    {
                        form.rows.remove(index);
                    }
                    cx.notify();
                }),
            ))
            .into_any_element()
    }

    /// The headers or variables, then the button that adds one.
    fn form_values(&self, form: &ServerForm, window: &Window, cx: &mut Context<Self>) -> Div {
        let rows: Vec<AnyElement> = form
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| self.form_value_row(index, row, window, cx))
            .collect();
        let (title, add) = if form.command {
            ("Environment variables", "Add variable")
        } else {
            ("Headers", "Add header")
        };
        let add = self.row_button(
            "ai-form-add-value",
            add,
            Some(icons::PLUS),
            Kind::Ghost,
            cx.listener(|this, _, window, cx| this.add_value_row(window, cx)),
        );
        self.form_field(
            title,
            Some("Only if the server's docs ask for one"),
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(6.))
                .children(rows.into_iter().map(|row| div().w_full().child(row)))
                .child(add.ml(px(-10.)))
                .into_any_element(),
        )
    }

    fn form_body(&self, form: &ServerForm, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = &self.data.theme;
        let reach = div()
            .flex()
            .child(
                div()
                    .p(px(2.))
                    .flex()
                    .gap(px(2.))
                    .rounded(px(radius::MEDIUM))
                    .bg(theme.fill)
                    .child(self.form_segment("ai-form-url", "URL", icons::LINK, false, cx))
                    .child(self.form_segment(
                        "ai-form-command",
                        "Command",
                        icons::space_icon("terminal"),
                        true,
                        cx,
                    )),
            )
            .into_any_element();
        let name = self
            .form_input("ai-form-name".into(), &form.name, None, window, cx)
            .into_any_element();
        let url = form.address.read(cx).text().trim().to_owned();
        let site = (!form.command && url.starts_with("http")).then(|| self.site_icon(&url, 14.));
        let address = self
            .form_input("ai-form-address".into(), &form.address, site, window, cx)
            .into_any_element();
        div()
            .px(px(space::S5))
            .pt(px(space::S3))
            .pb(px(18.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(self.form_field("Name", None, name))
            .child(self.form_field("How jaal reaches it", None, reach))
            .child(self.form_field(if form.command { "Command" } else { "URL" }, None, address))
            .child(self.form_values(form, window, cx))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .caption()
                    .text_color(theme.ink_3)
                    .child(
                        svg()
                            .path(icons::SHIELD)
                            .size(px(13.))
                            .flex_none()
                            .mt(px(1.5))
                            .text_color(theme.ink_3),
                    )
                    .child(div().flex_1().min_w_0().child(
                        "Secrets go to Windows Credential Manager, never to jaal's settings file. If the server offers a sign-in, jaal starts it after you add it.",
                    )),
            )
            .children(form.error.clone().map(|error| {
                div().caption().text_color(theme.danger).child(error)
            }))
    }

    fn form_footer(&self, editing: bool, cx: &mut Context<Self>) -> Div {
        let theme = &self.data.theme;
        let paste = self.row_button(
            "ai-form-paste",
            "Paste JSON from the server's docs",
            Some(icons::CLIPBOARD),
            Kind::Ghost,
            cx.listener(|this, _, window, cx| this.paste_into_form(window, cx)),
        );
        let cancel = self.row_button(
            "ai-form-cancel",
            "Cancel",
            None,
            Kind::Ghost,
            cx.listener(|this, _, window, cx| {
                this.pages.form = None;
                window.focus(&this.focus);
                cx.notify();
            }),
        );
        let save = self.row_button(
            "ai-form-save",
            if editing { "Save" } else { "Add server" },
            None,
            Kind::Primary,
            cx.listener(|this, _, _, cx| this.save_form(cx)),
        );
        let enter = div()
            .h(px(size::CHIP))
            .px(px(5.))
            .flex()
            .items_center()
            .rounded(px(radius::SMALL - 1.))
            .bg(Rgba {
                a: 0.2,
                ..theme.on_accent
            })
            .tag()
            .strong()
            .child("Enter");
        div()
            .h(px(60.))
            .pl(px(space::S5))
            .pr(px(14.))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .border_t_1()
            .border_color(theme.line)
            .bg(theme.surface_2)
            .child(paste.ml(px(-10.)).regular())
            .child(div().flex_1())
            .child(Self::large(cancel))
            .child(Self::large(save).pr(px(6.)).child(enter))
    }

    /// The dialog over the Tools page, when it is open.
    pub(in crate::settings_view) fn server_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let form = self.pages.form.as_ref()?;
        let theme = &self.data.theme;
        let title: SharedString = match &form.previous {
            Some(name) => format!("Edit {name}").into(),
            None => "Add an MCP server".into(),
        };
        let dialog = div()
            .id("ai-server-dialog")
            .occlude()
            .w(px(540.))
            .max_w_full()
            .flex_none()
            .rounded(px(radius::LARGE + 2.))
            .bg(theme.surface)
            .border_1()
            .border_color(theme.line)
            .shadow(theme.pop_shadow.clone())
            .overflow_hidden()
            .child(
                div()
                    .px(px(space::S5))
                    .pt(px(18.))
                    .pb(px(space::S1))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(div().title().child(title))
                    .child(
                        div()
                            .note()
                            .text_color(theme.ink_2)
                            .child("Every thread gets it, in every space. You can turn it off for a space after."),
                    ),
            )
            .child(self.form_body(form, window, cx))
            .child(self.form_footer(form.previous.is_some(), cx))
            .children(trace("ai-server-dialog".into()));
        Some(
            div()
                .id("ai-server-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .bg(theme.scrim())
                .overflow_y_scroll()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(space::S12 + space::S6))
                .px(px(space::S4))
                .child(dialog)
                .into_any_element(),
        )
    }
}
