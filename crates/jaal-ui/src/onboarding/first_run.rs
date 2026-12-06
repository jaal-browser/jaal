//! Whether this start is the profile's first, so the setup window shows
//! before the browser window.
//!
//! The engine's `window_profile_dir` needs a window, and on a first run the
//! browser window doesn't exist yet. So the UI finds the profile folder the
//! way Chrome does: `--user-data-dir`, then the profile Local State says was
//! used last (`profile.last_used`), else `Default`.

use std::path::{Path, PathBuf};

/// The file whose presence says setup ran (or was skipped) in this profile.
pub const MARKER: &str = "jaal-setup-done";

/// The flag the checks pass so a fresh profile opens the browser window
/// directly, as it did before setup existed. check-onboarding leaves it
/// out.
pub const SKIP_FLAG: &str = "--jaal-skip-setup";

/// The profile folder this start opens, from the command line.
pub fn profile_dir(args: &[String]) -> Option<PathBuf> {
    let user_data = args.iter().find_map(|arg| {
        arg.strip_prefix("--user-data-dir=")
            .map(|dir| PathBuf::from(dir.trim_matches('"')))
    })?;
    let profile = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--profile-directory="))
        .map(|dir| dir.trim_matches('"').to_string())
        .or_else(|| last_used_profile(&user_data))
        .unwrap_or_else(|| "Default".into());
    Some(user_data.join(profile))
}

fn last_used_profile(user_data: &Path) -> Option<String> {
    let text = std::fs::read_to_string(user_data.join("Local State")).ok()?;
    let state: serde_json::Value = serde_json::from_str(&text).ok()?;
    state["profile"]["last_used"]
        .as_str()
        .filter(|name| !name.is_empty())
        .map(String::from)
}

/// Whether setup should show for `profile`. A profile from before setup
/// existed already has a sidebar file: it gets the marker quietly instead,
/// so an update never greets an old user as a new one.
pub fn needs_setup(profile: &Path) -> bool {
    if profile.join(MARKER).exists() {
        return false;
    }
    if crate::sidebar::Layout::path(profile).exists() {
        let _ = mark_done(profile);
        return false;
    }
    true
}

/// Records that setup ran, so the next start opens the browser directly.
pub fn mark_done(profile: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(profile)?;
    let when = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_secs())
        .unwrap_or(0);
    std::fs::write(profile.join(MARKER), format!("{when}\n"))
}

/// What a launch does first: show setup, or open the browser.
pub fn shows_setup(args: &[String], profile: Option<&Path>) -> bool {
    if args.iter().any(|arg| arg == SKIP_FLAG) {
        return false;
    }
    match profile {
        Some(profile) => needs_setup(profile),
        // No --user-data-dir: Chrome's default folder, which jaal's own
        // launches never use (install.ts passes one). Don't guess.
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("jaal-first-run-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn the_profile_is_default_without_local_state() {
        let dir = temp("default");
        let found = profile_dir(&args(&[
            "jaal.exe",
            &format!("--user-data-dir={}", dir.display()),
        ]));
        assert_eq!(found, Some(dir.join("Default")));
    }

    #[test]
    fn the_profile_is_the_one_local_state_used_last() {
        let dir = temp("last-used");
        std::fs::write(
            dir.join("Local State"),
            r#"{"profile":{"last_used":"Profile 2"}}"#,
        )
        .unwrap();
        let found = profile_dir(&args(&[&format!("--user-data-dir=\"{}\"", dir.display())]));
        assert_eq!(found, Some(dir.join("Profile 2")));
    }

    #[test]
    fn no_user_data_dir_means_no_profile() {
        assert_eq!(profile_dir(&args(&["jaal.exe", "--jaal-background"])), None);
    }

    #[test]
    fn a_fresh_profile_needs_setup_once() {
        let profile = temp("fresh").join("Default");
        assert!(needs_setup(&profile));
        mark_done(&profile).unwrap();
        assert!(!needs_setup(&profile));
    }

    #[test]
    fn a_profile_from_before_setup_is_marked_quietly() {
        let profile = temp("old").join("Default");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(crate::sidebar::Layout::path(&profile), "{}").unwrap();
        assert!(!needs_setup(&profile));
        assert!(profile.join(MARKER).exists());
    }

    #[test]
    fn the_skip_flag_opens_the_browser_directly() {
        let profile = temp("skip").join("Default");
        assert!(shows_setup(&args(&["jaal.exe"]), Some(&profile)));
        assert!(!shows_setup(
            &args(&["jaal.exe", SKIP_FLAG]),
            Some(&profile)
        ));
        assert!(!shows_setup(&args(&["jaal.exe"]), None));
    }
}
