use super::*;

impl CommandBar {
    pub(super) fn accept_cleanup_rule(&mut self, cx: &mut Context<Self>) -> bool {
        if self.context.ai_available
            && self.commands_mode
            && let Some(words) = self.typed.trim().strip_prefix("rule ")
        {
            let words = words.to_owned();
            self.close(true, cx);
            let _ = self
                .shell
                .update(cx, |shell, cx| shell.review_cleanup_rule(&words, None, cx));
            return true;
        }
        false
    }
    pub(super) fn close(&mut self, refocus_page: bool, cx: &mut Context<Self>) {
        self.suggest_task = None;
        let _ = self.engine.stop_suggesting(self.engine_window);
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.close_command_bar(refocus_page, cx));
    }

    /// Ctrl+T, Ctrl+L or Ctrl+S while the bar is open: the shell does what
    /// it does from the page, once this window's update is over.
    pub(super) fn hand_to_shell(
        &mut self,
        shortcut: crate::shell::Shortcut,
        cx: &mut Context<Self>,
    ) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            let _ = shell.update(cx, |shell, cx| shell.run_shortcut_later(shortcut, cx));
        });
    }
}
