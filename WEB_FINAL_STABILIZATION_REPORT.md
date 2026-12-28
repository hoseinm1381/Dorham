# Dorham Web React — Final Stabilization Pass Report

## 1. Exact Baseline & Final Commit Status
- **Baseline commit (reviewed at 8.3/10):** `eb3edf8d` (`artifacts/web-review-eb3edf8d/review.md`)
- **Final stabilization commits (prior to adding this report):** `1be80aa6` (4 small, localized commits on local `main`; **not pushed**, **not deployed**, **no version bump**)
- **Working tree:** Clean; no modifications to production Go backend (`apps/api-go/internal/backend`), Windows Rust+GPUI (`apps/desktop-gpui`), or legacy Android (`apps/android/android/native`).

| Commit | Summary |
| --- | --- |
| `dfc845fd` | `fix(web): reset audio-meter backoff only after successful analyser read` |
| `dca51cff` | `test: align test-config guest default and wire ttsSynthesize callback into Go test fixture` |
| `5aee0e47` | `fix(web): ensure DirectCall disposes prior AudioContext before re-entry and on unmount` |
| `1be80aa6` | `test(browser): dismiss speech voice onboarding modal in completeRecovery helper` |

---

## 2. Confirmed Bugs Discovered
1. **Premature retry backoff reset in `apps/web/src/audio-meter.ts`:** `resetBackoff()` ran at the end of `attachTrack()`, before `analyser.getFloatTimeDomainData(buf)` succeeded, collapsing exponential backoff to a constant 250ms loop on persistent analyser read failures.
2. **Stale test configuration in `tests/test-config.ts`:** `guestsEnabled` defaulted to `false` (contradicting the Go backend's own `GUESTS_ENABLED != "false"` default of `true`), breaking `tests/member-invites.test.ts` with HTTP 403.
3. **Unwired `ttsSynthesize` option in `tests/go-harness.ts` & Go test fixture + `expect.poll` timeout mismatch in `tests/tts-loading.test.ts`:** `createGoApp(c, _options)` ignored `options.ttsSynthesize`, and `tests/tts-loading.test.ts` used Vitest's default 1000ms `expect.poll` timeout even though `mediaSpeech.waitFirst()` intentionally holds initial TTS publication for 3000ms.
4. **Re-entry / unmount safety gap in `apps/web/src/DirectCall.tsx`:** `join()` created a new `AudioContext` and `boostNoiseChanged` listener without first invoking `disposeAudio.current()`, and `useDirectCall` lacked an unmount `useEffect(() => () => clear(), [])` safety net.
5. **Outdated Playwright onboarding helper (`tests/browser/recovery-helper.ts`):** `completeRecovery()` did not dismiss the v2.7 `Choose your speech voice` onboarding dialog via its `Done` button.

---

## 3. Root Cause of Each Bug
- **`audio-meter.ts`:** Line 175 called `resetBackoff()` immediately after `attachTrack()` created the audio nodes. When `sample()` subsequently threw inside `analyser.getFloatTimeDomainData(buf)`, `recordFailure()` incremented `failureCount` from `0` to `1` (`250ms` delay) on every cycle instead of escalating `250ms → 500ms → 1000ms → 2000ms → 4000ms`. Moving `resetBackoff()` to execute strictly after `analyser.getFloatTimeDomainData(buf)` succeeds fixes the bug while keeping track-change recovery immediate.
- **`member-invites.test.ts`:** `apps/api-go/internal/backend/config.go:144` sets `GuestsEnabled: env("GUESTS_ENABLED", "") != "false"` (default `true`), but `tests/test-config.ts:91` hardcoded `guestsEnabled: false`, causing `go-harness.ts` to pass `GUESTS_ENABLED=false` and `auth.go:289` to return `403 GUESTS_DISABLED`.
- **`tts-loading.test.ts`:** The test passed an in-process JS callback `{ ttsSynthesize }` to `harness()`. After migrating from the deleted Node.js server to the external Go test fixture (`dorham-fixture.exe`), `go-harness.ts` ignored `_options`. Wiring a loopback-only callback bridge in `tests/go-harness.ts` and test-only `apps/api-go/cmd/fixture/main.go` (`//go:build dorhamtest`), rebuilding `dorham-fixture.exe`, and setting `{ timeout: 5000 }` on the two `voice:tts` `expect.poll` assertions (to accommodate `mediaSpeech.waitFirst()`'s intentional 3000ms delay) restored full end-to-end verification without weakening any assertions or altering production backend code.
- **`DirectCall.tsx`:** `disposeAudio.current()` was only called inside `clear()`, not before overwriting `disposeAudio.current` in `join()` or on hook unmount. Adding `disposeAudio.current();` before `new AudioContext(...)` and `useEffect(() => () => clear(), [])` closes both paths.

---

## 4. Audio Retry Measurements (Before & After)
Scenario: 100 samples at 65ms intervals (`1` initial sample + `99` ticks across `6,435 ms`), followed by `stop()`, verified deterministically in `tests/audio-meter-lifecycle.test.ts` (14 tests total, including new tests 16–19):

| Scenario (100 samples @ 65ms + stop) | Before (`eb3edf8d`) | After (`dfc845fd`) |
| --- | ---: | ---: |
| Normal operation | 1 created, 1 closed | 1 created, 1 closed |
| Persistent `createMediaStreamSource()` failure | 5 created, 5 closed | 5 created, 5 closed |
| Persistent `createAnalyser()` / `connect()` failure | 5 created, 5 closed | 5 created, 5 closed |
| **Persistent `getFloatTimeDomainData()` failure** | **25 created, 25 closed** | **5 created, 5 closed** |
| **Interleaved init + read failures** | **17 created, 17 closed** | **5 created, 5 closed** |
| Recovery after failures → subsequent failure | Backoff reset prematurely | Escalates 250→500ms, resets on success, restarts at 250ms |
| Track replacement / `stop()` during backoff | Immediate recovery / clean stop | Immediate recovery / 0 timers & 0 creates after stop |

---

## 5. Root Cause of the Three Previously Failing Tests
- **`tests/member-invites.test.ts` (1 test):** Not a backend bug. `tests/test-config.ts` set `guestsEnabled: false` contrary to the Go backend default (`true`). Fixed in `tests/test-config.ts`; test passes unmodified (`2/2`).
- **`tests/tts-loading.test.ts` (2 tests):** Not a backend bug. `tests/go-harness.ts` ignored `options.ttsSynthesize`, and `tests/tts-loading.test.ts` used a 1000ms `expect.poll` timeout against the Go backend's 3000ms `waitFirst()` delay. Wired callback in `tests/go-harness.ts` + test-only `apps/api-go/cmd/fixture/main.go`, rebuilt `apps/api-go/dist/dorham-fixture.exe`, and raised only those two `expect.poll` timeouts to `5000ms`; both tests pass with all assertions intact (`2/2`).

---

## 6. Exact Test Commands & Results
| Command | Exact Result |
| --- | --- |
| `npx vitest run tests/audio-meter-lifecycle.test.ts` | **PASS** — 1 file, **14/14 tests** (13 ms) |
| `npx vitest run tests/member-invites.test.ts tests/tts-loading.test.ts` | **PASS** — 2 files, **4/4 tests** (7.98 s) |
| `npm test` (full Vitest suite) | **PASS** — **45/45 files, 219/219 tests** (28.57 s, exit code 0) |
| `npx tsc --noEmit` | **PASS** — 0 errors |
| `npx eslint apps/web/src` | **PASS** — 0 errors, 0 warnings |
| `npm run build:web` (Web `2.8.3` + PWA `sw.js`) | **PASS** — 0 warnings (995 ms) |
| `DORHAM_ANDROID_VERSION=2.10.3 npm run build:web` | **PASS** — 0 warnings (restored to Web `2.8.3` afterward) |
| `node .../scratch/final_stability_verify.mjs` (Playwright Chrome vs local `dorham-fixture.exe`) | **PASS** — **13/13 checks true**, **0 `pageerror`s** (28 s) |

---

## 7. Browser Stability Results (Playwright Stress Check)
Executed against isolated local `apps/api-go/dist/dorham-fixture.exe` with Chromium fake media devices (simulated media, not physical hardware):
- Login & session restoration across reload: **PASS**
- Logout & sign-in as second account (`StabBob`): **PASS**
- Send/receive messages, Direct Messages, mention-only grouped Inbox (`Ctrl+I`): **PASS**
- **20 channel switches** (`#general` ↔ `#random`): **511 ms** (~25.5 ms/switch) — **PASS**
- **20 settings open/close cycles**: **1,734 ms** (~86.7 ms/cycle) — **PASS**
- **10 voice join/leave cycles** (`Lounge`) + mute/unmute: **2,110 ms** (~211 ms/cycle) — **PASS**
- **10 microphone meter activation/deactivation cycles** in voice + threshold & strong noise removal toggles: **6,132 ms** — **PASS**
- **2 offline/online network interruption & reconnection cycles** + post-reconnect message send: **PASS**
- Persian RTL (`fa-IR`) + English LTR (`en`) + Mobile (`390x844`) zero horizontal overflow: **PASS**
- Unhandled `pageerror`s: **0** (1 expected HTTP 401 console response on initial unauthenticated `/api/v1/auth/me`).

---

## 8. Resource Cleanup Measurements (Instrumented Browser Session)
Measured in-page via instrumented `window.AudioContext` and `window.setInterval`/`clearInterval` wrappers across the entire 60+ cycle stress session:
- Live intervals before / after **20 channel switches**: `4 → 4` (**0 leaked**)
- Live intervals before / after **20 settings cycles**: `4 → 4` (**0 leaked**)
- Live intervals before / after **10 voice join/leave cycles**: `4 → 4` (**0 leaked**)
- **10 microphone meter cycles** (opening/closing Audio settings while in voice):
  - `AudioContext` delta: **11 created, 11 closed** (**0 leaked**)
  - Live intervals delta: `7 → 7` (**0 leaked**)
- Live intervals after **logout**: dropped cleanly to `1` (the standing 1-hour `ReleaseProvider` check)
- Full-session totals after re-login as second account: `77` intervals created / `74` cleared (`3` active steady-state), `24` `AudioContext` created / `23` closed (`1` active singleton UI cue context in `notifications.ts`), **`13.93 MB` used JS heap**.

---

## 9. Production Bundle Comparison
No bundling architecture changes were made. Comparison against `eb3edf8d`:

| Metric | Baseline (`eb3edf8d`) | Final (`1be80aa6`) | Delta |
| --- | ---: | ---: | ---: |
| Main JS (`index.js`) | 691.61 kB | 691.66 kB | +0.05 kB |
| `core.js` | 86.31 kB | 86.31 kB | 0 |
| `i18n.js` | 230.21 kB | 230.21 kB | 0 |
| `rolldown-runtime.js` | 0.72 kB | 0.72 kB | 0 |
| Initial CSS (`index.css`) | 174.58 kB | 174.58 kB | 0 |
| Initial JS/CSS transfer (`dist/index.html`) | 1,155.71 KiB raw / 332.48 KiB gzip | 1,155.76 KiB raw / 332.50 KiB gzip | +0.02 KiB gzip |
| Initial JS requests in `index.html` | 4 (+1 CSS = 5 total assets) | 4 (+1 CSS = 5 total assets) | 0 |
| Vite build warnings | 0 | **0** | Clean |

---

## 10. Android Compatibility Verification
- Active Android hybrid path (`apps/web/src` + `apps/android/android/app` + `packages/media/src`) preserved with zero breaking changes to Capacitor plugin contracts, `localStorage` keys, or API/Socket.IO protocols.
- Legacy `apps/android/android/native` and Windows `apps/desktop-gpui` were **not modified**.
- Verified `DORHAM_ANDROID_VERSION=2.10.3 npm run build:web` succeeded with **0 warnings** (and restored `apps/web/dist` to Web `2.8.3` afterward).
- All Android & native Vitest suites pass: `tests/native-voice-join.test.ts` (5), `tests/android-session-upgrade.test.ts` (9), `tests/android-incoming-share.test.ts` (3), `tests/native-picture.test.ts` (13).

---

## 11. Remaining Limitations & Unverified Scenarios
- **Simulated vs. real media/hardware:** Browser voice and meter stress tests used Chromium's `--use-fake-device-for-media-stream` against the local mesh-mode Go fixture; real LiveKit SFU media transport, real acoustic devices, and physical Android WebView hardware were not exercised in this pass.
- **Full legacy Playwright spec suite:** `tests/browser/recovery-helper.ts` was updated to dismiss the v2.7 speech voice onboarding modal, though only the focused stress suite (`final_stability_verify.mjs`) was executed end-to-end in this pass.
- **Standalone Go backend tests:** No production Go backend files were changed; only test-only `apps/api-go/cmd/fixture/main.go` (`//go:build dorhamtest`) was updated and rebuilt into `apps/api-go/dist/dorham-fixture.exe`.

---

## 12. Complete List of Changed Files (`eb3edf8d..HEAD`)
1. `apps/web/src/audio-meter.ts` — Move `resetBackoff()` to execute only after a successful `getFloatTimeDomainData()` read.
2. `apps/web/src/DirectCall.tsx` — Call `disposeAudio.current()` before creating a new `AudioContext` in `join()` and add unmount `useEffect(() => () => clear(), [])`.
3. `tests/audio-meter-lifecycle.test.ts` — Add 4 deterministic regression tests (cases 16–19) covering 100-sample persistent read failures, recovery + subsequent failure, track replacement/stop during backoff, and interleaved init/read failures.
4. `tests/test-config.ts` — Align default `guestsEnabled` from `false` to `true` matching `apps/api-go/internal/backend/config.go`.
5. `tests/go-harness.ts` — Wire loopback callback server for `options.ttsSynthesize`.
6. `apps/api-go/cmd/fixture/main.go` — Wire `DORHAM_TTS_CALLBACK_URL` and `tts.loading` fixture RPC (test-only `//go:build dorhamtest` binary).
7. `tests/tts-loading.test.ts` — Set `{ timeout: 5000 }` on the two `voice:tts` `expect.poll` waits to match `mediaSpeech.waitFirst()`'s 3000ms delay.
8. `tests/browser/recovery-helper.ts` — Dismiss `Choose your speech voice` onboarding dialog via `Done` in `completeRecovery()`.
9. `WEB_FINAL_STABILIZATION_REPORT.md` — This report.
