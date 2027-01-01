package backend

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/gorilla/websocket"
)

func TestDirectCallTransientRecovery(t *testing.T) {
	sfu := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { _, _ = w.Write([]byte("{}")) }))
	defer sfu.Close()
	a, server := integrationApp(t, func(c *Config) {
		c.MediaTransport, c.LivekitURL, c.LivekitAPIURL = "livekit", "wss://voice.example", sfu.URL
		c.LivekitKey, c.LivekitSecret, c.MediaAdmissionSecret = "test-key", "test-secret", "test-gate"
	})
	caller, sid, access, _ := integrationSession(a, true)
	callee, _, other, _ := integrationSession(a, true)
	cv := Str(a.Service.DM(caller, ID(), callee), "id")
	connect := func(access string) *websocket.Conn {
		s, ok := integrationSocket(t, server.URL, "capacitor://localhost", "", M{"token": access})
		if !ok {
			t.Fatal("socket rejected")
		}
		return s
	}
	action := func(s *websocket.Conn, b M, code string) M {
		t.Helper()
		r := voiceSocketAction(t, s, "dm:call", b)
		if B(r["ok"]) != (code == "") || Str(Obj(r["error"]), "code") != code {
			t.Fatalf("unexpected %s result, expected %s: %v", Str(b, "action"), code, r["error"])
		}
		return Obj(r["data"])
	}
	readState := func(s *websocket.Conn, phase string) M {
		s.SetReadDeadline(time.Now().Add(3 * time.Second))
		for {
			_, p, err := s.ReadMessage()
			if err != nil {
				t.Fatal(err)
			}
			if !strings.HasPrefix(string(p), "42[") {
				continue
			}
			var event []any
			if json.Unmarshal(p[2:], &event) == nil && len(event) > 1 && event[0] == directCallEvent && Str(Obj(event[1]), "phase") == phase {
				return Obj(event[1])
			}
		}
	}
	first, second := connect(access), connect(other)
	start := func() (string, string) {
		action(first, M{"action": "start", "conversationId": cv, "recoverable": true}, "")
		id := Str(readState(second, "incoming"), "id")
		action(second, M{"action": "accept", "id": id, "recoverable": true}, "")
		tok := Str(readState(first, "active"), "resumeToken")
		if tok == "" {
			t.Fatal("no active call ticket")
		}
		return id, tok
	}
	id, token := start()
	ticket := M{"action": "resume", "id": id, "resumeToken": token}
	action(second, ticket, "CALL_ENDED")
	action(connect(access), M{"action": "resume", "id": id}, "CALL_ENDED")
	wrongSession := Token()
	a.DB.Run("INSERT INTO sessions(id,user_id,access_hash,csrf,native,access_expires,expires_at,created_at) VALUES(?,?,?,?,?,?,?,?)", ID(), caller, Hash(wrongSession), Token(), 1, Now()+600000, Now()+3600000, Now())
	action(connect(wrongSession), ticket, "CALL_ENDED")
	drop := func(s *websocket.Conn) {
		s.Close()
		deadline := time.Now().Add(2 * time.Second)
		for time.Now().Before(deadline) {
			a.Hub.directCalls.mu.Lock()
			call := a.Hub.directCalls.byID[id]
			held := call != nil && call.from.until > Now()
			a.Hub.directCalls.mu.Unlock()
			if held {
				return
			}
			time.Sleep(5 * time.Millisecond)
		}
		t.Fatal("call did not enter grace")
	}
	drop(first)
	a.Hub.maintainDirectCalls()
	if !a.Hub.admitDirectCall(callee, id) {
		t.Fatal("other endpoint lost media during grace")
	}
	first = connect(access)
	for range 2 {
		resumed := action(first, ticket, "")
		if Str(resumed, "id") != id || Str(resumed, "phase") != "active" {
			t.Fatal("incorrect active call state")
		}
	}
	action(first, M{"action": "credentials", "id": id}, "")
	drop(first)
	first = connect(access)
	a.Hub.directCalls.mu.Lock()
	a.Hub.directCalls.byID[id].from.until = Now() - 1
	a.Hub.directCalls.mu.Unlock()
	action(first, ticket, "CALL_ENDED")
	a.Hub.maintainDirectCalls()
	if a.Hub.directCallBusy(caller) {
		t.Fatal("expired call still busy")
	}
	id, token = start()
	drop(first)
	a.DB.Run("DELETE FROM sessions WHERE id=?", sid)
	a.Hub.DisconnectSession(sid)
	if a.Hub.directCallBusy(callee) {
		t.Fatal("logged out call retained")
	}
}

func TestVoiceHoldAndHeartbeatRepair(t *testing.T) {
	a, server := integrationApp(t)
	uid, sid, access, _ := integrationSession(a, true)
	space := Str(a.Service.CreateServer(uid, ID(), "Recovery"), "id")
	channel := Str(a.DB.One("SELECT id FROM channels WHERE server_id=? AND kind='voice'", space), "id")
	s, ok := integrationSocket(t, server.URL, "capacitor://localhost", "", M{"token": access})
	if !ok {
		t.Fatal("socket rejected")
	}
	action := func(event string, b M) M {
		t.Helper()
		r := voiceSocketAction(t, s, event, b)
		if !B(r["ok"]) {
			t.Fatalf("%s: %v", event, r["error"])
		}
		return Obj(r["data"])
	}
	join := action("voice:join", M{"channelId": channel, "eligible": true, "recoverable": true})
	epoch := Str(join, "epoch")
	socket := Str(a.DB.One("SELECT socket_id FROM voice_members WHERE user_id=?", uid), "socket_id")
	lease := Str(Obj(action("share:start", M{"protocolVersion": 2, "includeAudio": true})["lease"]), "id")
	for _, fields := range []M{{"epoch": ID(), "leaseId": lease}, {"epoch": epoch, "leaseId": ID()}} {
		if !B(action("share:stop", fields)["stale"]) {
			t.Fatal("accepted stale stop")
		}
	}
	a.DB.Run("UPDATE voice_members SET heartbeat=? WHERE user_id=?", Now()-23000, uid)
	a.DB.Run("UPDATE share_leases SET expires_at=? WHERE user_id=?", Now()+7000, uid)
	now := Now()
	d := detachedVoice{uid: uid, channel: channel, session: sid, epoch: epoch, until: now + 30000}
	a.Service.holdVoice(d, socket)
	if N(a.DB.One("SELECT heartbeat FROM voice_members WHERE user_id=?", uid)["heartbeat"]) < now || N(a.DB.One("SELECT expires_at FROM share_leases WHERE user_id=?", uid)["expires_at"]) < now+30000 {
		t.Fatal("shortened recovery window")
	}
	action("voice:heartbeat", M{"epoch": epoch, "muted": true, "deafened": true, "sharing": true})
	self := a.DB.One("SELECT muted,deafened FROM voice_members WHERE user_id=?", uid)
	if N(self["muted"]) != 1 || N(self["deafened"]) != 1 {
		t.Fatal("heartbeat did not repair missed mute")
	}
	action("share:stop", M{"epoch": epoch, "leaseId": lease})
	if a.DB.One("SELECT id FROM share_leases WHERE user_id=?", uid) != nil {
		t.Fatal("lease not removed")
	}
	a.DB.Run("UPDATE voice_members SET heartbeat=? WHERE user_id=?", Now()-31000, uid)
	a.Service.holdVoice(d, socket)
	if N(a.DB.One("SELECT heartbeat FROM voice_members WHERE user_id=?", uid)["heartbeat"]) > Now()-30000 {
		t.Fatal("revived expired membership")
	}
}
