package backend

import (
	"strings"
	"sync"
	"testing"
)

func TestWebRenewalSurvivesLostDeliveryAndTabs(t *testing.T) {
	a, _ := integrationApp(t)
	_, sid, old, csrf := integrationSession(a, false)
	renew := func(cookie string) string {
		w := integrationHTTP(a, "POST", "/api/v1/auth/renew", cookie, "", csrf, a.C.PublicURL, M{"requestId": ID(), "confirmDelivery": true})
		if w.Code != 200 {
			t.Errorf("renewal refused: %d", w.Code)
			return ""
		}
		cookies := w.Result().Cookies()
		if len(cookies) != 1 || !cookies[0].HttpOnly {
			t.Error("expected one HTTP-only replacement")
			return ""
		}
		return cookies[0].Value
	}
	probe := func(raw string) int { return integrationHTTP(a, "GET", "/api/v1/auth/me", raw, "", "", "", nil).Code }
	if w := integrationHTTP(a, "POST", "/api/v1/auth/renew", old, "", "", a.C.PublicURL, M{"requestId": ID(), "confirmDelivery": true}); w.Code != 403 {
		t.Fatalf("missing CSRF accepted: %d", w.Code)
	}
	before := N(a.DB.One("SELECT expires_at FROM sessions WHERE id=?", sid)["expires_at"])
	first := renew(old)
	if first == "" || first == old || pendingWebHash(first) == "" || probe(old) != 200 {
		t.Fatal("lost response retired the original session")
	}
	row := a.DB.One("SELECT access_hash,refresh_hash,expires_at FROM sessions WHERE id=?", sid)
	if N(row["expires_at"]) != before || Str(row, "access_hash") != Hash(old) || Str(row, "refresh_hash") != pendingWebHash(first) || strings.Contains(JSON(row), first) {
		t.Fatal("session changed before receipt or database contains the credential")
	}
	var wg sync.WaitGroup
	for range 4 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if renew(old) != first {
				t.Error("competing tabs received different credentials")
			}
		}()
	}
	wg.Wait()
	if probe(first[:47]+Token()) != 401 || probe(old) != 200 {
		t.Fatal("incorrect proof accepted or replaced session")
	}
	for range 4 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if probe(first) != 200 {
				t.Error("a simultaneous confirmation failed")
			}
		}()
	}
	wg.Wait()
	if probe(old) != 401 || probe(first) != 200 {
		t.Fatal("predecessor still active after committed rotation")
	}
	row = a.DB.One("SELECT access_hash,refresh_hash,expires_at FROM sessions WHERE id=?", sid)
	if Str(row, "access_hash") != Hash(first) || row["refresh_hash"] != nil || N(row["expires_at"]) <= before {
		t.Fatal("rotation did not commit")
	}
	second := renew(first)
	if second == first || second == "" {
		t.Fatal("did not rotate a second time")
	}
	logout := integrationHTTP(a, "POST", "/api/v1/auth/logout", first, "", csrf, a.C.PublicURL, M{"requestId": ID()})
	if logout.Code != 200 || probe(second) != 401 || probe(first) != 401 {
		t.Fatal("pending renewal resurrected an explicit sign-out")
	}
}

func TestWebRenewalRespectsExpiryAndAccountState(t *testing.T) {
	for _, scenario := range []string{"expired", "banned", "deleted", "native", "replaced"} {
		t.Run(scenario, func(t *testing.T) {
			a, _ := integrationApp(t)
			uid, sid, old, csrf := integrationSession(a, scenario == "native")
			r := integrationHTTP(a, "POST", "/api/v1/auth/renew", old, "", csrf, a.C.PublicURL, M{"requestId": ID(), "confirmDelivery": true})
			if scenario == "native" {
				if r.Code != 400 {
					t.Fatalf("native session used browser renewal: %d", r.Code)
				}
				return
			}
			next := r.Result().Cookies()[0].Value
			switch scenario {
			case "expired":
				a.DB.Run("UPDATE sessions SET expires_at=? WHERE id=?", Now()-1, sid)
			case "banned":
				a.DB.Run("UPDATE users SET banned=1 WHERE id=?", uid)
			case "deleted":
				a.DB.Run("UPDATE users SET deleted_at=? WHERE id=?", Now(), uid)
			case "replaced":
				if integrationHTTP(a, "POST", "/api/v1/auth/renew", old, "", csrf, a.C.PublicURL, M{"requestId": ID()}).Code != 200 {
					t.Fatal("legacy renewal failed")
				}
			}
			if integrationHTTP(a, "GET", "/api/v1/auth/me", next, "", "", "", nil).Code != 401 {
				t.Fatal("stale renewal accepted")
			}
		})
	}
}
