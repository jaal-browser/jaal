use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{icons, look::Mode};

mod ai;
pub(crate) use ai::{AiSettings, ModelRef};

const VERSION: u32 = 1;
pub(crate) const APP_VERSION: &str = include_str!("../../../VERSION");

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Settings {
    /// None preserves the theme chosen for each space, including at setup.
    pub theme: Option<Mode>,
    pub opaque: bool,
    pub archive: Archive,
    pub new_tabs_at_top: bool,
    /// App-wide, in the user data folder: providers are signed in once for
    /// every profile. Loaded by `load_ai`, saved by `AiSettings::save`.
    #[serde(skip)]
    pub ai: AiSettings,
    /// "Model for this space", by space ID. Spaces belong to a profile, so
    /// this stays in the profile's file. Absent: the app's default.
    pub space_models: BTreeMap<crate::sidebar::Id, ModelRef>,
    /// Before Settings → AI, one model for every provider, per profile.
    /// Read once into `ai.models` and never written again.
    #[serde(skip_serializing)]
    default_model: String,
    /// Clean up's AI switch before Settings → AI. Read once into
    /// `ai.enabled` and never written again.
    #[serde(skip_serializing)]
    ai_enabled: Option<bool>,
    pub rewind: crate::rewind::RecordingPolicy,
