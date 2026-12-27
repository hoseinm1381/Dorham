# `internal/turn`

Typed, bounded, single-flight Cloudflare TURN credential client with strict URL allowlist validation and redirect rejection.

- Returns typed `[]IceServer` and explicit `error` (`ErrUnavailable`) — never panics and never exposes provider credentials in errors or logs.
- Run isolated tests: `go test ./internal/turn/...`
