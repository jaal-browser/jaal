use super::*;

impl Shell {
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    pub(super) fn on_engine_event(
        &mut self,
        event: Event,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.rewind_event(&event, cx);
        #[cfg(windows)]
        let outside_tab = self.is_outside_tab_event(&event);
        #[cfg(windows)]
        self.outside_window_event(&event, cx);
        self.on_thread_browser_event(&event, cx);
        #[cfg(windows)]
        if outside_tab {
            return;
        }
        let event_kind = match &event {
            Event::TabInserted(_) => EventKind::Inserted,
            _ => EventKind::Other,
        };
        match event {
            Event::BrowserLeasePaused(lease) | Event::BrowserLeaseEnded(lease)
                if self.is_internal_cleanup_lease(lease) => {}

            #[cfg(feature = "mock")]
            Event::WindowClosed(closed)
                if self.engine.is_mock() && closed == self.engine_window =>
            {
                window.remove_window();
                cx.quit();
            }
            Event::TabInserted(state) | Event::TabState(state) => {
                if matches!(event_kind, EventKind::Inserted) {
                    self.on_tab_inserted(state.tab, state.index, state.opener_lease, cx);
                }
                let loaded = !state.loading && !state.url.is_empty();
                #[cfg(feature = "mock")]
                if self.engine.is_mock() && state.loading {
                    self.schedule_mock_loads(cx);
                }
                self.on_tab_state(state, cx);
                if loaded && !self.first_load_marked {
                    self.first_load_marked = true;
                    mark("first_load");
                    self.start_frame_bench(window, cx);
                }
            }
            Event::TabRemoved {
                tab,
                window_closing,
                closed_before_commit,
            } => {
                let request = self.pending_tab_closes.remove(&tab);
                if !window_closing && !self.closing && (!closed_before_commit || request.is_some())
                {
                    self.remember_tab_close(tab, request);
                }
                let keep_pin = request == Some(TabClose::Unload);
                self.journal_tab(
                    tab,
                    !records_tab_close(
                        window_closing,
                        closed_before_commit,
                        request,
                        matches!(self.places.get(&tab), Some(Place::Pinned(_))),
                    ),
                    cx,
                );
                self.on_tab_removed(tab, window_closing, keep_pin);
                if self.find_bar_tab() == Some(tab) {
                    self.close_find_bar(false, cx);
                }
                self.tabs.retain(|row| row.tab != tab);
                if self.media.is_some_and(|media| media.tab == tab) {
                    self.media = self.audible_fallback();
                }
                if self.active == Some(tab) {
                    self.active = None;
                }
                cx.notify();
            }
            Event::Key {
                key,
                window: source,
                ..
            } if source.is_none_or(|source| source == self.engine_window) => {
                if let Some(shortcut) = shortcut_for(key) {
                    self.run_shortcut(shortcut, window, cx);
                }
            }
            Event::ComposerCatalog { window, json } if window == self.engine_window => {
                self.update_composer_catalog(json, cx);
            }
            Event::ComposerHistoryCleared(window) if window == self.engine_window => {
                self.composer_catalog_task = None;
                self.composer_catalog = Rc::default();
                self.composer_learning.clear();
                self.close_command_bar(false, cx);
            }
            Event::ComposerInput { window, text, key } if window == self.engine_window => {
                if let Some(bar) = &self.command_bar {
                    let entity = bar.entity.clone();
                    let shell = cx.entity().downgrade();
                    cx.defer(move |cx| {
                        let current = shell.upgrade().is_some_and(|shell| {
                            shell
                                .read(cx)
                                .command_bar
                                .as_ref()
                                .is_some_and(|bar| bar.entity == entity)
                        });
                        if current {
                            entity.update(cx, |bar, cx| bar.buffered_input(&text, key, cx));
                        }
                    });
                } else if let Some(queue) = &mut self.composer_input
                    && queue.len() < 256
                {
                    queue.push((text, key));
                }
            }
            Event::ExtensionsChanged => self.refresh_extensions(cx),
            Event::PrefChanged { window, .. } if window == self.engine_window => {
                self.refresh_settings(cx)
            }
            Event::PageFavicon { window, url, png } if window == self.engine_window => {
                if self.favicons.remember_history(url, &png) {
                    self.notify_favicon_views(cx);
                    cx.notify();
                }
            }
            Event::SuggestionsChanged(changed) if changed == self.engine_window => {
                if let Some(bar) = &self.command_bar {
                    match self.engine.suggestions(changed) {
                        Ok(suggestions) => {
                            bar.entity
                                .update(cx, |bar, cx| bar.set_suggestions(suggestions, cx));
                        }
                        Err(error) => log(&format!("ui: could not read suggestions: {error}")),
                    }
                }
            }
            Event::DownloadsChanged => {
                self.refresh_downloads(cx);
                self.quit_if_downloads_done();
            }
            Event::CloseWithDownloads {
                window: asking,
                downloads,
            } if asking == self.engine_window => self.open_close_prompt(downloads, cx),
            Event::DownloadStarted(started) if started == self.engine_window => {
                self.on_download_started(window, cx)
            }
            Event::FindResult {
                tab,
                matches,
                active,
                last,
            } => {
                if last {
                    log(&format!("ui: found {active} of {matches}"));
                }
                if let Some((bar, searched)) = &self.find_bar
                    && *searched == tab
                {
                    bar.entity
                        .update(cx, |bar, cx| bar.set_result(matches, active, cx));
                }
            }
            Event::TabMoved { tab, index } => {
                self.on_tab_moved(tab, index);
                self.schedule_tab_strip_sync(cx);
                cx.notify();
            }
            Event::SessionRestored(restored) if restored == self.engine_window => {
                self.on_session_restored();
                log(&format!("ui: session restored, {} tabs", self.tabs.len()));
                // A first start, or a last session with no tabs.
                if self.tabs.is_empty() {
                    self.open_tab("about:blank", cx);
                }
            }
            Event::WindowState(info) if info.window == self.engine_window => {
                self.info = Some(info);
                self.apply_layout(cx);
                cx.notify();
            }
            Event::NativeModal { window, active }
                if window == self.engine_window && self.shared_overlay =>
            {
                self.native_modal = active;
                if active {
                    self.close_command_bar(false, cx);
                    self.close_menu(cx);
                    self.close_site_panel(cx);
                    self.close_peek(false, cx);
                    self.close_space_editor(cx);
                }
                cx.notify();
            }
            _ => {}
        }
    }
}

pub(super) fn tab_element_id(tab: Tab) -> usize {
    let handle = tab.raw();
    (handle.slot as usize) << 32 | handle.generation as usize
}
