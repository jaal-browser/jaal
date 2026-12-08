use gpui::{AnyElement, Context, div, prelude::*, px, svg};
use jaal_engine::ViewOptions;
use serde_json::json;

use super::Shell;
use crate::{
    ai::providers,
    command_bar::child_window_options,
    icons, log,
    look::{Look, Mode},
    onboarding::{steps, system},
    overlay::Hosted,
    settings::{Archive, Control, OptionItem, ROWS, Section, Setting},
    settings_view::{AiSnapshot, SettingsView, Snapshot},
    theme::{SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH, Theme},
};

const STARTUP: &[OptionItem] = &[
    OptionItem("Continue where you left off", "1"),
    OptionItem("Open a new tab", "5"),
];
const THEMES: &[OptionItem] = &[
    OptionItem("Per space", "space"),
    OptionItem("System", "system"),
    OptionItem("Light", "light"),
    OptionItem("Dark", "dark"),
];
const SIDES: &[OptionItem] = &[OptionItem("Left", "left"), OptionItem("Right", "right")];
const ARCHIVE: &[OptionItem] = &[
    OptionItem("12 hours", "12"),
    OptionItem("1 day", "24"),
    OptionItem("3 days", "72"),
    OptionItem("1 week", "168"),
    OptionItem("Never", "never"),
];
const SEARCH: &[OptionItem] = &[
    OptionItem("Google", "google"),
    OptionItem("DuckDuckGo", "duckduckgo"),
    OptionItem("Bing", "bing"),
    OptionItem("Brave", "brave"),
    OptionItem("Ecosia", "ecosia"),
    OptionItem("Kagi", "kagi"),
    OptionItem("Startpage", "startpage"),
];

impl Shell {
    pub(super) fn settings_theme(&self, look: &Look) -> Theme {
        Self::theme_with_settings(look, self.dark, &self.settings)
    }

    pub(super) fn theme_with_settings(
        look: &Look,
        dark: bool,
        settings: &crate::settings::Settings,
    ) -> Theme {
        let mut look = look.clone();
        if let Some(mode) = settings.theme {
            look.mode = mode;
            if mode == Mode::Light || (mode == Mode::Auto && !dark) {
                look.galaxy = false;
            }
        }
        if settings.opaque {
            look.opacity = 1.;
        }
        Theme::from_look(&look, dark)
    }

    pub(crate) fn open_settings(
        &mut self,
        section: Section,
        query: String,
        cx: &mut Context<Self>,
    ) {
        if self.native_modal || self.layout_mode == Some(super::LayoutMode::PageAlone) {
            return;
        }
        self.close_library(false, cx);
        self.hide_thread(false, cx);
        self.close_command_bar(false, cx);
        self.close_find_bar(false, cx);
        self.close_downloads(cx);
        self.close_menu(cx);
        self.close_site_panel(cx);
        self.settings_status = None;
        if let Some(view) = &self.settings_view {
            if let Some((handle, _)) = view.child {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |view, window, cx| {
                        crate::activate(window);
                        view.show(section, &query, window, cx);
                    });
                });
            } else {
                let entity = view.entity.clone();
                self.later_in_window(cx, move |_, window, cx| {
                    entity.update(cx, |view, cx| view.show(section, &query, window, cx));
                });
            }
            self.refresh_settings(cx);
            return;
        }
        let shell = cx.entity().downgrade();
        let data = self.settings_snapshot();
        if self.shared_overlay || self.engine.is_mock() {
            self.later_in_window(cx, move |this, window, cx| {
                let view = cx.new(|cx| SettingsView::new(shell, data, section, &query, window, cx));
                crate::activate(window);
                this.settings_view = Some(Hosted::inline(view));
                log(&format!("ui: settings opened ({section:?})"));
                this.sync_vault_picker(cx);
                cx.notify();
            });
        } else if let Ok(handle) = cx.open_window(child_window_options(900, 640), |window, cx| {
            cx.new(|cx| SettingsView::new(shell, data, section, &query, window, cx))
        }) {
            let attached = handle.update(cx, |_, window, _| {
                let view = crate::native_view(window);
                self.engine.attach_view(
                    self.engine_window,
                    view,
                    ViewOptions::opaque(self.page_placement),
                )?;
                crate::activate(window);
                Ok::<_, jaal_engine::Error>(view)
            });
            if let Ok(Ok(view)) = attached {
                self.settings_view = Hosted::attached(handle, view, cx);
                log(&format!("ui: settings opened ({section:?})"));
                self.sync_vault_picker(cx);
            } else {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
                log("ui: could not attach settings");
            }
        }
        self.check_providers(cx);
        cx.notify();
    }

    pub(crate) fn close_settings(&mut self, refocus: bool, cx: &mut Context<Self>) {
        if let Some(view) = self.settings_view.take() {
            view.close(self.engine, self.engine_window, cx);
            log("ui: settings closed");
            self.sync_vault_picker(cx);
            // Only the user's own close answers a waiting Ask. A close caused by
            // a tab, the Library or a "Get it" link opening leaves it waiting.
            if refocus && let Some((prompt, context)) = self.ai.pending_ask.take() {
                // Connected while the prompt waited: it goes now, on the
                // default.
                if self.signed_in_providers().next().is_some() {
                    self.ask(prompt, context, cx);
                    return;
                }
                log("ui: Ask still has no provider");
            }
            if refocus {
                self.refocus_page(cx);
            }
            cx.notify();
        }
    }

    pub(crate) fn refresh_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &self.settings_view {
            let entity = view.entity.clone();
            let data = self.settings_snapshot();
            cx.defer(move |cx| entity.update(cx, |view, cx| view.update_data(data, cx)));
        }
    }

    pub(super) fn render_settings_address(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.settings_view.as_ref()?;
        Some(
            div()
                .id("settings-address")
                .h(px(32.))
                .px(px(9.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(9.))
                .bg(self.theme.fill)
                .text_size(px(12.5))
                .text_color(self.theme.ink)
                .child(
                    svg()
                        .path(icons::SITE)
                        .size(px(15.))
                        .text_color(self.theme.ink_2),
                )
                .child("Settings")
                .on_click(cx.listener(|this, _, _, cx| this.close_settings(true, cx)))
                .into_any_element(),
        )
    }

    fn settings_snapshot(&self) -> Snapshot {
        let vault = self.vault_settings();
        Snapshot {
            theme: self.theme.clone(),
            favicons: self.favicons.clone(),
            controls: ROWS
                .iter()
                .map(|row| {
                    let mut control = self.setting_control(row.id);
                    if let Control::Button { value, .. } = &mut control {
                        match row.id {
                            Setting::AgentAccess => *value = vault.access_summary(),
                            Setting::AgentActivity => *value = vault.activity_summary(),
                            _ => {}
                        }
                    }
                    (row.id, control)
                })
                .collect(),
            status: self.settings_status.clone(),
            #[cfg(windows)]
            agents: self.outside_agents_for_settings(),
            ai: AiSnapshot {
                settings: self.settings.ai.clone(),
                providers: self.providers.clone(),
                busy: self.provider_busy.clone(),
                checking: self.provider_checking,
            },
            vault,
        }
    }

    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    fn setting_control(&self, id: Setting) -> Control {
        use Setting::*;
        let on = |on| Control::Switch { on, editable: true };
        let selection = |value: &str, items| Control::Select {
            value: value.into(),
            items,
            editable: true,
        };
        let text = |value, placeholder, editable| Control::Text {
            value,
            placeholder,
            editable,
        };
        let status = |value: &str| Control::Status(value.into());
        let button = |label, value: &str| Control::Button {
            label,
            value: value.into(),
            enabled: true,
        };
        let pref = |name, read: &dyn Fn(jaal_engine::Pref) -> Control| {
            self.engine
                .pref(self.engine_window, name)
                .map(read)
                .unwrap_or_else(|_| status("Unavailable"))
        };
        let pref_switch = |name| {
            pref(name, &|pref| Control::Switch {
                on: pref.value.as_bool().unwrap_or(false),
                editable: pref.editable,
            })
        };
        match id {
            DefaultBrowser => {
                if system::jaal_is_default() {
                    status("jaal is your default")
                } else {
                    button("Set default", "Choose which browser opens links")
                }
            }
            Startup => pref("startup", &|pref| Control::Select {
                value: match pref.value.as_i64() {
                    Some(1) => STARTUP[0].0,
                    Some(5) => STARTUP[1].0,
                    Some(4) => "Open specific pages",
                    Some(6) => "Restore tabs and open pages",
                    _ => "Default",
                }
                .into(),
                items: STARTUP,
                editable: pref.editable,
            }),
            Downloads => pref("download_directory", &|pref| {
                text(
                    pref.value.as_str().unwrap_or("").into(),
                    "Downloads folder path",
                    pref.editable,
                )
            }),
            Theme => selection(
                match self.settings.theme {
                    None => "Per space",
                    Some(Mode::Auto) => "System",
                    Some(Mode::Light) => "Light",
                    Some(Mode::Dark) => "Dark",
                },
                THEMES,
            ),
            Transparency => on(!self.settings.opaque),
            SidebarSide => selection(
                if self.layout.sidebar_right {
                    "Right"
                } else {
                    "Left"
                },
                SIDES,
            ),
            SidebarWidth => text(self.sidebar_width().to_string(), "Width in pixels", true),
            Compact => on(self.layout.compact),
            Archive => selection(
                match self.settings.archive {
                    crate::settings::Archive::TwelveHours => "12 hours",
                    crate::settings::Archive::OneDay => "1 day",
                    crate::settings::Archive::ThreeDays => "3 days",
                    crate::settings::Archive::OneWeek => "1 week",
                    crate::settings::Archive::Never => "Never",
                },
                ARCHIVE,
            ),
            NewTabs => on(self.settings.new_tabs_at_top),
            Spaces => button("Edit current space", &self.layout.active().name),
            Profiles => button("Manage", "Profile name and avatar"),
            DefaultSearch => pref("default_search", &|pref| Control::Select {
                value: pref.value.as_str().unwrap_or("").into(),
                items: SEARCH,
                editable: pref.editable,
            }),
            Bangs => Control::BangCatalog,
            Keywords => button("Manage", "Add your own site search shortcuts"),
            Autoplay => pref_switch("block_autoplay"),
            AdBlocking => status("Coming"),
            AiEnabled | Codex | Claude | DefaultModel | SmallModel | AiThreads | AiBrowser
            | AiCleanup | Rewind | AiOtherApps | AiTools | AiAgents | AiSites | AiData => {
                Control::Ai
            }
            ClearData => button("Open", "History, cookies and cached files"),
            Cookies => pref("cookie_controls", &|pref| Control::Switch {
                on: pref.value.as_i64() == Some(1),
                editable: pref.editable,
            }),
            Permissions => button("Manage", "Camera, microphone, notifications and more"),
            HttpsFirst => pref_switch("https_first"),
            PasswordManager => button("Open", "Passwords and passkeys saved in this profile"),
            SavePasswords => pref_switch("save_passwords"),
            // The summary comes from the vault, in `settings_snapshot`.
            AgentAccess | AgentActivity => button("Open", ""),
            Import => button("Import", "Bring passwords from another browser"),
            Extensions => button("Manage", "Enable, configure or remove extensions"),
            Version => status(&self.build_info.0),
            Channel => status(&self.build_info.1),
            CheckUpdates => self.update_control(),
            Chromium => button("Build details", chromium_version()),
            Source => button("GitHub", "jaal-browser/jaal"),
        }
    }

    pub(crate) fn change_setting(&mut self, id: Setting, value: &str, cx: &mut Context<Self>) {
        self.settings_status = None;
        let mut settings = self.settings.clone();
        let result = match id {
            Setting::Theme => {
                settings.theme = match value {
                    "light" => Some(Mode::Light),
                    "dark" => Some(Mode::Dark),
                    "system" => Some(Mode::Auto),
                    _ => None,
                };
                self.save_settings(settings)
            }
            Setting::Transparency => {
                settings.opaque = value == "false";
                self.save_settings(settings)
            }
            Setting::Archive => {
                settings.archive = match value {
                    "24" => Archive::OneDay,
                    "72" => Archive::ThreeDays,
                    "168" => Archive::OneWeek,
                    "never" => Archive::Never,
                    _ => Archive::TwelveHours,
                };
                self.save_settings(settings)
            }
            Setting::NewTabs => {
                settings.new_tabs_at_top = value == "true";
                self.save_settings(settings)
            }
            Setting::AiEnabled
            | Setting::AiThreads
            | Setting::AiBrowser
            | Setting::AiCleanup
            | Setting::Rewind
            | Setting::AiOtherApps
            | Setting::DefaultModel
            | Setting::SmallModel
            | Setting::Codex
            | Setting::Claude => {
                let Some(result) = self.change_ai_setting(id, value, settings, cx) else {
                    return;
                };
                result
            }
            Setting::SidebarSide => {
                self.set_sidebar_right(value == "right", cx);
                Ok(())
            }
            Setting::SidebarWidth => match value.trim().parse::<i32>() {
                Ok(width) if (SIDEBAR_MIN_WIDTH..=SIDEBAR_MAX_WIDTH).contains(&width) => {
                    self.layout.sidebar_width = width;
                    self.apply_layout(cx);
                    self.save_layout();
                    Ok(())
                }
                _ => Err(format!(
                    "Enter a width from {SIDEBAR_MIN_WIDTH} to {SIDEBAR_MAX_WIDTH} pixels."
                )),
            },
            Setting::Compact => {
                if self.layout.compact != (value == "true") {
                    self.toggle_sidebar(cx);
                }
                Ok(())
            }
            Setting::Startup => {
                self.write_pref("startup", json!(value.parse::<i32>().unwrap_or(-1)))
            }
            Setting::Downloads => self.write_pref("download_directory", json!(value.trim())),
            Setting::DefaultSearch => self.write_pref("default_search", json!(value)),
            Setting::Autoplay => self.write_pref("block_autoplay", json!(value == "true")),
            Setting::Cookies => self.write_pref(
                "cookie_controls",
                json!(if value == "true" { 1 } else { 2 }),
            ),
            Setting::HttpsFirst => self.write_pref("https_first", json!(value == "true")),
            Setting::SavePasswords => self.write_pref("save_passwords", json!(value == "true")),
            _ => return,
        };
        match result {
            Ok(()) => {
                if matches!(id, Setting::Theme | Setting::Transparency) {
                    self.color_change = None;
                    self.apply_space_theme();
                }
                log(&format!("ui: settings changed {id:?}"));
            }
            Err(error) => self.settings_status = Some(error),
        }
        self.refresh_settings(cx);
        cx.notify();
    }

    /// Settings › AI's rows. None when the value means nothing to the row.
    fn change_ai_setting(
        &mut self,
        id: Setting,
        value: &str,
        mut settings: crate::settings::Settings,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        let result = match id {
            Setting::AiEnabled => {
                settings.ai.enabled = value == "true";
                let result = self.save_settings(settings);
                if result.is_ok() {
                    if self.settings.ai.enabled {
                        self.check_providers(cx);
                    } else {
                        #[cfg(windows)]
                        self.stop_all_outside_sessions(cx);
                        self.ai.stop();
                        self.hide_thread(false, cx);
                        self.dismiss_cleanup_panel();
                    }
                }
                result
            }
            Setting::AiThreads
            | Setting::AiBrowser
            | Setting::AiCleanup
            | Setting::Rewind
            | Setting::AiOtherApps => {
                let on = value == "true";
                match id {
                    Setting::AiThreads => settings.ai.threads = on,
                    Setting::AiBrowser => settings.ai.browser_use = on,
                    Setting::AiCleanup => settings.ai.cleanup = on,
                    Setting::Rewind => settings.ai.rewind_ask = on,
                    _ => settings.ai.other_apps = on,
                }
                let result = self.save_settings(settings);
                #[cfg(windows)]
                if result.is_ok() && !on && matches!(id, Setting::AiThreads | Setting::AiOtherApps)
                {
                    self.stop_all_outside_sessions(cx);
                }
                if result.is_ok() && id == Setting::AiThreads && !on {
                    self.hide_thread(false, cx);
                }
                if result.is_ok() && id == Setting::AiCleanup && !on {
                    self.dismiss_cleanup_panel();
                }
                result
            }
            Setting::DefaultModel | Setting::SmallModel => {
                // "provider\tmodel" from the model menu.
                let (provider, model) = value.split_once('\t').unwrap_or((value, ""));
                if !self.offers_model(provider, model) {
                    Err("That model isn't offered by a signed-in provider.".into())
                } else if id == Setting::DefaultModel {
                    settings.ai.provider = provider.into();
                    settings.ai.models.insert(provider.into(), model.into());
                    self.save_settings(settings)
                } else {
                    settings.ai.small_provider = provider.into();
                    settings.ai.small_model = model.into();
                    self.save_settings(settings)
                }
            }
            Setting::Codex | Setting::Claude => {
                let provider = id.provider().unwrap_or_default();
                match value {
                    "enable" | "disable" => {
                        settings.ai.disabled.retain(|item| item != provider);
                        if value == "disable" {
                            settings.ai.disabled.push(provider.into());
                        }
                        self.save_settings(settings)
                    }
                    "default" => {
                        settings.ai.provider = provider.into();
                        self.save_settings(settings)
                    }
                    "sign-in" | "sign-out" => {
                        // Connecting an account is how AI gets turned on
                        // (docs/ai.md, section 9).
                        let saved = if value == "sign-in" && !settings.ai.enabled {
                            settings.ai.enabled = true;
                            self.save_settings(settings)
                        } else {
                            Ok(())
                        };
                        if saved.is_ok() {
                            self.sign_provider(provider, value == "sign-in", cx);
                        }
                        saved
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        Some(result)
    }

    pub(super) fn save_settings(
        &mut self,
        settings: crate::settings::Settings,
    ) -> Result<(), String> {
        if let Some(error) = &self.settings_error {
            return Err(error.clone());
        }
        if let Some(path) = &self.settings_path {
            settings
                .save(path)
                .map_err(|error| format!("Could not save settings ({error})."))?;
            if settings.ai != self.settings.ai
                && let Some(profile) = path.parent()
            {
                settings
                    .ai
                    .save(profile)
                    .map_err(|error| format!("Could not save AI settings ({error})."))?;
            }
        }
        self.settings = settings;
        Ok(())
    }

    /// An empty model selects the provider's default.
    fn offers_model(&self, provider: &str, model: &str) -> bool {
        self.providers
            .as_ref()
            .and_then(|list| list.instance(provider))
            .is_some_and(|instance| {
                model.is_empty() || instance.models.iter().any(|item| item.id == model)
            })
    }

    /// A Clean up request for jaal-ai, on the small-jobs provider and model.
    pub(crate) fn cleanup_request(
        &self,
        task: &str,
        input: serde_json::Value,
    ) -> serde_json::Value {
        let small = crate::ai::providers::small_choice(&self.settings.ai, self.providers.as_ref());
        serde_json::json!({
            "method": "cleanup", "task": task, "input": input,
            "provider": small.provider, "model": small.model,
        })
    }

    /// What the space editor's Model row shows. None while threads are off.
    pub(crate) fn space_ai(
        &self,
        space: crate::sidebar::Id,
    ) -> Option<crate::space_editor::SpaceAi> {
        self.settings
            .ai
            .threads_on()
            .then(|| crate::space_editor::SpaceAi {
                settings: self.settings.ai.clone(),
                providers: self.providers.clone(),
                model: self.settings.space_models.get(&space).cloned(),
            })
    }

    /// "Model for this space" from the space editor. None follows the
    /// default model.
    pub(crate) fn set_space_model(
        &mut self,
        space: crate::sidebar::Id,
        model: Option<crate::settings::ModelRef>,
        cx: &mut Context<Self>,
    ) {
        let mut settings = self.settings.clone();
        match model {
            Some(model) if self.offers_model(&model.provider, &model.model) => {
                settings.space_models.insert(space, model);
            }
            Some(_) => return,
            None => {
                settings.space_models.remove(&space);
            }
        }
        match self.save_settings(settings) {
            Ok(()) => {
                log(&format!(
                    "ui: space model {}",
                    self.settings.space_models.get(&space).map_or(
                        "default".into(),
                        |model| format!("{}/{}", model.provider, model.model)
                    )
                ))
            }
            Err(error) => log(&format!("ui: space model not saved: {error}")),
        }
        cx.notify();
    }

    fn write_pref(&self, name: &str, value: serde_json::Value) -> Result<(), String> {
        self.engine
            .set_pref(self.engine_window, name, &value)
            .map_err(|error| format!("Could not change this setting ({error})."))
    }

    pub(crate) fn open_settings_link(&mut self, url: &str, cx: &mut Context<Self>) {
        self.close_settings(false, cx);
        self.open_tab(url, cx);
    }

    pub(crate) fn run_setting(&mut self, id: Setting, cx: &mut Context<Self>) {
        use Setting::*;
        let url = match id {
            DefaultBrowser => {
                if let Err(error) = system::open_default_apps() {
                    self.settings_status = Some(error);
                    self.refresh_settings(cx);
                }
                return;
            }
            Spaces => {
                self.close_settings(false, cx);
                let space = self.layout.active_space;
                self.later_in_window(cx, move |this, window, cx| {
                    this.run_menu_action(crate::menu::Action::EditSpace(space), window, cx);
                });
                return;
            }
            Import => {
                self.close_settings(false, cx);
                self.open_setup(steps::Mode::ImportOnly, cx);
                return;
            }
            CheckUpdates => {
                self.request_update(cx);
                return;
            }
            Profiles => "chrome://settings/manageProfile",
            Keywords => "chrome://settings/searchEngines",
            ClearData => super::CLEAR_DATA_URL,
            Permissions => "chrome://settings/content",
            PasswordManager => "chrome://password-manager/passwords",
            Extensions => "chrome://extensions",
            Chromium => "chrome://version",
            Source => "https://github.com/jaal-browser/jaal",
            _ => return,
        };
        self.open_settings_link(url, cx);
    }

    fn update_control(&self) -> Control {
        #[cfg(target_os = "windows")]
        {
            let label = if self.pending_update.is_some() {
                "Restart to update"
            } else {
                "Check now"
            };
            Control::Button {
                label,
                value: self.update_status.clone(),
                enabled: self.build_info.1 != "Development" && !self.update_checking,
            }
        }
        #[cfg(not(target_os = "windows"))]
        Control::Status("Unavailable for this build".into())
    }

    fn request_update(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "windows")]
        {
            if let Some(update) = &self.pending_update {
                update.restart(self.engine);
                return;
            }
            if !self.update_checking {
                self.update_checking = true;
                self.update_status = "Checking for updates…".into();
                self.refresh_settings(cx);
                crate::updates::check_now(cx);
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = cx;
    }

    /// Asks jaal-ai for each provider's status and models. Settings shows
    /// the cached list until the answer arrives.
    fn check_providers(&mut self, cx: &mut Context<Self>) {
        if !self.settings.ai.enabled || self.provider_checking {
            return;
        }
        let Some(profile) = self.ai.profile().map(std::path::Path::to_owned) else {
            return;
        };
        self.provider_checking = true;
        let task = cx
            .background_executor()
            .spawn(async move { providers::probe(&profile) });
        cx.spawn(async move |shell, cx| {
            let result = task.await;
            let _ = shell.update(cx, |this, cx| {
                this.provider_checking = false;
                match result {
                    Ok(list) => {
                        log("ui: AI providers checked");
                        this.providers = Some(list);
                    }
                    Err(error) => this.settings_status = Some(error),
                }
                this.refresh_settings(cx);
            });
        })
        .detach();
    }

    /// Runs the provider's own sign-in (it opens the browser) or sign-out,
    /// then checks again.
    fn sign_provider(&mut self, provider: &str, sign_in: bool, cx: &mut Context<Self>) {
        let Some(profile) = self.ai.profile().map(std::path::Path::to_owned) else {
            return;
        };
        if self.provider_busy.is_some() {
            return;
        }
        let message = if sign_in {
            "Finish signing in in your browser…"
        } else {
            "Signing out…"
        };
        self.provider_busy = Some((provider.into(), message.into()));
        let id = provider.to_owned();
        let task = cx
            .background_executor()
            .spawn(async move { providers::sign(&profile, &id, sign_in) });
        cx.spawn(async move |shell, cx| {
            let result = task.await;
            let _ = shell.update(cx, |this, cx| {
                this.provider_busy = None;
                if let Err(error) = result {
                    this.settings_status = Some(error);
                }
                log(&format!(
                    "ui: AI provider {} finished",
                    if sign_in { "sign-in" } else { "sign-out" }
                ));
                this.check_providers(cx);
                this.refresh_settings(cx);
            });
        })
        .detach();
    }
}

fn chromium_version() -> &'static str {
    include_str!("../../../../engine/chromium.lock")
        .lines()
        .find_map(|line| {
            line.strip_prefix("version = ")
                .map(|value| value.trim_matches('"'))
        })
        .unwrap_or("Unknown")
}
