# `internal/gamesengine`

Pure, stateless rule engines for all built-in Dorham games (zero DB, HTTP, or Socket.IO coupling):

- `chess.go` — Chess rules, legal move generator, checkmate/repetition detection, AI opponent
- `poker.go` — Texas Hold'em betting, pot & hand ranking
- `boards.go` — Domino, Ludo, Four-in-a-Row
- `party.go` — Drawing, Telephone, Words
- `quick.go` — RPS, High-Low, Target-Dice, Odd-One, Color-Sequence, Memory-Match, Number-Hunt, Treasure-Grid
- `engine.go` — Unified dispatch (`Start`, `Act`, `Timeout`, `Depart`, `Project`)
- `validation.go` — Create/command payload validation
- `rules_test.go` + `testdata/games_contract_fixtures.json` — Contract compatibility tests

Run isolated tests:
```powershell
go test ./internal/gamesengine/...
```
