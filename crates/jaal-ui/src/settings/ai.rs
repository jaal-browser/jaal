//! Settings › AI's choices: app-wide, in `<user data>/jaal-ai/settings.json`,
//! which jaal-ai reads too.
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::write_json;

/// One provider's model. An empty model is the account's default.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct ModelRef {
    pub provider: String,
    pub model: String,
}

/// Which providers jaal's AI may use, the models it picks by default, and
/// which AI features are on. Provider IDs are jaal-ai's instance IDs
/// ("codex", "claude"). jaal-ai reads the same file for `mcpServers`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct AiSettings {
    /// Off: jaal-ai never starts and every AI surface is removed
    /// (docs/ai.md, section 9).
    pub enabled: bool,
    /// New threads use this provider.
    pub provider: String,
    /// The chosen model per provider. Missing or empty: the account's default.
    pub models: BTreeMap<String, String>,
    /// How hard a new thread's model thinks, such as "high". Empty, or a
    /// level the model lacks: the model's own default.
    pub effort: String,
    /// A pick in a thread's model chip becomes the default for the next
    /// thread.
    pub use_last_pick: bool,
    /// Tab cleanup and titles. An empty provider follows `provider`.
    pub small_provider: String,
    pub small_model: String,
    /// Providers the user turned off. Their threads stay readable.
    pub disabled: Vec<String>,
    /// One switch per AI feature, under the main switch.
    pub threads: bool,
    pub browser_use: bool,
    pub cleanup: bool,
    pub rewind_ask: bool,
    /// "Let other apps use jaal": off until the first pairing.
    pub other_apps: bool,
    /// The user's MCP servers in T3 Code's `mcpServers` shape, kept as
    /// written. Secrets live in the OS credential store, never here.
    pub mcp_servers: serde_json::Map<String, serde_json::Value>,
    /// Servers turned off everywhere. Their config and sign-in stay.
    pub mcp_servers_off: Vec<String>,
    /// Servers turned off in a space, as `<profile folder>:<space id>`,
    /// which is how jaal-ai names the thread's space.
    pub mcp_spaces_off: BTreeMap<String, Vec<String>>,
    /// Skills threads never see. The folder stays.
    pub disabled_skills: Vec<String>,
    /// Sites agents never lease, such as a bank.
    pub never_for_agents: Vec<String>,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            provider: "codex".into(),
            models: BTreeMap::new(),
            effort: String::new(),
            use_last_pick: true,
            small_provider: String::new(),
            small_model: String::new(),
            disabled: Vec::new(),
            threads: true,
            browser_use: true,
            cleanup: true,
            rewind_ask: true,
            other_apps: false,
            mcp_servers: serde_json::Map::new(),
            mcp_servers_off: Vec::new(),
            mcp_spaces_off: BTreeMap::new(),
            disabled_skills: Vec::new(),
            never_for_agents: Vec::new(),
        }
    }
}

impl AiSettings {
    /// Whether the composer may start threads: AI and its Threads switch are on.
    pub fn threads_on(&self) -> bool {
        self.enabled && self.threads
    }

    /// Whether Clean up may ask a model: AI and its Clean up switch are on.
    /// Off, Clean up uses the user's rules alone.
    pub fn cleanup_on(&self) -> bool {
        self.enabled && self.cleanup
    }

    pub fn is_enabled(&self, provider: &str) -> bool {
        !self.disabled.iter().any(|id| id == provider)
    }

    pub fn model(&self, provider: &str) -> &str {
        self.models.get(provider).map_or("", String::as_str)
    }

    pub fn small_provider(&self) -> &str {
        if self.small_provider.is_empty() {
            &self.provider
        } else {
            &self.small_provider
        }
    }
}

impl AiSettings {
    /// `<user data>/jaal-ai/settings.json`, beside the profile folders and
    /// jaal-ai's provider list.
    pub fn path(profile: &Path) -> PathBuf {
        profile
            .parent()
            .unwrap_or(profile)
            .join("jaal-ai")
            .join("settings.json")
    }

    /// Profiles in one user data folder share one browser process, and
    /// settings are written on its UI thread, so writes don't race.
    pub fn save(&self, profile: &Path) -> io::Result<()> {
        let path = Self::path(profile);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        write_json(&path, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn ai_master_switch_overrides_both_features() {
        let mut settings = AiSettings {
            enabled: false,
            ..AiSettings::default()
        };
        assert!(!settings.threads_on());
        assert!(!settings.cleanup_on());
        settings.enabled = true;
        assert!(settings.threads_on());
        assert!(settings.cleanup_on());
        settings.threads = false;
        assert!(!settings.threads_on());
        assert!(settings.cleanup_on());
        settings.cleanup = false;
        assert!(!settings.cleanup_on());
    }

    #[test]
    fn ai_settings_keep_the_users_mcp_servers_in_jaal_ais_file() {
        let root = std::env::temp_dir().join(format!("jaal-ai-mcp-{}", std::process::id()));
        let profile = root.join("Default");
        std::fs::create_dir_all(root.join("jaal-ai")).unwrap();
        std::fs::write(
            AiSettings::path(&profile),
            r#"{"cleanup": false, "mcpServers": {"linear": {"url": "https://mcp.linear.app/sse", "headers": {"Authorization": "Bearer ${LINEAR_TOKEN}"}}}}"#,
        )
        .unwrap();

        let mut settings = Settings::default();
        settings.load_ai(&profile).unwrap();
        assert!(settings.ai.threads && settings.ai.browser_use && settings.ai.rewind_ask);
        assert!(!settings.ai.cleanup && !settings.ai.other_apps);
        settings.ai.never_for_agents.push("bank.example".into());
        settings.ai.save(&profile).unwrap();

        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(AiSettings::path(&profile)).unwrap()).unwrap();
        assert_eq!(
            written["mcpServers"]["linear"]["headers"]["Authorization"],
            "Bearer ${LINEAR_TOKEN}"
        );
        assert_eq!(written["neverForAgents"][0], "bank.example");
        assert_eq!(written["browserUse"], true);
        std::fs::remove_dir_all(root).unwrap();
    }
}
