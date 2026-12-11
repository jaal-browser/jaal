//! The downloads Chrome lists for a profile, and what can be done to one.

/// One download, as [`crate::Engine::downloads`] lists it.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Download {
    pub id: u32,
    /// The file's name.
    pub name: String,
    /// The site it came from.
    pub host: String,
    pub state: DownloadState,
    pub paused: bool,
    /// Bytes so far, and in all; `total` is 0 when the size is unknown.
    pub received: f64,
    pub total: f64,
    /// `None` when Chrome can't tell yet.
    #[serde(deserialize_with = "seconds_or_none")]
    pub seconds_left: Option<u32>,
    /// Chrome holds the file until [`DownloadAction::Keep`] or
    /// [`DownloadAction::Discard`].
    pub dangerous: bool,
    pub can_resume: bool,
    pub file_exists: bool,
    /// When it started, in Unix seconds; 0 from engines before Dec 2026,
    /// which don't send it.
    #[serde(default)]
    pub started: f64,
    /// The file's full path: empty until Chrome picks it, and from engines
    /// before Dec 2026, which don't send it.
    #[serde(default)]
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadState {
    InProgress,
    Complete,
    Cancelled,
    Interrupted,
}

/// What [`crate::Engine::act_on_download`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadAction {
    Open,
    ShowInFolder,
    Cancel,
    Pause,
    Resume,
    Keep,
    Discard,
    Remove,
}

fn seconds_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u32>, D::Error> {
    let seconds: i64 = serde::Deserialize::deserialize(deserializer)?;
    Ok(u32::try_from(seconds).ok())
}
