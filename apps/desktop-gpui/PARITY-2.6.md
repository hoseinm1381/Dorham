# Windows 2.6.0 comparison

This comparison uses the [2.3.1 Tauri source](https://github.com/hoseinm1381/Dorham/tree/v2.3.1) and the 2.5.3 GPUI client. It covers the Windows client. Both layouts use the same call, messaging and settings logic. No new server migration is required for these controls.

## Differences addressed

| Area | Where 2.5.3 fell short | 2.6.0 behavior |
| --- | --- | --- |
| Microphone | Input gain stopped at 200%. The earlier client allowed a normal 250% and an optional +45 dB range. | The ordinary limit is 250%. The **Extra volume** switch extends it to +45 dB. The slider keeps the ordinary range easy to reach. Click the readout for 100%. |
| Listening | Speakers and individual tracks stopped at 200%. | **Allow playback up to 400%** is a separate, optional extension. It covers the master output, individual voices and share audio. The switches leave existing levels unchanged when enabled and clamp them when disabled. |
| Audio setup | The device controls lacked the earlier local test, voice clarity and strong filtering. | Compare the same five seconds with different filters, check live levels or play a speaker tone. Recording stays in memory. Device changes can reopen capture. Gain and processing changes apply to the existing track. |
| Streaming | Some presets, the bandwidth selector and controls in the small player were missing. | Select 480p, 720p or 1080p with 15 or 30 fps within server limits. Switch sources and quality live. Pick a bandwidth limit when starting a share. The Mini Player supports fit, crop, pointers when permitted, return and stop watching. |
| Privacy | Lock and sleep needed independent handling. | Windows lock and suspend invalidate existing and queued capture. Muting or deafening yourself leaves video sharing available. A moderator or server policy can still prohibit sharing. |
| Contacts and servers | Folder, directory, quick profile actions and channel links were incomplete. | The server menu supports folders. Friends or People lists online, all, blocked and active voice rooms. A profile offers direct messaging and calling when allowed. Moderators can move eligible voice users. Soundboard mute is per listener. |
| Navigation | The switcher and emoji picker covered fewer actions. | Ctrl+K includes people, servers and settings. The emoji picker supports translated searches, highlighted reactions and an option to stay open. Channel links and guest invites open the intended accessible chat without joining voice. |
| Files | Image size choice and in-chat video were missing. | Review a single eligible picture over 2 MiB and up to 25 MiB. Choose the original, smaller copy or cancel. Supported MP4 and WebM files up to 100 MiB play after a click using Windows codecs. Saving is available if decoding fails. |
| Storage and access | Cache limits, cleanup controls and recovery reminders were incomplete. | Manage previews and cached chats separately. The default preview budget stays at 96 MiB. Other budgets are 25, 50, 100, 250 and 500 MiB. Previously unindexed files are left alone when ownership is unclear. Returning users can review recovery setup when requested by the server. Guest and registration forms support Persian and English. |
| Connection details | The chat ping did not describe voice quality. | Show voice latency, loss and stream statistics separately when available. Diagnostics exclude hosting provider names, account identifiers and tokens. |
| Activities | Several small game and music controls were missing. | Keyboard navigation and clock warnings in chess, confirmation before clearing a shared drawing, music search across metadata, album import within the playlist limit and music status in the overlay. |

## Compatibility and checks

Use the [Windows build and test commands](README.md#isolated-verification). All window scenarios use temporary accounts and a local test service. For native codec tests, set `DORHAM_CLIP_FIXTURE` to a directory with `test-media.mp4` (H.264 and AAC) and `test-media.webm` (VP9 and Opus). Each should be a 1.5-second, 160 × 96 clip with 12 frames per second and an audible test signal. The checks decode the frames and audio, then seek within each clip.

```powershell
$verify = 'apps/desktop-gpui/verify.mjs'
$window = 'apps/desktop-gpui/window-test.ps1'
node $verify $window --window --roster --panels=settings-audio,settings-storage,people,folder-menu,switch,connection,picture-review,audio-boost,my-menu,peer-menu
node $verify $window --window --legacy --persian --roster --panels=settings-audio,settings-storage,picture-review,audio-boost,peer-menu
node $verify $window --window --settings-test
node $verify $window --window --panels=clip,clip-expanded,clip-close
node $verify $window --window --offline --files --legacy
node $verify $window --window --media --voice --capture
```

Set `DORHAM_FIXTURE_FFMPEG` to the FFmpeg executable to create a silent clip for the video panel check. The two-peer screen test uses synthetic audio and video. It checks new frames after self-mute and deafen, starting a second share while deafened, changing resolution and resuming voice. The Windows session tests simulate lock and suspend state. They do not lock the test PC.

Keep the previous installer and signed release metadata separately. The new installer contains the current Windows executable and its two capture helpers. A first upgrade from Tauri retains compatible protected credentials and supported settings. Local WebView2-only preferences and drafts have no general import path. Server-side session expiry and revocation still apply.
