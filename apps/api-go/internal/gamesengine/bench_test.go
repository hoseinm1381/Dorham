package gamesengine

import "testing"

func BenchmarkChessLegalMoves(b *testing.B) {
	pos := InitialChess("standard")
	b.ReportAllocs()
	for b.Loop() {
		_ = LegalChess(pos)
	}
}
