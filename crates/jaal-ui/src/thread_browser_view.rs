use gpui::{AnyElement, prelude::*};
use jaal_engine::Tab;
use serde_json::Value;

pub(crate) fn fixture_target(name: &'static str) -> Option<AnyElement> {
    std::env::var_os("JAAL_AI_BROWSER_FIXTURE_URL")?;
    Some(
        gpui::canvas(
            move |bounds, _, _| {
                crate::log(&format!(
                    "ui: browser fixture {name} {} {}",
                    f32::from(bounds.origin.x + bounds.size.width / 2.),
                    f32::from(bounds.origin.y + bounds.size.height / 2.)
                ));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element(),
    )
}

pub(crate) struct TabWork {
    pub tab: Tab,
    pub title: String,
    pub icon: Option<std::sync::Arc<gpui::RenderImage>>,
    pub acting: bool,
    pub paused: bool,
    pub approvals: Vec<Value>,
    /// The tab when it asked for the first of them.
    pub picture: Option<crate::ask::Picture>,
    pub sign_in: Option<crate::shell::vault_ops::PendingSignIn>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    Approve,
    TakeOver,
    Deny,
}
