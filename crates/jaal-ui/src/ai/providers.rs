//! The provider list from jaal-ai's manager (`ai/provider.ts`): each
//! instance's sign-in status, account and models. Settings and the composer
//! read it; nothing here touches a provider's credentials.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::settings::{AiSettings, ModelRef};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Status {
    Missing,
    Installed,
    SignedIn,
    SignedOut,
    Error,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct Model {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub default: bool,
    #[serde(default)]
    pub small: bool,
    /// The reasoning efforts the model takes, lowest first, by the
    /// provider's own names ("low", "xhigh").
    #[serde(default)]
    pub efforts: Vec<String>,
    #[serde(default, rename = "defaultEffort")]
    pub default_effort: Option<String>,
    /// Listed under "Show older models".
    #[serde(default)]
    pub legacy: bool,
    #[serde(default)]
    pub new: bool,
}

impl Model {
    /// The effort a run sends: the picked one while the model takes it,
    /// else the model's own default.
    pub fn effort(&self, picked: Option<&str>) -> Option<String> {
        picked
            .filter(|effort| self.efforts.iter().any(|item| item == effort))
            .map(str::to_owned)
            .or_else(|| self.default_effort.clone())
    }
}

/// An effort's name as the picker shows it.
pub(crate) fn effort_label(effort: &str) -> String {
    match effort {
        "xhigh" => "Extra high".into(),
        "minimal" => "Minimal".into(),
        other => {
            let mut chars = other.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct Instance {
    pub id: String,
    pub name: String,
    pub status: Status,
    /// A server on this computer, such as Ollama. It has no account.
    #[serde(default)]
    pub local: bool,
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub models: Vec<Model>,
    /// The agent's own `/` commands and skills (`ai/provider.ts`).
    #[serde(default)]
    pub commands: Vec<AgentCommand>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CommandKind {
    Command,
    Skill,
}

/// One `/` entry the agent reads when its name is typed.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct AgentCommand {
    pub name: String,
    pub description: String,
    pub kind: CommandKind,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProviderList {
    pub version: u32,
    pub checked_at: u64,
    pub instances: Vec<Instance>,
}

/// What a thread or a small job runs on. An empty model lets the provider
/// pick its default for the account.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Choice {
    pub provider: String,
    pub model: String,
}

impl ProviderList {
    pub fn instance(&self, id: &str) -> Option<&Instance> {
        self.instances.iter().find(|instance| instance.id == id)
    }

    /// Instances a new thread may use: signed in and not turned off.
    pub fn usable<'a>(&'a self, settings: &'a AiSettings) -> impl Iterator<Item = &'a Instance> {
        self.instances.iter().filter(|instance| {
            instance.status == Status::SignedIn && settings.is_enabled(&instance.id)
        })
    }

    /// A chosen local model waits for its server. Falling back would send
    /// what the user kept on this computer to another company.
    fn waits_for(&self, settings: &AiSettings, id: &str) -> bool {
        self.instance(id).is_some_and(|instance| {
            instance.local
                && instance.status != Status::SignedIn
                && settings.is_enabled(&instance.id)
        })
    }

    pub(crate) fn parse(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice::<Self>(bytes)
            .ok()
            .filter(|list| list.version == 1)
    }
}

/// The provider and model for a new thread: the space's own model when it
/// has one, else the default. Falls back to the first usable provider when
/// the chosen one is signed out or off, and to the account's default model
/// when the chosen one is gone. Without a list yet, the saved choice
/// stands; jaal-ai reports a provider that can't run. A local model's
/// choice stands too, while its server isn't running.
pub(crate) fn choice(
    settings: &AiSettings,
    list: Option<&ProviderList>,
    space: Option<&ModelRef>,
) -> Choice {
    if let Some(space) = space
        && list.is_none_or(|list| {
            list.usable(settings).any(|item| item.id == space.provider)
                || list.waits_for(settings, &space.provider)
        })
    {
        return pick(settings, list, &space.provider, &space.model, false);
    }
    pick(
        settings,
        list,
        &settings.provider,
        settings.model(&settings.provider),
        false,
    )
}

/// The provider and model for tab cleanup and titles.
pub(crate) fn small_choice(settings: &AiSettings, list: Option<&ProviderList>) -> Choice {
    let provider = settings.small_provider();
    let model = if settings.small_provider.is_empty() {
        ""
    } else {
        &settings.small_model
    };
    pick(settings, list, provider, model, true)
}

fn pick(
    settings: &AiSettings,
    list: Option<&ProviderList>,
    provider: &str,
    model: &str,
    small: bool,
) -> Choice {
    let Some(list) = list.filter(|list| !list.waits_for(settings, provider)) else {
        return Choice {
            provider: provider.into(),
            model: model.into(),
        };
    };
    let instance = list
        .usable(settings)
        .find(|instance| instance.id == provider)
        .or_else(|| list.usable(settings).next());
    let Some(instance) = instance else {
        return Choice {
            provider: provider.into(),
            model: model.into(),
        };
    };
    let chosen = (instance.id == provider)
        .then(|| instance.models.iter().find(|item| item.id == model))
        .flatten();
    let model = chosen
        .or_else(|| {
            instance
                .models
                .iter()
                .find(|item| if small { item.small } else { item.default })
        })
        .map_or(String::new(), |item| item.id.clone());
    Choice {
        provider: instance.id.clone(),
        model,
    }
}

/// Providers are app-wide: their sign-in and the list's cache live in the
/// user data folder, beside the profile folders.
fn app_dir(profile: &Path) -> &Path {
    profile.parent().unwrap_or(profile)
}

/// The list jaal-ai wrote last, for showing Settings at once.
pub(crate) fn cached(profile: &Path) -> Option<ProviderList> {
    let path = app_dir(profile).join("jaal-ai").join("providers.json");
    ProviderList::parse(&std::fs::read(path).ok()?)
}

pub(crate) fn executable() -> PathBuf {
    std::env::var_os("JAAL_AI_EXECUTABLE")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .map(|exe| exe.with_file_name("jaal-ai.exe"))
        })
        .unwrap_or_else(|| PathBuf::from("jaal-ai.exe"))
}

/// Runs a one-shot jaal-ai command. It prints one JSON line and exits; it
/// never opens the thread pipe.
fn run(args: &[&str], profile: &Path) -> Result<Vec<u8>, String> {
    let mut command = Command::new(executable());
    command
        .arg(args[0])
        .arg(app_dir(profile))
        .args(&args[1..])
        .args(std::env::var("JAAL_AI_PROVIDER").ok())
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let output = command
        .output()
        .map_err(|error| format!("Couldn't start jaal AI ({error})."))?;
    crate::log("ui: AI one-shot process ran");
    if !output.status.success() {
        return Err("jaal AI couldn't check the providers.".into());
    }
    Ok(output.stdout)
}

/// Asks each provider for its status and models. Takes a few seconds: run it
/// off the UI thread.
pub(crate) fn probe(profile: &Path) -> Result<ProviderList, String> {
    ProviderList::parse(&run(&["providers"], profile)?)
        .ok_or_else(|| "jaal AI gave an unreadable provider list.".into())
}

/// Runs the provider's own sign-in or sign-out (`codex login`,
/// `claude auth login`). Sign-in waits for the user to finish in their
/// browser.
pub(crate) fn sign(profile: &Path, provider: &str, sign_in: bool) -> Result<(), String> {
    let command = if sign_in { "sign-in" } else { "sign-out" };
    let output = run(&[command, provider], profile)?;
    let reply: serde_json::Value =
        serde_json::from_slice(&output).map_err(|_| "jaal AI gave no answer.".to_string())?;
    match reply["error"].as_str() {
        Some(error) => Err(error.into()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> ProviderList {
        ProviderList::parse(
            br#"{"version":1,"checkedAt":1,"instances":[
              {"id":"codex","driver":"codex","name":"Codex","status":"signedIn","account":"kai@example.com","models":[
                {"id":"gpt-6.2-sol","name":"GPT-6.2-Sol","default":true},
                {"id":"gpt-6-luna","name":"GPT-6-Luna","small":true}]},
              {"id":"claude","driver":"claude","name":"Claude Code","status":"signedOut","models":[
                {"id":"default","name":"Default","default":true},
                {"id":"haiku","name":"Haiku","small":true}]}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn a_run_sends_the_picked_effort_or_the_models_default() {
        let list = ProviderList::parse(
            br#"{"version":1,"checkedAt":1,"instances":[{"id":"claude","name":"Claude","status":"signedIn","models":[
              {"id":"opus","name":"Opus 5.5","efforts":["low","medium","high","xhigh","max"],"defaultEffort":"medium"},
              {"id":"claude-opus-5","name":"Opus 5","legacy":true}]}]}"#,
        )
        .unwrap();
        let opus = &list.instances[0].models[0];
        assert_eq!(opus.effort(Some("max")).as_deref(), Some("max"));
        assert_eq!(opus.effort(None).as_deref(), Some("medium"));
        assert_eq!(
            opus.effort(Some("ultra")).as_deref(),
            Some("medium"),
            "an effort the model doesn't take falls back to its default"
        );
        let old = &list.instances[0].models[1];
        assert!(old.legacy);
        assert_eq!(old.effort(Some("high")), None);
        assert_eq!(effort_label("xhigh"), "Extra high");
        assert_eq!(effort_label("medium"), "Medium");
    }

    #[test]
    fn the_list_reads_jaal_ais_shape() {
        let list = list();
        assert_eq!(list.instances[0].status, Status::SignedIn);
        assert_eq!(
            list.instances[0].account.as_deref(),
            Some("kai@example.com")
        );
        assert_eq!(list.instance("claude").unwrap().status, Status::SignedOut);
        assert!(ProviderList::parse(br#"{"version":2,"checkedAt":1,"instances":[]}"#).is_none());
    }

    #[test]
    fn a_new_thread_uses_the_chosen_provider_and_model_while_they_work() {
        let mut settings = AiSettings::default();
        let list = list();
        assert_eq!(
            choice(&settings, Some(&list), None),
            Choice {
                provider: "codex".into(),
                model: "gpt-6.2-sol".into()
            }
        );
        settings.models.insert("codex".into(), "gpt-6-luna".into());
        assert_eq!(choice(&settings, Some(&list), None).model, "gpt-6-luna");
        settings.models.insert("codex".into(), "retired".into());
        assert_eq!(choice(&settings, Some(&list), None).model, "gpt-6.2-sol");
        // Claude is signed out, so a Claude default falls back to Codex.
        settings.provider = "claude".into();
        assert_eq!(choice(&settings, Some(&list), None).provider, "codex");
        // Before the first check, the saved choice stands.
        assert_eq!(choice(&settings, None, None).provider, "claude");
    }

    #[test]
    fn a_space_with_its_own_model_uses_it_while_its_provider_works() {
        let settings = AiSettings::default();
        let mut list = list();
        let work = ModelRef {
            provider: "codex".into(),
            model: "gpt-6-luna".into(),
        };
        assert_eq!(
            choice(&settings, Some(&list), Some(&work)).model,
            "gpt-6-luna"
        );
        let claude = ModelRef {
            provider: "claude".into(),
            model: "haiku".into(),
        };
        assert_eq!(
            choice(&settings, Some(&list), Some(&claude)).model,
            "gpt-6.2-sol",
            "a signed-out space provider falls back to the default"
        );
        list.instances[1].status = Status::SignedIn;
        assert_eq!(
            choice(&settings, Some(&list), Some(&claude)),
            Choice {
                provider: "claude".into(),
                model: "haiku".into()
            }
        );
    }

    #[test]
    fn a_chosen_local_model_never_falls_back_to_an_account() {
        let list = ProviderList::parse(
            br#"{"version":1,"checkedAt":1,"instances":[
              {"id":"codex","name":"Codex","status":"signedIn","models":[{"id":"sol","name":"Sol","default":true,"small":true}]},
              {"id":"ollama","name":"Ollama","local":true,"status":"missing","models":[]}]}"#,
        )
        .unwrap();
        let local = Choice {
            provider: "ollama".into(),
            model: "qwen4:8b".into(),
        };
        let mut settings = AiSettings::default();
        let space = ModelRef {
            provider: local.provider.clone(),
            model: local.model.clone(),
        };
        assert_eq!(choice(&settings, Some(&list), Some(&space)), local);
        settings.small_provider = "ollama".into();
        settings.small_model = "qwen4:8b".into();
        assert_eq!(small_choice(&settings, Some(&list)), local);
        settings.provider = "ollama".into();
        settings.models.insert("ollama".into(), "qwen4:8b".into());
        assert_eq!(choice(&settings, Some(&list), None), local);
        settings.disabled.push("ollama".into());
        assert_eq!(choice(&settings, Some(&list), None).provider, "codex");
    }

    #[test]
    fn small_jobs_use_a_small_model_unless_one_is_chosen() {
        let mut settings = AiSettings::default();
        let list = list();
        assert_eq!(small_choice(&settings, Some(&list)).model, "gpt-6-luna");
        settings.small_provider = "codex".into();
        settings.small_model = "gpt-6.2-sol".into();
        assert_eq!(small_choice(&settings, Some(&list)).model, "gpt-6.2-sol");
        settings.disabled.push("codex".into());
        assert_eq!(
            small_choice(&settings, Some(&list)).provider,
            "codex",
            "with nothing usable the saved choice stands"
        );
    }
}
