use super::*;

pub(super) trait OutsideWork {
    fn reply(self) -> SyncSender<Reply>;
}

impl OutsideWork for Pending {
    fn reply(self) -> SyncSender<Reply> {
        self.reply
    }
}

impl OutsideWork for SyncSender<Reply> {
    fn reply(self) -> SyncSender<Reply> {
        self
    }
}

impl Shell {
    pub(super) fn ensure_outside_window<T>(
        &mut self,
        work: T,
        cx: &mut Context<Self>,
        resume: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) where
        T: OutsideWork + 'static,
    {
        if self.outside_agents.window.is_some() {
            self.ensure_outside_space(cx);
            resume(self, work, cx);
            return;
        }
        if self.engine.is_mock() {
            match self.engine.create_window() {
                Ok(window) => {
                    self.outside_agents.window = Some(window);
                    self.ensure_outside_space(cx);
                    resume(self, work, cx);
                }
                Err(error) => fail(work.reply(), error.to_string()),
            }
            return;
        }
        if self.engine.abi_minor() < 25 || self.outside_agents.opening {
            fail(
                work.reply(),
                "The Agent window is unavailable or still opening",
            );
            return;
        }
        let (send, receive) = oneshot::channel();
        if let Err(error) = self.engine.open_agent_window(move |result| {
            let _ = send.send(result);
        }) {
            fail(work.reply(), error.to_string());
            return;
        }
        self.outside_agents.opening = true;
        cx.spawn(async move |this, cx| {
            let result = receive.await.unwrap_or(Err(jaal_engine::Error::Cancelled));
            let _ = this.update(cx, |shell, cx| {
                shell.outside_agents.opening = false;
                match result {
                    Ok(window) => {
                        shell.outside_agents.window = Some(window);
                        shell.ensure_outside_space(cx);
                        resume(shell, work, cx);
                    }
                    Err(error) => fail(work.reply(), error.to_string()),
                }
            });
        })
        .detach();
    }

    fn ensure_outside_space(&mut self, cx: &mut Context<Self>) {
        if self.outside_agents.space.is_none() {
            let space = self.layout.add_space();
            if let Some(saved) = self.layout.spaces.iter_mut().find(|item| item.id == space) {
                saved.name = "Agents".into();
            }
            self.outside_agents.space = Some(space);
            self.set_active_space(space, false, cx);
            self.save_layout();
        }
    }
}
