use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, TimeDelta, Utc};

use crate::text::line_safe;

const CONNECT_TIMEOUT: TimeDelta = TimeDelta::seconds(30);
const REPEATED_FAILURES: u32 = 5;
/// When UDP 7844 is blocked, cloudflared makes nine QUIC attempts (up to 5s each, plus up to 190s
/// of backoff) before it falls back to HTTP/2. Restarting it earlier starts that count again.
const RETRY_AFTER: TimeDelta = TimeDelta::seconds(240);

const REGISTERED: &str = "Registered tunnel connection";
const LOST: [&str; 4] = [
    "Retrying connection in up to",
    "Connection terminated",
    "Unregistered tunnel connection",
    "Account region changed",
];
const FAILED: [&str; 4] = [
    "Failed to dial a quic connection",
    "Unable to establish connection",
    "Register tunnel error from server side",
    "Serve tunnel error",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum EdgeStatus {
    Connecting,
    Connected,
    Failing { message: String, retryable: bool },
}

#[derive(Debug, PartialEq, Eq)]
enum EdgeEvent {
    Registered,
    Lost,
    Failed(String),
}

/// Connection between cloudflared and the Cloudflare edge, as reported by cloudflared's log.
#[derive(Debug)]
pub(super) struct EdgeConnection {
    connected: bool,
    disconnected_at: DateTime<Utc>,
    failures: u32,
    last_error: Option<String>,
}

impl EdgeConnection {
    fn new(started_at: DateTime<Utc>) -> Self {
        Self {
            connected: false,
            disconnected_at: started_at,
            failures: 0,
            last_error: None,
        }
    }

    fn observe_line(&mut self, line: &str, now: DateTime<Utc>) {
        let Some(event) = edge_event(line) else {
            return;
        };
        if event == EdgeEvent::Registered {
            self.connected = true;
            self.failures = 0;
            self.last_error = None;
            return;
        }
        if self.connected {
            self.connected = false;
            self.disconnected_at = now;
        }
        if let EdgeEvent::Failed(message) = event {
            self.failures += 1;
            self.last_error = Some(message);
        }
    }

    fn status(&self, now: DateTime<Utc>) -> EdgeStatus {
        if self.connected {
            return EdgeStatus::Connected;
        }
        let disconnected_for = now - self.disconnected_at;
        if self.failures < REPEATED_FAILURES && disconnected_for < CONNECT_TIMEOUT {
            return EdgeStatus::Connecting;
        }
        EdgeStatus::Failing {
            message: self.last_error.clone().unwrap_or_else(|| {
                "cloudflared did not connect to the Cloudflare edge before timeout".to_string()
            }),
            retryable: disconnected_for >= RETRY_AFTER,
        }
    }
}

/// Written by the cloudflared output readers, read when the tunnel status is refreshed.
#[derive(Clone)]
pub(super) struct SharedEdgeConnection(Arc<Mutex<EdgeConnection>>);

impl SharedEdgeConnection {
    pub(super) fn new(started_at: DateTime<Utc>) -> Self {
        Self(Arc::new(Mutex::new(EdgeConnection::new(started_at))))
    }

    pub(super) fn observe_line(&self, line: &str, now: DateTime<Utc>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .observe_line(line, now);
    }

    pub(super) fn status(&self, now: DateTime<Utc>) -> EdgeStatus {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .status(now)
    }
}

/// Classifies a `<timestamp> <level> <message> <fields>` log line. The level is ignored because
/// cloudflared logs the same connection failure as `WRN` or `ERR` depending on timing.
fn edge_event(line: &str) -> Option<EdgeEvent> {
    let message = line.splitn(3, ' ').nth(2)?;
    let starts_with = |prefix: &&str| message.starts_with(*prefix);
    if message.starts_with(REGISTERED) {
        Some(EdgeEvent::Registered)
    } else if LOST.iter().any(starts_with) {
        Some(EdgeEvent::Lost)
    } else if FAILED.iter().any(starts_with) {
        let reason = message
            .split_once(" connIndex=")
            .map_or(message, |(reason, _fields)| reason);
        Some(EdgeEvent::Failed(line_safe(reason)))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    // Lines recorded from cloudflared 2026.12.0.
    const REGISTERED_LINE: &str = "2026-12-16T00:51:19Z INF Registered tunnel connection connIndex=0 connection=a5111a7f-3165-4f72-ae38-7980b8e868b8 event=0 ip=198.41.200.113 location=syd01 protocol=quic";
    const DIAL_FAILED_LINE: &str = "2026-12-16T00:52:40Z ERR Failed to dial a quic connection error=\"failed to dial to edge with quic: timeout: no recent network activity\" connIndex=0 event=0 ip=192.0.2.1";
    const SERVE_FAILED_LINE: &str = "2026-12-16T00:52:10Z ERR Serve tunnel error error=\"accept stream listener error: failed to accept QUIC stream: timeout: no recent network activity\" connIndex=0 event=0 ip=198.41.200.113";
    const RETRYING_LINE: &str = "2026-12-16T00:52:10Z INF Retrying connection in up to 2s connIndex=0 event=0 ip=198.41.200.113";
    const DIAL_FAILED: &str = "Failed to dial a quic connection error=\"failed to dial to edge with quic: timeout: no recent network activity\"";

    fn at(seconds: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 16, 0, 0, 0).unwrap() + TimeDelta::seconds(seconds)
    }

    fn failing(message: &str, retryable: bool) -> EdgeStatus {
        EdgeStatus::Failing {
            message: message.to_string(),
            retryable,
        }
    }

    #[test]
    fn edge_event_classifies_recorded_cloudflared_lines() {
        assert_eq!(edge_event(REGISTERED_LINE), Some(EdgeEvent::Registered));
        assert_eq!(edge_event(RETRYING_LINE), Some(EdgeEvent::Lost));
        assert_eq!(
            edge_event("2026-12-16T00:57:13Z INF Unregistered tunnel connection connIndex=0 event=0 ip=198.41.200.113"),
            Some(EdgeEvent::Lost)
        );
        assert_eq!(
            edge_event("2026-12-16T00:57:13Z ERR Connection terminated connIndex=0"),
            Some(EdgeEvent::Lost)
        );
        assert_eq!(
            edge_event(DIAL_FAILED_LINE),
            Some(EdgeEvent::Failed(DIAL_FAILED.to_string()))
        );
        assert_eq!(
            edge_event(&DIAL_FAILED_LINE.replace(" ERR ", " WRN ")),
            Some(EdgeEvent::Failed(DIAL_FAILED.to_string()))
        );
    }

    #[test]
    fn edge_event_ignores_lines_that_do_not_report_the_edge_connection() {
        for line in [
            "",
            "https://fixture.trycloudflare.com",
            "2026-12-16T00:51:18Z INF |  https://fixture.trycloudflare.com  |",
            "2026-12-16T00:51:18Z INF Initial protocol quic",
            "2026-12-16T00:52:05Z INF precheck component=\"UDP Connectivity\" details=\"QUIC connection failed\" status=fail",
            "2026-12-16T00:52:05Z ERR Request failed error=\"Registered tunnel connection\" connIndex=0",
        ] {
            assert_eq!(edge_event(line), None, "{line}");
        }
    }

    #[test]
    fn edge_event_sanitises_control_characters_in_errors() {
        assert_eq!(
            edge_event("2026-12-16T00:52:10Z ERR Serve tunnel error error=\"a\u{1b}[31mb\""),
            Some(EdgeEvent::Failed(
                "Serve tunnel error error=\"a [31mb\"".to_string()
            ))
        );
    }

    #[test]
    fn edge_connection_is_connecting_until_registered() {
        let mut edge = EdgeConnection::new(at(0));
        assert_eq!(edge.status(at(5)), EdgeStatus::Connecting);

        edge.observe_line(DIAL_FAILED_LINE, at(5));
        assert_eq!(edge.status(at(6)), EdgeStatus::Connecting);

        edge.observe_line(REGISTERED_LINE, at(7));
        assert_eq!(edge.status(at(8)), EdgeStatus::Connected);
        assert_eq!(edge.status(at(10_000)), EdgeStatus::Connected);
    }

    #[test]
    fn edge_connection_fails_after_timeout_with_the_last_error() {
        let mut edge = EdgeConnection::new(at(0));
        assert_eq!(edge.status(at(29)), EdgeStatus::Connecting);
        assert_eq!(
            edge.status(at(30)),
            failing(
                "cloudflared did not connect to the Cloudflare edge before timeout",
                false
            )
        );

        edge.observe_line(DIAL_FAILED_LINE, at(31));
        assert_eq!(edge.status(at(32)), failing(DIAL_FAILED, false));
    }

    #[test]
    fn edge_connection_fails_early_on_repeated_errors() {
        let mut edge = EdgeConnection::new(at(0));
        for second in 1..REPEATED_FAILURES {
            edge.observe_line(DIAL_FAILED_LINE, at(second.into()));
            edge.observe_line(RETRYING_LINE, at(second.into()));
        }
        assert_eq!(edge.status(at(5)), EdgeStatus::Connecting);

        edge.observe_line(DIAL_FAILED_LINE, at(5));
        assert_eq!(edge.status(at(5)), failing(DIAL_FAILED, false));
    }

    #[test]
    fn edge_connection_becomes_retryable_after_the_http2_fallback_window() {
        let mut edge = EdgeConnection::new(at(0));
        edge.observe_line(DIAL_FAILED_LINE, at(5));
        assert_eq!(edge.status(at(239)), failing(DIAL_FAILED, false));
        assert_eq!(edge.status(at(240)), failing(DIAL_FAILED, true));
    }

    #[test]
    fn edge_connection_drop_reconnects_and_restarts_the_timeout() {
        let mut edge = EdgeConnection::new(at(0));
        edge.observe_line(REGISTERED_LINE, at(1));

        edge.observe_line(SERVE_FAILED_LINE, at(1_000));
        edge.observe_line(RETRYING_LINE, at(1_000));
        assert_eq!(edge.status(at(1_029)), EdgeStatus::Connecting);
        assert!(matches!(edge.status(at(1_030)), EdgeStatus::Failing { .. }));

        edge.observe_line(REGISTERED_LINE, at(1_031));
        assert_eq!(edge.status(at(1_032)), EdgeStatus::Connected);
    }
}
