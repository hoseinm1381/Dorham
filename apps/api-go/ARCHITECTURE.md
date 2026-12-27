# Dorham Go Backend — Architecture Guide

Dorham's production backend is a single static Go binary (`apps/api-go/cmd/dorham`) backed by SQLite (default) or PostgreSQL, paired with LiveKit SFU for media and a Python subprocess worker (`deployment/tts-worker.py`) for Persian/bilingual TTS.

---

## Package Map

```mermaid
flowchart TD
    CMD["cmd/dorham (main.go)"] --> BACKEND["internal/backend"]
    BACKEND --> KIT["internal/kit"]
    BACKEND --> SYS["internal/sysutil"]
    BACKEND --> GAMES["internal/gamesengine"]
    BACKEND --> SPEECH["internal/speech"]
    BACKEND --> TURN["internal/turn"]
    SPEECH --> PY["deployment/tts-worker.py"]
    BACKEND --> DB["SQLite / Postgres"]
    BACKEND --> LK["LiveKit SFU"]
```

| Package | Responsibility | Notes |
| --- | --- | --- |
| `cmd/dorham` | Production CLI entrypoint (`serve`, `migrate`, `backup`) | Loads `.env` and starts `backend.NewApp` |
| `cmd/fixture` | Isolated loopback test harness (`-tags dorhamtest`) | Used by `tests/go-harness.ts`; never shipped |
| `cmd/voice-fixture` | Loopback TCP TURN test fixture (`-tags dorham_fixture`) | Used for local Windows WebRTC testing |
| `internal/kit` | Shared zero-dependency primitives (`M`, `APIError`, `Fail`, `Check`, `JSON`, `TextLen`, `RevisionFlight`) | Imported by all domain packages |
| `internal/sysutil` | OS-conditional helpers (`FreeBytes`, `FileVersion`, `HideWindow`, `MemoryHeadroom`, `ProcessAlive/CPU/RSS`) | Isolates `linux` / `windows` / `!windows` build tags |
| `internal/gamesengine` | Pure stateless rules for Chess, Poker, Domino, Ludo, Four, Drawing, Telephone, Words, and Quick Games | Zero DB/HTTP/Socket coupling; has isolated `testdata/` contract suite |
| `internal/speech` | Linux cgroup v2 CPU isolation for the TTS Python worker | Prevents TTS synthesis from starving live voice |
| `internal/turn` | Typed Cloudflare TURN credential client with bounded single-flight cache | Explicit `error` return (`ErrUnavailable`), never leaks credentials |
| `internal/backend` | HTTP router, Auth/Sessions, Core Services, Socket.IO Hub, Voice/SFU, Attachments/Images, Music, TTS Orchestration | See file layout below |

---

## Key Files Inside `internal/backend/`

- **Core & Storage:** `config.go`, `db.go`, `schema_sql.go`, `lock.go`, `storage.go`, `backup.go`, `runtime_storage.go`
- **HTTP & Auth:** `http.go`, `auth.go`, `auth_refresh.go`, `web_renewal.go`, `admin_accounts.go`, `admin_games.go`, `validation.go`
- **Core Domain Services:** `service.go`, `service_servers.go`, `service_messages.go`, `service_message_navigation.go`, `service_voice.go`, `service_moderation.go`, `service_turn.go`, `service_receipts.go`, `core_routes.go`, `core_reactions.go`, `direct_calls.go`, `notifications.go`, `channel_discovery.go`
- **Realtime Hub (Socket.IO v4):** `hub.go` (connection lifecycle, presence, notifications) + `hub_dispatch.go` (inbound event routing, WebRTC signaling, latency probes)
- **Screen Sharing & Control:** `share_audience.go`, `share_control.go`, `share_pointer.go`, `share_preview.go`, `voice_recovery.go`
- **Media & Attachments:** `media.go`, `media_attachments.go`, `media_attachments_helpers.go`, `media_images.go`, `media_thumbnail.go`, `media_transfers.go`, `media_sfu.go`, `media_screen_relay.go`
- **TTS / Speech:** `media_speech.go` (queue, cooldowns, audience, HTTP clips) + `media_speech_worker.go` (Python subprocess lifecycle & NDJSON IPC) + `media_speech_cache.go` + `feature_speech.go` + `feature_speech_realtime.go` + `feature_speech_meter.go`
- **Music:** `music.go`, `music_controls.go` (HTTP/auth commands), `music_queue.go` (queue fairness & playlists), `music_library.go`, `music_schedule.go`, `music_worker.go`, `music_members.go`
- **Features & Soundboard:** `features.go`, `feature_catalog.go`, `feature_soundboard.go`, `feature_soundboard_seed.go`, `client_features.go`
- **Games Wiring:** `games_service.go`, `games_commands.go`, `chess_service.go`, `game_deltas.go`

---

## Common Development Recipes

### 1. Adding a New HTTP Endpoint
1. Register the route in the domain's registration function (e.g. `core_routes.go`, `features.go`, `media.go`) via `a.Route(method, "/api/v1/...", requireAuth, handler)`.
2. Validate request fields using `VString`, `VInt`, `VBool`, `VEnum`, `Strict`, and `RID` (for idempotent mutations).
3. Wrap database writes in `a.DB.Tx(func(tx *DB) any { ... })`. Calling `Check(...)` or `Fail(...)` rolls back the transaction and converts the error to the standard JSON error envelope.
4. Emit realtime updates **after** `a.DB.Tx` commits via `a.Hub.Notify(...)` or `a.Hub.EmitUser(...)`.

### 2. Adding a New Socket.IO Event
1. Register the event handler inside `(*Hub).handlers` in `internal/backend/hub_dispatch.go` using `h.handle(p, "event:name", func(b M) any { ... })`.
2. Return the JSON payload directly; `h.handle` wraps it in `{ ok: true, data: ... }` or `{ ok: false, error: { code, message } }`.

### 3. Adding a Database Migration
1. Add an additive entry to `expansionSchema[<nextVersion>]` in `internal/backend/schema_sql.go`.
2. **Rule:** Migrations must be strictly additive (`CREATE TABLE`, `CREATE INDEX`, `ALTER TABLE ... ADD COLUMN ... DEFAULT ...`) so older binaries can safely roll back without schema errors.

---

## Build, Run & Test Commands

```powershell
# Run full Go test suite (backend + gamesengine + speech)
npm.cmd run test:api:go

# Run isolated package tests
go test ./internal/gamesengine/...
go test ./internal/speech/...

# Build production Linux binary (for server deployment)
npm.cmd run build:api:go -- --linux

# Build local Windows binary
npm.cmd run build:api:go

# Start local dev (Go backend + Vite web)
npm.cmd run dev

# Offline SQLite backup or schema migration
npm.cmd run db:migrate
npm.cmd run db:backup -- /path/to/backup.sqlite
```
