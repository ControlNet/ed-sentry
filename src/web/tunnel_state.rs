use std::sync::Arc;

use chrono::{DateTime, Utc};
use tokio::sync::Mutex;

use crate::app::{
    ActiveTunnel, CloudflareQuickTunnelProvider, CloudflareStartStep, TunnelAuth, TunnelAuthError,
    TunnelAuthIssue, TunnelAuthToken, TunnelAuthValidation, TunnelAuthValidationResult,
    TunnelLifecycleManager, TunnelProvider, TunnelStatus,
};
use crate::config::RuntimeConfig;

#[derive(Clone)]
pub(crate) struct WebTunnelState {
    manager: Arc<Mutex<TunnelLifecycleManager>>,
    auth: TunnelAuth,
}

impl WebTunnelState {
    #[cfg(test)]
    pub(crate) fn new(bound_port: Option<u16>) -> Result<Self, TunnelAuthError> {
        Self::with_manager(TunnelLifecycleManager::new(
            CloudflareQuickTunnelProvider::disabled(),
            bound_port,
            true,
        ))
    }

    pub(crate) fn for_config(
        bound_port: Option<u16>,
        config: &RuntimeConfig,
    ) -> Result<Self, TunnelAuthError> {
        let mut manager = TunnelLifecycleManager::new(
            CloudflareQuickTunnelProvider::disabled(),
            bound_port,
            true,
        );
        manager.configure_provider(config, Utc::now());
        Self::with_manager(manager)
    }

    #[cfg(test)]
    pub(crate) fn from_manager(manager: TunnelLifecycleManager) -> Result<Self, TunnelAuthError> {
        Self::with_manager(manager)
    }

    fn with_manager(manager: TunnelLifecycleManager) -> Result<Self, TunnelAuthError> {
        Ok(Self {
            manager: Arc::new(Mutex::new(manager)),
            auth: TunnelAuth::new_per_run()?,
        })
    }

    pub(crate) async fn apply_startup_policy(
        &self,
        config: &RuntimeConfig,
        watch_capable: bool,
        now: DateTime<Utc>,
    ) -> TunnelStatus {
        if !watch_capable {
            return TunnelStatus::disabled(TunnelProvider::CloudflareQuick);
        }
        let step = {
            let mut manager = self.manager.lock().await;
            manager.prepare_startup_policy(config, now)
        };
        self.finish_start_step(step, now).await
    }

    pub(crate) async fn status(&self, now: DateTime<Utc>) -> TunnelStatus {
        self.manager.lock().await.refresh(now)
    }

    pub(crate) async fn configure_provider(
        &self,
        config: &RuntimeConfig,
        now: DateTime<Utc>,
    ) -> TunnelStatus {
        self.manager.lock().await.configure_provider(config, now)
    }

    pub(crate) async fn start(&self, now: DateTime<Utc>) -> TunnelStatus {
        let step = {
            let mut manager = self.manager.lock().await;
            manager.prepare_manual_start(now)
        };
        self.finish_start_step(step, now).await
    }

    #[cfg(test)]
    pub(crate) async fn stop(&self, now: DateTime<Utc>) -> TunnelStatus {
        let (status, child) = {
            let mut manager = self.manager.lock().await;
            manager.prepare_stop(now)
        };
        CloudflareQuickTunnelProvider::finish_stop(child).await;
        status
    }

    async fn finish_start_step(
        &self,
        step: CloudflareStartStep,
        started_at: DateTime<Utc>,
    ) -> TunnelStatus {
        match step {
            CloudflareStartStep::Immediate(status) => status,
            CloudflareStartStep::Prepared(prepared) => {
                let completed = CloudflareQuickTunnelProvider::run_prepared_start(*prepared).await;
                let completed_at = Utc::now().max(started_at);
                let (status, abandoned) = {
                    let mut manager = self.manager.lock().await;
                    manager.commit_start(completed, completed_at)
                };
                if let Some(abandoned) = abandoned {
                    CloudflareQuickTunnelProvider::cleanup_abandoned_start(abandoned).await;
                }
                status
            }
        }
    }

    pub(crate) async fn active_tunnel(&self, now: DateTime<Utc>) -> Option<ActiveTunnel> {
        let mut manager = self.manager.lock().await;
        manager.refresh(now);
        manager.provider().active_tunnel()
    }

    pub(crate) async fn issue_token(
        &self,
        config_password: &str,
        password_attempt: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<TunnelAuthToken>, TunnelAuthError> {
        let Some(active_tunnel) = self.active_tunnel(now).await else {
            return Ok(None);
        };
        self.auth.issue_token(TunnelAuthIssue {
            config_password,
            password_attempt,
            active_tunnel: &active_tunnel,
            now,
        })
    }

    pub(crate) async fn validate_authorization(
        &self,
        config_password: &str,
        authorization_header: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<TunnelAuthValidationResult, TunnelAuthError> {
        let Some(active_tunnel) = self.active_tunnel(now).await else {
            return Err(TunnelAuthError::StaleHost);
        };
        self.auth.validate_authorization(TunnelAuthValidation {
            config_password,
            authorization_header,
            active_tunnel: &active_tunnel,
            now,
        })
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    /// On Unix the script is created by `install`, so this process never has it open for writing.
    /// A process spawned by a parallel test would briefly inherit that open file, and running the
    /// script would then fail with "Text file busy".
    pub(crate) fn write_executable_script(path: &Path, script: &str) {
        if cfg!(windows) {
            fs::write(path, script).unwrap();
            return;
        }
        let source = path.with_extension("source");
        fs::write(&source, script).unwrap();
        let status = Command::new("install")
            .args(["-m", "755"])
            .args([source.as_path(), path])
            .status()
            .unwrap();
        assert!(status.success(), "install failed: {status}");
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use chrono::Utc;

    use crate::app::{
        CloudflareQuickTunnelProvider, TunnelLifecycleManager, TunnelStatus, TunnelStatusKind,
        TunnelStatusView,
    };
    use crate::config::RuntimeConfig;

    use super::test_support::write_executable_script;
    use super::WebTunnelState;

    const REGISTERED_LINE: &str =
        "2026-12-16T00:51:19Z INF Registered tunnel connection connIndex=0";
    const RETRYING_LINE: &str =
        "2026-12-16T00:52:10Z INF Retrying connection in up to 2s connIndex=0";
    const DIAL_FAILED_LINE: &str = "2026-12-16T00:52:40Z ERR Failed to dial a quic connection error=\"timeout: no recent network activity\" connIndex=0";

    #[tokio::test]
    async fn web_tunnel_state_reads_do_not_block_while_start_waits_for_url() {
        let temp_dir = tempfile::tempdir().unwrap();
        let release_signal = temp_dir.path().join("release-url");
        let start_log = temp_dir.path().join("starts.log");
        let fake_bin = fake_slow_cloudflared(
            temp_dir.path(),
            &release_signal,
            Some(&start_log),
            None,
            &[],
        );
        let provider = CloudflareQuickTunnelProvider::with_executable_and_timeout(
            fake_bin,
            Duration::from_secs(5),
        );
        let state =
            WebTunnelState::from_manager(TunnelLifecycleManager::new(provider, Some(8765), true))
                .unwrap();

        let started_at = Utc::now();
        let start_state = state.clone();
        let start_task = tokio::spawn(async move { start_state.start(started_at).await });

        // Wait until start has marked the provider Starting.
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let status = state.status(Utc::now()).await;
                if status.kind == TunnelStatusKind::Starting {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("start should enter Starting promptly");

        // Readers (status + active_tunnel) must return immediately without blocking on cloudflared.
        let read_start = Instant::now();
        let status_during_start =
            tokio::time::timeout(Duration::from_millis(250), state.status(Utc::now()))
                .await
                .expect("status() must not block while cloudflared is starting");
        let active_during_start =
            tokio::time::timeout(Duration::from_millis(250), state.active_tunnel(Utc::now()))
                .await
                .expect("active_tunnel() must not block while cloudflared is starting");
        assert!(read_start.elapsed() < Duration::from_millis(250));
        assert_eq!(status_during_start.kind, TunnelStatusKind::Starting);
        assert!(active_during_start.is_none());

        // A concurrent start request must not spawn a second cloudflared process.
        let concurrent = tokio::time::timeout(Duration::from_millis(250), state.start(Utc::now()))
            .await
            .expect("concurrent start must return immediately while Starting");
        assert_eq!(concurrent.kind, TunnelStatusKind::Starting);

        // Release the fake cloudflared after a measurable pause to verify completion-time checked_at.
        tokio::time::sleep(Duration::from_millis(30)).await;
        let before_release = Utc::now();
        fs::write(&release_signal, "go").unwrap();

        let final_status = tokio::time::timeout(Duration::from_secs(10), start_task)
            .await
            .expect("start task should finish after release")
            .unwrap();
        assert_eq!(final_status.kind, TunnelStatusKind::Starting);
        assert_eq!(
            final_status.public_url.as_deref(),
            Some("https://fixture.trycloudflare.com")
        );
        assert!(
            final_status.checked_at.unwrap() >= before_release,
            "checked_at should reflect completion time"
        );
        let starts = fs::read_to_string(&start_log).unwrap();
        assert_eq!(starts.lines().count(), 1);
    }

    #[tokio::test]
    async fn web_tunnel_state_stop_during_startup_cancels_without_orphan_process() {
        let temp_dir = tempfile::tempdir().unwrap();
        let release_signal = temp_dir.path().join("never-release");
        let pid_file = temp_dir.path().join("child.pid");
        let fake_bin =
            fake_slow_cloudflared(temp_dir.path(), &release_signal, None, Some(&pid_file), &[]);
        let provider = CloudflareQuickTunnelProvider::with_executable_and_timeout(
            fake_bin,
            Duration::from_secs(5),
        );
        let state =
            WebTunnelState::from_manager(TunnelLifecycleManager::new(provider, Some(8765), true))
                .unwrap();

        let start_state = state.clone();
        let start_task = tokio::spawn(async move { start_state.start(Utc::now()).await });

        // Wait until the fake cloudflared process is spawned and has written its PID.
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if fs::read_to_string(&pid_file)
                    .ok()
                    .is_some_and(|raw| raw.trim().parse::<u32>().is_ok())
                {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("fake cloudflared should write its PID");

        let child_pid: u32 = fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();

        let stopped = tokio::time::timeout(Duration::from_millis(500), state.stop(Utc::now()))
            .await
            .expect("stop() must not block on slow cloudflared startup");
        assert_eq!(stopped.kind, TunnelStatusKind::Disabled);

        let start_result = tokio::time::timeout(Duration::from_secs(5), start_task)
            .await
            .expect("start task should exit promptly after stop")
            .unwrap();
        assert_eq!(start_result.kind, TunnelStatusKind::Disabled);
        assert!(state.active_tunnel(Utc::now()).await.is_none());

        #[cfg(unix)]
        {
            tokio::time::timeout(Duration::from_secs(2), async {
                loop {
                    if !Path::new("/proc").join(child_pid.to_string()).exists() {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(15)).await;
                }
            })
            .await
            .expect("stopped in-flight child process must not remain alive");
        }
        #[cfg(not(unix))]
        {
            let _ = child_pid;
        }
    }

    #[tokio::test]
    async fn web_tunnel_state_follows_the_edge_connection_reported_by_cloudflared() {
        let temp_dir = tempfile::tempdir().unwrap();
        let signal = |name: &str| temp_dir.path().join(name);
        let (registered, dropped, failing, recovered) = (
            signal("registered"),
            signal("dropped"),
            signal("failing"),
            signal("recovered"),
        );
        let start_log = signal("starts.log");
        let state = started_state(
            temp_dir.path(),
            &start_log,
            &[
                (&registered, &[REGISTERED_LINE]),
                (&dropped, &[RETRYING_LINE]),
                (&failing, &[DIAL_FAILED_LINE; 5]),
                (&recovered, &[REGISTERED_LINE]),
            ],
        )
        .await;

        // The URL is printed before cloudflared connects to the edge.
        let connecting = state.status(Utc::now()).await;
        assert_eq!(connecting.kind, TunnelStatusKind::Starting);
        assert_eq!(
            TunnelStatusView::from(connecting.clone()).status_label,
            "Connecting"
        );
        let active = state.active_tunnel(Utc::now()).await;
        assert!(active.is_some());

        fs::write(&registered, "go").unwrap();
        let running = wait_for_kind(&state, TunnelStatusKind::Running).await;
        assert_eq!(running.session_id, connecting.session_id);
        assert_eq!(running.public_url, connecting.public_url);

        fs::write(&dropped, "go").unwrap();
        let reconnecting = wait_for_kind(&state, TunnelStatusKind::Starting).await;
        assert_eq!(reconnecting.public_url, connecting.public_url);

        fs::write(&failing, "go").unwrap();
        let failed = wait_for_kind(&state, TunnelStatusKind::Error).await;
        assert_eq!(
            failed.message.as_deref(),
            Some("Failed to dial a quic connection error=\"timeout: no recent network activity\"")
        );
        assert!(!failed.retryable_error);

        // cloudflared is still running, so a saved config must not hide it behind a Start button.
        let configured = state
            .configure_provider(&RuntimeConfig::default(), Utc::now())
            .await;
        assert_eq!(configured.kind, TunnelStatusKind::Error);
        assert_eq!(state.active_tunnel(Utc::now()).await, active);

        fs::write(&recovered, "go").unwrap();
        let recovered = wait_for_kind(&state, TunnelStatusKind::Running).await;
        assert_eq!(recovered.session_id, connecting.session_id);
        assert!(recovered.message.is_none());

        let repeated = state.start(Utc::now()).await;
        assert_eq!(repeated.session_id, connecting.session_id);
        assert_eq!(fs::read_to_string(&start_log).unwrap().lines().count(), 1);
    }

    #[tokio::test]
    async fn web_tunnel_state_start_replaces_a_process_that_cannot_connect() {
        let temp_dir = tempfile::tempdir().unwrap();
        let start_log = temp_dir.path().join("starts.log");
        let failing = temp_dir.path().join("failing");
        let state = started_state(
            temp_dir.path(),
            &start_log,
            &[(&failing, &[DIAL_FAILED_LINE; 5])],
        )
        .await;
        fs::write(&failing, "go").unwrap();
        let failed = wait_for_kind(&state, TunnelStatusKind::Error).await;
        fs::remove_file(&failing).unwrap();

        let restarted = state.start(Utc::now()).await;

        assert_eq!(restarted.kind, TunnelStatusKind::Starting);
        assert_ne!(restarted.session_id, failed.session_id);
        assert_eq!(fs::read_to_string(&start_log).unwrap().lines().count(), 2);
    }

    /// Lines the fake cloudflared prints once the signal file exists.
    type Stage<'a> = (&'a Path, &'a [&'a str]);

    async fn started_state(dir: &Path, start_log: &Path, stages: &[Stage<'_>]) -> WebTunnelState {
        let release_signal = dir.join("release-url");
        fs::write(&release_signal, "go").unwrap();
        let fake_bin = fake_slow_cloudflared(dir, &release_signal, Some(start_log), None, stages);
        let provider = CloudflareQuickTunnelProvider::with_executable_and_timeout(
            fake_bin,
            Duration::from_secs(5),
        );
        let state =
            WebTunnelState::from_manager(TunnelLifecycleManager::new(provider, Some(8765), true))
                .unwrap();
        state.start(Utc::now()).await;
        state
    }

    async fn wait_for_kind(state: &WebTunnelState, kind: TunnelStatusKind) -> TunnelStatus {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let status = state.status(Utc::now()).await;
                if status.kind == kind {
                    return status;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_elapsed| panic!("tunnel should reach {kind:?}"))
    }

    fn fake_slow_cloudflared(
        dir: &Path,
        release_signal: &Path,
        start_log: Option<&Path>,
        pid_file: Option<&Path>,
        stages: &[Stage<'_>],
    ) -> PathBuf {
        let name = if cfg!(windows) {
            "cloudflared-slow.cmd"
        } else {
            "cloudflared-slow"
        };
        let path = dir.join(name);
        let script = if cfg!(windows) {
            let mut lines = vec!["@echo off".to_string()];
            if let Some(log) = start_log {
                lines.push(format!("echo started>> \"{}\"", log.display()));
            }
            if let Some(pid) = pid_file {
                lines.push(format!("(echo 1)> \"{}\"", pid.display()));
            }
            lines.push(":wait".to_string());
            lines.push(format!(
                "if not exist \"{}\" (ping -n 2 127.0.0.1 >NUL\r\ngoto wait)",
                release_signal.display()
            ));
            lines.push("echo https://fixture.trycloudflare.com".to_string());
            for (index, (signal, output)) in stages.iter().enumerate() {
                lines.push(format!(":stage{index}"));
                lines.push(format!(
                    "if not exist \"{}\" (ping -n 2 127.0.0.1 >NUL\r\ngoto stage{index})",
                    signal.display()
                ));
                lines.extend(output.iter().map(|line| format!("echo {line}")));
            }
            lines.push("ping -n 31 127.0.0.1 >NUL".to_string());
            lines.join("\r\n")
        } else {
            let mut parts = vec!["#!/bin/sh".to_string()];
            if let Some(log) = start_log {
                parts.push(format!("printf 'started\\n' >> {}", shell_quote(log)));
            }
            if let Some(pid) = pid_file {
                parts.push(format!("printf '%s\\n' \"$$\" > {}", shell_quote(pid)));
            }
            parts.push(format!(
                "while [ ! -f {} ]; do sleep 0.01; done",
                shell_quote(release_signal)
            ));
            parts.push("printf '%s\\n' 'https://fixture.trycloudflare.com'".to_string());
            for (signal, output) in stages {
                parts.push(format!(
                    "while [ ! -f {} ]; do sleep 0.01; done",
                    shell_quote(signal)
                ));
                parts.extend(output.iter().map(|line| format!("printf '%s\\n' '{line}'")));
            }
            parts.push("while :; do sleep 1; done".to_string());
            parts.join("\n")
        };
        write_executable_script(&path, &format!("{script}\n"));
        path
    }

    fn shell_quote(path: &Path) -> String {
        format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
    }
}
