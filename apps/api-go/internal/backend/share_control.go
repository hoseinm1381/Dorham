package backend

import (
	"sync"
	"time"
	"unicode"
	"unicode/utf8"

	sio "github.com/zishang520/socket.io/servers/socket/v3"
)

// Grants never survive socket recovery, even when the voice lease survives.
// The shared mutex serializes input with acceptance, revocation and expiry.
type shareControls struct {
	sync.Mutex
	byLease map[string]*shareControl
	rev     int64
}
type shareControl struct {
	rev                                 int64
	id, channel, hostEpoch, viewerEpoch string
	host, viewer                        *peer
	token, name, username               string
	keyboard, active                    bool
	hostUntil, viewerUntil              int64
	inputWindow                         int64
	inputs                              int
}

func (c *shareControl) state(p *peer) M {
	event := M{"id": c.id, "state": "available", "rev": c.rev}
	switch {
	case c.host == nil:
		event["state"] = "off"
	case c.viewer == nil:
	case p != c.host && p != c.viewer:
		event["state"] = "busy"
	default:
		event["state"] = "pending"
		if c.active {
			event["state"] = "active"
		}
		event["token"], event["userId"], event["name"], event["keyboard"] = c.token, c.viewer.uid, c.name, c.keyboard
		event["username"] = c.username
	}
	return event
}

// A volatile single-socket broadcast avoids Socket.IO replaying old grants or
// keystrokes after reconnection. Do not mutate flags on the shared socket.
func (h *Hub) controlEmit(p *peer, event string, body M) {
	if p != nil && h.server != nil && h.pointerPeer(p.id) == p {
		_ = h.server.To(sio.Room(p.id)).Volatile().Emit(event, body)
	}
}

func (h *Hub) publishControl(c *shareControl) {
	h.controls.rev++
	c.rev = h.controls.rev
	h.controlEmit(c.host, "share:control", c.state(c.host))
	h.pointerViewers(c.channel, c.id, func(p *peer) {
		if p != c.host {
			h.controlEmit(p, "share:control", c.state(p))
		}
	})
}

func (h *Hub) revokeControl(c *shareControl, disable bool) {
	host, viewer, epoch := c.host, c.viewer, c.viewerEpoch
	*c = shareControl{id: c.id, channel: c.channel, host: host, hostEpoch: c.hostEpoch}
	if disable {
		delete(h.controls.byLease, c.id)
		c.host = nil
	}
	h.publishControl(c)
	if disable {
		h.controlEmit(host, "share:control", c.state(host))
	}
	// A removed viewer no longer necessarily appears in the audience.
	if viewer != nil && !viewer.watchesPointer(c.id, epoch) {
		h.controlEmit(viewer, "share:control", M{"id": c.id, "state": "off", "rev": c.rev})
	}
}

func (h *Hub) dropControls(p *peer, hostOnly bool) {
	h.controls.Lock()
	defer h.controls.Unlock()
	for _, c := range h.controls.byLease {
		if c.host == p || (!hostOnly && c.viewer == p) {
			h.revokeControl(c, c.host == p)
		}
	}
}
func (h *Hub) checkControlViewer(p *peer) {
	h.controls.Lock()
	defer h.controls.Unlock()
	for _, c := range h.controls.byLease {
		if c.viewer == p && !p.watchesPointer(c.id, c.viewerEpoch) {
			h.revokeControl(c, false)
		}
	}
}

// This runs both on the timer and before each input. A room move or a share
// that ended between two heartbeats must take effect before the next click.
func (h *Hub) currentControl(id string, now int64) *shareControl {
	c := h.controls.byLease[id]
	if c == nil {
		return nil
	}
	db := h.a.DB
	if h.pointerPeer(c.host.id) != c.host || db.One("SELECT 1 FROM share_leases l JOIN voice_members v ON l.user_id=v.user_id AND l.channel_id=v.channel_id WHERE l.id=? AND l.expires_at>=? AND v.channel_id=? AND v.user_id=? AND v.socket_id=? AND v.epoch=? AND v.heartbeat>=?", id, now, c.channel, c.host.uid, c.host.id, c.hostEpoch, now-30000) == nil {
		h.revokeControl(c, true)
		return nil
	}
	if p := c.viewer; p != nil && (now >= c.hostUntil || now >= c.viewerUntil || h.pointerPeer(p.id) != p || !p.watchesPointer(id, c.viewerEpoch) || db.One("SELECT 1 FROM voice_members WHERE user_id=? AND channel_id=? AND socket_id=? AND epoch=? AND heartbeat>=?", p.uid, c.channel, p.id, c.viewerEpoch, now-30000) == nil) {
		h.revokeControl(c, false)
	}
	return c
}

func (h *Hub) controlLoop() {
	defer h.loopWG.Done()
	ticker := time.NewTicker(time.Second)
	defer ticker.Stop()
	for {
		select {
		case <-h.a.stop:
			return
		case <-ticker.C:
			h.safe(func() {
				h.controls.Lock()
				defer h.controls.Unlock()
				for id := range h.controls.byLease {
					h.currentControl(id, Now())
				}
			})
		}
	}
}

func (h *Hub) shareControl(p *peer, b M) M {
	Strict(b, "requestId", "id", "action", "token", "keyboard")
	id := VString(b, "id", 1, 80, false)
	action := VEnum(b, "action", []string{"enable", "disable", "request", "accept", "stop", "heartbeat", "status"})
	h.controls.Lock()
	defer h.controls.Unlock()
	member, owner := h.pointerContext(p, id)
	isHost := Str(owner, "socket_id") == p.id && Str(owner, "user_id") == p.uid
	Check(h.pointerPeer(p.id) == p && (isHost || p.watchesPointer(id, Str(member, "epoch"))), 403, "NOT_WATCHING", "Open this share first.")
	now := Now()
	c := h.currentControl(id, now)
	switch action {
	case "enable", "disable":
		Check(isHost, 403, "FORBIDDEN", "Only the sharer can allow control requests.")
		if action == "disable" {
			if c != nil {
				h.revokeControl(c, true)
			}
			return M{"id": id, "state": "off", "rev": h.controls.rev}
		}
		if c == nil {
			if h.controls.byLease == nil {
				h.controls.byLease = map[string]*shareControl{}
			}
			c = &shareControl{id: id, channel: Str(member, "channel_id"), host: p, hostEpoch: Str(owner, "epoch")}
			h.controls.byLease[id] = c
			h.publishControl(c)
		}
	case "status":
		if c == nil {
			return M{"id": id, "state": "off", "rev": h.controls.rev}
		}
	case "request":
		Check(!isHost && c != nil, 403, "CONTROL_DISABLED", "Control requests are off.")
		Check(c.viewer == nil, 409, "CONTROL_BUSY", "Someone else is requesting or using control.")
		Check(now-p.controlRequestAt >= 5000, 429, "RATE_LIMIT", "Wait before requesting control again.")
		user := h.a.DB.One("SELECT display_name,username FROM users WHERE id=?", p.uid)
		p.controlRequestAt = now
		c.viewer, c.viewerEpoch, c.token = p, Str(member, "epoch"), Token()
		c.name, c.username = Str(user, "display_name"), Str(user, "username")
		c.hostUntil, c.viewerUntil = now+25000, now+25000
		h.publishControl(c)
	default:
		Check(c != nil && c.viewer != nil && (c.host == p || c.viewer == p) && Equal(c.token, Str(b, "token")), 403, "CONTROL_EXPIRED", "This control request has ended.")
		switch action {
		case "accept":
			Check(c.host == p && !c.active, 403, "FORBIDDEN", "Only the sharer can accept a pending request.")
			c.keyboard = VBool(b, "keyboard", true)
			c.active = true
			c.hostUntil, c.viewerUntil = now+10000, now+10000
			h.publishControl(c)
		case "heartbeat":
			if c.active {
				if p == c.host {
					c.hostUntil = now + 10000
				} else {
					c.viewerUntil = now + 10000
				}
			}
		case "stop":
			h.revokeControl(c, false)
		}
	}
	return c.state(p)
}

func controlCoordinate(b M, key string) float64 {
	switch b[key].(type) {
	case int, int64, float64:
	default:
		Fail(400, "VALIDATION", "A numeric coordinate is required.")
	}
	v := F(b[key])
	Check(v >= 0 && v <= 1, 400, "VALIDATION", "Coordinate outside the shared screen.")
	return v
}

func (h *Hub) shareInput(p *peer, b M) M {
	Strict(b, "requestId", "id", "token", "kind", "x", "y", "delta", "text", "key")
	id := VString(b, "id", 1, 80, false)
	kind := VEnum(b, "kind", []string{"move", "click", "right", "scroll", "text", "key"})
	h.controls.Lock()
	defer h.controls.Unlock()
	now := Now()
	c := h.currentControl(id, now)
	Check(c != nil && c.active && c.viewer == p && Equal(c.token, Str(b, "token")), 403, "CONTROL_EXPIRED", "You do not have control of this share.")
	if now-c.inputWindow >= 1000 {
		c.inputWindow, c.inputs = now, 0
	}
	c.inputs++
	Check(c.inputs <= 35, 429, "RATE_LIMIT", "Too many control events.")
	event := M{"id": id, "token": c.token, "kind": kind, "userId": p.uid, "rev": c.rev}
	switch kind {
	case "key", "text":
		Check(c.keyboard, 403, "FORBIDDEN", "Keyboard access was not granted.")
		if kind == "key" {
			Strict(b, "requestId", "id", "token", "kind", "key")
			event["key"] = VEnum(b, "key", []string{"Enter", "Backspace", "Tab", "Escape", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Delete", "Space"})
		} else {
			Strict(b, "requestId", "id", "token", "kind", "text")
			s := VString(b, "text", 1, 2, false)
			ch, n := utf8.DecodeRuneInString(s)
			Check(n == len(s) && ch != utf8.RuneError && unicode.IsPrint(ch), 400, "VALIDATION", "Only one printable character is allowed.")
			event["text"] = s
		}
	default:
		event["x"], event["y"] = controlCoordinate(b, "x"), controlCoordinate(b, "y")
		if kind == "scroll" {
			Strict(b, "requestId", "id", "token", "kind", "x", "y", "delta")
			delta := VInt(b, "delta", -5, 5)
			Check(delta != 0, 400, "VALIDATION", "Expected a scroll direction.")
			event["delta"] = delta
		} else {
			Strict(b, "requestId", "id", "token", "kind", "x", "y")
		}
	}
	h.controlEmit(c.host, "share:input", event)
	return M{"id": id}
}
