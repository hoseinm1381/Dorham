# `internal/kit`

Shared zero-dependency primitives imported by `internal/backend` and extracted domain packages (`gamesengine`, `speech`, `musiclib`):

- Wire-compatible `M` (`map[string]any`), `Rows`, `APIError`, `Fail`/`Check`, `RecoverError`
- Safe coercion & JSON helpers (`S`, `F`, `N`, `B`, `Obj`, `Arr`, `JSON`, `Parse`, `Clone`, `Merge`)
- UTF-16 `TextLen` (matching JavaScript client string limits), `ID`, `Token`, `Hash`, `Equal`
- `RevisionFlight` coalescing single-flight runner

> Note: `TextLen` intentionally measures UTF-16 code units for exact parity with Web/Android/Windows clients.
