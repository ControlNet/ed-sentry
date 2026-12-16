# Post-quantum Matrix TLS and the JWT crypto backend (2026-12-16)

## Matrix HTTPS prefers X25519MLKEM768

`Cargo.lock` moved rustls from 0.23.40 to 0.23.49. Nothing in `src/` changed.

- In 0.23.40 the aws-lc-rs provider puts `X25519MLKEM768` first only when the `prefer-post-quantum` feature is on. Neither reqwest nor matrix-sdk turns it on for Linux or Windows, so Matrix requests negotiated plain `X25519`.
- From 0.23.49 the provider's `DEFAULT_KX_GROUPS` starts with `X25519MLKEM768` unconditionally. The `prefer-post-quantum` feature still exists but has no effect, so do not add it.
- rustls 0.23.49 needs aws-lc-rs 1.18 or later. The lock now has aws-lc-rs 1.20.0, aws-lc-sys 0.48.0 and rustls-webpki 0.103.17.

A homeserver without `X25519MLKEM768` still works: the client also offers `SECP384R1`, `X25519` and `SECP256R1`.

## How the test proves it

`tests/tls_post_quantum.rs` starts a local TLS 1.3 server that supports both groups and lists `X25519` first. A rustls server follows the client's order, so the negotiated group shows what the client prefers. The client is built from `matrix_sdk::reqwest`, the same crate `src/matrix.rs` uses.

With rustls 0.23.40 the test fails (`left: Some(X25519)`, `right: Some(X25519MLKEM768)`). With 0.23.49 it passes.

rustls is only a dev-dependency, because the test server uses its API. Its `0.23.49` minimum also stops the lock from going back to an older version. rcgen creates the test certificate, with its aws-lc-rs backend so that it does not bring in ring.

```bash
CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0 cargo test -j 2 --test tls_post_quantum -- --test-threads=2
cargo tree -i aws-lc-rs --depth 1
cargo tree -i ring
```

Expected: 1 test passes, rustls is listed under aws-lc-rs, and `cargo tree -i ring` prints `nothing to print`.

In a fresh worktree, build the frontend first (`pnpm --dir ui install --frozen-lockfile && pnpm --dir ui build`). Without `ui/dist` the library does not compile, because the Tauri macro reads that directory.

## JWT backend

jsonwebtoken now uses its `aws_lc_rs` feature instead of `rust_crypto`. The tunnel login token is still HS256 with a random 32-byte key, and the code in `src/app/tunnel/auth.rs` is unchanged.

`rust_crypto` pulled in RSA and elliptic-curve crates that HS256 never uses. `rsa`, `p256`, `p384` and 15 helper crates (such as `ecdsa` and `elliptic-curve`) are gone from `Cargo.lock` on every target.

## What remains

- `ed25519-dalek` and `hmac` stay because matrix-sdk needs them through vodozemac.
- `ring` stays in `Cargo.lock` as an optional dependency of rustls-webpki. Linux and Windows builds do not compile it.
- Server certificates are still checked with classical signatures. This change covers only the key exchange, which protects recorded traffic from being decrypted later.

## Windows packaging with Cargo 1.100

Cargo 1.100 writes build-script output to `build/webview2-com-sys/<hash>/out`, not `build/webview2-com-sys-<hash>/out`. `scripts/package-windows-gnu.sh` searched only the old path, so it failed in a fresh checkout with `Expected WebView2 loader DLL was not produced`. A checkout with an old `target/` still passed, but packaged the outdated DLL left there. The script now searches the new path.
