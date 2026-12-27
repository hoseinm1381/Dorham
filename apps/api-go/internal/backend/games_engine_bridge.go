package backend

import "dorham.local/backend/internal/gamesengine"

type ChessAction = gamesengine.ChessAction
type ChessPosition = gamesengine.ChessPosition

var gameLimits = gamesengine.Limits

func gi(v any) int                                             { return gamesengine.Int(v) }
func isQuickGame(kind string) bool                             { return gamesengine.IsQuickGame(kind) }
func startGameEngine(kind string, n int, settings M, now int64) M { return gamesengine.Start(kind, n, settings, now) }
func gameAct(kind string, s M, seat int, a, settings M, now int64) { gamesengine.Act(kind, s, seat, a, settings, now) }
func gameTimeout(kind string, s, settings M, now int64)        { gamesengine.Timeout(kind, s, settings, now) }
func gameDepart(kind string, s M, seat int, settings M, now int64) { gamesengine.Depart(kind, s, seat, settings, now) }
func gameProject(kind string, s M, seat int) M                 { return gamesengine.Project(kind, s, seat) }
func pokerJoin(s, settings M, index int)                       { gamesengine.PokerJoin(s, settings, index) }
func validateGameCreate(b M)                                   { gamesengine.ValidateGameCreate(b) }
func validateGameCommand(b M)                                  { gamesengine.ValidateGameCommand(b) }
func validateChessCreate(b M)                                  { gamesengine.ValidateChessCreate(b) }
func validateChessCommand(b M)                                 { gamesengine.ValidateChessCommand(b) }
func InitialChess(variant string) ChessPosition                { return gamesengine.InitialChess(variant) }
func LegalChess(p ChessPosition) []ChessAction                 { return gamesengine.LegalChess(p) }
func ApplyChess(p ChessPosition, a ChessAction) ChessPosition  { return gamesengine.ApplyChess(p, a) }
func chessAI(s ChessPosition, difficulty string) *ChessAction  { return gamesengine.ChessAI(s, difficulty) }
func chessCanMate(s ChessPosition, color int) bool             { return gamesengine.ChessCanMate(s, color) }
func chessCheck(s ChessPosition, color int) bool               { return gamesengine.ChessCheck(s, color) }
func chessOutcome(s ChessPosition) any                         { return gamesengine.ChessOutcome(s) }
func chessRepetition(s ChessPosition) int                      { return gamesengine.ChessRepetition(s) }
func chessSquare(i int) string                                 { return gamesengine.ChessSquare(i) }
func chessWinner(color int, reason string) string              { return gamesengine.ChessWinner(color, reason) }
func quickStart(kind string, n int, now int64) M               { return gamesengine.QuickStart(kind, n, now) }
func quickAction(kind string, s M, seat int, a M, now int64)   { gamesengine.QuickAction(kind, s, seat, a, now) }
func quickTimeout(kind string, s M, now int64)                 { gamesengine.QuickTimeout(kind, s, now) }
func quickProject(kind string, s M, seat int) M                { return gamesengine.QuickProject(kind, s, seat) }
var dominoTiles = gamesengine.DominoTiles
func gamePicture() M                                           { return gamesengine.GamePicture() }
func gameStroke(p M, v M)                                      { gamesengine.GameStroke(p, v) }
