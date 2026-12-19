# Dorham Android 2.7.4 local preview

The `:native` application uses Kotlin, Android Views, OkHttp, Gson, AndroidX and LiveKit/WebRTC. Run Gradle with `-PnativeOnly` to exclude the legacy application and both bridge projects. The shared Kotlin files are listed in `build.gradle`. The native assets include 24 first-party WebP profile pictures and 64 emoji. Run the repository Node binary with scripts/native-emoji.mjs from the repository root after changing the web emoji catalog. The converter uses the existing sharp dependency and stores WebP files and metadata in src/main/assets/emotes. See [the Android 2.7.4 comparison](PARITY-2.7.4.md).

Keep this preview out of the public download directory. The legacy build still lives in `:app`. Both applications use `com.dorham.chat` and version code 2007004, so keep their APKs in different directories. Upgrade checks use the signed 2.7.3 APKs in `artifacts/v273`. Keep those files intact.

## Build and test on the Windows workstation

Run from the repository root in PowerShell. The local tools, release keystore protected by Windows DPAPI, and original 2.6.4 APKs are outside Git.

```powershell
$env:JAVA_HOME = "$PWD/.tools/jdk/jdk-21.0.9+10"
$env:ANDROID_HOME = "$PWD/.tools/android-sdk36"
$env:ANDROID_USER_HOME = "$PWD/.tools/dorham-140-android-user"
$env:GRADLE_USER_HOME = "$PWD/.tools/dorham-140-gradle"
$env:DORHAM_UI_TEST_REPO = "$PWD/artifacts/v270/maven"
$env:DORHAM_UI_TEST_SDK = "$PWD/artifacts/v270/android-jvm"
$env:DORHAM_ANDROID_VERSION = '2.7.4'
$gradle = ".tools/gradle/gradle-8.14.3/bin/gradle.bat"
$out = 'artifacts/v274'
New-Item -ItemType Directory -Force $out
$ErrorActionPreference = 'Stop'
& $gradle -p apps/android/android --offline -PnativeOnly :native:lintDebug *> "$out/lint.log"
if ($LASTEXITCODE) {throw 'Check lint.log'}
$env:CGO_ENABLED = '0'
& .tools/go-toolchain/go/bin/go.exe build -C apps/api-go -tags dorhamtest -o ../../artifacts/v270/fixture.exe ./cmd/fixture
if ($LASTEXITCODE) {throw 'Check fixture build'}
& .tools/node/node-v24.22.1-win-x64/node.exe --import tsx tests/native-android-upgrade.mjs --ui *> "$out/ui.log"
if ($LASTEXITCODE) {throw 'Check ui.log'}
Copy-Item apps/android/android/native/build/test-results/testDebugUnitTest/*.xml -Destination $out
& .tools/node/node-v24.22.1-win-x64/node.exe --import tsx tests/native-android-upgrade.mjs *> "$out/api.log"
if ($LASTEXITCODE) {throw 'Check api.log'}
Copy-Item apps/android/android/native/build/test-results/testDebugUnitTest/*.xml -Destination $out
& ./scripts/android-native-preview.ps1 *> "$out/build.log"
& ./scripts/android-beta-report.ps1
```

The fixture test needs Chrome, the test dependencies and a free local port 3101. It reads the shipped frontend from the universal 2.6.4 APK. Playwright emulates the old native storage bridge for a new test account. The Kotlin test receives the temporary session through the process environment, restores it, checks the account and reads the original message. The fixture runs independently from production. A normal Gradle unit test invocation skips fixture-dependent cases. Check the skipped count on the integration run.

With `--ui`, Robolectric tests Android 14 and 15 navigation. The Android 15 upgrade test uses a temporary software key and seeds the 2.6.4 preference format, opens the conversation through the activity, and sends a reply on loopback. The fixture never contacts a real account. For offline UI runs, set `DORHAM_UI_TEST_REPO` to a local Maven repository containing AndroidX Test monitor and Espresso idling resource, and `DORHAM_UI_TEST_SDK` to the directory containing the verified Robolectric instrumented jars. This workstation uses `artifacts/v270/maven` and `artifacts/v270/android-jvm` respectively. Use absolute paths.

The preview script signs both variants locally and checks their certificate, package identifier, version code, SDK, ABI, alignment, size, DEX markers and absence of bundled web assets. Its outputs live under `artifacts/v274`. Only use signed APKs named `Dorham-2.7.4-Android*.apk`. The report script compares their SHA-256 digests with the upgrade reports, collects screenshots and writes `verification.json`. Run all steps together to avoid mixing results from different builds.

## In-app updater

The native client checks `/downloads/android.json` on launch and every four hours while in the foreground. It retries failed requests after five minutes. The manual check in Settings bypasses the timer. The client defers automatic prompts during voice sessions and shows the release notes from the optional manifest field `releaseNotes` with string keys `fa` and `en`. Supply new text for each release. The Android and ARM64 entries retain their existing fields. The automatic check can be disabled. When enabled, an unmetered connection starts the transfer automatically. On a metered connection or a manual check the app asks before downloading. Only an explicit installation action launches the Android package installer. The toggle applies to this device.

The updater waits for queued work, uploads and edits. The updater tests serve a synthetic newer release on loopback and simulate both metered and unmetered connections. On Android 14 and 15 under Robolectric it pauses at 25%, verifies the byte range on resume, checks the completed file and captures the Android install intent after returning from permissions. It also checks rejection of a mismatched SHA-256. Android package metadata and signing identities are simulated. Windows tests normalize the path beneath the cache root for AndroidX FileProvider. The signed release APKs are checked separately against the published baseline.

## Additional coverage

The upgrade fixture exercises a saved draft in the actual Android web bundle and the isolated reader with synthetic uploads, cached media and an outbox. Additional suites check all 16 game views, media controls, transfer restart, account isolation, settings, and chat restoration. Run the two fixture invocations sequentially. The bridge to WebView storage is used for one-time local migration only. No HTML, CSS, JS assets or Capacitor runtime ship with the application.

## Acceptance still required

| Area | Evidence and remaining checks |
| --- | --- |
| Account continuity | Same preferences slot, alias and encrypted format. Verify in-place upgrade, cold launch, locked keystore and process death with a disposable account on Android. Never uninstall or clear app data during this check. |
| Chat | Exercise live edits, pins, replies, private chats, real content providers, interrupted uploads, large histories and queued sends after process death. The one-time local importer reads matching 2.6.4 drafts, queued messages, supported preferences, saved upload data and media. Recovered messages require manual confirmation. Test cold restart during migration. |
| Voice and screen | Confirm media on two devices, mesh and SFU, reconnect, phone calls, mic denial, Bluetooth switching, foreground service, screen audio, PiP and background notifications. Signalling tests alone do not verify audio or video. |
| Games | All 16 lobbies, a two-user Four in a Row move and an AI chess move have server coverage. Verify full rounds, spectators, timing, reconnection, drawing and presentation for every game. |
| Remaining parity | Check advanced moderation, catalog management, themes, live pointers, audio levels and music with at least two non-personal test accounts. Keyboard shortcuts for desktop are outside Android scope. Test Persian RTL, large fonts and accessibility. |
| Performance | Measure cold start, memory, frame pacing, battery and bandwidth under equivalent load before drawing conclusions about Kotlin performance. |

No publication, production migration or Git push is part of this procedure.
