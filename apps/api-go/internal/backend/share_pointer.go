package backend

func (h *Hub) pointerPeer(id string) *peer {
	h.mu.RLock()
	defer h.mu.RUnlock()
	return h.peers[id]
}

func (h *Hub) pointerEnabled(owner M, lease string) bool {
	p := h.pointerPeer(Str(owner, "socket_id"))
	if p == nil {
		return false
	}
	p.mu.Lock()
	defer p.mu.Unlock()
	return p.pointerLease == lease && p.pointerEpoch == Str(owner, "epoch")
}

func (h *Hub) pointerContext(p *peer, id string) (member, owner M) {
	now := Now()
	member = h.a.DB.One("SELECT channel_id,epoch FROM voice_members WHERE user_id=? AND socket_id=? AND heartbeat>=?", p.uid, p.id, now-30000)
	Check(member != nil, 403, "NOT_IN_VOICE", "Join voice first.")
	owner = h.a.DB.One("SELECT v.user_id,v.socket_id,v.epoch FROM share_leases l JOIN voice_members v ON v.user_id=l.user_id AND v.channel_id=l.channel_id WHERE l.id=? AND l.channel_id=? AND l.expires_at>=? AND v.heartbeat>=?", id, member["channel_id"], now, now-30000)
	Check(owner != nil, 404, "SHARE_ENDED", "This screen share has ended.")
	return
}

func (h *Hub) pointerViewers(channel, lease string, send func(*peer)) {
	for _, member := range h.a.DB.All("SELECT socket_id,epoch FROM voice_members WHERE channel_id=? AND heartbeat>=?", channel, Now()-30000) {
		viewer := h.pointerPeer(Str(member, "socket_id"))
		if viewer == nil {
			continue
		}
		if viewer.watchesPointer(lease, Str(member, "epoch")) {
			send(viewer)
		}
	}
}

func (p *peer) watchesPointer(lease, epoch string) bool {
	p.mu.Lock()
	defer p.mu.Unlock()
	return p.screenWatchingUntil >= Now() && p.screenWatchingEpoch == epoch && p.screenWatching[lease]
}

func (h *Hub) pointerPolicy(p *peer, b M) M {
	Strict(b, "requestId", "leaseId", "enabled")
	id := VString(b, "leaseId", 1, 80, false)
	enabled := VBool(b, "enabled")
	member, owner := h.pointerContext(p, id)
	Check(Str(owner, "socket_id") == p.id, 403, "FORBIDDEN", "Only the sharer can allow pointers.")
	p.mu.Lock()
	p.pointerLease, p.pointerEpoch = "", ""
	if enabled {
		p.pointerLease, p.pointerEpoch = id, Str(member, "epoch")
	}
	p.mu.Unlock()
	event := M{"leaseId": id, "enabled": enabled}
	h.EmitSocket(p.id, "share:pointer-policy", event)
	h.pointerViewers(Str(member, "channel_id"), id, func(viewer *peer) { h.EmitSocket(viewer.id, "share:pointer-policy", event) })
	return event
}

func (h *Hub) sendPointer(p *peer, b M) M {
	Strict(b, "requestId", "leaseId", "x", "y")
	id := VString(b, "leaseId", 1, 80, false)
	x, y := VInt(b, "x", 0, 10000), VInt(b, "y", 0, 10000)
	member, owner := h.pointerContext(p, id)
	Check(h.pointerEnabled(owner, id), 403, "POINTER_DISABLED", "The sharer has turned off live pointers.")
	isOwner := p.id == Str(owner, "socket_id")
	Check(isOwner || p.watchesPointer(id, Str(member, "epoch")), 403, "NOT_WATCHING", "Open the stream before pointing.")
	now := Now()
	p.mu.Lock()
	limited := now-p.pointerAt < 350
	if !limited {
		p.pointerAt = now
	}
	p.mu.Unlock()
	Check(!limited, 429, "RATE_LIMIT", "Wait a moment before pointing again.")
	display := h.a.DB.One("SELECT display_name FROM users WHERE id=?", p.uid)
	event := M{"leaseId": id, "x": x, "y": y, "name": S(display["display_name"])}
	if !isOwner {
		h.EmitSocket(Str(owner, "socket_id"), "share:pointer", event)
	}
	h.pointerViewers(Str(member, "channel_id"), id, func(viewer *peer) {
		if viewer.id != p.id {
			h.EmitSocket(viewer.id, "share:pointer", event)
		}
	})
	return event
}
