use ed_sentry::config::WebConfig;
use ed_sentry::web::{resolve_assets_for_executable, start};

use crate::support::{env_lock, get_root, request, write_dist};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn webui_serves_env_dist_root() {
    let _env = env_lock().await;
    let dist = tempfile::tempdir().unwrap();
    write_dist(dist.path(), "integration env dist");
    std::env::set_var("ED_SENTRY_WEBUI_DIST", dist.path());
    let config = WebConfig {
        enabled: true,
        port: 0,
        ..WebConfig::default()
    };

    let server = start(&config).await;
    let response = get_root(server.bound_port().unwrap());

    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(response.contains("integration env dist"), "{response}");
    std::env::remove_var("ED_SENTRY_WEBUI_DIST");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn webui_resolves_packaged_sibling_webui() {
    let _env = env_lock().await;
    std::env::remove_var("ED_SENTRY_WEBUI_DIST");
    let package = tempfile::tempdir().unwrap();
    let exe = package.path().join("ed-sentry");
    let webui = package.path().join("webui");
    std::fs::write(&exe, "").unwrap();
    write_dist(&webui, "integration packaged dist");

    let resolved = resolve_assets_for_executable(&exe).unwrap();

    assert_eq!(resolved, webui);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn webui_serves_assets_and_rejects_unknown_paths() {
    let _env = env_lock().await;
    let dist = tempfile::tempdir().unwrap();
    write_dist(dist.path(), "asset dist");
    std::fs::create_dir(dist.path().join("assets")).unwrap();
    std::fs::write(dist.path().join("assets/app.js"), "console.log('asset');").unwrap();
    std::env::set_var("ED_SENTRY_WEBUI_DIST", dist.path());
    let config = WebConfig {
        enabled: true,
        port: 0,
        ..WebConfig::default()
    };

    let server = start(&config).await;
    let port = server.bound_port().unwrap();
    std::env::remove_var("ED_SENTRY_WEBUI_DIST");
    let get = |path: &str, headers: &str| {
        request(
            port,
            &format!(
                "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{headers}Connection: close\r\n\r\n"
            ),
        )
    };

    let asset = get("/assets/app.js", "");
    assert!(asset.starts_with("HTTP/1.1 200 OK"), "{asset}");
    assert!(asset.contains("content-type: text/javascript"), "{asset}");
    assert!(asset.ends_with("console.log('asset');"), "{asset}");

    let last_modified = asset
        .lines()
        .find_map(|line| line.strip_prefix("last-modified: "))
        .expect("asset should have a last-modified header");
    let unchanged = get(
        "/assets/app.js",
        &format!("If-Modified-Since: {last_modified}\r\n"),
    );
    assert!(unchanged.starts_with("HTTP/1.1 304"), "{unchanged}");

    for missing in ["/assets/missing.js", "/no-such-page", "/../config.toml"] {
        let response = get(missing, "");
        assert!(
            response.starts_with("HTTP/1.1 404"),
            "{missing}: {response}"
        );
    }
}
