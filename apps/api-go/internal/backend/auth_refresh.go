package backend

import (
	"crypto/hmac"
	"crypto/sha256"
	"encoding/base64"
	"strconv"
)

// Recovering an interrupted rotation requires both the consumed token and
// the per-request secret kept in the native credential store. No replacement
// token is kept in the database.
func (a *App) recoverableRefresh(r *Request) any {
	Strict(r.Body, "requestId", "refreshToken", "retryProof")
	id := RID(r.Body)
	old := VString(r.Body, "refreshToken", 20, 512, false)
	proof := VString(r.Body, "retryProof", 43, 43, false)
	decoded, err := base64.RawURLEncoding.Strict().DecodeString(proof)
	Check(err == nil && len(decoded) == 32, 400, "VALIDATION", "Invalid refresh proof.")
	derive := func(purpose string) string {
		mac := hmac.New(sha256.New, []byte(old))
		_, _ = mac.Write([]byte("Dorham refresh v1\x00" + purpose + "\x00" + id + "\x00" + proof))
		return base64.RawURLEncoding.EncodeToString(mac.Sum(nil))
	}
	fingerprint, retry := Hash(old), Hash(id+"\x00"+proof)
	access, refresh := derive("access"), derive("refresh")
	result := a.DB.Tx(func(tx *DB) any {
		now := Now()
		if consumed := tx.One("SELECT session_id FROM used_refresh WHERE hash=?", fingerprint); consumed != nil {
			previous := tx.One("SELECT proof,retry_until FROM refresh_recovery WHERE hash=?", fingerprint)
			// A suspended or offline client can miss the response for longer than
			// the access TTL. Only the exact stored proof can recover the *current*
			// rotation. Never extend the session or resurrect a superseded token.
			if previous != nil && Equal(Str(previous, "proof"), retry) {
				if N(previous["retry_until"]) < now {
					return nil
				}
				session := tx.One("SELECT s.csrf,s.access_hash,s.access_expires,s.expires_at FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.id=? AND s.refresh_hash=? AND s.expires_at>=? AND s.native=1 AND u.banned=0 AND u.deleted_at IS NULL", consumed["session_id"], Hash(refresh), now)
				if session != nil {
					expires := N(session["access_expires"])
					if expires < now {
						// A fresh access token prevents revival of an expired bearer.
						expires = min(now+15*60000, N(session["expires_at"]))
						access = derive("recovery-" + strconv.FormatInt(expires, 10))
						tx.Run("UPDATE sessions SET access_hash=?,access_expires=?,last_seen=? WHERE id=?", Hash(access), expires, now, consumed["session_id"])
					} else if !Equal(Str(session, "access_hash"), Hash(access)) {
						access = derive("recovery-" + strconv.FormatInt(expires, 10))
						if !Equal(Str(session, "access_hash"), Hash(access)) {
							return nil
						}
					}
					return M{"accessToken": access, "refreshToken": refresh, "csrf": session["csrf"]}
				}
				return nil
			}
			tx.Run("DELETE FROM sessions WHERE id=?", consumed["session_id"])
			return nil
		}
		session := tx.One("SELECT s.* FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.refresh_hash=? AND s.native=1 AND s.expires_at>=? AND u.banned=0 AND u.deleted_at IS NULL", fingerprint, now)
		if session == nil {
			return nil
		}
		tx.Run("INSERT INTO used_refresh(hash,session_id,expires_at) VALUES(?,?,?)", fingerprint, session["id"], now+30*86400000)
		tx.Run("INSERT INTO refresh_recovery(hash,proof,retry_until) VALUES(?,?,?)", fingerprint, retry, now+30*86400000)
		tx.Run("UPDATE sessions SET access_hash=?,refresh_hash=?,access_expires=?,expires_at=?,last_seen=? WHERE id=?", Hash(access), Hash(refresh), now+15*60000, now+30*86400000, now, session["id"])
		return M{"accessToken": access, "refreshToken": refresh, "csrf": session["csrf"]}
	})
	Check(result != nil, 401, "REFRESH_INVALID", "Session expired. Sign in again.")
	return result
}
