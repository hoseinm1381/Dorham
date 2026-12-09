# Development and verification

Run the following from the source checkout after installing the [Go and Node prerequisites](SELF-HOSTING.md#1-try-it-locally). The Node tests use native dependencies. Install Python and a C/C++ toolchain when a prebuilt addon is unavailable. On Windows, this means Visual Studio C++ Build Tools with a Windows SDK.

```sh
npm ci
npm run lint
npm run typecheck
npm test
npm run test:api:go
npm run build:web
```

Run `npm run build:server` to build the Linux x86-64 deployment outputs. For the standard guarded browser scenario on Windows, install Chrome and run `npm run test:e2e`. It uses disposable local accounts and data. For example, `node scripts/browser-tests.mjs --gaming` selects the voice and sharing browser features. The browser runner monitors memory and stops only the test's own browser processes if it reaches its limit.

## Browser tests against Go

Build the fixture from `apps/api-go` on Windows with `go build -tags=dorhamtest -o ../../.tools/dorham-fixture.exe ./cmd/fixture`. Create the output directory first if needed. Build the web app, then set the backend engine and fixture path before running the browser guard from the repository root.

```powershell
$env:DORHAM_BACKEND_ENGINE = 'go'
$env:DORHAM_GO_FIXTURE_BINARY = (Resolve-Path .tools/dorham-fixture.exe).Path
node scripts/browser-tests.mjs --gaming
```

The fixture build tag enables test controls excluded from production executables. The four-stream replacement scenario requires setting `STANDARD_SHARE_SLOTS=4` in the isolated test environment. Keep real service credentials out of fixtures and use dedicated test origins for any cross-network scenario.

## What to verify before publishing

- Check readiness and sign-in on a clean install, and restore real backups only into an isolated verification instance.
- Test settings, chat, voice, and screen sharing in both UI layouts. Test narrow screens and Persian right-to-left layout.
- Verify audio/video across two networks through the configured TURN or LiveKit path. Fake browser hardware cannot establish physical microphone, Android screen capture, or native installer behavior.
- For native distribution, verify the installer or APK, its update identity, and upgrades on the supported device. Record the version and environment tested.

Keep generated local reports in `artifacts/`, `playwright-report/`, or `test-results/`. [Historical testing and release notes](README.md#historical-releases-and-deployments)
