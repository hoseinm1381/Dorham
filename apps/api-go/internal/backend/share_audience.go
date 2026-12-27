package backend

import "sort"

const audienceExpiry = 12000

// Watching is an ephemeral, authenticated subscription to a current voice-room share.
// Current voice members can see each live share's audience. The publisher fields
// remain available to clients that predate the room-wide view.
func (h *Hub) shareAudience(p *peer, body M) M {
	Strict(body, "requestId", "watching")
	var picked []string
	if raw, exists := body["watching"]; exists {
		items, ok := raw.([]any)
		Check(ok && len(items) <= 3, 400, "VALIDATION", "Invalid watched screens.")
		for _, item := range items {
			id, ok := item.(string)
			Check(ok && len(id) > 0 && len(id) <= 80, 400, "VALIDATION", "Invalid watched screen.")
			picked = append(picked, id)
		}
	}
	now := Now()
	db := h.a.DB
	membership := db.One("SELECT channel_id,epoch FROM voice_members WHERE user_id=? AND socket_id=? AND heartbeat>=?", p.uid, p.id, now-30000)
	channel := Str(membership, "channel_id")
	if channel != "" && serviceAttempt(func() { h.a.Service.Channel(db, p.uid, channel) }) != nil {
		channel = ""
	}
	valid := make(map[string]bool)
	roomViewers := map[string][]string{}
	var own string
	if channel != "" {
		for _, share := range db.All("SELECT l.id,l.user_id FROM share_leases l JOIN voice_members v ON v.channel_id=l.channel_id AND v.user_id=l.user_id WHERE l.channel_id=? AND l.expires_at>=? AND v.heartbeat>=?", channel, now, now-30000) {
			id := Str(share, "id")
			roomViewers[id] = []string{}
			if Str(share, "user_id") == p.uid {
				own = id
				continue
			}
			for _, requested := range picked {
				if requested == id {
					valid[id] = true
				}
			}
		}
	}
	p.mu.Lock()
	p.screenWatching, p.screenWatchingUntil = valid, now+audienceExpiry
	p.screenWatchingEpoch = Str(membership, "epoch")
	p.mu.Unlock()
	h.checkControlViewer(p)
	if len(roomViewers) > 0 {
		members := db.All("SELECT user_id,socket_id,epoch FROM voice_members WHERE channel_id=? AND heartbeat>=?", channel, now-30000)
		for _, member := range members {
			h.mu.RLock()
			viewer := h.peers[Str(member, "socket_id")]
			h.mu.RUnlock()
			if viewer == nil || viewer.uid != Str(member, "user_id") {
				continue
			}
			viewer.mu.Lock()
			if viewer.screenWatchingUntil >= now && viewer.screenWatchingEpoch == Str(member, "epoch") {
				for id := range viewer.screenWatching {
					if current, ok := roomViewers[id]; ok {
						roomViewers[id] = append(current, viewer.uid)
					}
				}
			}
			viewer.mu.Unlock()
		}
		for _, viewers := range roomViewers {
			sort.Strings(viewers)
		}
	}
	viewers := roomViewers[own]
	if viewers == nil {
		viewers = []string{}
	}
	pointers := []string{}
	if channel != "" && (len(valid) > 0 || own != "") {
		for _, share := range db.All("SELECT l.id,v.socket_id,v.epoch FROM share_leases l JOIN voice_members v ON v.user_id=l.user_id AND v.channel_id=l.channel_id WHERE l.channel_id=? AND l.expires_at>=?", channel, now) {
			id := Str(share, "id")
			if (valid[id] || id == own) && h.pointerEnabled(share, id) {
				pointers = append(pointers, id)
			}
		}
	}
	return M{"shareId": own, "viewers": viewers, "roomViewers": roomViewers, "pointers": pointers}
}
