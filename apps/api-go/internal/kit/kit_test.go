package kit

import (
	"encoding/json"
	"errors"
	"sync"
	"sync/atomic"
	"testing"
	"unicode/utf16"
)

func TestCoercionsAndJSONHelpers(t *testing.T) {
	if S(nil) != "" || S([]byte("ok")) != "ok" || S(json.Number("42")) != "42" || S(7) != "7" {
		t.Fatal("S coercion mismatch")
	}
	if F(int64(5)) != 5 || F(true) != 1 || F(false) != 0 || F("3.5") != 3.5 || N("9") != 9 {
		t.Fatal("F/N coercion mismatch")
	}
	if B(nil) || !B(true) || B("") || !B("x") || B(0) || !B(1) {
		t.Fatal("B coercion mismatch")
	}
	src := M{"a": "سلام", "n": 12, "nested": M{"ok": true}}
	cloned := Clone(src)
	cloned["a"] = "changed"
	if Str(src, "a") != "سلام" || Num(src, "n") != 12 || !Bool(Obj(src["nested"]), "ok") {
		t.Fatal("Clone mutated source or helpers failed")
	}
	merged := Merge(M{"a": 1, "b": 2}, M{"b": 3, "c": 4})
	if Num(merged, "a") != 1 || Num(merged, "b") != 3 || Num(merged, "c") != 4 {
		t.Fatalf("Merge mismatch: %v", merged)
	}
	if len(Arr([]string{"x", "y"})) != 2 || len(Strings([]any{"a", 2})) != 2 {
		t.Fatal("Arr/Strings mismatch")
	}
	if !Contains([]string{"a", "b"}, "b") || Contains([]string{"a", "b"}, "c") {
		t.Fatal("Contains mismatch")
	}
}

func TestTextLenUTF16Parity(t *testing.T) {
	samples := []string{
		"",
		"hello",
		"سلام",
		"سلام دوستان\u200c!",
		"😀",
		"👨‍👩‍👧‍👦",
		"Mixed فارسی + English + 🚀🎉",
		string([]byte{0xff, 0xfe, 'a'}),
	}
	for _, s := range samples {
		want := len(utf16.Encode([]rune(s)))
		if got := TextLen(s); got != want {
			t.Fatalf("TextLen(%q) = %d, want %d", s, got, want)
		}
	}
}

func TestCloneDeepIsolationAndNilSafety(t *testing.T) {
	if got := Clone(nil); got == nil || len(got) != 0 {
		t.Fatalf("Clone(nil) must return empty non-nil M, got %#v", got)
	}
	src := M{
		"nested": M{"k": "v"},
		"list":   []any{M{"x": 1}, "y"},
		"tags":   []string{"a", "b"},
		"rows":   []M{{"id": "1"}},
	}
	cp := Clone(src)
	Obj(cp["nested"])["k"] = "mutated"
	Obj(Arr(cp["list"])[0])["x"] = 99
	cp["tags"].([]string)[0] = "z"
	Obj(Arr(cp["rows"])[0])["id"] = "2"

	if Str(Obj(src["nested"]), "k") != "v" {
		t.Fatal("Clone shared nested map")
	}
	if Num(Obj(Arr(src["list"])[0]), "x") != 1 {
		t.Fatal("Clone shared []any element map")
	}
	if src["tags"].([]string)[0] != "a" {
		t.Fatal("Clone shared []string slice")
	}
	if Str(src["rows"].([]M)[0], "id") != "1" {
		t.Fatal("Clone shared []M element map")
	}
}

func TestCryptoAndRecoverError(t *testing.T) {
	id := ID()
	if !UUIDPattern.MatchString(id) {
		t.Fatalf("ID did not match UUIDPattern: %s", id)
	}
	if tok := Token(); len(tok) < 32 {
		t.Fatalf("Token too short: %d", len(tok))
	}
	if !Equal("secret", "secret") || Equal("secret", "other") {
		t.Fatal("Equal constant-time check failed")
	}
	if e := RecoverError(APIError{Status: 403, Code: "DENIED", Message: "no"}); e.Status != 403 || e.Code != "DENIED" {
		t.Fatalf("unexpected APIError recovery: %+v", e)
	}
	if e := RecoverError(errors.New("SQLITE_FULL: disk full")); e.Status != 507 || e.Code != "STORAGE_FULL" {
		t.Fatalf("unexpected SQLITE_FULL recovery: %+v", e)
	}
	if e := RecoverError(errors.New("UNIQUE constraint failed")); e.Status != 409 || e.Code != "CONFLICT" {
		t.Fatalf("unexpected CONSTRAINT recovery: %+v", e)
	}
	if e := RecoverError("unknown"); e.Status != 500 || e.Code != "INTERNAL" {
		t.Fatalf("unexpected generic recovery: %+v", e)
	}
}

func TestRevisionFlightCoalescesAndRecovers(t *testing.T) {
	var f RevisionFlight
	var runs atomic.Int32
	gate := make(chan struct{})
	started := make(chan struct{}, 1)

	var wg sync.WaitGroup
	wg.Add(2)
	go func() {
		defer wg.Done()
		f.Run(func() {
			if runs.Add(1) == 1 {
				started <- struct{}{}
				<-gate
			}
		})
	}()
	<-started
	go func() {
		defer wg.Done()
		f.Run(func() { runs.Add(1) })
	}()
	close(gate)
	wg.Wait()
	if runs.Load() < 1 || !f.Idle() || f.Requested() != 2 {
		t.Fatalf("unexpected flight state: runs=%d idle=%v req=%d", runs.Load(), f.Idle(), f.Requested())
	}
}
