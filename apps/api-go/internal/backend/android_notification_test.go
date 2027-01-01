package backend

import (
	"net/http"
	"testing"
)

func TestAndroidStopAlertsOnlyRevokesCurrentCredential(t *testing.T) {
	a, _ := integrationApp(t)
	user, session, _, _ := integrationSession(a, true)
	create := func(token string) string {
		id := ID()
		a.DB.Run("INSERT INTO notification_devices(id,user_id,session_id,installation_id,token_hash,created_at) VALUES(?,?,?,?,?,?)", id, user, session, ID(), Hash(token), Now())
		return id
	}
	old, current, other := Token(), Token(), Token()
	id, otherID := create(old), create(other)
	a.DB.Run("UPDATE notification_devices SET token_hash=? WHERE id=?", Hash(current), id)
	stop := func(token string, expected int) {
		t.Helper()
		result := integrationHTTP(a, "POST", "/api/v1/notifications/unregister", "", token, "", "", M{})
		if result.Code != expected {
			t.Fatalf("unexpected status %d: %s", result.Code, result.Body.String())
		}
	}
	stop(old, http.StatusUnauthorized)
	stop(current, http.StatusOK)
	stop(current, http.StatusUnauthorized)
	if a.DB.One("SELECT id FROM notification_devices WHERE id=?", id) != nil ||
		a.DB.One("SELECT id FROM notification_devices WHERE id=?", otherID) == nil {
		t.Fatal("wrong registration removed")
	}
}
