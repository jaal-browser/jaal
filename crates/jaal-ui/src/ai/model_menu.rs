//! The provider logos and the model list that Settings › AI and the space
//! editor open: models grouped by signed-in account, with a check on the
//! current one.
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, App, Image, SharedString, Window, div, img, prelude::*, px, svg};

use super::providers::{Choice, Instance};
use crate::{
    icons,
    space_icon::colored_svg,
    theme::{Theme, TypeScale, oklch, radius, size, space},
};

/// The provider's own mark, from T3 Code (third_party/t3code). Codex's is
/// one color, drawn for each theme; Claude's keeps its color in both. Any
/// other provider wears the AI mark.
pub(crate) fn logo(provider: &str, dark: bool, size: f32) -> AnyElement {
    let svg: &str = match (provider, dark) {
        ("claude", _) => include_str!("logos/claude.svg"),
        ("codex", true) => include_str!("logos/codex-dark.svg"),
        ("codex", false) => include_str!("logos/codex-light.svg"),
        _ => {
            return svg()
                .path(icons::SPARKLE)
                .size(px(size))
                .flex_none()
                .text_color(oklch(if dark { 0.8 } else { 0.38 }, 0., 0., 1.))
                .into_any_element();
        }
    };
    let image: Arc<Image> = colored_svg(svg.to_owned());
    img(image).size(px(size)).flex_none().into_any_element()
}

/// The picked model's name, or "Provider default" when the account doesn't
/// list it.
pub(crate) fn model_name(usable: &[&Instance], choice: &Choice) -> String {
    usable
        .iter()
        .find(|instance| instance.id == choice.provider)
        .and_then(|instance| {
            instance
                .models
                .iter()
                .find(|model| model.id == choice.model)
        })
        .map_or_else(|| "Provider default".into(), |model| model.name.clone())
}

/// What a pick means: a model, or None for "Same as default".
pub(crate) type OnPick = Rc<dyn Fn(Option<Choice>, &mut Window, &mut App)>;

pub(crate) struct Menu<'a> {
    pub theme: &'a Theme,
    pub usable: &'a [&'a Instance],
    /// The checked model. None checks "Same as default" when it is offered.
    pub current: Option<&'a Choice>,
    /// Small jobs: "Fast" marks the small models instead of "Recommended"
    /// marking the defaults.
    pub small: bool,
    /// Offer "Same as default" first, for a space.
    pub follow_default: bool,
    /// Names each item for the checks: `{prefix}-default`,
    /// `{prefix}-{provider}-{model}`.
    pub prefix: &'a str,
    pub trace: fn(String) -> Option<AnyElement>,
}

/// One row of the menu. `target` names it for the checks and as its ID.
struct Item {
    label: SharedString,
    note: Option<&'static str>,
    checked: bool,
    target: String,
    pick: Option<Choice>,
}

impl Menu<'_> {
    fn item(&self, item: Item, on_pick: &OnPick) -> AnyElement {
        let Item {
            label,
            note,
            checked,
            target,
            pick,
        } = item;
        let theme = self.theme;
        let on_pick = on_pick.clone();
        div()
            .id(SharedString::from(target.clone()))
            .h(px(size::CONTROL))
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .rounded(px(radius::MEDIUM))
            .cursor_pointer()
            .body()
            .text_color(theme.ink)
            .when(checked, |item| item.bg(theme.selected))
            .hover(|style| style.bg(theme.fill_hover))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .children(note.map(|note| div().caption().text_color(theme.ink_3).child(note)))
            .child(
                div()
                    .size(px(size::ICON))
                    .flex_none()
                    .when(checked, |slot| {
                        slot.child(
                            svg()
                                .path(icons::CHECK)
                                .size(px(size::ICON))
                                .text_color(theme.accent_ink),
                        )
                    }),
            )
            .children((self.trace)(target))
            .on_click(move |_, window, cx| on_pick(pick.clone(), window, cx))
            .into_any_element()
    }

    /// The menu's rows, for a caller's own floating box.
    pub fn rows(&self, on_pick: OnPick) -> Vec<AnyElement> {
        let theme = self.theme;
        let mut rows = Vec::new();
        if self.follow_default {
            rows.push(self.item(
                Item {
                    label: "Same as default".into(),
                    note: None,
                    checked: self.current.is_none(),
                    target: format!("{}-default", self.prefix),
                    pick: None,
                },
                &on_pick,
            ));
        }
        for instance in self.usable {
            let provider = instance.id.clone();
            rows.push(
                div()
                    .px(px(space::S2))
                    .pt(px(space::S2))
                    .pb(px(space::S1))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .caption()
                    .strong()
                    .text_color(theme.ink_3)
                    .child(logo(&provider, theme.dark, 12.))
                    .child(instance.name.clone())
                    .into_any_element(),
            );
            for model in &instance.models {
                let checked = self
                    .current
                    .is_some_and(|choice| choice.provider == provider && choice.model == model.id);
                let note = if self.small && model.small {
                    Some("Fast")
                } else if !self.small && model.default {
                    Some("Recommended")
                } else {
                    None
                };
                rows.push(self.item(
                    Item {
                        label: model.name.clone().into(),
                        note,
                        checked,
                        target: format!("{}-{provider}-{}", self.prefix, model.id),
                        pick: Some(Choice {
                            provider: provider.clone(),
                            model: model.id.clone(),
                        }),
                    },
                    &on_pick,
                ));
            }
        }
        rows
    }
}
