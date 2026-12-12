package backend

import (
	"crypto/hmac"
	"crypto/sha256"
	"encoding/base64"
	"strings"
)

// A lost Set-Cookie response must not strand the browser. Until the replacement
// cookie arrives on an authenticated request, the old one retains its original
// expiry. Concurrent tabs retrying the same cookie receive the same replacement.
// Native and browser sessions have disjoint hash formats. No cookie is stored.
const webPrefix = "w1."

func browserCandidate(old, nonce string) string {
	mac := hmac.New(sha256.New, []byte(old))
	mac.Write([]byte("Dorham web renewal v1\x00" + nonce))
	return webPrefix + nonce + "." + base64.RawURLEncoding.EncodeToString(mac.Sum(nil))
}
func pendingWebHash(candidate string) string {
	if len(candidate) != 90 || !strings.HasPrefix(candidate, webPrefix) || candidate[46] != '.' {
		return ""
	}
	return webPrefix + candidate[3:46] + "." + Hash(candidate)
}

func (a *App) stageWebRenewal(r *Request) string {
	raw := a.rawToken(r.R)
	return a.DB.Tx(func(tx *DB) any {
		now := Now()
		s := tx.One("SELECT refresh_hash FROM sessions WHERE id=? AND access_hash=? AND native=0 AND expires_at>=? AND access_expires>=?", r.Session["id"], Hash(raw), now, now)
		Check(s != nil, 409, "SESSION_CHANGED", "A different tab already renewed this session. Please retry.")
		prior := Str(s, "refresh_hash")
		if len(prior) == 111 && strings.HasPrefix(prior, webPrefix) {
			candidate := browserCandidate(raw, prior[3:46])
			if Equal(pendingWebHash(candidate), prior) {
				return candidate
			}
		}
		candidate := browserCandidate(raw, Token())
		tx.Run("UPDATE sessions SET refresh_hash=? WHERE id=? AND native=0", pendingWebHash(candidate), r.Session["id"])
		return candidate
	}).(string)
}

func (a *App) confirmWebRenewal(raw string) bool {
	hash := pendingWebHash(raw)
	if hash == "" {
		return false
	}
	return a.DB.Tx(func(tx *DB) any {
		now := Now()
		row := tx.One("SELECT s.id FROM sessions s JOIN users u ON s.user_id=u.id WHERE s.refresh_hash=? AND s.native=0 AND s.access_expires>=? AND s.expires_at>=? AND u.banned=0 AND u.deleted_at IS NULL", hash, now, now)
		if row != nil {
			// The first use commits this rotation. Replays use the regular
			// access lookup and cannot extend the session or revive old data.
			until := now + 30*86400000
			tx.Run("UPDATE sessions SET access_hash=?,refresh_hash=NULL,access_expires=?,expires_at=?,last_seen=? WHERE id=? AND refresh_hash=?", Hash(raw), until, until, now, row["id"], hash)
			return true
		}
		// Another request may have committed between lookup and lock.
		return tx.One("SELECT id FROM sessions WHERE access_hash=? AND native=0", Hash(raw)) != nil
	}).(bool)
}
