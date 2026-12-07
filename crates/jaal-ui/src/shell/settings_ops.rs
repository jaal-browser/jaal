use gpui::{AnyElement, Context, div, prelude::*, px, svg};
use jaal_engine::ViewOptions;
use serde_json::json;

use super::Shell;
use crate::{
    command_bar::child_window_options,
    icons, log,
    look::{Look, Mode},
    onboarding::{steps, system},
    overlay::Hosted,
    settings::{Archive, Control, OptionItem, ROWS, Section, Setting},
    settings_view::{SettingsView, Snapshot},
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
            } else {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
                log("ui: could not attach settings");
            }
        }
        self.check_provider_status(cx);
        cx.notify();
    }

    pub(crate) fn close_settings(&mut self, refocus: bool, cx: &mut Context<Self>) {
        if let Some(view) = self.settings_view.take() {
            view.close(self.engine, self.engine_window, cx);
            log("ui: settings closed");
            if let Some((prompt, mut context)) = self.pending_ask.take() {
                // Connected while the prompt waited: it goes now, on the
                // new default.
                if let Some(model) = self.ai.models(&self.settings.default_model).first() {
                    context.model = Some(model.clone());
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

    /// Ctrl+Enter with no provider: Settings › AI, and the prompt after.
    pub(crate) fn ask_after_connecting(
        &mut self,
        prompt: String,
        context: crate::command_bar::AskContext,
        cx: &mut Context<Self>,
    ) {
        self.pending_ask = Some((prompt, context));
        self.open_settings(Section::Ai, String::new(), cx);
    }

    /// The model list's "Make default": what the chip offers after.
    pub(crate) fn make_default_model(
        &mut self,
        model: &str,
        cx: &mut Context<Self>,
    ) -> Vec<crate::ai::ModelChoice> {
        self.change_setting(Setting::DefaultModel, model, cx);
        self.ai.models(&self.settings.default_model)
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
        Snapshot {
            theme: self.theme.clone(),
            favicons: self.favicons.clone(),
            controls: ROWS
                .iter()
                .map(|row| (row.id, self.setting_control(row.id)))
                .collect(),
            status: self.settings_status.clone(),
        }
    }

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
            AdBlocking | Rewind => status("Coming"),
            ClearData => button("Open", "History, cookies and cached files"),
            Cookies => pref("cookie_controls", &|pref| Control::Switch {
                on: pref.value.as_i64() == Some(1),
                editable: pref.editable,
            }),
            Permissions => button("Manage", "Camera, microphone, notifications and more"),
            HttpsFirst => pref_switch("https_first"),
            PasswordManager => button("Open", "Passwords and passkeys saved in this profile"),
            SavePasswords => pref_switch("save_passwords"),
            Import => button("Import", "Bring passwords from another browser"),
            Extensions => button("Manage", "Enable, configure or remove extensions"),
            Codex => status(&self.provider_status.0),
            Claude => status(&self.provider_status.1),
            DefaultModel => text(
                self.settings.default_model.clone(),
                "Provider default",
                true,
            ),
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
            Setting::DefaultModel => {
                let value = value.trim();
                if value.len() > 100
                    || !value
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:/".contains(&byte))
                {
                    Err("Enter a model ID, or leave it empty to use the provider default.".into())
                } else {
                    settings.default_model = value.into();
                    self.save_settings(settings)
                }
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

    fn save_settings(&mut self, settings: crate::settings::Settings) -> Result<(), String> {
        if let Some(error) = &self.settings_error {
            return Err(error.clone());
        }
        if let Some(path) = &self.settings_path {
            settings
                .save(path)
                .map_err(|error| format!("Could not save settings ({error})."))?;
        }
        self.settings = settings;
        Ok(())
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

    fn check_provider_status(&mut self, cx: &mut Context<Self>) {
        let task = cx
            .background_executor()
            .spawn(async { crate::ai::login_status() });
        cx.spawn(async move |shell, cx| {
            let status = task.await;
            let _ = shell.update(cx, |this, cx| {
                this.provider_status = status;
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
