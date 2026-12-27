# Backend Debloat & Compatibility Safety Notes (`DEBLOAT_NOTES.md`)

This document records **tightly-coupled contracts and subtle invariants** in `apps/api-go` that MUST be preserved during any future backend refactoring or client (Web / Windows GPUI / Android) debloating so existing, un-updated clients never break.

---

## 1. Backward Compatibility Rules (Un-updated Clients)

1. **Never rename or remove JSON response keys** in `/api/v1/*` or Socket.IO payloads. Additive optional fields are safe; removing or renaming fields breaks older Windows GPUI (`2.6.x–2.8.x`) and Android (`2.8.x–2.10.x`) clients.
2. **Preserve `null` vs omitted `replyToId`** in `core_routes.go` / `service_messages.go`. Clients distinguish clearing a reply (`null`) from leaving it untouched (omitted).
3. **Preserve UTF-16 string length counting (`kit.TextLen`)**. Message, bio, and username limits count UTF-16 code units to match JavaScript `string.length` on Web/Android. Do not replace with `len(s)` or `utf8.RuneCountInString(s)`.
4. **Additive-only SQL migrations (`schema_sql.go`)**. Never drop/rename columns or rewrite existing rows destructively so a server binary rollback remains safe.

---

## 2. Fragile / Tightly-Coupled Subsystems (Do Not Rewrite Blindly)

### A. `internal/backend/service_receipts.go` — Idempotency Fingerprinting
- **Why it looks unusual:** Reconstructs legacy Node `JSON.stringify` insertion key order for mutation receipts alongside canonical fingerprints.
- **Invariant:** Changing key ordering or removing legacy fingerprint acceptance will cause `IDEMPOTENCY_CONFLICT` errors on retries from older clients or in-flight requests during upgrades.

### B. `internal/backend/core_reactions.go` — 65 Fixed Reaction Keys
- **Why it looks unusual:** Hardcodes 65 reaction keys including 5 legacy Unicode mappings.
- **Invariant:** Existing messages in SQLite store these exact keys. Never rename or prune existing keys without a data migration and client support across all versions.

### C. `internal/backend/hub.go` & `hub_dispatch.go` — Socket.IO v4 Wire Framing
- **Why it looks unusual:** Implements Engine.IO / Socket.IO v4 handshake, ack envelopes (`{ ok, data }` / `{ ok, error: { code, message } }`), and `share:start` `protocolVersion: 2`.
- **Invariant:** Windows GPUI (`apps/desktop-gpui/src/wire.rs`) and Web/Android (`socket.io-client`) depend on exact packet framing, ack shapes, and event names (`voice:changed`, `state:changed`, `message:new`, `share:*`, `speech:*`).

### D. `internal/kit/kit.go` — `M` (`map[string]any`) & `Fail()` Panic Boundary
- **Why it looks unusual:** Uses `Fail(status, code, message)` panics instead of returning `error` everywhere inside `internal/backend`.
- **Invariant:** `DB.Tx(...)`, `App.Route(...)`, and `Hub.handle(...)` rely on `recover()` to roll back SQL transactions and format `APIError` responses automatically. Converting any single helper from `Fail()` to `error` requires updating **every** caller in its call chain; otherwise panics/rollbacks will silently break. New isolated packages (`internal/gamesengine`, `internal/speech`, `internal/sysutil`) should prefer explicit `error` returns at their public API.

### E. `internal/backend/media_speech_worker.go` ↔ `deployment/tts-worker.py`
- **Why it is tightly coupled:** Long-lived Python subprocess communicating over NDJSON stdin/stdout lines, supporting dynamic Pocket-TTS voice catalogs + Khadijah bilingual fallback + Linux cgroup v2 CPU quotas (`internal/speech`).
- **Invariant:** Any change to the JSON request/response keys (`text`, `voice`, `audio_b64`, `progress`, `error`) must be coordinated simultaneously between `media_speech_worker.go` and `deployment/tts-worker.py`.

### F. `internal/backend/client_features.json` & `/opt/dorham/WEB_RELEASE.json`
- **Why it matters for client debloating:** Web, Android, and Windows clients inspect capability flags and release version manifests (`windows.json`, `android.json`, `latest.json`, `releases.json`). Keep existing keys intact when adding new feature flags.

---

## 3. Safe Debloat Checklist for Future Passes

Before deleting or refactoring any backend code:
1. Run `npm.cmd run test:api:go` (covers all HTTP, Socket.IO, DB, media, TTS, music, and game contracts).
2. Run `npm.cmd run build:api:go -- --linux` AND `npm.cmd run build:api:go` (catches OS build-tag mismatches).
3. Run `npm.cmd run typecheck` and `npm.cmd test` (catches any client/shared contract drift).
4. Never modify `schema_sql.go` historical migration versions (`1..25`); always append a new version number.
