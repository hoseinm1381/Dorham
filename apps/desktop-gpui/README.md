# Dorham for Windows 2.5 preview

This experimental Windows client runs Rust, GPUI (the gpui-pre distribution pinned by GPUI Component) and Win32. The Go backend stays unchanged. Production Windows packages still build from desktop-tauri. The GitHub tag [v2.3.1](https://github.com/hoseinm1381/Dorham/tree/v2.3.1) preserves the source before this port.

## Using the preview

Use a test account. The default executable connects to the real Dorham service. Signing in creates a device session and can retire an older session under the server's device limit. Messages are real. Use the exit icon in the profile strip to sign out. Closing the window discards the in-memory session locally. It does not revoke the server session. Drafts and pending sends are also memory-only.

Select a server or DM from the rail. The Lounge opens its text chat only. Enter sends text. Retry reuses the message ID. The header switches between Discord and Legacy. Window placement and layout preferences live in the separate DorhamGPUI-Preview directory under local app data. The member list uses the server snapshot and refreshes on server changes or manual refresh. Active conversation events use HTTP polling.

## Build and test

Use Windows x64, MSVC with Windows SDK, Rust 1.100.0, Node 24 and PowerShell 7. Run from the repository root. Build the ordinary development Go server into apps/api-go/dist first. The harness launches it with an isolated directory and loopback port 38473.

```powershell
go -C apps/api-go build -o dist/dorham.exe ./cmd/dorham
$env:CARGO_TARGET_DIR = "$PWD/artifacts/gpui-target"
$manifest = "apps/desktop-gpui/Cargo.toml"
cargo test --locked --manifest-path $manifest --no-run
# Supply the test executable path printed by cargo as the next argument
node apps/desktop-gpui/verify.mjs "<test executable path>"
cargo build --locked --manifest-path $manifest --features loopback-test
node apps/desktop-gpui/verify.mjs apps/desktop-gpui/window-test.ps1 --window
$env:DORHAM_TEST_LEGACY = "1"
node apps/desktop-gpui/verify.mjs apps/desktop-gpui/window-test.ps1 --window
# Rebuild with the normal service connection after the loopback tests
cargo build --locked --manifest-path $manifest
```

The loopback feature only contacts the fixture, fills a synthetic account, switches channels and sends one Persian message. The harness checks receipt and monitors system memory. Window captures in artifacts are for visual review. This does not test physical keyboard input or production media.

## Release blockers

- Complete Socket.IO presence, recovery and unread state. Finish account management, app settings, notifications, search, attachments, moderation, games and remaining chat actions.
- Port LiveKit media, microphone diagnostics, hotkeys, overlay, sharing and capture helpers. Verify two-way audio, reconnect and TURN routing on both network paths. Windows WebView routing hooks currently depend on browser APIs.
- Compare both layouts against production across all screens, languages, themes, scaling settings and window sizes. Current previews cover the login and basic chat surfaces. Preserve existing settings, sessions and drafts during migration.
- Verify performance under load, the install-over path, updater, rollback and supported Windows versions before distribution. Keep the existing updater feeds unchanged until those checks pass.
