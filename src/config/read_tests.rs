use std::path::PathBuf;

use super::*;

#[test]
fn cli_config_defaults_match_locked_contract() {
    let config = AppConfig::default();

    assert_eq!(config.journal.folder, "");
    assert_eq!(config.journal.recent_files, 10);
    assert!(!config.monitor.use_utc);
    assert!(config.monitor.live_status);
    assert!(config.monitor.dynamic_title);
    assert_eq!(config.monitor.warn_kill_rate, 20);
    assert_eq!(config.monitor.warn_kill_rate_delay_minutes, 5);
    assert_eq!(config.monitor.warn_no_kills_minutes, 20);
    assert_eq!(config.monitor.warn_no_kills_initial_minutes, 5);
    assert_eq!(config.monitor.warn_cooldown_minutes, 30);
    assert_eq!(config.monitor.duplicate_max, 5);
    assert!(!config.monitor.pirate_names);
    assert!(!config.monitor.bounty_faction);
    assert!(!config.monitor.bounty_value);
    assert!(!config.monitor.extended_stats);
    assert_eq!(config.monitor.min_scan_level, 1);
    assert_eq!(config.monitor.poll_interval_ms, 1000);
    assert_eq!(
        default_level_two_log_fields(&config.log_levels),
        vec![
            "fighter_down",
            "died",
            "cargo_lost",
            "fuel_low",
            "fuel_critical",
            "missions_all",
            "rank_promotion",
            "no_kills",
        ]
    );
    assert_eq!(config.log_levels.summary_faction, 0);
    assert_eq!(config.log_levels.summary_scans, 0);
    assert_eq!(config.log_levels.merits, 0);
    assert_eq!(config.log_levels.duplicate_suppression, 1);
    assert_eq!(config.matrix, None);
    assert_eq!(config.web, WebConfig::default());
    assert!(!config.web.enabled);
    assert_eq!(config.web.host, "127.0.0.1");
    assert_eq!(config.web.port, 8765);
    assert!(!config.web.open_browser);
}

fn default_level_two_log_fields(log_levels: &LogLevelConfig) -> Vec<&'static str> {
    [
        ("scan_incoming", log_levels.scan_incoming),
        ("scan_easy", log_levels.scan_easy),
        ("scan_hard", log_levels.scan_hard),
        ("kill_easy", log_levels.kill_easy),
        ("kill_hard", log_levels.kill_hard),
        ("fighter_hull", log_levels.fighter_hull),
        ("fighter_down", log_levels.fighter_down),
        ("ship_shields", log_levels.ship_shields),
        ("ship_hull", log_levels.ship_hull),
        ("died", log_levels.died),
        ("cargo_lost", log_levels.cargo_lost),
        ("bait_value_low", log_levels.bait_value_low),
        ("security_scan", log_levels.security_scan),
        ("security_attack", log_levels.security_attack),
        ("fuel_report", log_levels.fuel_report),
        ("fuel_low", log_levels.fuel_low),
        ("fuel_critical", log_levels.fuel_critical),
        ("missions", log_levels.missions),
        ("missions_all", log_levels.missions_all),
        ("merits", log_levels.merits),
        ("rank_promotion", log_levels.rank_promotion),
        ("no_kills", log_levels.no_kills),
        ("kill_rate", log_levels.kill_rate),
        ("summary_kills", log_levels.summary_kills),
        ("summary_faction", log_levels.summary_faction),
        ("summary_scans", log_levels.summary_scans),
        ("summary_bounties", log_levels.summary_bounties),
        ("summary_merits", log_levels.summary_merits),
        ("duplicate_suppression", log_levels.duplicate_suppression),
    ]
    .into_iter()
    .filter_map(|(name, level)| (level == 2).then_some(name))
    .collect()
}

#[test]
fn cli_config_toml_values_override_defaults() -> Result<(), ConfigError> {
    let loaded = AppConfig::from_toml_str(
        r#"
        [journal]
        folder = "/journals"

        [monitor]
        live_status = false
        poll_interval_ms = 2500

        [log_levels]
        duplicate_suppression = 2
        "#,
    )?;

    assert!(loaded.warnings.is_empty());
    assert_eq!(loaded.config.journal.folder, "/journals");
    assert_eq!(loaded.config.journal.recent_files, 10);
    assert!(!loaded.config.monitor.live_status);
    assert_eq!(loaded.config.monitor.poll_interval_ms, 2500);
    assert_eq!(loaded.config.log_levels.duplicate_suppression, 2);
    Ok(())
}

#[test]
fn cli_config_wrong_typed_keys_warn_and_keep_defaults() -> Result<(), ConfigError> {
    let loaded = AppConfig::from_toml_str(
        r#"
        [monitor]
        poll_interval_ms = "fast"

        [log_levels]
        duplicate_suppression = "loud"
        "#,
    )?;

    assert_eq!(loaded.config.monitor.poll_interval_ms, 1000);
    assert_eq!(loaded.config.log_levels.duplicate_suppression, 1);
    assert_eq!(loaded.warnings.len(), 2);
    assert!(loaded.warnings[0].contains("monitor.poll_interval_ms"));
    assert!(loaded.warnings[1].contains("log_levels.duplicate_suppression"));
    Ok(())
}

#[test]
fn journal_folder_with_control_character_warns() -> Result<(), ConfigError> {
    for folder in [r#""D:\elite""#, r#""D:\new""#, r#""D:\x41\x7f""#] {
        let loaded = AppConfig::from_toml_str(&format!("[journal]\nfolder = {folder}\n"))?;

        assert_eq!(
            loaded.warnings,
            [
                r"journal.folder contains a control character; write Windows paths in single quotes, e.g. folder = 'D:\elite'"
            ],
            "{folder}"
        );
    }
    for folder in [r"'D:\elite'", r#""D:\\elite""#, r#""D:/精英 Pilot's""#] {
        let loaded = AppConfig::from_toml_str(&format!("[journal]\nfolder = {folder}\n"))?;

        assert!(
            loaded.warnings.is_empty(),
            "{folder}: {:?}",
            loaded.warnings
        );
    }
    Ok(())
}

#[test]
fn config_web_characterizes_wrong_typed_keys_warn_and_keep_defaults() {
    web::test_support::assert_wrong_typed_keys_warn_and_keep_defaults();
}

#[test]
fn cli_config_cli_overrides_toml_config() -> Result<(), ConfigError> {
    let loaded = AppConfig::from_toml_str(
        r#"
        [journal]
        folder = "/toml/journals"

        [monitor]
        live_status = true
        poll_interval_ms = 1500
        "#,
    )?;

    let runtime = loaded.config.into_runtime(&CliConfigOverrides {
        journal_folder: Some(PathBuf::from("/cli/journals")),
        set_file: Some(PathBuf::from("Journal.log")),
        no_status_line: true,
        poll_interval_ms: Some(500),
        debug: true,
        ..CliConfigOverrides::default()
    });

    assert_eq!(runtime.journal.folder, "/cli/journals");
    assert_eq!(runtime.monitor.poll_interval_ms, 500);
    assert!(!runtime.monitor.live_status);
    assert_eq!(runtime.matrix, None);
    assert_eq!(runtime.set_file, Some(PathBuf::from("Journal.log")));
    assert!(runtime.debug);
    Ok(())
}

#[test]
fn config_web_defaults_to_disabled_localhost() {
    web::test_support::assert_defaults_to_disabled_localhost();
}

#[test]
fn config_source_tracks_write_target() {
    source::test_support::assert_source_tracks_write_target();
}

#[test]
fn zero_poll_interval_in_toml_produces_non_zero_live_poll_duration() -> Result<(), ConfigError> {
    let loaded = AppConfig::from_toml_str(
        r#"
        [monitor]
        poll_interval_ms = 0
        "#,
    )?;
    let runtime = loaded.config.into_runtime(&CliConfigOverrides::default());
    let interval = crate::journal::live_poll_interval(&runtime);

    assert!(!interval.is_zero());
    assert_eq!(interval, std::time::Duration::from_millis(1));
    Ok(())
}

#[test]
fn realistic_user_config_loads_every_section() -> Result<(), ConfigError> {
    let contents = r##"# My settings
[journal]
folder = 'C:\Users\Commander\Saved Games\Frontier Developments\Elite Dangerous' # moved
recent_files = 25

[monitor]
use_utc = true
warn_kill_rate = 30
poll_interval_ms = 2_500

[log_levels]
scan_easy = 0
died = 3

[web]
enabled = true
host = "0.0.0.0"
port = 9000

[tunnel]
provider = "cloudflare_quick"
auto_start = true

[matrix]
enabled = true
homeserver = "https://matrix.invalid"
room_id = "#alerts:matrix.invalid"
mention_user_id = "@commander:matrix.invalid"
status_update_interval_seconds = 120
"##;

    for contents in [contents.to_string(), contents.replace('\n', "\r\n")] {
        let loaded = AppConfig::from_toml_str(&contents)?;
        let config = loaded.config;

        assert_eq!(
            config.journal.folder,
            r"C:\Users\Commander\Saved Games\Frontier Developments\Elite Dangerous"
        );
        assert_eq!(config.journal.recent_files, 25);
        assert!(config.monitor.use_utc);
        assert_eq!(config.monitor.warn_kill_rate, 30);
        assert_eq!(config.monitor.poll_interval_ms, 2500);
        assert_eq!(config.log_levels.scan_easy, 0);
        assert_eq!(config.log_levels.died, 3);
        assert!(config.web.enabled);
        assert_eq!(config.web.host, "0.0.0.0");
        assert_eq!(config.web.port, 9000);
        assert!(config.tunnel.auto_start);
        let matrix = config.matrix.expect("matrix section should load");
        assert!(matrix.enabled);
        assert_eq!(matrix.status_update_interval_seconds, 120);
    }
    Ok(())
}

#[test]
fn example_config_loads_without_unexpected_values() -> Result<(), ConfigError> {
    let loaded = AppConfig::from_toml_str(include_str!("../../config.example.toml"))?;

    assert_eq!(loaded.config.journal, AppConfig::default().journal);
    assert_eq!(loaded.config.monitor, AppConfig::default().monitor);
    assert_eq!(loaded.config.log_levels, AppConfig::default().log_levels);
    assert_eq!(loaded.config.web, AppConfig::default().web);
    Ok(())
}
