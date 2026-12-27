# `internal/kit`

Shared zero-dependency primitives imported by `internal/backend` and extracted domain packages (`gamesengine`, `speech`, `musiclib`):

- Wire-compatible `M` (`map[string]any`), `Rows`, `APIError`, `Fail`/`Check`, `RecoverError`
- Safe coercion & JSON helpers (`S`, `F`, `N`, `B`, `Obj`, `Arr`, `JSON`, `Parse`, `Clone`, `Merge`)
- UTF-16 `TextLen` (matching JavaScript client string limits with zero allocations), `ID`, `Token`, `Hash`, `Equal`
- `RevisionFlight` coalescing single-flight runner

### `Clone` Contract
- Top-level `Clone(nil)` returns a non-nil empty `M{}` (matching legacy `Obj(Parse(JSON(nil)))`).
- Nested `nil` maps, `nil` slices, and `nil` elements (including `[]M{nil}`) remain `nil` (`null` in JSON), distinct from empty `{}` and `[]`.
- Fast paths deep-copy `M`, `[]any`, `[]M`, primitive slices (`[]string`, `[]int`, `[]int64`, `[]float64`, `[]bool`, `[]byte`), common typed maps (`map[string]string/int/int64/bool`), and pass through immutable scalars (`json.Number`, strings, numbers, bools).
- Any uncommon or custom mutable type (pointers, structs, arbitrary maps/slices) falls back to `Parse(JSON(v))` to preserve full mutation isolation and JSON wire parity.

> Note: `TextLen` intentionally measures UTF-16 code units for exact parity with Web/Android/Windows clients.
