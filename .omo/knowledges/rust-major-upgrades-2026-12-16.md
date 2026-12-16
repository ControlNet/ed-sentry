# Rust major upgrades: what changed for ED Sentry (2026-12-16)

notify 8 to 9, windows-sys 0.61 to 0.101, getrandom 0.3 to 0.4, toml 0.8 to 1, toml_edit 0.22 to 0.25, crossterm 0.27 to 0.29, tower-http 0.6 to 0.7. The only source change is in `src/config/read.rs`.

## Config files (toml 1, toml_edit 0.25)

- `str.parse::<toml::Value>()` now parses one value, not a document. Use `toml::Table` to parse a config file.
- Config files that loaded before give the same settings, and saving from the WebUI writes the same bytes. `realistic_user_config_loads_every_section` and `webui_config_write_changes_only_the_edited_lines` cover this.
- Parse errors have new wording. For example, `duplicate key` no longer names the key or its table.
- TOML 1.1 syntax is accepted: multi-line inline tables, and the `\e` and `\xHH` string escapes. `folder = "D:\elite"` used to be a syntax error. It now loads with an escape character in the path, so the journal folder is not found. Loading such a config warns that `journal.folder` contains a control character. Windows paths need single quotes or doubled backslashes.

## WebUI responses (tower-http 0.7)

- Static files have an `ETag` made from size and modification time. A matching `If-None-Match` gets `304`.
- A file path with a trailing slash, such as `/assets/app.js/`, returns `404`. It used to return the file.
- `Vary` is `origin`. It used to list the two `access-control-request-*` headers as well.
- `416` responses have no `Content-Type`.

matrix-sdk still brings in tower-http 0.6 through reqwest, so the lockfile has both versions.

## File watcher (notify 9)

- On Windows, notify 9 sends a rescan event without paths when its buffer overflows. `WatchedFileSet::normalize_event` only looks at paths, so it ignores the event. The journal is also polled, but `Status.json` and `Cargo.json` wait for their next change.
- A missing journal folder on Windows is reported as `PathNotFound` in the polling fallback warning. It used to be `Generic`.
