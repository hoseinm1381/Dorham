package turn

import (
	"errors"
	"fmt"
	"net/http"
	"net/http/httptest"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func TestCloudflareTurnSingleFlightFilteringAndIsolation(t *testing.T) {
	var requests atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		requests.Add(1)
		if r.Header.Get("Authorization") != "Bearer test-secret" {
			t.Error("missing bearer authorization")
		}
		time.Sleep(5 * time.Millisecond)
		fmt.Fprint(w, `{"iceServers":[{"urls":["stun:stun.cloudflare.com:3478","turn:turn.cloudflare.com:3478?transport=udp","turn:evil.example:3478"],"username":"u1","credential":"c1"}]}`)
	}))
	defer srv.Close()

	client := NewClient("key-1", "test-secret")
	client.BaseURL = srv.URL
	client.HTTPClient = srv.Client()

	var wg sync.WaitGroup
	for i := 0; i < 8; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			rows, err := client.ForUser("alice")
			if err != nil {
				t.Errorf("unexpected error: %v", err)
				return
			}
			if len(rows) != 1 || len(rows[0].URLs) != 2 {
				t.Errorf("unexpected filtered ICE servers: %+v", rows)
			}
		}()
	}
	wg.Wait()
	if requests.Load() != 1 {
		t.Fatalf("expected 1 single-flight request, got %d", requests.Load())
	}

	// Mutating returned slice must not corrupt cached copy.
	rows, err := client.ForUser("alice")
	if err != nil {
		t.Fatal(err)
	}
	rows[0].Username = "mutated"
	rows[0].URLs[0] = "turn:mutated"
	again, err := client.ForUser("alice")
	if err != nil {
		t.Fatal(err)
	}
	if again[0].Username != "u1" || again[0].URLs[0] != "stun:stun.cloudflare.com:3478" {
		t.Fatalf("cached entry mutated: %+v", again[0])
	}
}

func TestCloudflareTurnRejectsMissingCredentialsAndRedirects(t *testing.T) {
	bad := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		fmt.Fprint(w, `{"iceServers":[{"urls":"turn:turn.cloudflare.com:3478"}]}`)
	}))
	defer bad.Close()

	client := NewClient("key-1", "super-secret")
	client.BaseURL = bad.URL
	client.HTTPClient = bad.Client()
	_, err := client.ForUser("bob")
	if !errors.Is(err, ErrUnavailable) {
		t.Fatalf("expected ErrUnavailable, got %v", err)
	}

	redir := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, "https://example.invalid/", http.StatusFound)
	}))
	defer redir.Close()
	client2 := NewClient("key-1", "super-secret")
	client2.BaseURL = redir.URL
	if _, err := client2.ForUser("carol"); !errors.Is(err, ErrUnavailable) {
		t.Fatalf("expected ErrUnavailable on redirect, got %v", err)
	}
}
