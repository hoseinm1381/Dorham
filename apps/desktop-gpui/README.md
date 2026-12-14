# Dorham for Windows 2.6

The Windows app uses Rust, GPUI and Win32 with LiveKit for calls. Open **Settings → Updates** for the current signed update offer. Exit Dorham from the system tray before manually installing.

In 2.6.2, **X** hides the window by default. Calls and screen sharing continue. Click the tray icon to reopen Dorham. Right-click it and select **Quit Dorham** (or **Quit and disconnect** during a call) to exit. If Windows cannot provide a tray icon, closing the window exits the app.

In **Settings → Startup & tray**, select **Never** to exit on close, or **During calls** to stay open only when calling. Choose **Save changes**. The update preserves a previous **Never** choice. Earlier versions stored the same value for their default and an explicit **During calls** choice, so both become **Always** on upgrade.

Starting with 2.5.3, the installer contains only the current release. Keep a separate copy of the previous installer for offline recovery. See the [2.6 comparison and verification guide](PARITY-2.6.md) for changes since the [Tauri client](https://github.com/hoseinm1381/Dorham/tree/v2.3.1). For the Go service, web client and self-hosted media see the [hosting guide](../../docs/SELF-HOSTING.md).

## What changed in 2.6.0

- In **Settings → Voice & audio → Extra volume**, enable microphone boost for up to +45 dB, or enable playback up to 400% for speakers, individual voices and streams. Both switches start off and keep the current levels when enabled. Raise levels gradually. Playback levels multiply, and high gain can distort the sound. Click the readout to reset a slider to 100%.
- Use **Record 5 seconds** to compare filters with the same private sample. The test pauses call audio. The recording stays in memory until you discard it or leave the page. **Strong** noise removal uses [nnnoiseless](nnnoiseless-LICENSE.txt).
- You can start and continue screen sharing with your microphone muted or your headphones deafened. Locking Windows or putting the PC to sleep ends the share. Select a quality preset or set resolution and frame rate individually. The bandwidth cap applies when you start a share. Changing the cap during a share requires restarting it.
- Open the server menu and select **Server folders** to organize the rail. In Direct messages, **Friends** (**People** in the legacy layout) lists contacts and active voice rooms. Ctrl+K also finds people, servers and settings.
- Drop one large picture into a chat to choose between the original and a smaller copy when compression helps. Select **Play video** to watch a supported MP4 or WebM in the chat. If Windows lacks the codec, save the file and use a local player.
- **Storage & Downloads** offers a media preview budget and separate options for clearing previews or cached conversations. Saved files, drafts, queued messages and credentials stay intact.

## Using the installed app and portable previews

Keep the extracted folder together and run `Dorham-2.5-Preview.exe`. Read [START-HERE](PREVIEW.md) before signing in. The portable client reaches the real Dorham server by default and has a separate profile under `%LOCALAPPDATA%\DorhamGPUI-Preview`. To use another deployment, select **Change server** on the sign-in screen and enter its HTTPS origin.

- Choose a voice channel to join. Its chat bubble opens the conversation without joining. Use the microphone and headphones in the lower left. The connection indicator opens route, latency and audio diagnostics.
- New application shares default to **Application** sound on supported Windows systems. Whole-screen shares start silent. **System audio** must be selected explicitly. Use **480p · 15** for lower bandwidth or switch between 480p, 720p and 1080p during a share.
- Voice alerts play an ascending tone when someone joins your channel and a descending tone when someone leaves. Adjust the volume or switch voice alerts off under **Notifications**.
- The right member list shows each online user's round trip to the chat server. Green is under 150 ms, amber is 150 through 299 ms and red starts at 300 ms. A dash means no sample is available. Offline users have no ping. The **Direct** and **Backup** labels describe the current connection. Open connection details for voice packet loss.
- Leave voice and finish transfers before using **Settings → Updates** (through 2.5.2, **Settings → Windows & overlay → Updates**). On 2.5.0 or 2.5.1, check for updates, download the release, then select **Install and restart**. From 2.5.2 onward, the top bar shows progress and offers **Install now** once verified. Automatic installs count down for 30 seconds when idle. **Later** delays the countdown for an hour in the current session. Turn off automatic installation in Updates to keep downloading without restarting.
- **Notifications → Show sender and message preview** controls whether Windows alerts include message text.
- The gear opens account, appearance, voice, privacy, notifications, storage and Windows controls. Choose between the modern and legacy layouts.
- In 2.5.3, right-click your microphone, headphones or avatar to change input gain and speaker volume. Right-click a voice participant or use the **…** button on their tile to change how loudly you hear them. Drag the slider, use **−** and **+**, or click the percentage to reset to 100%. The speaker icon silences only that source for you. A stream you are watching has a separate volume control.
- Select the name at the top of a member menu to open their profile. **Manage member** holds server-wide actions for authorized members. Right-click a message for actions, use ↑ or ↓ and Enter to choose one, or press Escape to cancel.
- Press Ctrl+K to find a conversation, Ctrl+I for unread messages, Ctrl+F to search and Ctrl+U to attach files. Drop files onto chat or paste a screenshot. In a call, choose **Share screen** to select a source and quality.
- The preview leaves the existing installer and update channel alone. Account actions, messages and permission changes still go to the server you selected.

## Sessions and migration

Windows DPAPI protects saved device credentials, pending refresh proofs, conversation snapshots, drafts and the send queue. The client never saves the account password. After one successful sign-in with a saved snapshot, open Dorham offline to read cached conversations, edit drafts and queue text. A lost connection, failed readiness probe or interrupted renewal retains the credential. The server still enforces account revocation and expiry. Explicit device sign-out removes the saved sign-in.

The separate `installed` feature supports the previous client's protected settings format, including an interrupted rotation. It preserves unrelated settings. The previous window placement and overlay are imported on first use. A local download folder can carry over. Tauri preferences and drafts stored only inside WebView2 have no general import path yet. The migration starts with the mic muted. Global voice shortcuts work in other apps and games by default. Change them under **Settings → Shortcuts**.

The official server gets up to 11 seconds per route. A slow start shows a collapsible indicator after 2.5 seconds. Custom deployments connect directly. Trying a different route is blocked during calls, edits and transfers. A failed HTTP request alone should not tear down a working voice connection.

## Build from the repository root

Use Windows x64, PowerShell 7, Rust with the x64 MSVC target (tested with 1.100.0), Visual Studio C++ Build Tools, Windows SDK with C++/WinRT and the resource compiler, Node 24, and Go matching [go.mod](../api-go/go.mod) for local tests. Install the repository's Node dependencies as described in the hosting guide. Keep Cargo, Go, Node, tar and the SDK tools available to the build shell. Allow space for both Cargo dependencies and the native media archive.

```powershell
# Only on a prerelease Cargo version. The destination must be a new folder.
./apps/desktop-gpui/windows-build.ps1 -Mode Preview -Optimized -Folder v2.5-preview-4
# Check the hashes and launch a fresh blank profile at several sizes.
./apps/desktop-gpui/window-test.ps1 -PreviewFolder v2.5-preview-4
```

For a stable release, prepare the dependencies and native helpers using `./apps/desktop-gpui/windows-build.ps1 -Mode Fixture`. Follow the [packaging guide](installer/README.md) with the installed Cargo feature and the release public key. Portable builds require a prerelease version.

The build script checks the WebRTC archive digest and prepares a local copy of the exact webrtc-sys crate. The C++ adapter change permits loopback for the approved backup route or a local test. Normal direct connections keep the upstream network selection. Native helpers are compiled through the helpers-only mode of the Windows build script. Reuse helpers only when they were built from the same source. `-Offline` needs the archives in `artifacts/v250` and cached Rust dependencies. Prepare the native crate before invoking Cargo directly.

## Isolated verification

Close any prior fixture. Run one command at a time from the repository root. The test scripts use temporary profiles, local Go/LiveKit and an isolated TURN server on loopback ports 38473 through 38477. The verification harness stops at 15.5 GiB total system RAM. DPAPI and window tests require an interactive Windows user session. Keep the computer unlocked and avoid interacting with the test windows.

```powershell
./apps/desktop-gpui/windows-build.ps1 -Mode Fixture
./apps/desktop-gpui/windows-build.ps1 -Mode Tests
node --test apps/desktop-gpui/installer/contract.test.mjs
$verify = 'apps/desktop-gpui/verify.mjs'
$window = 'apps/desktop-gpui/window-test.ps1'
node $verify $window --window --chat
node $verify $window --window --roster
node $verify $window --window --roster --legacy
node $verify $window --window --roster --light --persian
node $verify $window --window --offline --files --legacy
node $verify $window --window --settings-test
node $verify $window --window --media --voice --capture
node $verify $window --window --inbox --persian --light --panels=inbox,switch,settings,connection,none
```

The fixture executable uses only the loopback account. It sends a synthetic Persian message and uses generated audio. The capture test owns its two source windows. The offline test stops only its temporary server, relaunches without a password, restores the server and checks ordered, duplicate-free delivery. The optional music test uses a local FFmpeg build with libopus and the repository's offline Go worker cache. Set `DORHAM_FIXTURE_FFMPEG` to that executable, run `node apps/desktop-gpui/music-fixture.mjs --prepare`, then pass the Rust test executable to `verify.mjs` with `--media --music --updater-fixture --overlay-fixture`.

The roster test creates five peers on the local server. Three report different timed responses to the real server probes. One connects without replying and one stays offline. The test validates the presence data and saves the Windows views under `artifacts/gpui-roster*.png`.

To compare with the previous server, first prepare a fresh local copy of its Go source and binary. The following commands need a checkout with the v2.3.1 tag and an empty destination. All accounts and messages in this exercise stay on loopback.

```powershell
$old = Join-Path $PWD 'artifacts/v250/baseline-231'
New-Item -ItemType Directory -Path $old -ErrorAction Stop
git archive --format=zip --output="$old/archived-backend.zip" v2.3.1 -- apps/api-go
Expand-Archive -LiteralPath "$old/archived-backend.zip" -DestinationPath $old
go -C "$old/apps/api-go" build -buildvcs=false -o "$old/dorham-231.exe" ./cmd/dorham
node $verify $window --window --baseline --roster
node $verify $window --window --baseline --chat
node $verify $window --window --baseline --offline --files --legacy
node $verify $window --window --baseline --media --voice --capture
```

For the profile migration test build a separate debug executable with the `installed` feature and the same x64 target, static CRT and local WebRTC path set by the build script. Copy only that executable to `artifacts/v250/migration-candidate/Dorham-Upgrade-Check.exe`. Do not launch it against a real profile. Run `node apps/desktop-gpui/verify.mjs apps/desktop-gpui/upgrade-test.ps1 --window --upgrade`. It creates a synthetic Tauri-format session, isolates every launch and checks compatibility after a simulated rollback and interrupted renewal. Rebuild the fixture after changing Cargo features.

The isolated suite excludes the following opt-in tests. Run each with the compiled test executable using `--ignored --exact <test> --nocapture`. The two public checks supply no account or room information.

- Set `DORHAM_PUBLIC_READINESS=yes` for `wire::windows_public_readiness` to check public HTTPS startup and the first WebSocket frame on both routes.
- Set `DORHAM_CHECK_PUBLIC_FEED` to `direct` or `backup` for `windows_ui::update::tests::check_public_feed` to validate the live Windows signature and the first 4 KiB of the installer over the selected route.
- Set `DORHAM_CHECK_CANDIDATE` to the local candidate folder for `windows_ui::update::tests::check_signed_candidate` to check the previous offer, current signature, installer hash and rejection of altered metadata without installing. Both updater tests need the release public key set at compilation.

## Before distribution

Follow the [installer and rollback guide](installer/README.md). Keep the preview outside the public updater. Check a signed fresh install, an actual 2.3.1 update and rollback, physical audio and capture devices, both routes from independent networks, long calls, multiple displays, layout and language coverage, and hardware performance. These checks are independent of local fixture success.

Use a matching Go backend to test upload cancellation when the reservation response was lost. This recovery case needs the account-scoped reservation lookup in this branch. Existing deployments may leave that cancellation pending until server support is available. The branch also contains changes to browser session renewal that require coordinated backend and web rollout.
