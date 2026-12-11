use super::*;

#[test]
fn an_old_profile_keeps_its_space_theme_and_archive_default() {
    let profile = std::env::temp_dir().join(format!("jaal-settings-old-{}", std::process::id()));
    std::fs::create_dir_all(&profile).unwrap();
    let path = Settings::path(&profile);
    let _ = std::fs::remove_file(&path);
    assert_eq!(Settings::load(&path).unwrap(), Settings::default());
    std::fs::write(&path, r#"{"opaque": true}"#).unwrap();
    let settings = Settings::load(&path).unwrap();
    assert!(settings.opaque);
    assert_eq!(settings.theme, None);
    assert_eq!(settings.archive.seconds(), Some(43_200));
    settings.save(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap(), settings);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap()["version"],
        VERSION
    );
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(profile).unwrap();
}

#[test]
fn ai_settings_are_shared_by_profiles_and_keep_an_old_default_model() {
    let root = std::env::temp_dir().join(format!("jaal-ai-settings-{}", std::process::id()));
    let (work, home) = (root.join("Work"), root.join("Default"));
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        Settings::path(&work),
        r#"{"default_model": "gpt-6-luna", "ai_enabled": false}"#,
    )
    .unwrap();

    let mut settings = Settings::load(&Settings::path(&work)).unwrap();
    settings.load_ai(&work).unwrap();
    assert!(!settings.ai.enabled);
    assert_eq!(settings.ai.provider, "codex");
    assert_eq!(settings.ai.model("codex"), "gpt-6-luna");

    settings.ai.provider = "claude".into();
    settings.ai.disabled.push("codex".into());
    settings.ai.save(&work).unwrap();
    settings.save(&Settings::path(&work)).unwrap();
    let written = std::fs::read_to_string(Settings::path(&work)).unwrap();
    assert!(
        !written.contains("default_model")
            && !written.contains("ai_enabled")
            && !written.contains("claude")
    );

    let mut other = Settings::default();
    other.load_ai(&home).unwrap();
    assert_eq!(other.ai.provider, "claude");
    assert!(!other.ai.is_enabled("codex"));
    assert_eq!(other.ai.small_provider(), "claude");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_newer_file_is_reported_to_the_caller() {
    let path =
        std::env::temp_dir().join(format!("jaal-settings-newer-{}.json", std::process::id()));
    std::fs::write(&path, r#"{"version": 900}"#).unwrap();
    assert_eq!(
        Settings::load(&path).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn composer_finds_a_setting_by_its_name_or_keyword() {
    assert_eq!(
        composer_target("autoplay"),
        Some((Section::Privacy, "Block autoplay"))
    );
    assert_eq!(
        composer_target("sidebar side"),
        Some((Section::Appearance, "Sidebar side"))
    );
    assert_eq!(composer_target("how do birds fly"), None);
    assert_eq!(composer_target("google"), None);
}
