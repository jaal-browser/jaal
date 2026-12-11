//! What a thread started from the bar takes besides its words.

use super::*;

pub(crate) struct AskContext {
    /// The page Ctrl+J was pressed on, when the bar opened for Ask.
    pub tabs: Vec<jaal_engine::Tab>,
    /// What the thread page's prompt box already held.
    pub pages: Vec<crate::prompt_input::Attachment>,
    /// The model picked for this thread; None runs on the default.
    pub pick: Option<crate::thread_view::ModelPick>,
}

impl CommandBar {
    /// Ctrl+T goes places: only Ctrl+J's "Ask about this page" carries its
    /// page into the thread.
    pub(super) fn ask_context(&self) -> AskContext {
        AskContext {
            tabs: (self.context.mode == BarMode::Ask)
                .then_some(self.context.ask_tab)
                .flatten()
                .into_iter()
                .collect(),
            pages: Vec::new(),
            pick: None,
        }
    }
}
