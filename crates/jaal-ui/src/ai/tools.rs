//! What threads can use beside jaal's browser: the user's MCP servers and
//! skills. jaal-ai checks them (`ai/mcp-check.ts`, `ai/skills.ts`) and
//! caches `tools.json` and `skills.json` beside `providers.json`, so Settings
//! and the composer's `/` drawer (through `cached_skills`) show the last
//! answer at once. Secrets never
//! pass through here except on their way into Credential Manager.
use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::providers::{app_dir, run_with};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ServerState {
    Ready,
    NeedsSignIn,
    Unreachable,
    Error,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ServerStatus {
    pub name: String,
    pub state: ServerState,
    #[serde(default)]
    pub tools: Vec<String>,
    pub detail: Option<String>,
    #[serde(default)]
    pub signed_in: bool,
}

/// A server in Claude Code's or Codex's own config.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FoundServer {
    pub id: String,
    pub name: String,
    pub from: String,
    pub scope: String,
    pub summary: String,
    #[serde(default)]
    pub sse: bool,
    #[serde(default)]
    pub added: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ToolsReport {
    pub checked_at: u64,
    #[serde(default)]
    pub servers: Vec<ServerStatus>,
    #[serde(default)]
    pub found: Vec<FoundServer>,
}

impl ToolsReport {
    pub fn server(&self, name: &str) -> Option<&ServerStatus> {
        self.servers.iter().find(|server| server.name == name)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Skill {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub sites: Vec<String>,
    pub path: String,
    #[serde(default)]
    pub files: u32,
    #[serde(default = "on")]
    pub enabled: bool,
}

fn on() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct FoundSkill {
    pub name: String,
    pub description: String,
    pub from: String,
    pub path: String,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct Listed {
    pub tokens: u32,
    pub budget: u32,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SkillsReport {
    pub checked_at: u64,
    #[serde(default)]
    pub skills: Vec<Skill>,
    #[serde(default)]
    pub listed: Listed,
    #[serde(default)]
    pub found: Vec<FoundSkill>,
}

/// A server as Settings writes it in `mcpServers`: T3 Code's shape, with
/// `${NAME}` where a secret goes.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub(crate) struct ServerConfig {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty", default)]
    pub headers: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty", default)]
    pub env: BTreeMap<String, String>,
}

impl ServerConfig {
    pub fn parse(value: &Value) -> Option<Self> {
        let config: Self = serde_json::from_value(value.clone()).ok()?;
        (config.url.is_some() || config.command.is_some()).then_some(config)
    }

    /// The URL, or the command line. Never a header or variable value.
    pub fn summary(&self) -> String {
        match (&self.url, &self.command) {
            (Some(url), _) => url.clone(),
            (None, Some(command)) => std::iter::once(command.as_str())
                .chain(self.args.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" "),
            _ => String::new(),
        }
    }

    /// The header or variable values, which Settings stores apart from
    /// the address.
    pub fn values(&self) -> &BTreeMap<String, String> {
        if self.url.is_some() {
            &self.headers
        } else {
            &self.env
        }
    }

    /// Every `${NAME}` its address and values use, whose secrets go with the
    /// server.
    pub fn variables(&self) -> Vec<String> {
        let mut names = Vec::new();
        for value in self
            .url
            .iter()
            .chain(self.values().values())
            .chain(&self.args)
        {
            let mut rest = value.as_str();
            while let Some(start) = rest.find("${") {
                let Some(end) = rest[start..].find('}') else {
                    break;
                };
                let name = &rest[start + 2..start + end];
                if is_variable(name) && !names.iter().any(|known| known == name) {
                    names.push(name.to_string());
                }
                rest = &rest[start + end + 1..];
            }
        }
        names
    }
}

/// The names jaal-ai fills from secrets. `${input:org}` and the like are
/// left for the server's own client, so no secret is kept for them.
pub(crate) fn is_variable(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// What Settings' Add and Edit dialog hands the shell to save.
pub(crate) struct ServerEdit {
    pub previous: Option<String>,
    pub name: String,
    pub config: ServerConfig,
    /// `${NAME}` values to keep in Credential Manager.
    pub secrets: BTreeMap<String, String>,
}

/// A space for a server's per-space switches: its key in settings.json
/// (`<profile folder>:<space id>`), its name and its color.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SpaceChoice {
    pub key: String,
    pub name: String,
    pub color: gpui::Rgba,
}

/// A server's name as jaal-ai accepts it: lowercase letters, digits, - and
/// _, starting with a letter. `jaal` and `jaal-skills` are jaal's own.
pub(crate) fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && name.len() <= 40
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        && !matches!(name, "jaal" | "jaal-skills")
}

/// What saving or removing a server does to Credential Manager.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct SecretChanges {
    /// A renamed server's keys, old to new.
    pub moved: BTreeMap<String, String>,
    pub deleted: Vec<String>,
    pub set: BTreeMap<String, String>,
}

impl SecretChanges {
    /// Follows a server from its old name and config to its new ones, or to
    /// nothing. A sign-in stays only while the URL does, so its token never
    /// reaches another host.
    pub fn between(old: (&str, &ServerConfig), new: Option<(&str, &ServerConfig)>) -> Self {
        let mut changes = Self::default();
        let (old_name, old_config) = old;
        for variable in old_config
            .variables()
            .into_iter()
            .chain(["oauth".to_string()])
        {
            let kept = new.filter(|(_, config)| {
                if variable == "oauth" {
                    config.url == old_config.url
                } else {
                    config.variables().contains(&variable)
                }
            });
            let key = secret_key(old_name, &variable);
            match kept {
                Some((name, _)) if name != old_name => {
                    changes.moved.insert(key, secret_key(name, &variable));
                }
                Some(_) => {}
                None => changes.deleted.push(key),
            }
        }
        changes
    }
}

/// The secret key jaal-ai reads a server's `${NAME}` from.
pub(crate) fn secret_key(server: &str, name: &str) -> String {
    format!("mcp/{server}/{name}")
}

fn cached<T: for<'a> Deserialize<'a>>(profile: &Path, file: &str) -> Option<T> {
    let path = app_dir(profile).join("jaal-ai").join(file);
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub(crate) fn cached_tools(profile: &Path) -> Option<ToolsReport> {
    cached(profile, "tools.json")
}

pub(crate) fn cached_skills(profile: &Path) -> Option<SkillsReport> {
    cached(profile, "skills.json")
}

/// Runs a command and returns its JSON, or the error it printed.
fn command(profile: &Path, args: &[&str], input: Option<&Value>) -> Result<Value, String> {
    let input = input.map(Value::to_string);
    let output = run_with(args, profile, input.as_deref().map(str::as_bytes))?;
    let reply: Value =
        serde_json::from_slice(&output).map_err(|_| "jaal AI gave no answer.".to_string())?;
    match reply["error"].as_str() {
        Some(error) => Err(error.into()),
        None => Ok(reply),
    }
}

/// Connects to each server and lists its tools. Takes seconds: run it off
/// the UI thread.
pub(crate) fn check_tools(profile: &Path) -> Result<ToolsReport, String> {
    serde_json::from_value(command(profile, &["tools"], None)?)
        .map_err(|_| "jaal AI gave an unreadable tools list.".into())
}

pub(crate) fn check_skills(profile: &Path) -> Result<SkillsReport, String> {
    serde_json::from_value(command(profile, &["skills"], None)?)
        .map_err(|_| "jaal AI gave an unreadable skills list.".into())
}

/// Moves, deletes and saves secrets in Credential Manager.
pub(crate) fn store_secrets(profile: &Path, changes: &SecretChanges) -> Result<(), String> {
    if *changes == SecretChanges::default() {
        return Ok(());
    }
    command(
        profile,
        &["secret"],
        Some(&json!({ "move": changes.moved, "delete": changes.deleted, "set": changes.set })),
    )
    .map(|_| ())
}

/// The server's own sign-in in the user's browser. Waits up to 5 minutes.
pub(crate) fn sign_in(profile: &Path, server: &str) -> Result<(), String> {
    command(profile, &["mcp-sign-in", server], None).map(|_| ())
}

pub(crate) fn sign_out(profile: &Path, server: &str) -> Result<(), String> {
    command(profile, &["mcp-sign-out", server], None).map(|_| ())
}

/// Copies a server from an agent's config as `name`; its literal secrets
/// move to Credential Manager and the returned config refers to them.
pub(crate) fn import(profile: &Path, found: &str, name: &str) -> Result<Value, String> {
    command(profile, &["mcp-import", found, name], None).map(|reply| reply["config"].clone())
}

pub(crate) fn add_skill(profile: &Path, folder: &Path) -> Result<String, String> {
    let folder = folder.to_string_lossy();
    command(profile, &["skill-add", &folder], None)
        .map(|reply| reply["name"].as_str().unwrap_or_default().to_string())
}

/// Starts a skill from a blank SKILL.md and returns its path.
pub(crate) fn new_skill(profile: &Path, name: &str) -> Result<String, String> {
    command(profile, &["skill-new", name], None)
        .map(|reply| reply["path"].as_str().unwrap_or_default().to_string())
}

pub(crate) fn set_skill_sites(profile: &Path, name: &str, sites: &[String]) -> Result<(), String> {
    command(profile, &["skill-sites", name], Some(&json!(sites))).map(|_| ())
}

pub(crate) fn remove_skill(profile: &Path, name: &str) -> Result<(), String> {
    command(profile, &["skill-remove", name], None).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(url: &str, headers: &[(&str, &str)]) -> ServerConfig {
        ServerConfig {
            url: Some(url.into()),
            headers: headers
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
            ..ServerConfig::default()
        }
    }

    #[test]
    fn a_renamed_server_keeps_its_secrets_and_sign_in() {
        let config = server("https://a.example/mcp", &[("Authorization", "${TOKEN}")]);
        let changes = SecretChanges::between(("old", &config), Some(("new", &config)));
        assert_eq!(
            changes.moved,
            BTreeMap::from([
                ("mcp/old/TOKEN".into(), "mcp/new/TOKEN".into()),
                ("mcp/old/oauth".into(), "mcp/new/oauth".into()),
            ])
        );
        assert!(changes.deleted.is_empty());
    }

    #[test]
    fn a_new_url_drops_the_sign_in_and_a_removed_header_its_secret() {
        let old = server(
            "https://a.example/mcp",
            &[("Authorization", "${TOKEN}"), ("X-Team", "${TEAM}")],
        );
        let new = server("https://b.example/mcp", &[("X-Team", "${TEAM}")]);
        let changes = SecretChanges::between(("docs", &old), Some(("docs", &new)));
        assert!(changes.moved.is_empty());
        assert_eq!(changes.deleted, ["mcp/docs/TOKEN", "mcp/docs/oauth"]);
    }

    #[test]
    fn a_token_in_the_address_goes_with_its_server() {
        let config = server("https://a.example/mcp?api_key=${API_KEY}", &[]);
        let changes = SecretChanges::between(("zap", &config), None);
        assert_eq!(changes.deleted, ["mcp/zap/API_KEY", "mcp/zap/oauth"]);
    }

    #[test]
    fn a_vs_code_input_is_no_secret_of_jaal() {
        let config = server(
            "https://a.example/mcp",
            &[("X-Org", "${input:org}"), ("Authorization", "${TOKEN}")],
        );
        let changes = SecretChanges::between(("gh", &config), None);
        assert_eq!(changes.deleted, ["mcp/gh/TOKEN", "mcp/gh/oauth"]);
    }

    #[test]
    fn a_removed_server_takes_every_secret_with_it() {
        let config = server("https://a.example/mcp", &[("Authorization", "${TOKEN}")]);
        let changes = SecretChanges::between(("docs", &config), None);
        assert_eq!(changes.deleted, ["mcp/docs/TOKEN", "mcp/docs/oauth"]);
    }

    #[test]
    fn reports_read_what_jaal_ai_prints() {
        let tools: ToolsReport = serde_json::from_str(
            r#"{"version":1,"checkedAt":5,"servers":[
              {"name":"linear","state":"needsSignIn","tools":[],"detail":"Sign in so threads can use it.","signedIn":false},
              {"name":"github","state":"ready","tools":["create_issue","search_code"],"signedIn":false}],
              "found":[{"id":"claude:user:stripe","name":"stripe","from":"claude","scope":"user","summary":"https://mcp.stripe.com","sse":false,"added":false}]}"#,
        )
        .unwrap();
        assert_eq!(
            tools.server("linear").unwrap().state,
            ServerState::NeedsSignIn
        );
        assert_eq!(tools.server("github").unwrap().tools.len(), 2);
        assert_eq!(tools.found[0].id, "claude:user:stripe");

        let skills: SkillsReport = serde_json::from_str(
            r#"{"version":1,"checkedAt":5,"skills":[
              {"name":"research","description":"Read several sources","sites":[],"path":"C:\\s\\research","files":1,"enabled":true},
              {"name":"summarize-pdf","description":"Summarize a PDF","sites":[],"path":"C:\\s\\pdf","files":1,"enabled":false}],
              "listed":{"tokens":41,"budget":600},"found":[]}"#,
        )
        .unwrap();
        assert_eq!(
            skills.listed,
            Listed {
                tokens: 41,
                budget: 600
            }
        );
        assert!(!skills.skills[1].enabled);
    }

    #[test]
    fn the_cache_is_what_settings_and_the_slash_drawer_read() {
        let root = std::env::temp_dir().join(format!("jaal-skills-cache-{}", std::process::id()));
        let profile = root.join("Default");
        std::fs::create_dir_all(root.join("jaal-ai")).unwrap();
        std::fs::write(
            root.join("jaal-ai").join("skills.json"),
            r#"{"checkedAt":1,"skills":[
              {"name":"research","description":"Read several sources and write it up with citations","path":"a"},
              {"name":"off","description":"x","path":"c","enabled":false}]}"#,
        )
        .unwrap();
        let skills = cached_skills(&profile).unwrap().skills;
        assert_eq!(
            skills
                .iter()
                .filter(|s| s.enabled)
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            ["research"]
        );
        assert!(cached_skills(&root.join("missing").join("Default")).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn configs_round_trip_in_t3s_shape_and_name_their_secrets() {
        let value = json!({"type": "http", "url": "https://api.githubcopilot.com/mcp",
            "headers": {"Authorization": "Bearer ${GITHUB_TOKEN}", "X-Team": "${TEAM}"}});
        let config = ServerConfig::parse(&value).unwrap();
        assert_eq!(serde_json::to_value(&config).unwrap(), value);
        assert_eq!(config.variables(), ["GITHUB_TOKEN", "TEAM"]);
        let stdio = ServerConfig::parse(
            &json!({"command": "npx", "args": ["-y", "@upstash/context7-mcp"]}),
        )
        .unwrap();
        assert_eq!(stdio.summary(), "npx -y @upstash/context7-mcp");
        assert!(ServerConfig::parse(&json!({"nothing": true})).is_none());
    }

    #[test]
    fn names_follow_jaal_ais_rule() {
        assert!(valid_name("linear") && valid_name("my-server_2"));
        assert!(
            !valid_name("Linear")
                && !valid_name("2fa")
                && !valid_name("jaal-skills")
                && !valid_name("")
        );
    }
}
