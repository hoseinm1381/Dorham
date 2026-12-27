package kit

import (
	"encoding/json"
	"errors"
	"sync"
	"sync/atomic"
	"testing"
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
	// ASCII: 5 units, Persian "سلام": 4 units, surrogate-pair emoji "😀": 2 UTF-16 code units.
	if TextLen("hello") != 5 {
		t.Fatalf("expected 5, got %d", TextLen("hello"))
	}
	if TextLen("سلام") != 4 {
		t.Fatalf("expected 4, got %d", TextLen("سلام"))
	}
	if TextLen("😀") != 2 {
		t.Fatalf("expected 2 UTF-16 units for emoji, got %d", TextLen("😀"))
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
