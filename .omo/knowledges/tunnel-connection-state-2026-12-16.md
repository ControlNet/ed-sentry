# Tunnel connection state from the cloudflared log

## What changed

- Windows packages bundle cloudflared 2026.12.0. In 2026.6.1 a Quick Tunnel used QUIC only, so a network that blocks UDP 7844 never connected. The new version falls back to HTTP/2.
- The tunnel is `running` only while cloudflared is registered with the Cloudflare edge. Before this change it was `running` as soon as the URL was printed, which happens before cloudflared connects.

The log parsing and timing live in `src/app/tunnel/provider/cloudflare/edge.rs`. The stdout and stderr readers pass it every line, and `CloudflareQuickTunnelProvider::refresh` copies the result into the tunnel status.

## cloudflared lines used

Lines look like `<timestamp> <level> <message> <fields>`. Only the start of the message is matched. The level is ignored because cloudflared picks `WRN` or `ERR` for the same failure depending on timing.

| Meaning | Message starts with |
| --- | --- |
| Connected | `Registered tunnel connection` |
| Not connected | `Retrying connection in up to`, `Connection terminated`, `Unregistered tunnel connection`, `Account region changed` |
| Failed, text is shown to the user | `Failed to dial a quic connection`, `Unable to establish connection`, `Register tunnel error from server side`, `Serve tunnel error` |

The shown text stops before ` connIndex=` and goes through `line_safe`. `precheck` lines are ignored: they can report a failed region while the tunnel itself is connected.

## Status mapping

| cloudflared | Status | Card |
| --- | --- | --- |
| No URL yet | `starting` | Starting |
| URL printed, or connection dropped | `starting` with `public_url`, label `Connecting` | Connecting, URL as plain text |
| Registered | `running` | Online, link and QR code |
| 5 failures in a row, or 30 seconds without a connection | `error` with the last cloudflared error | Error and the message |
| Still failing after 240 seconds | `error`, `retryable_error = true` | Retry |
| Process exited | `error`, `retryable_error = true` (unchanged) | Retry |

- An error does not stop cloudflared. It keeps retrying, and the status returns to `running` when it registers.
- Retry appears late on purpose. With UDP 7844 blocked, cloudflared made nine QUIC attempts and registered over HTTP/2 after 87 seconds in our test, where each attempt failed at once. If packets are dropped silently each attempt takes 5 more seconds, and the backoff can add up to 190 seconds. A restart before that begins the nine attempts again.
- Host checks and login tokens depend on the live process and its session, not on the connection state, so a short drop does not log anyone out.

## Reproducing the cases

In a container with `NET_ADMIN`, run cloudflared and block the edge port with `iptables -A OUTPUT -p udp --dport 7844 -j DROP` (add the same rule for TCP to block HTTP/2 too). Flush the rules to let it reconnect. Cloudflare rate-limits Quick Tunnel creation: three starts within a second returned HTTP 429 for one of them.
