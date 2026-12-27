package backend

import (
	"encoding/json"
	"math"
	"strings"
	"testing"
	"time"

	"github.com/gorilla/websocket"
)

func TestShareControlOverSocket(t *testing.T) {
	a, srv := integrationApp(t)
	user, _, hostSession, _ := integrationSession(a, true)
	guest, _, viewerSession, _ := integrationSession(a, true)
	space := Str(a.Service.CreateServer(user, ID(), "Control"), "id")
	channel := Str(a.DB.One("SELECT id FROM channels WHERE server_id=? AND kind='voice'", space), "id")
	a.DB.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,'member',?)", space, guest, Now())
	call := func(s *websocket.Conn, event string, body M) M {
		t.Helper()
		result := voiceSocketAction(t, s, event, body)
		if !Bool(result, "ok") {
			t.Fatalf("%s: %v", event, result["error"])
		}
		return Obj(result["data"])
	}
	join := func(token string) *websocket.Conn {
		t.Helper()
		socket, ok := integrationSocket(t, srv.URL, "capacitor://localhost", "", M{"token": token})
		if !ok {
			t.Fatal("socket rejected")
		}
		call(socket, "voice:join", M{"channelId": channel, "eligible": true})
		return socket
	}
	host, viewer := join(hostSession), join(viewerSession)
	id := Str(Obj(call(host, "share:start", M{"protocolVersion": 2})["lease"]), "id")
	call(viewer, "share:audience", M{"watching": []string{id}})
	call(host, "share:control", M{"id": id, "action": "enable"})
	request := call(viewer, "share:control", M{"id": id, "action": "request"})
	token := Str(request, "token")
	if token == "" || request["userId"] != guest {
		t.Fatal("invalid control request")
	}
	read := func(event string) M {
		t.Helper()
		host.SetReadDeadline(time.Now().Add(4 * time.Second))
		for {
			_, data, err := host.ReadMessage()
			if err != nil {
				t.Fatal(err)
			}
			if !strings.HasPrefix(string(data), "42[") {
				continue
			}
			var packet []any
			if err = json.Unmarshal(data[2:], &packet); err != nil {
				t.Fatal(err)
			}
			if len(packet) > 1 && packet[0] == event {
				if len(packet) != 2 {
					t.Fatal("control event marked for replay on reconnect")
				}
				return Obj(packet[1])
			}
		}
	}
	if got := read("share:control"); got["state"] != "pending" || got["token"] != token {
		t.Fatal("request was not delivered to sharer")
	}
	call(host, "share:control", M{"id": id, "action": "accept", "keyboard": true, "token": token})
	input := M{"id": id, "token": token, "kind": "text", "text": "ژ"}
	call(viewer, "share:input", input)
	if got := read("share:input"); got["text"] != "ژ" || got["userId"] != guest || got["token"] != token || got["id"] != id {
		t.Fatal("input not received by sharer")
	}
	call(viewer, "share:audience", M{"watching": []string{}})
	if got := read("share:control"); got["state"] != "available" || got["token"] != nil {
		t.Fatal("control did not end after unwatch")
	}
	if Bool(voiceSocketAction(t, viewer, "share:input", input), "ok") {
		t.Fatal("stale input accepted")
	}
}

func controlFixture(t *testing.T) (*Hub, *peer, *peer, *peer) {
	t.Helper()
	g, _, _ := gamesTestFixture(t)
	h := g.a.Hub
	db := g.a.DB
	db.Run("UPDATE voice_members SET heartbeat=?", Now())
	db.Run("INSERT INTO share_leases(id,user_id,channel_id,expires_at) VALUES('screen','a','voice',?)", Now()+30000)
	for _, uid := range []string{"a", "b", "c", "d"} {
		p := &peer{id: "socket-" + uid, uid: uid}
		h.peers[p.id] = p
		if uid == "b" || uid == "c" {
			h.shareAudience(p, M{"watching": []any{"screen"}})
		}
	}
	return h, h.peers["socket-a"], h.peers["socket-b"], h.peers["socket-c"]
}

func controlBody(action string) M { return M{"action": action, "id": "screen"} }

func startControl(t *testing.T, h *Hub, host, viewer *peer, keyboard bool) string {
	t.Helper()
	h.shareControl(host, controlBody("enable"))
	pending := h.shareControl(viewer, controlBody("request"))
	token := Str(pending, "token")
	active := h.shareControl(host, M{"id": "screen", "action": "accept", "keyboard": keyboard, "token": token})
	if token == "" || active["state"] != "active" || Num(active, "rev") <= Num(pending, "rev") || Bool(active, "keyboard") != keyboard {
		t.Fatal(active)
	}
	return token
}

func TestShareControlConsentAndPrivacy(t *testing.T) {
	h, host, viewer, other := controlFixture(t)
	status := func(p *peer) M { return h.shareControl(p, controlBody("status")) }
	if status(viewer)["state"] != "off" {
		t.Fatal("default enabled")
	}
	gamesExpectError(t, "CONTROL_DISABLED", func() { h.shareControl(viewer, controlBody("request")) })
	gamesExpectError(t, "FORBIDDEN", func() { h.shareControl(viewer, controlBody("enable")) })
	h.shareControl(host, controlBody("enable"))
	gamesExpectError(t, "NOT_WATCHING", func() { h.shareControl(h.peers["socket-d"], controlBody("request")) })
	pending := h.shareControl(viewer, controlBody("request"))
	token := Str(pending, "token")
	if token == "" || pending["state"] != "pending" || status(host)["token"] != token || status(host)["userId"] != viewer.uid || status(host)["username"] != "b" {
		t.Fatal(pending)
	}
	if s := status(other); s["token"] != nil || s["userId"] != nil || s["name"] != nil || s["username"] != nil || s["state"] != "busy" {
		t.Fatal(s)
	}
	gamesExpectError(t, "CONTROL_BUSY", func() { h.shareControl(other, controlBody("request")) })
	accept := M{"action": "accept", "id": "screen", "token": token}
	gamesExpectError(t, "FORBIDDEN", func() { h.shareControl(viewer, accept) })
	gamesExpectError(t, "CONTROL_EXPIRED", func() { h.shareControl(host, Merge(accept, M{"token": "wrong"})) })
	click := M{"id": "screen", "token": token, "kind": "click", "x": 0.1, "y": 0.2}
	gamesExpectError(t, "CONTROL_EXPIRED", func() { h.shareInput(viewer, click) })
	active := h.shareControl(host, accept)
	if active["state"] != "active" || Bool(active, "keyboard") || Num(active, "rev") <= Num(pending, "rev") {
		t.Fatal(active)
	}
	h.shareInput(viewer, click)
	gamesExpectError(t, "CONTROL_EXPIRED", func() { h.shareInput(other, click) })
	gamesExpectError(t, "CONTROL_EXPIRED", func() { h.shareInput(viewer, Merge(click, M{"token": "old"})) })
	gamesExpectError(t, "FORBIDDEN", func() { h.shareInput(viewer, M{"id": "screen", "kind": "text", "text": "a", "token": token}) })
	gamesExpectError(t, "FORBIDDEN", func() { h.shareControl(host, Merge(accept, M{"keyboard": true})) })
	stop := M{"id": "screen", "action": "stop", "token": token}
	gamesExpectError(t, "CONTROL_EXPIRED", func() { h.shareControl(other, stop) })
	stopped := h.shareControl(viewer, stop)
	if stopped["state"] != "available" || Num(stopped, "rev") <= Num(active, "rev") {
		t.Fatal(stopped)
	}
	gamesExpectError(t, "CONTROL_EXPIRED", func() { h.shareInput(viewer, click) })
	gamesExpectError(t, "RATE_LIMIT", func() { h.shareControl(viewer, controlBody("request")) })
	next := h.shareControl(other, controlBody("request"))
	if next["token"] == token {
		t.Fatal("reused token")
	}
	gamesExpectError(t, "CONTROL_EXPIRED", func() { h.shareControl(host, accept) })
	h.shareControl(host, controlBody("disable"))
	if status(other)["state"] != "off" {
		t.Fatal("still enabled")
	}
}

func TestShareControlExpiry(t *testing.T) {
	for _, reason := range []string{"host-timeout", "viewer-timeout", "unwatch", "host-epoch", "viewer-epoch", "channel", "lease", "reconnect", "disconnect", "audience-timeout", "share-stop"} {
		t.Run(reason, func(t *testing.T) {
			h, host, v, _ := controlFixture(t)
			token := startControl(t, h, host, v, true)
			c := h.controls.byLease["screen"]
			heartbeat := M{"id": "screen", "token": token, "action": "heartbeat"}
			h.shareControl(v, heartbeat)
			h.shareControl(host, heartbeat)
			switch reason {
			case "host-timeout":
				c.hostUntil = Now()
			case "viewer-timeout":
				c.viewerUntil = Now()
			case "unwatch":
				h.shareAudience(v, M{"watching": []any{}})
				h.shareAudience(v, M{"watching": []any{"screen"}})
			case "host-epoch":
				h.a.DB.Run("UPDATE voice_members SET epoch=? WHERE user_id='a'", ID())
			case "viewer-epoch":
				h.a.DB.Run("UPDATE voice_members SET epoch=? WHERE user_id='b'", ID())
			case "channel":
				h.a.DB.Run("UPDATE voice_members SET channel_id='other' WHERE user_id='b'")
			case "lease":
				h.a.DB.Run("DELETE FROM share_leases")
			case "reconnect":
				h.peers[v.id] = &peer{id: v.id, uid: v.uid}
			case "disconnect":
				h.dropControls(v, false)
			case "audience-timeout":
				v.screenWatchingUntil = Now() - 1
			case "share-stop":
				h.dropControls(host, true)
			}
			gamesExpectError(t, "CONTROL_EXPIRED", func() { h.shareInput(v, M{"id": "screen", "token": token, "kind": "text", "text": "a"}) })
			if c.active || c.token != "" {
				t.Fatal("retained grant")
			}
		})
	}
}

func TestShareControlRequestDeadline(t *testing.T) {
	h, host, v, _ := controlFixture(t)
	h.shareControl(host, controlBody("enable"))
	token := h.shareControl(v, controlBody("request"))["token"]
	c := h.controls.byLease["screen"]
	until := c.viewerUntil
	h.shareControl(v, M{"id": "screen", "action": "heartbeat", "token": token})
	if until != c.viewerUntil {
		t.Fatal("viewer extended pending request")
	}
	c.viewerUntil = Now()
	gamesExpectError(t, "CONTROL_EXPIRED", func() { h.shareControl(host, M{"id": "screen", "action": "accept", "token": token}) })
}

func TestShareControlInputValidation(t *testing.T) {
	h, host, v, _ := controlFixture(t)
	token := startControl(t, h, host, v, true)
	input := func(b M) { h.shareInput(v, Merge(b, M{"id": "screen", "token": token, "requestId": ID()})) }
	for _, body := range []M{
		{"kind": "text", "text": "ک"}, {"kind": "key", "key": "Backspace"},
		{"kind": "move", "x": 0, "y": 1}, {"kind": "right", "x": 1, "y": 0}, {"kind": "scroll", "x": 0.25, "y": 0.75, "delta": -1},
	} {
		input(body)
	}
	for _, body := range []M{
		{"kind": "move", "x": math.NaN(), "y": 1}, {"kind": "click", "x": true, "y": 1}, {"kind": "click", "x": 1.1, "y": 0}, {"kind": "right", "x": 0},
		{"kind": "text", "text": "aa"}, {"kind": "text", "text": "\n"}, {"kind": "key", "key": "Alt"}, {"kind": "key", "key": "Enter", "modifier": "Ctrl"},
		{"kind": "scroll", "x": 0, "y": 0, "delta": 6}, {"kind": "scroll", "x": 0, "y": 0, "delta": 0}, {"kind": "move", "x": 0, "y": 0, "text": "a"},
	} {
		gamesExpectError(t, "VALIDATION", func() { input(body) })
	}
	c := h.controls.byLease["screen"]
	c.inputs, c.inputWindow = 35, Now()
	gamesExpectError(t, "RATE_LIMIT", func() { input(M{"kind": "text", "text": "ک"}) })
}
