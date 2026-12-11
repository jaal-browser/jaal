//! The model chip's panel, T3 Code's layout: labs on a rail, the lab's
//! models, then how hard the model thinks. Left and Right move between the
//! columns, so one panel picks both without closing.

use gpui::{
    AnyElement, Context, FocusHandle, KeyDownEvent, SharedString, Window, div, prelude::*, px,
};

use crate::{
    ai::{
        model_menu::logo,
        providers::{Choice, Instance, Model, effort_label},
    },
    icons,
    theme::{Theme, TypeScale, radius, size, space},
};

/// The model and effort a thread runs on. No effort runs at the model's
/// own default. `fast` asks Codex for its fast tier.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ModelPick {
    pub choice: Choice,
    pub effort: Option<String>,
    pub fast: bool,
}

impl ModelPick {
    pub fn model<'a>(&self, instances: &'a [Instance]) -> Option<&'a Model> {
        instances
            .iter()
            .find(|instance| instance.id == self.choice.provider)?
            .models
            .iter()
            .find(|model| model.id == self.choice.model)
            .or_else(|| {
                // An empty model is the account's default.
                let instance = instances
                    .iter()
                    .find(|instance| instance.id == self.choice.provider)?;
                self.choice
                    .model
                    .is_empty()
                    .then(|| instance.models.iter().find(|model| model.default))
                    .flatten()
            })
    }

    /// The effort a run sends: the picked one while the model takes it.
    pub fn effort(&self, instances: &[Instance]) -> Option<String> {
        self.model(instances)?.effort(self.effort.as_deref())
    }

    /// "Opus 5.5 · Max", as the closed chip shows both picks.
    pub fn label(&self, instances: &[Instance]) -> (String, Option<String>) {
        let name = self
            .model(instances)
            .map_or_else(|| self.choice.model.clone(), |model| model.name.clone());
        (
            name,
            self.effort(instances).map(|effort| effort_label(&effort)),
        )
    }
}

/// What a click or key in the panel asks of the view hosting it.
pub(crate) enum Input {
    Lab(usize),
    Model(usize),
    Effort(usize),
    Key { key: String, typed: Option<String> },
}

/// Hands an input to the hosting view, which owns the picker state.
pub(crate) type Handler<V> = fn(&mut V, Input, &mut Window, &mut Context<V>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Column {
    Labs,
    Models,
    Thinking,
}

pub(crate) enum Outcome {
    Stay,
    Close,
}

pub(crate) struct Picker {
    pub column: Column,
    pub lab: usize,
    /// The highlighted row of the model list; one past the models is
    /// "Show older models".
    pub row: usize,
    pub effort: usize,
    pub older: bool,
    pub query: String,
}

impl Picker {
    pub fn open(instances: &[Instance], pick: &ModelPick) -> Self {
        let lab = instances
            .iter()
            .position(|instance| instance.id == pick.choice.provider)
            .unwrap_or(0);
        let older = pick.model(instances).is_some_and(|model| model.legacy);
        let mut picker = Self {
            column: Column::Models,
            lab,
            row: 0,
            effort: 0,
            older,
            query: String::new(),
        };
        picker.row = picker.position_of(instances, pick).unwrap_or(0);
        picker.effort = picker.effort_of(instances, pick);
        picker
    }

    /// The models the list shows: a search looks through every lab, else
    /// the rail's lab, with older models after "Show older models".
    pub fn rows<'a>(&self, instances: &'a [Instance]) -> Vec<(&'a Instance, &'a Model)> {
        let query = self.query.to_lowercase();
        instances
            .iter()
            .enumerate()
            .filter(|(index, _)| !query.is_empty() || *index == self.lab)
            .flat_map(|(_, instance)| instance.models.iter().map(move |model| (instance, model)))
            .filter(|(instance, model)| {
                if query.is_empty() {
                    !model.legacy || self.older
                } else {
                    format!("{} {} {}", instance.name, model.name, model.id)
                        .to_lowercase()
                        .contains(&query)
                }
            })
            .collect()
    }

    pub fn offers_older(&self, instances: &[Instance]) -> bool {
        self.query.is_empty()
            && !self.older
            && instances
                .get(self.lab)
                .is_some_and(|instance| instance.models.iter().any(|model| model.legacy))
    }

    fn position_of(&self, instances: &[Instance], pick: &ModelPick) -> Option<usize> {
        let model = pick.model(instances)?;
        self.rows(instances)
            .iter()
            .position(|(instance, row)| instance.id == pick.choice.provider && row.id == model.id)
    }

    fn effort_of(&self, instances: &[Instance], pick: &ModelPick) -> usize {
        let efforts = pick
            .model(instances)
            .map(|model| model.efforts.clone())
            .unwrap_or_default();
        pick.effort(instances)
            .and_then(|effort| efforts.iter().position(|item| *item == effort))
            .unwrap_or(0)
    }

    fn row_count(&self, instances: &[Instance]) -> usize {
        self.rows(instances).len() + usize::from(self.offers_older(instances))
    }

    /// Picks the highlighted model row, or shows the older models.
    fn choose_row(&mut self, instances: &[Instance], pick: &mut ModelPick) -> Outcome {
        let rows = self.rows(instances);
        let Some((instance, model)) = rows.get(self.row) else {
            self.older = true;
            return Outcome::Stay;
        };
        pick.choice = Choice {
            provider: instance.id.clone(),
            model: model.id.clone(),
        };
        pick.effort = None;
        self.effort = self.effort_of(instances, pick);
        if model.efforts.is_empty() {
            return Outcome::Close;
        }
        self.column = Column::Thinking;
        Outcome::Stay
    }

    fn choose_effort(&mut self, instances: &[Instance], pick: &mut ModelPick) -> Outcome {
        if let Some(effort) = pick
            .model(instances)
            .and_then(|model| model.efforts.get(self.effort))
        {
            pick.effort = Some(effort.clone());
        }
        Outcome::Close
    }

    pub fn click_model(
        &mut self,
        row: usize,
        instances: &[Instance],
        pick: &mut ModelPick,
    ) -> Outcome {
        self.row = row;
        self.column = Column::Models;
        self.choose_row(instances, pick)
    }

    pub fn click_effort(
        &mut self,
        effort: usize,
        instances: &[Instance],
        pick: &mut ModelPick,
    ) -> Outcome {
        self.effort = effort;
        self.choose_effort(instances, pick)
    }

    pub fn click_lab(&mut self, lab: usize) {
        self.show_lab(lab);
        self.column = Column::Models;
    }

    fn show_lab(&mut self, lab: usize) {
        self.lab = lab;
        self.row = 0;
        self.query.clear();
    }

    /// A key pressed while the panel has focus: GPUI's key name, or the
    /// typed character for search.
    pub fn key(
        &mut self,
        key: &str,
        typed: Option<&str>,
        instances: &[Instance],
        pick: &mut ModelPick,
    ) -> Outcome {
        let efforts = pick.model(instances).map_or(0, |model| model.efforts.len());
        match (key, self.column) {
            ("escape", _) if !self.query.is_empty() => {
                self.query.clear();
                self.row = 0;
            }
            ("escape", _) => return Outcome::Close,
            ("left", Column::Thinking) => self.column = Column::Models,
            ("left", Column::Models) if self.query.is_empty() => self.column = Column::Labs,
            ("right", Column::Labs) => self.column = Column::Models,
            ("right", Column::Models) if efforts > 0 => self.column = Column::Thinking,
            ("up", Column::Labs) if self.lab > 0 => self.show_lab(self.lab - 1),
            ("down", Column::Labs) if self.lab + 1 < instances.len() => self.show_lab(self.lab + 1),
            ("up", Column::Models) => self.row = self.row.saturating_sub(1),
            ("down", Column::Models) => {
                self.row = (self.row + 1).min(self.row_count(instances).saturating_sub(1));
            }
            ("up", Column::Thinking) => self.effort = self.effort.saturating_sub(1),
            ("down", Column::Thinking) => {
                self.effort = (self.effort + 1).min(efforts.saturating_sub(1))
            }
            ("enter", Column::Labs) => self.column = Column::Models,
            ("enter", Column::Models) => return self.choose_row(instances, pick),
            ("enter", Column::Thinking) => return self.choose_effort(instances, pick),
            ("backspace", _) => {
                self.query.pop();
                self.row = 0;
            }
            _ => {
                if let Some(typed) = typed.filter(|text| text.chars().all(|c| !c.is_control())) {
                    self.query.push_str(typed);
                    self.row = 0;
                    self.column = Column::Models;
                }
            }
        }
        Outcome::Stay
    }
}

impl Picker {
    /// Applies a click or key; Close when the pick is complete.
    pub fn input(&mut self, input: Input, instances: &[Instance], pick: &mut ModelPick) -> Outcome {
        match input {
            Input::Lab(lab) => {
                self.click_lab(lab);
                Outcome::Stay
            }
            Input::Model(row) => self.click_model(row, instances, pick),
            Input::Effort(effort) => self.click_effort(effort, instances, pick),
            Input::Key { key, typed } => self.key(&key, typed.as_deref(), instances, pick),
        }
    }
}

/// Rising bars for an effort: as many as the model has levels, lit up to
/// this one.
pub(crate) fn bars(
    level: usize,
    of: usize,
    lit: gpui::Rgba,
    unlit: gpui::Rgba,
) -> impl IntoElement {
    div()
        .flex_none()
        .w(px(size::ICON + 2.))
        .h(px(size::ICON))
        .flex()
        .items_end()
        .gap(px(1.5))
        .children((0..of.min(5)).map(|index| {
            div()
                .w(px(3.))
                .h(px(4. + 2.5 * index as f32))
                .rounded(px(1.))
                .bg(if index <= level { lit } else { unlit })
        }))
}

pub(crate) fn badge(label: &'static str, accent: bool, theme: &Theme) -> impl IntoElement {
    div()
        .flex_none()
        .px(px(space::S1 + 2.))
        .rounded(px(radius::SMALL - 2.))
        .caption()
        .bg(if accent {
            theme.accent_fill
        } else {
            theme.fill
        })
        .text_color(if accent {
            theme.accent_ink
        } else {
            theme.ink_2
        })
        .child(label)
}

/// The panel, drawn for any view: it reads the picker and the current
/// pick, and sends each click and key to `handler`.
pub(crate) struct Panel<'a, V: 'static> {
    pub picker: &'a Picker,
    pub pick: &'a ModelPick,
    pub instances: &'a [Instance],
    pub theme: &'a Theme,
    pub focus: &'a FocusHandle,
    pub handler: Handler<V>,
    /// A click target for the browser checks, by name.
    pub trace: fn(String) -> Option<AnyElement>,
    /// A row under the columns: the thread page's speed and browsing.
    pub footer: Option<AnyElement>,
}

impl<V: 'static> Panel<'_, V> {
    pub fn render(self, cx: &mut Context<V>) -> AnyElement {
        let handler = self.handler;
        let columns = div()
            .flex()
            .flex_row()
            .child(self.rail(cx))
            .child(self.models(cx))
            .child(self.thinking(cx));
        crate::ui::menu(self.theme)
            .id("model-picker")
            .track_focus(self.focus)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                cx.stop_propagation();
                let input = Input::Key {
                    key: event.keystroke.key.clone(),
                    typed: event.keystroke.key_char.clone(),
                };
                handler(this, input, window, cx);
            }))
            .w(px(528.))
            .p(px(0.))
            .flex_col()
            .overflow_hidden()
            .child(columns)
            .children(self.footer)
            .into_any_element()
    }

    fn rail(&self, cx: &mut Context<V>) -> impl IntoElement {
        let theme = self.theme;
        let picker = self.picker;
        let handler = self.handler;
        div()
            .flex_none()
            .w(px(44.))
            .py(px(space::S2))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(space::S1))
            .border_r_1()
            .border_color(theme.line)
            .bg(theme.surface_2)
            .children(self.instances.iter().enumerate().map(|(index, instance)| {
                let on = index == picker.lab;
                let focused = on && picker.column == Column::Labs;
                div()
                    .id(SharedString::from(format!("picker-lab-{}", instance.id)))
                    .relative()
                    .size(px(size::CONTROL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(radius::MEDIUM))
                    .cursor_pointer()
                    .when(on, |lab| {
                        lab.bg(theme.raised).shadow(theme.raised_shadow.clone())
                    })
                    .when(focused, |lab| lab.border_1().border_color(theme.accent))
                    .hover(|lab| lab.bg(theme.fill_hover))
                    .child(logo(&instance.id, theme.dark, size::ICON + 2.))
                    .children((self.trace)(format!("picker-lab-{}", instance.id)))
                    .when(on, |lab| {
                        lab.child(
                            div()
                                .absolute()
                                .right(px(-6.))
                                .top(px(8.))
                                .w(px(3.))
                                .h(px(16.))
                                .rounded(px(2.))
                                .bg(theme.accent),
                        )
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        handler(this, Input::Lab(index), window, cx);
                    }))
            }))
    }

    fn models(&self, cx: &mut Context<V>) -> impl IntoElement {
        let theme = self.theme;
        let picker = self.picker;
        let handler = self.handler;
        let instances = self.instances;
        let rows = picker.rows(instances);
        let lab = instances.get(picker.lab);
        let search = div()
            .h(px(size::ROW))
            .mx(px(space::S1))
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .border_b_1()
            .border_color(theme.line)
            .text_color(if picker.query.is_empty() {
                theme.ink_3
            } else {
                theme.ink
            })
            .child(crate::ui::icon(icons::SEARCH, theme.ink_3))
            .child(if picker.query.is_empty() {
                "Search all models".to_owned()
            } else {
                picker.query.clone()
            });
        let header = lab.filter(|_| picker.query.is_empty()).map(|lab| {
            div()
                .px(px(space::S3))
                .pt(px(space::S3))
                .pb(px(space::S1))
                .flex()
                .items_center()
                .caption()
                .child(
                    div()
                        .flex_1()
                        .strong()
                        .text_color(theme.ink_2)
                        .child(lab.name.clone()),
                )
                .children(
                    lab.account
                        .clone()
                        .map(|account| div().text_color(theme.ink_3).child(account)),
                )
        });
        let list = rows
            .iter()
            .enumerate()
            .map(|(index, (instance, model))| self.model_row(index, instance, model, cx))
            .collect::<Vec<_>>();
        let older = picker.offers_older(instances).then(|| {
            let index = rows.len();
            div()
                .id("picker-older")
                .relative()
                .h(px(size::CONTROL))
                .mx(px(space::S1))
                .px(px(space::S2))
                .flex()
                .items_center()
                .rounded(px(radius::MEDIUM))
                .cursor_pointer()
                .text_color(theme.ink_2)
                .when(
                    picker.column == Column::Models && picker.row == index,
                    |row| row.bg(theme.selected),
                )
                .hover(|row| row.bg(theme.fill_hover))
                .child("Show older models")
                .children((self.trace)("picker-older".into()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    handler(this, Input::Model(index), window, cx)
                }))
        });
        let empty = rows.is_empty().then(|| {
            div()
                .px(px(space::S3))
                .py(px(space::S3))
                .text_color(theme.ink_3)
                .child(format!("No model matches \u{201c}{}\u{201d}", picker.query))
        });
        div()
            .id("picker-models")
            .flex_1()
            .min_w_0()
            .max_h(px(360.))
            .overflow_y_scroll()
            .pt(px(space::S1))
            .pb(px(space::S2))
            .flex()
            .flex_col()
            .child(search)
            .children(header)
            .children(list)
            .children(older)
            .children(empty)
    }

    fn model_row(
        &self,
        index: usize,
        instance: &Instance,
        model: &Model,
        cx: &mut Context<V>,
    ) -> AnyElement {
        let theme = self.theme;
        let picker = self.picker;
        let handler = self.handler;
        let picked = self.pick;
        let instances = self.instances;
        let chosen = picked.choice.provider == instance.id
            && picked
                .model(instances)
                .is_some_and(|current| current.id == model.id);
        let focused = picker.column == Column::Models && picker.row == index;
        div()
            .id(SharedString::from(format!(
                "picker-model-{}-{}",
                instance.id, model.id
            )))
            .relative()
            .h(px(size::CONTROL + 2.))
            .mx(px(space::S1))
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .cursor_pointer()
            .when(focused, |row| row.bg(theme.selected))
            .hover(|row| row.bg(theme.fill_hover))
            .child(logo(&instance.id, theme.dark, size::ICON))
            .children((self.trace)(format!(
                "picker-model-{}-{}",
                instance.id, model.id
            )))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .strong()
                    .child(model.name.clone()),
            )
            .when(model.small, |row| row.child(badge("Fast", false, theme)))
            .when(model.new, |row| row.child(badge("New", true, theme)))
            .when(chosen, |row| {
                row.child(crate::ui::icon(icons::CHECK, theme.accent_ink))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                handler(this, Input::Model(index), window, cx)
            }))
            .into_any_element()
    }

    fn thinking(&self, cx: &mut Context<V>) -> impl IntoElement {
        let theme = self.theme;
        let picker = self.picker;
        let handler = self.handler;
        let instances = self.instances;
        let model = self.pick.model(instances);
        let efforts = model.map(|model| model.efforts.clone()).unwrap_or_default();
        let chosen = self.pick.effort(instances);
        let default = model.and_then(|model| model.default_effort.clone());
        let rows = efforts.iter().enumerate().map(|(index, effort)| {
            let focused = picker.column == Column::Thinking && picker.effort == index;
            let picked = chosen.as_deref() == Some(effort.as_str());
            div()
                .id(SharedString::from(format!("picker-effort-{effort}")))
                .relative()
                .h(px(size::CONTROL + 2.))
                .px(px(space::S2))
                .flex()
                .items_center()
                .gap(px(space::S2))
                .rounded(px(radius::MEDIUM))
                .cursor_pointer()
                .when(focused, |row| {
                    row.bg(theme.raised).shadow(theme.raised_shadow.clone())
                })
                .hover(|row| row.bg(theme.fill_hover))
                .child(bars(
                    index,
                    efforts.len(),
                    theme.accent_ink,
                    theme.line_strong,
                ))
                .children((self.trace)(format!("picker-effort-{effort}")))
                .child(
                    div()
                        .when(picked, |name| name.strong())
                        .child(effort_label(effort)),
                )
                .when(default.as_deref() == Some(effort.as_str()), |row| {
                    row.child(div().caption().text_color(theme.ink_3).child("Default"))
                })
                .child(div().flex_1())
                .when(picked, |row| {
                    row.child(crate::ui::icon(icons::CHECK, theme.accent_ink))
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    handler(this, Input::Effort(index), window, cx)
                }))
        });
        div()
            .flex_none()
            .w(px(176.))
            .p(px(space::S2))
            .flex()
            .flex_col()
            .gap(px(space::S1 / 2.))
            .border_l_1()
            .border_color(theme.line)
            .bg(theme.surface_2)
            .child(
                div()
                    .px(px(space::S1))
                    .pt(px(space::S1))
                    .pb(px(space::S2))
                    .flex()
                    .caption()
                    .child(
                        div()
                            .flex_1()
                            .strong()
                            .text_color(theme.ink_2)
                            .child("Thinking"),
                    )
                    .children(
                        model.map(|model| div().text_color(theme.ink_3).child(model.name.clone())),
                    ),
            )
            .when(efforts.is_empty(), |column| {
                column.child(
                    div()
                        .px(px(space::S1))
                        .caption()
                        .text_color(theme.ink_3)
                        .child("This model picks its own"),
                )
            })
            .children(rows)
            .child(div().flex_1().min_h(px(space::S4)))
            .child(
                div()
                    .px(px(space::S1))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .caption()
                    .text_color(theme.ink_3)
                    .child(crate::ui::keycap("‹›", theme))
                    .child("moves between columns"),
            )
    }
}

#[cfg(test)]
mod tests;
