use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use chrono::Utc;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::text::line_safe;

use super::edge::SharedEdgeConnection;
use super::parser::cloudflare_trycloudflare_url;

const CHILD_EXIT_POLL: Duration = Duration::from_millis(25);
const CHILD_STOP_TIMEOUT: Duration = Duration::from_secs(1);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub(super) struct SpawnedCloudflared {
    pub(super) child: Child,
    pub(super) readers: Vec<JoinHandle<()>>,
    pub(super) public_url: String,
    pub(super) edge: SharedEdgeConnection,
}

pub(super) async fn spawn_cloudflared(
    executable: &Path,
    local_url: &str,
    url_timeout: Duration,
) -> Result<SpawnedCloudflared, String> {
    let mut command = Command::new(executable);
    command
        .args(["tunnel", "--url", local_url, "--metrics", "127.0.0.1:0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    configure_cloudflared_command(&mut command);
    let mut child = command.spawn().map_err(|error| {
        format!(
            "cloudflared failed to start: {}",
            line_safe(&error.to_string())
        )
    })?;
    let (sender, mut receiver) = mpsc::channel(4);
    let edge = SharedEdgeConnection::new(Utc::now());
    let mut readers = ReadersGuard(spawn_output_readers(&mut child, sender, &edge));
    match tokio::time::timeout(url_timeout, wait_for_tunnel_url(&mut child, &mut receiver)).await {
        Ok(Ok(public_url)) => Ok(SpawnedCloudflared {
            child,
            readers: readers.take(),
            public_url,
            edge,
        }),
        Ok(Err(message)) => {
            terminate_child(child).await;
            readers.abort();
            Err(message)
        }
        Err(_elapsed) => match child.try_wait() {
            Ok(Some(exit_status)) => {
                readers.abort();
                Err(format!(
                    "cloudflared exited before URL was reported: {exit_status}"
                ))
            }
            Ok(None) => {
                terminate_child(child).await;
                readers.abort();
                Err("cloudflared did not report a tunnel URL before timeout".to_string())
            }
            Err(error) => {
                terminate_child(child).await;
                readers.abort();
                Err(format!(
                    "cloudflared status check failed: {}",
                    line_safe(&error.to_string())
                ))
            }
        },
    }
}

struct ReadersGuard(Vec<JoinHandle<()>>);

impl ReadersGuard {
    fn take(&mut self) -> Vec<JoinHandle<()>> {
        std::mem::take(&mut self.0)
    }

    fn abort(&mut self) {
        abort_tasks(self.take());
    }
}

impl Drop for ReadersGuard {
    fn drop(&mut self) {
        self.abort();
    }
}

pub(super) async fn terminate_child(mut child: Child) {
    let _ = child.start_kill();
    let _ = tokio::time::timeout(CHILD_STOP_TIMEOUT, child.wait()).await;
}

#[cfg(windows)]
fn configure_cloudflared_command(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn configure_cloudflared_command(_command: &mut Command) {}

pub(super) fn abort_tasks(tasks: Vec<JoinHandle<()>>) {
    for task in tasks {
        task.abort();
    }
}

fn spawn_output_readers(
    child: &mut Child,
    sender: mpsc::Sender<String>,
    edge: &SharedEdgeConnection,
) -> Vec<JoinHandle<()>> {
    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        readers.push(spawn_output_reader(stdout, sender.clone(), edge.clone()));
    }
    if let Some(stderr) = child.stderr.take() {
        readers.push(spawn_output_reader(stderr, sender, edge.clone()));
    }
    readers
}

fn spawn_output_reader<R>(
    reader: R,
    sender: mpsc::Sender<String>,
    edge: SharedEdgeConnection,
) -> JoinHandle<()>
where
    R: AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut reported_url = false;
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            edge.observe_line(&line, Utc::now());
            if !reported_url {
                if let Some(public_url) = cloudflare_trycloudflare_url(&line) {
                    let _ = sender.send(public_url).await;
                    reported_url = true;
                }
            }
        }
    })
}

async fn wait_for_tunnel_url(
    child: &mut Child,
    receiver: &mut mpsc::Receiver<String>,
) -> Result<String, String> {
    match receiver.recv().await {
        Some(public_url) => Ok(public_url),
        None => Err(child_exit_message(child).await),
    }
}

async fn child_exit_message(child: &mut Child) -> String {
    match tokio::time::timeout(CHILD_EXIT_POLL, child.wait()).await {
        Ok(Ok(exit_status)) => format!("cloudflared exited before URL was reported: {exit_status}"),
        Ok(Err(error)) => format!(
            "cloudflared status check failed: {}",
            line_safe(&error.to_string())
        ),
        Err(_elapsed) => "cloudflared output closed before URL was reported".to_string(),
    }
}
