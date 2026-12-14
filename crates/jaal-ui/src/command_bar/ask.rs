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
            tabs: (self.asking && self.context.mode == BarMode::Ask)
                .then_some(self.context.ask_tab)
                .flatten()
                .into_iter()
                .collect(),
            pages: Vec::new(),
            pick: None,
        }
    }
}

impl BarContext {
    pub(super) fn placeholder(&self, commands: bool, asking: bool) -> &'static str {
        if asking {
            "Ask a question"
        } else if matches!(self.mode, BarMode::NewTab | BarMode::Ask) {
            bar_model::placeholder(commands)
        } else {
            bar_model::placeholder_with_threads(commands, self.ai_available)
        }
    }
}

impl CommandBar {
    /// Ctrl+Enter: a thread page that has not started, the typed words
    /// waiting in its prompt. Ctrl+Enter there sends them.
    pub(super) fn new_thread(&mut self, prompt: String, cx: &mut Context<Self>) {
        if self.commands_mode {
            return;
        }
        log("ui: bar picked NewThread with the typed words");
        self.suggest_task = None;
        let _ = self.engine.stop_suggesting(self.engine_window);
        let _ = self.shell.update(cx, |shell, cx| {
            shell.close_command_bar(false, cx);
            shell.open_new_thread_with(prompt, self.ask_context().tabs, cx);
        });
    }

    pub(super) fn can_switch(&self) -> bool {
        self.context.ai_available
            && !self.commands_mode
            && matches!(self.context.mode, BarMode::NewTab | BarMode::Ask)
    }

    pub(super) fn filtering_tabs(&self) -> bool {
        (!self.context.ai_available || self.can_switch())
            && self.typed.trim_start().starts_with('@')
    }

    pub(super) fn log_ask(&self) {
        log(&format!(
            "ui: composer Ask, bytes={}, attached={}",
            self.typed.len(),
            self.context.mode == BarMode::Ask && self.context.ask_tab.is_some()
        ));
    }

    pub(super) fn on_tab(&mut self, cx: &mut Context<Self>) {
        if !self.can_switch() {
            return self.accept_completion(cx);
        }
        // The selected suffix came from autocomplete. Only the user's prefix
        // belongs in the prompt, even if the provider replies after the switch.
        if !self.completion.is_empty() {
            self.completion.clear();
            self.input
                .update(cx, |input, cx| input.set_text(self.typed.clone(), cx));
        }
        self.asking = !self.asking;
        self.suggest_task = None;
        let _ = self.engine.stop_suggesting(self.engine_window);
        self.suggestions = Suggestions::default();
        self.draft_route = None;
        self.learning_prefix = None;
        self.manual_selection = false;
        self.selected = Some(0);
        self.prevent_inline = self.input.read(cx).selected_range().start < self.typed.len();
        self.height.settle(0);
        self.height.typed(&self.typed);
        self.update_placeholder(cx);
        self.show_results(cx);
        if self.asking {
            self.log_ask();
        } else {
            log(&format!("ui: composer Browser, bytes={}", self.typed.len()));
            self.show_local_completion(String::new(), cx);
            self.ask_chrome(cx);
        }
    }
}
