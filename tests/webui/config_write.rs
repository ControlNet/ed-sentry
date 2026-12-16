use ed_sentry::app::EditableConfigUpdate;
use ed_sentry::config::{AppConfig, ConfigPath, ConfigSource, ConfigWriteError};

#[test]
fn webui_config_write_targets_and_toml_editing_are_documented() {
    let temp_dir = tempfile::tempdir().unwrap();
    let explicit = temp_dir.path().join("explicit.toml");
    std::fs::write(
        &explicit,
        r#"
        # keep comment
        unknown_root = "keep"

        [journal]
        folder = "old"
        unknown_journal = "keep"
        "#,
    )
    .unwrap();
    let update = EditableConfigUpdate {
        journal: Some(ed_sentry::app::JournalConfigEdit {
            folder: Some("new".to_string()),
            recent_files: Some(12),
        }),
        ..EditableConfigUpdate::default()
    };
    AppConfig::write_update_to_source(
        &ConfigSource::Explicit(ConfigPath::editable(explicit.clone())),
        &update,
    )
    .unwrap();
    let edited = std::fs::read_to_string(&explicit).unwrap();
    assert!(edited.contains("# keep comment"), "{edited}");
    assert!(edited.contains("unknown_root"), "{edited}");
    assert!(edited.contains("unknown_journal"), "{edited}");
    assert!(edited.contains("folder = \"new\""), "{edited}");

    let implicit = temp_dir.path().join("implicit.toml");
    std::fs::write(&implicit, "").unwrap();
    AppConfig::write_update_to_source(
        &ConfigSource::Implicit(ConfigPath::editable(implicit.clone())),
        &update,
    )
    .unwrap();
    assert_eq!(
        AppConfig::load_from_path(&implicit)
            .unwrap()
            .config
            .journal
            .recent_files,
        12
    );

    let first_save = temp_dir.path().join("first-save.toml");
    AppConfig::write_update_to_source(
        &ConfigSource::Defaults {
            first_save_target: ConfigPath::first_save(first_save.clone()),
        },
        &update,
    )
    .unwrap();
    assert!(first_save.exists());

    let tauri = temp_dir.path().join("tauri").join("config.toml");
    AppConfig::write_update_to_source(
        &ConfigSource::Tauri {
            target: ConfigPath::first_save(tauri.clone()),
        },
        &update,
    )
    .unwrap();
    assert!(tauri.exists());

    let malformed = temp_dir.path().join("malformed.toml");
    let malformed_original = "[monitor\n";
    std::fs::write(&malformed, malformed_original).unwrap();
    let error = AppConfig::write_update_to_source(
        &ConfigSource::Explicit(ConfigPath::editable(malformed.clone())),
        &update,
    )
    .unwrap_err();
    assert!(matches!(error, ConfigWriteError::MalformedToml { .. }));
    assert_eq!(
        std::fs::read_to_string(&malformed).unwrap(),
        malformed_original
    );
}

#[test]
fn webui_config_write_allows_non_loopback_web_host() {
    let temp_dir = tempfile::tempdir().unwrap();
    let config = temp_dir.path().join("config.toml");
    let update = EditableConfigUpdate {
        web: Some(ed_sentry::app::WebConfigEdit {
            enabled: Some(true),
            host: Some("0.0.0.0".to_string()),
            port: Some(8765),
            open_browser: Some(false),
        }),
        ..EditableConfigUpdate::default()
    };

    AppConfig::write_update_to_source(
        &ConfigSource::Defaults {
            first_save_target: ConfigPath::first_save(config.clone()),
        },
        &update,
    )
    .unwrap();

    assert_eq!(
        AppConfig::load_from_path(&config).unwrap().config.web.host,
        "0.0.0.0"
    );
}

#[cfg(unix)]
#[test]
fn webui_config_write_permission_failure_is_reported() {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = tempfile::tempdir().unwrap();
    let locked = temp_dir.path().join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
    let target = locked.join("config.toml");
    let update = EditableConfigUpdate {
        web: Some(ed_sentry::app::WebConfigEdit {
            enabled: Some(true),
            host: Some("127.0.0.1".to_string()),
            port: Some(8765),
            open_browser: Some(false),
        }),
        ..EditableConfigUpdate::default()
    };

    let error = AppConfig::write_update_to_source(
        &ConfigSource::Defaults {
            first_save_target: ConfigPath::first_save(target),
        },
        &update,
    )
    .unwrap_err();

    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(error, ConfigWriteError::Io { .. }));
}

#[test]
fn webui_config_write_changes_only_the_edited_lines() {
    let temp_dir = tempfile::tempdir().unwrap();
    let path = temp_dir.path().join("config.toml");
    // Windows checkouts may turn the fixture into CRLF; toml_edit writes LF, so compare in LF.
    let original = include_str!("../../config.example.toml").replace("\r\n", "\n");
    std::fs::write(&path, &original).unwrap();
    let update = EditableConfigUpdate {
        journal: Some(ed_sentry::app::JournalConfigEdit {
            folder: Some(r"C:\Games\Journals".to_string()),
            recent_files: Some(12),
        }),
        web: Some(ed_sentry::app::WebConfigEdit {
            enabled: Some(true),
            host: Some("127.0.0.1".to_string()),
            port: Some(9000),
            open_browser: Some(false),
        }),
        ..EditableConfigUpdate::default()
    };

    AppConfig::write_update_to_source(
        &ConfigSource::Explicit(ConfigPath::editable(path.clone())),
        &update,
    )
    .unwrap();

    let (before_web, web) = original.split_once("[web]").unwrap();
    let expected = format!(
        "{}[web]{}",
        before_web
            .replace("folder = \"\"", r"folder = 'C:\Games\Journals'")
            .replace("recent_files = 10", "recent_files = 12"),
        web.replacen("enabled = false", "enabled = true", 1)
            .replace("port = 8765", "port = 9000"),
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
}

#[test]
fn webui_config_write_round_trips_windows_journal_folders() {
    let temp_dir = tempfile::tempdir().unwrap();
    let path = temp_dir.path().join("config.toml");
    for folder in [
        r"D:\elite",
        r"C:\Users\O'Brien\new",
        r"D:\it's 'quoted'",
        r"\\server\x41",
    ] {
        let update = EditableConfigUpdate {
            journal: Some(ed_sentry::app::JournalConfigEdit {
                folder: Some(folder.to_string()),
                recent_files: None,
            }),
            ..EditableConfigUpdate::default()
        };

        AppConfig::write_update_to_source(
            &ConfigSource::Explicit(ConfigPath::editable(path.clone())),
            &update,
        )
        .unwrap();

        let written = std::fs::read_to_string(&path).unwrap();
        let loaded = AppConfig::load_from_path(&path).unwrap();
        assert_eq!(loaded.config.journal.folder, folder, "{written}");
        assert!(loaded.warnings.is_empty(), "{written}");
    }
}
