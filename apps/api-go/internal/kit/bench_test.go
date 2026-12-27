package kit

import "testing"

func BenchmarkCloneSmall(b *testing.B) {
	src := M{"userId": "u-12345", "milliseconds": int64(42), "measuredAt": int64(1735300000000)}
	b.ReportAllocs()
	for b.Loop() {
		_ = Clone(src)
	}
}

func BenchmarkCloneNested(b *testing.B) {
	src := M{
		"id":             "msg-987654321",
		"conversationId": "conv-12345",
		"content":        "سلام دوستان، این یک پیام نمونه برای تست سرعت است",
		"tts":            true,
		"reactions":      []any{M{"key": "thumbs_up", "users": []any{"u1", "u2", "u3"}}},
		"mentions":       []string{"u1", "u2"},
		"meta":           M{"voice": "khadijah", "epoch": int64(7)},
	}
	b.ReportAllocs()
	for b.Loop() {
		_ = Clone(src)
	}
}

func BenchmarkTextLenPersian(b *testing.B) {
	text := "سلام دوستان 👋 این یک متن فارسی و English برای تست UTF-16 است"
	b.ReportAllocs()
	for b.Loop() {
		_ = TextLen(text)
	}
}
