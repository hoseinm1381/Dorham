# Android game parity review for 2.7.4

The reference UI is the 2.6.4 Android game bundle and its web sources in `apps/web/src`. The current contracts come from `apps/api-go/internal/backend`, including the private projections in `games_engine.go`, `games_party.go`, `games_quick.go`, `games_poker.go`, `games_boards.go` and `chess_service.go`.

| Area | Kotlin implementation and verification target |
|---|---|
| All 16 game rooms | `Games.draw` and `GameLogic.canAct` use the viewer's seat, role, pause state, phase and server deadline. Check waiting rooms, spectators, inactive seats, timeouts, next rounds and rejoining. |
| Rules and audio | Bilingual help during setup and play, per-event sounds, game volume, mute and low-time warning. Verify physical audio output during a call and while deafened. |
| Synchronization | Watch on connect, merge consecutive server projections and private canvas events, reload on gaps and conflicts, refresh the directory. Test two actual devices and an interrupted connection. |
| Standard chess | Server destinations, promotion choices, clocks, flip, move history, offers, draw claims, resignation, human and AI seats. |
| Elixer chess | Balances, all five shop prices, shortages and legal placement highlights. Purchases use only actions supplied by the server. |
| Poker | Shared and private cards, dealer, stacks, street bets, pot, ranks, legal raises, fold, payouts and hand history. Test split pots and limited all-in raises. |
| Domino | Chain, playable ends, per-seat counts, boneyard, draw or pass, scores, result and host advance. |
| Words | Team rosters, captains, private key, active roles, revealed tiles, remaining words, clue log and guesses. |
| Drawing | Drawer, word length, secret word visibility, round, scores, guesses, eraser, brush and history. |
| Telephone | Stage, finished seats, submission lock, prior prompt and final albums with attribution. |
| Ludo | Clickable highlighted legal tokens, alternative move buttons, per-seat colors and stacks. |
| Four in a row | Last move, winning line and turn-aware column controls. |
| Rock paper scissors | Private choice, submitted count, revealed choices and gains. |
| High-low | Face ranks, prediction and revealed result. |
| Target dice | Two initial dice and sum before choosing, bank or roll, individual totals and busts. |
| Odd one | Different symbol, chosen tile, answer and gains. |
| Color sequence | Animated watch phase, numbered colors, editable response retained during other players' updates and reveal. |
| Memory match | Pair count, matched and flipped cards, reveal feedback and turn lock. |
| Number hunt | Updated range and last guess with higher or lower hint. |
| Treasure grid | Server-compatible five columns, adjacent clues, last tile, collected and remaining gems. |

The local candidate passed eight `GameLogicTest` cases for deterministic state, role gates, deadlines, deltas and rendering inputs. All 19 Go backend game tests selected by `^Test(Chess|Game|QuickGame|Ludo|DrawDominoes)` passed, including compatibility fixtures, seat conflicts, private projections, clock and restart behavior.

`GameParityUiTest` uses Robolectric API 35 to render synthetic projected states for all 16 game types, including a Persian dice view and chess selection interactions. Consult the release test reports for its execution results. The native sound sequences differ from the web audio samples. End-to-end multiplayer acceptance still requires live accounts, physical devices, clock and audio checks.
