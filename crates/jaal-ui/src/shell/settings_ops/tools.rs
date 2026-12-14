//! Settings › AI › Tools and Skills: checking servers and skills through
//! jaal-ai, signing in to a server, and saving what the user changes. The
//! browser is settings.json's only writer; jaal-ai keeps the secrets.
use std::path::{Path, PathBuf};

use gpui::Context;

use crate::{
    ai::tools::{
        self, SecretChanges, ServerConfig, ServerEdit, ServerState, SkillsReport, SpaceChoice,
        ToolsReport,
    },
    log,
    shell::Shell,
};

#[derive(Default)]
pub(crate) struct AiChecks {
    /// A provider being signed in or out, and what the row says meanwhile.
    pub provider_busy: Option<(String, String)>,
    pub provider_checking: bool,
    pub tools: Option<ToolsReport>,
    pub skills: Option<SkillsReport>,
    pub tools_checking: bool,
    /// Something changed during a check, so its answer is already old.
    check_again: bool,
    /// A server or skill being changed, and what its row says meanwhile.
    pub tools_busy: Option<(String, String)>,
    /// A server just saved: its sign-in starts if the next check offers one.
    sign_in_next: Option<String>,
    /// Names held by imports that haven't saved yet, so a second Add picks
    /// another name instead of overwriting the first server and its secrets.
    importing: std::collections::HashSet<String>,
}

impl AiChecks {
    /// The answers jaal-ai cached last, so Settings shows them at once.
    pub fn load(profile: Option<&Path>) -> Self {
        Self {
            tools: profile.and_then(tools::cached_tools),
            skills: profile.and_then(tools::cached_skills),
            ..Self::default()
        }
    }
}

/// The key jaal-ai uses for a thread's space: `<profile folder>:<space id>`.
pub(crate) fn space_key(profile: &Path, space: u64) -> String {
    let folder = profile.file_name().unwrap_or_default().to_string_lossy();
    format!("{folder}:{space}")
}

/// A valid server name from an agent's, with -2, -3… when it is taken.
fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> Option<String> {
    let mut base: String = name
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(30)
        .collect();
    if !base.starts_with(|c: char| c.is_ascii_lowercase()) {
        base = format!("mcp-{base}");
    }
    std::iter::once(base.clone())
        .chain((2..20).map(|n| format!("{base}-{n}")))
        .find(|candidate| tools::valid_name(candidate) && !taken(candidate))
}

/// Opens a folder or file with Windows, unless checks run in the background.
fn open_with_windows(path: &Path) {
    if std::env::args().any(|arg| arg == "--jaal-background") {
        log(&format!("ui: settings would open {}", path.display()));
        return;
    }
    if let Err(error) = std::process::Command::new("explorer.exe").arg(path).spawn() {
        log(&format!("ui: couldn't open {} ({error})", path.display()));
    }
}

impl Shell {
    fn ai_profile(&self) -> Option<PathBuf> {
        self.settings_path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_owned)
    }

    pub(crate) fn ai_spaces(&self) -> Vec<SpaceChoice> {
        let Some(profile) = self.ai_profile() else {
            return Vec::new();
        };
        self.layout
            .spaces
            .iter()
            .map(|space| SpaceChoice {
                key: space_key(&profile, space.id),
                name: space.name.clone(),
                color: space
                    .look
                    .colors
                    .first()
                    .map_or(self.theme.ink_3, |dot| dot.swatch()),
            })
            .collect()
    }

    /// Checks every server and lists the skills, off the UI thread.
    pub(crate) fn check_ai_tools(&mut self, cx: &mut Context<Self>) {
        if self.checks.tools_checking || !self.settings.ai.enabled {
            return;
        }
        let Some(profile) = self.ai_profile() else {
            return;
        };
        self.checks.tools_checking = true;
        let task = cx
            .background_executor()
            .spawn(async move { (tools::check_tools(&profile), tools::check_skills(&profile)) });
        cx.spawn(async move |shell, cx| {
            let (servers, skills) = task.await;
            let _ = shell.update(cx, |this, cx| {
                this.checks.tools_checking = false;
                match servers {
                    Ok(report) => this.checks.tools = Some(report),
                    Err(error) => this.settings_status = Some(error),
                }
                match skills {
                    Ok(report) => this.checks.skills = Some(report),
                    Err(error) => this.settings_status = Some(error),
                }
                log("ui: AI tools checked");
                if std::mem::take(&mut this.checks.check_again) {
                    this.check_ai_tools(cx);
                } else if let Some(name) = this.checks.sign_in_next.take() {
                    this.sign_in_if_offered(&name, cx);
                }
                this.refresh_settings(cx);
            });
        })
        .detach();
    }

    /// Checks after a change; a check already under way is followed by another.
    fn check_changed_tools(&mut self, cx: &mut Context<Self>) {
        self.checks.check_again = self.checks.tools_checking;
        self.check_ai_tools(cx);
    }

    /// Runs a jaal-ai command for one server or skill, shows `message` on its
    /// row meanwhile, then checks again.
    fn run_tool_job(
        &mut self,
        name: &str,
        message: &str,
        job: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = self.ai_profile() else {
            return;
        };
        self.checks.tools_busy = Some((name.into(), message.into()));
        self.refresh_settings(cx);
        let task = cx.background_executor().spawn(async move { job(&profile) });
        let name = name.to_owned();
        cx.spawn(async move |shell, cx| {
            let result = task.await;
            let _ = shell.update(cx, |this, cx| {
                this.checks.tools_busy = None;
                if let Err(error) = result {
                    this.settings_status = Some(error);
                }
                log(&format!("ui: AI tool job for {name} finished"));
                this.check_changed_tools(cx);
                this.refresh_settings(cx);
            });
        })
        .detach();
    }

    fn save_ai(
        &mut self,
        change: impl FnOnce(&mut crate::settings::AiSettings),
        cx: &mut Context<Self>,
    ) {
        let mut settings = self.settings.clone();
        change(&mut settings.ai);
        if let Err(error) = self.save_settings(settings) {
            self.settings_status = Some(error);
        }
        self.refresh_settings(cx);
    }

    pub(crate) fn set_server_on(&mut self, name: &str, on: bool, cx: &mut Context<Self>) {
        self.save_ai(
            |ai| {
                ai.mcp_servers_off.retain(|item| item != name);
                if !on {
                    ai.mcp_servers_off.push(name.into());
                }
            },
            cx,
        );
        log(&format!("ui: AI server {name} on {on}"));
    }

    pub(crate) fn set_server_space(
        &mut self,
        name: &str,
        space: &str,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        self.save_ai(
            |ai| {
                let off = ai.mcp_spaces_off.entry(name.into()).or_default();
                off.retain(|item| item != space);
                if !on {
                    off.push(space.into());
                }
                if off.is_empty() {
                    ai.mcp_spaces_off.remove(name);
                }
            },
            cx,
        );
        log(&format!("ui: AI server {name} in {space} on {on}"));
    }

    /// Saves an added or edited server, its secrets first. A server that
    /// offers a sign-in starts it once the check says so, as T3 Code does.
    pub(crate) fn save_server(&mut self, edit: ServerEdit, cx: &mut Context<Self>) {
        let ServerEdit {
            previous,
            name,
            config,
            secrets,
        } = edit;
        let Ok(value) = serde_json::to_value(&config) else {
            return;
        };
        let mut changes = previous
            .as_deref()
            .and_then(|old| Some((old, self.server_config(old)?)))
            .map(|(old, before)| {
                SecretChanges::between((old, &before), Some((name.as_str(), &config)))
            })
            .unwrap_or_default();
        changes.set = secrets
            .into_iter()
            .map(|(variable, secret)| (tools::secret_key(&name, &variable), secret))
            .collect();
        let renamed = previous.filter(|old| *old != name);
        let saved_name = name.clone();
        self.save_ai(
            |ai| {
                if let Some(old) = &renamed {
                    ai.mcp_servers.remove(old);
                    for item in ai.mcp_servers_off.iter_mut().filter(|item| *item == old) {
                        item.clone_from(&saved_name);
                    }
                    if let Some(spaces) = ai.mcp_spaces_off.remove(old) {
                        ai.mcp_spaces_off.insert(saved_name.clone(), spaces);
                    }
                }
                ai.mcp_servers.insert(saved_name, value);
            },
            cx,
        );
        log(&format!("ui: AI server {name} saved"));
        if config.url.is_some() && config.headers.is_empty() {
            self.checks.sign_in_next = Some(name.clone());
        }
        self.run_tool_job(
            &name,
            "Checking…",
            move |profile| tools::store_secrets(profile, &changes),
            cx,
        );
    }

    fn server_config(&self, name: &str) -> Option<ServerConfig> {
        ServerConfig::parse(self.settings.ai.mcp_servers.get(name)?)
    }

    pub(crate) fn remove_server(&mut self, name: &str, cx: &mut Context<Self>) {
        let changes = self
            .server_config(name)
            .map(|config| SecretChanges::between((name, &config), None))
            .unwrap_or_default();
        self.save_ai(
            |ai| {
                ai.mcp_servers.remove(name);
                ai.mcp_servers_off.retain(|item| item != name);
                ai.mcp_spaces_off.remove(name);
            },
            cx,
        );
        if let Some(report) = &mut self.checks.tools {
            report.servers.retain(|server| server.name != name);
        }
        log(&format!("ui: AI server {name} removed"));
        self.run_tool_job(
            name,
            "Removing…",
            move |profile| tools::store_secrets(profile, &changes),
            cx,
        );
    }

    pub(crate) fn sign_in_server(&mut self, name: &str, sign_in: bool, cx: &mut Context<Self>) {
        let server = name.to_owned();
        let message = if sign_in {
            "Finish signing in in your browser…"
        } else {
            "Signing out…"
        };
        self.run_tool_job(
            name,
            message,
            move |profile| {
                if sign_in {
                    tools::sign_in(profile, &server)
                } else {
                    tools::sign_out(profile, &server)
                }
            },
            cx,
        );
    }

    /// Copies a server from an agent's config under a free name.
    pub(crate) fn import_server(&mut self, found: &str, name: &str, cx: &mut Context<Self>) {
        let Some(profile) = self.ai_profile() else {
            return;
        };
        let Some(free) = free_name(name, |name| {
            self.settings.ai.mcp_servers.contains_key(name) || self.checks.importing.contains(name)
        }) else {
            return;
        };
        self.checks.importing.insert(free.clone());
        let (found, task_name) = (found.to_owned(), free.clone());
        let task = cx
            .background_executor()
            .spawn(async move { tools::import(&profile, &found, &task_name) });
        cx.spawn(async move |shell, cx| {
            let result = task.await;
            let _ = shell.update(cx, |this, cx| {
                this.checks.importing.remove(&free);
                match result {
                    Ok(config) => {
                        this.save_ai(
                            |ai| {
                                ai.mcp_servers.insert(free.clone(), config);
                            },
                            cx,
                        );
                        log(&format!("ui: AI server {free} imported"));
                        this.check_changed_tools(cx);
                    }
                    Err(error) => this.settings_status = Some(error),
                }
                this.refresh_settings(cx);
            });
        })
        .detach();
    }

    /// Starts the sign-in of a server the last check found needing one.
    pub(crate) fn sign_in_if_offered(&mut self, name: &str, cx: &mut Context<Self>) {
        let offered = self
            .checks
            .tools
            .as_ref()
            .and_then(|report| report.server(name))
            .is_some_and(|server| server.state == ServerState::NeedsSignIn);
        if offered {
            self.sign_in_server(name, true, cx);
        }
    }

    pub(crate) fn set_skill_on(&mut self, name: &str, on: bool, cx: &mut Context<Self>) {
        self.save_ai(
            |ai| {
                ai.disabled_skills.retain(|item| item != name);
                if !on {
                    ai.disabled_skills.push(name.into());
                }
            },
            cx,
        );
        if let Some(skill) = self
            .checks
            .skills
            .as_mut()
            .and_then(|report| report.skills.iter_mut().find(|skill| skill.name == name))
        {
            skill.enabled = on;
        }
        log(&format!("ui: AI skill {name} on {on}"));
        self.refresh_settings(cx);
    }

    /// Asks for a folder with a SKILL.md and copies it in.
    pub(crate) fn add_skill_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add skill".into()),
        });
        cx.spawn(async move |shell, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = shell.update(cx, |this, cx| this.copy_skill(&path, cx));
            }
        })
        .detach();
    }

    pub(crate) fn copy_skill(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let folder = folder.to_owned();
        let label = folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.run_tool_job(
            &label,
            "Adding…",
            move |profile| tools::add_skill(profile, &folder).map(|_| ()),
            cx,
        );
    }

    /// Starts a skill from a blank SKILL.md and opens it in the user's editor.
    pub(crate) fn write_skill(&mut self, name: &str, cx: &mut Context<Self>) {
        let skill = name.to_owned();
        self.run_tool_job(
            name,
            "Creating…",
            move |profile| {
                let file = tools::new_skill(profile, &skill)?;
                open_with_windows(Path::new(&file));
                Ok(())
            },
            cx,
        );
    }

    pub(crate) fn set_skill_sites(
        &mut self,
        name: &str,
        sites: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let skill = name.to_owned();
        self.run_tool_job(
            name,
            "Saving…",
            move |profile| tools::set_skill_sites(profile, &skill, &sites),
            cx,
        );
    }

    pub(crate) fn remove_skill(&mut self, name: &str, cx: &mut Context<Self>) {
        let skill = name.to_owned();
        self.save_ai(|ai| ai.disabled_skills.retain(|item| item != name), cx);
        self.run_tool_job(
            name,
            "Removing…",
            move |profile| tools::remove_skill(profile, &skill),
            cx,
        );
    }

    pub(crate) fn show_skill(&mut self, path: &str) {
        open_with_windows(Path::new(path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_keys_match_jaal_ais() {
        // ai/mcp.ts spaceKey: the profile folder's name and the space ID.
        let profile = Path::new("User Data").join("Default");
        assert_eq!(space_key(&profile, 7), "Default:7");
    }

    #[test]
    fn imported_names_are_valid_and_free() {
        assert_eq!(free_name("linear", |_| false).as_deref(), Some("linear"));
        assert_eq!(
            free_name("linear", |name| name == "linear").as_deref(),
            Some("linear-2")
        );
        assert_eq!(
            free_name("My Server", |_| false).as_deref(),
            Some("my-server")
        );
        assert_eq!(free_name("jaal", |_| false).as_deref(), Some("jaal-2"));
        assert_eq!(free_name("2fa", |_| false).as_deref(), Some("mcp-2fa"));
    }
}
