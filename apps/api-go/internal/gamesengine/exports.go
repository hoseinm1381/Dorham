package gamesengine

import (
	"regexp"

	"dorham.local/backend/internal/kit"
)

// Internal aliases to kit primitives (keeps pure engine code concise and zero-coupling).
type M = kit.M

var (
	requestUUID = regexp.MustCompile(`(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`)
	Limits      = map[string][2]int{
		"poker": {2, 8}, "domino": {2, 4}, "telephone": {3, 8}, "drawing": {2, 8}, "words": {4, 8}, "ludo": {2, 4}, "four": {2, 2},
		"rps": {2, 16}, "high-low": {2, 16}, "target-dice": {2, 16}, "odd-one": {2, 16}, "color-sequence": {2, 16},
		"memory-match": {2, 8}, "number-hunt": {2, 8}, "treasure-grid": {2, 4},
	}
	gameLimits = Limits
)

func Fail(status int, code, message string)           { kit.Fail(status, code, message) }
func Check(ok bool, status int, code, message string) { kit.Check(ok, status, code, message) }
func S(x any) string                                  { return kit.S(x) }
func F(x any) float64                                 { return kit.F(x) }
func N(x any) int64                                   { return kit.N(x) }
func B(x any) bool                                    { return kit.B(x) }
func Obj(x any) M                                     { return kit.Obj(x) }
func Arr(x any) []any                                 { return kit.Arr(x) }
func Now() int64                                      { return kit.Now() }
func JSON(x any) string                               { return kit.JSON(x) }
func Parse(s string) any                              { return kit.Parse(s) }
func Clone(m M) M                                     { return kit.Clone(m) }
func ID() string                                      { return kit.ID() }
func Contains(a []string, v string) bool              { return kit.Contains(a, v) }
func TextLen(s string) int                            { return kit.TextLen(s) }

// Exported surface for internal/backend service wiring.
func Int(v any) int                                               { return gi(v) }
func IsQuickGame(kind string) bool                                { return isQuickGame(kind) }
func Start(kind string, n int, settings M, now int64) M           { return startGameEngine(kind, n, settings, now) }
func Act(kind string, s M, seat int, a, settings M, now int64)    { gameAct(kind, s, seat, a, settings, now) }
func Timeout(kind string, s, settings M, now int64)               { gameTimeout(kind, s, settings, now) }
func Depart(kind string, s M, seat int, settings M, now int64)    { gameDepart(kind, s, seat, settings, now) }
func Project(kind string, s M, seat int) M                        { return gameProject(kind, s, seat) }
func PokerJoin(s, settings M, index int)                          { pokerJoin(s, settings, index) }
func ValidateGameCreate(b M)                                      { validateGameCreate(b) }
func ValidateGameCommand(b M)                                     { validateGameCommand(b) }
func ValidateChessCreate(b M)                                     { validateChessCreate(b) }
func ValidateChessCommand(b M)                                    { validateChessCommand(b) }
func ChessAI(s ChessPosition, difficulty string) *ChessAction     { return chessAI(s, difficulty) }
func ChessCanMate(s ChessPosition, color int) bool                { return chessCanMate(s, color) }
func ChessCheck(s ChessPosition, color int) bool                  { return chessCheck(s, color) }
func ChessOutcome(s ChessPosition) any                            { return chessOutcome(s) }
func ChessRepetition(s ChessPosition) int                         { return chessRepetition(s) }
func ChessSquare(i int) string                                    { return chessSquare(i) }
func ChessWinner(color int, reason string) string                 { return chessWinner(color, reason) }
func QuickStart(kind string, n int, now int64) M                  { return quickStart(kind, n, now) }
func QuickAction(kind string, s M, seat int, a M, now int64)      { quickAction(kind, s, seat, a, now) }
func QuickTimeout(kind string, s M, now int64)                    { quickTimeout(kind, s, now) }
func QuickProject(kind string, s M, seat int) M                   { return quickProject(kind, s, seat) }
var DominoTiles = dominoTiles
func GamePicture() M                                              { return gamePicture() }
func GameStroke(p M, v M)                                         { gameStroke(p, v) }
