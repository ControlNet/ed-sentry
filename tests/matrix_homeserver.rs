//! Matrix delivery through the real matrix-sdk client against a local fake homeserver.

use std::sync::{Arc, Mutex};

use axum::{
    body::Bytes,
    extract::State,
    http::{header::AUTHORIZATION, HeaderMap, Method, StatusCode, Uri},
    Json, Router,
};
use chrono::{DateTime, Duration, Utc};
use ed_sentry::{
    config::MatrixRuntimeConfig,
    delivery::RemoteDelivery,
    matrix::MatrixDelivery,
    notifier::{AlertLevel, Notification},
};
use serde_json::{json, Value};
use tokio::net::TcpListener;

const ACCESS_TOKEN: &str = "fixture-access";
const BOT: &str = "@bot:matrix.invalid";
const COMMANDER: &str = "@commander:matrix.invalid";
const ROOM_ID: &str = "!room:matrix.invalid";
const ROOM_ALIAS: &str = "#alerts:matrix.invalid";

#[derive(Clone, Default)]
struct Homeserver {
    /// Content of every event sent to the room; event N has the ID `$event-N`.
    sent: Arc<Mutex<Vec<Value>>>,
    /// Requests this server has no answer for, or that lack the access token.
    unexpected: Arc<Mutex<Vec<String>>>,
}

impl Homeserver {
    async fn start(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = Router::new().fallback(respond).with_state(self.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}")
    }

    fn sent(&self) -> Vec<Value> {
        self.sent.lock().unwrap().clone()
    }

    fn assert_no_unexpected_requests(&self) {
        let unexpected = self.unexpected.lock().unwrap();
        assert!(unexpected.is_empty(), "{unexpected:?}");
    }
}

async fn respond(
    State(server): State<Homeserver>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> (StatusCode, Json<Value>) {
    let path = uri
        .path()
        .replace("%21", "!")
        .replace("%23", "#")
        .replace("%24", "$")
        .replace("%3A", ":");
    let path = path.strip_prefix("/_matrix/client").unwrap_or(&path);
    let room_path = path
        .strip_prefix("/v3/rooms/")
        .and_then(|path| path.strip_prefix(ROOM_ID));
    let authorized = headers
        .get(AUTHORIZATION)
        .is_some_and(|value| value == format!("Bearer {ACCESS_TOKEN}").as_str());

    let response = match (method.as_str(), path, room_path) {
        // These endpoints do not require authentication.
        ("GET", "/versions", _) => json!({ "versions": ["v1.11"] }),
        ("GET", "/v3/directory/room/#alerts:matrix.invalid", _) => {
            json!({ "room_id": ROOM_ID, "servers": ["matrix.invalid"] })
        }
        ("GET", "/v3/directory/room/#missing:matrix.invalid", _) => {
            return matrix_error(StatusCode::NOT_FOUND, "M_NOT_FOUND");
        }
        _ if !authorized => {
            let request = format!("unauthorized {method} {path}");
            server.unexpected.lock().unwrap().push(request);
            return matrix_error(StatusCode::UNAUTHORIZED, "M_UNKNOWN_TOKEN");
        }
        ("GET", "/v3/account/whoami", _) => json!({ "user_id": BOT, "device_id": "FIXTURE" }),
        ("GET", "/v3/sync", _) => json!({
            "next_batch": "batch-1",
            "rooms": { "join": { ROOM_ID: {
                "state": { "events": [member(BOT, "Sentry")] },
                "timeline": { "events": [], "limited": false, "prev_batch": "batch-0" },
            } } },
        }),
        ("GET", _, Some("/members")) => {
            json!({ "chunk": [member(BOT, "Sentry"), member(COMMANDER, "Commander")] })
        }
        // The room is not encrypted.
        ("GET", _, Some("/state/m.room.encryption/" | "/state/m.room.encryption")) => {
            return matrix_error(StatusCode::NOT_FOUND, "M_NOT_FOUND");
        }
        ("PUT", _, Some(path)) if path.starts_with("/send/m.room.message/") => {
            let mut sent = server.sent.lock().unwrap();
            sent.push(serde_json::from_slice(&body).unwrap());
            json!({ "event_id": format!("$event-{}", sent.len()) })
        }
        ("GET", _, Some("/event/$event-1")) => json!({
            "type": "m.room.message",
            "event_id": "$event-1",
            "room_id": ROOM_ID,
            "sender": BOT,
            "origin_server_ts": 1,
            "content": server.sent()[0],
        }),
        _ => {
            let request = format!("{method} {path}");
            server.unexpected.lock().unwrap().push(request);
            return matrix_error(StatusCode::NOT_FOUND, "M_UNRECOGNIZED");
        }
    };
    (StatusCode::OK, Json(response))
}

fn matrix_error(status: StatusCode, code: &str) -> (StatusCode, Json<Value>) {
    (
        status,
        Json(json!({ "errcode": code, "error": "fixture error" })),
    )
}

fn member(user_id: &str, display_name: &str) -> Value {
    json!({
        "type": "m.room.member",
        "state_key": user_id,
        "sender": user_id,
        "event_id": format!("$member-{display_name}"),
        "room_id": ROOM_ID,
        "origin_server_ts": 1,
        "content": { "membership": "join", "displayname": display_name },
    })
}

fn config(homeserver: String, room: &str) -> MatrixRuntimeConfig {
    MatrixRuntimeConfig {
        homeserver,
        room_id: room.to_owned(),
        access_token: ACCESS_TOKEN.to_owned(),
        mention_user_id: Some(COMMANDER.to_owned()),
        status_update_interval_seconds: 60,
    }
}

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(2_000_000_000, 0).unwrap()
}

#[tokio::test]
async fn matrix_alert_resolves_alias_and_mentions_member_display_name() {
    let server = Homeserver::default();
    let homeserver = server.start().await;
    let mut delivery = MatrixDelivery::connect(config(homeserver, ROOM_ALIAS))
        .await
        .unwrap();

    let alert = Notification::new(
        "matrix_fixture",
        2,
        AlertLevel::Warn,
        None,
        "terminal text",
        "Ship hull critical",
        now(),
    );
    delivery.send(&alert).await.unwrap();

    assert_eq!(
        server.sent(),
        [json!({
            "msgtype": "m.text",
            "body": "Commander Ship hull critical",
            "format": "org.matrix.custom.html",
            "formatted_body": "<a href=\"https://matrix.to/#/@commander:matrix.invalid\">Commander</a> Ship hull critical",
            "m.mentions": { "user_ids": [COMMANDER] },
        })]
    );
    server.assert_no_unexpected_requests();
}

#[tokio::test]
async fn matrix_status_updates_edit_the_first_status_event() {
    let server = Homeserver::default();
    let homeserver = server.start().await;
    let mut delivery = MatrixDelivery::connect(config(homeserver, ROOM_ID))
        .await
        .unwrap();

    for (kills, seconds) in [(1, 0), (2, 60), (3, 120)] {
        delivery
            .publish_status(
                &format!("Kills {kills}"),
                now() + Duration::seconds(seconds),
                false,
            )
            .await
            .unwrap();
    }

    let edit = |text: &str| {
        json!({
            "msgtype": "m.text",
            "body": format!("* {text}"),
            "m.new_content": { "msgtype": "m.text", "body": text },
            "m.relates_to": { "rel_type": "m.replace", "event_id": "$event-1" },
        })
    };
    assert_eq!(
        server.sent(),
        [
            json!({ "msgtype": "m.text", "body": "Kills 1" }),
            edit("Kills 2"),
            edit("Kills 3"),
        ]
    );
    server.assert_no_unexpected_requests();
}

#[tokio::test]
async fn matrix_connect_reports_unknown_alias_and_room() {
    let server = Homeserver::default();
    let homeserver = server.start().await;

    for (room, expected) in [
        (
            "#missing:matrix.invalid",
            "failed to resolve Matrix room alias #missing:matrix.invalid",
        ),
        (
            "!other:matrix.invalid",
            "configured Matrix room !other:matrix.invalid was not found after sync",
        ),
    ] {
        let error = MatrixDelivery::connect(config(homeserver.clone(), room))
            .await
            .err()
            .unwrap();
        assert_eq!(error.to_string(), expected);
    }
    server.assert_no_unexpected_requests();
}
