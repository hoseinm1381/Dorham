package backend

import (
	sio "github.com/zishang520/socket.io/servers/socket/v3"
	"time"
)

func (h *Hub) handle(p *peer, event string, fn func(M) any) {
	p.socket.On(event, func(args ...any) {
		if len(args) < 2 {
			return
		}
		ack, ok := args[len(args)-1].(sio.Ack)
		if !ok {
			return
		}
		h.mu.Lock()
		if h.closed {
			h.mu.Unlock()
			return
		}
		h.workWG.Add(1)
		h.mu.Unlock()
		defer h.workWG.Done()
		started := time.Now()
		failed := true
		defer func() { h.recordAction(event, time.Since(started), failed) }()
		p.eventMu.Lock()
		defer p.eventMu.Unlock()
		defer func() {
			if v := recover(); v != nil {
				e := RecoverError(v)
				if e.Status == 500 {
					e.Code = "INTERNAL"
					e.Message = "Real-time action failed."
				}
				ack([]any{M{"ok": false, "error": M{"code": e.Code, "message": e.Message}}}, nil)
			}
		}()
		b, is := args[0].(map[string]any)
		Check(is, 400, "VALIDATION", "Invalid real-time payload.")
		if Now()-p.windowStart > 10000 {
			p.windowStart = Now()
			p.eventCount = 0
		}
		p.eventCount++
		Check(p.eventCount <= 400, 429, "RATE_LIMIT", "Too many real-time actions.")
		h.valid(p)
		result := fn(b)
		failed = false
		ack([]any{M{"ok": true, "data": result}}, nil)
	})
}
func (h *Hub) handlers(p *peer) {
	s := h.a.Service
	h.handle(p, "dm:call", func(b M) any {
		Check(h.a.C.MediaTransport == "livekit", 409, "CALL_UNAVAILABLE", "Direct calls are unavailable on this server.")
		switch Str(b, "action") {
		case "start":
			h.startDirectCall(p, VString(b, "conversationId", 1, 80, false), B(b["recoverable"]))
		case "accept":
			h.acceptDirectCall(p, VString(b, "id", 1, 80, false), B(b["recoverable"]))
		case "resume":
			return h.resumeDirectCall(p, VString(b, "id", 1, 80, false), Str(b, "resumeToken"))
		case "credentials":
			return h.directCallCredentials(p, VString(b, "id", 1, 80, false))
		case "end":
			h.endDirectCall(p, VString(b, "id", 1, 80, false), Str(b, "resumeToken"))
		default:
			Fail(400, "VALIDATION", "Invalid direct call action.")
		}
		return M{}
	})
	h.handle(p, "message:send", func(raw M) any {
		b := CoreMessageBody(raw)
		return s.Send(p.uid, Str(b, "requestId"), Str(b, "conversationId"), Str(b, "content"), coreMessageReply(b), Strings(b["attachmentIds"]), Bool(b, "tts"), Obj(b["speech"]))
	})
	h.handle(p, "game:watch", func(b M) any {
		id := VString(b, "id", 1, 80, false)
		view := h.a.Games.View(p.uid, id, S(b["clientVersion"]))
		p.mu.Lock()
		p.gameWatching = id
		p.gameView, p.gameVersion = nil, S(b["clientVersion"])
		if B(b["deltas"]) {
			p.gameView = Obj(view)
		}
		p.mu.Unlock()
		return view
	})
	h.handle(p, "game:unwatch", func(b M) any {
		id := VString(b, "id", 1, 80, false)
		p.mu.Lock()
		if p.gameWatching == id {
			p.gameWatching = ""
			p.gameView = nil
		}
		p.mu.Unlock()
		return M{}
	})
	h.handle(p, "typing", func(b M) any {
		id := VString(b, "conversationId", 1, 80, false)
		active := VBool(b, "active")
		viewers := []M{}
		for _, v := range h.Viewers() {
			if Str(v, "socketId") != p.id {
				viewers = append(viewers, v)
			}
		}
		audience := s.ConversationAudience(viewers, id, p.uid)
		for _, sid := range audience {
			h.EmitSocket(sid, "typing", M{"conversationId": id, "active": active, "userId": p.uid})
		}
		return M{}
	})
	h.handle(p, "voice:transfer-target", func(b M) any {
		Strict(b, "requestId")
		return s.VoiceTransferTarget(p.uid, p.id)
	})
	h.handle(p, "voice:join", func(b M) any {
		channel := VString(b, "channelId", 1, 80, false)
		eligible := VBool(b, "eligible")
		recoverable := b["recoverable"] != nil && VBool(b, "recoverable")
		native := recoverable && B(b["nativeKeepalive"]) && nativeVoiceSessionActive(h.a.DB, p.uid, p.session, Now())
		transfer := ""
		if b["transferEpoch"] != nil {
			transfer = VString(b, "transferEpoch", 1, 80, false)
		}
		result := s.joinVoice(p.uid, p.id, channel, eligible, transfer, p.session)
		epoch := Str(result, "epoch")
		h.bindVoice(p, channel, epoch, recoverable, native)
		if !p.socket.Connected() {
			s.VoiceAction(p.uid, p.id, "leave", M{"epoch": epoch})
			Fail(401, "UNAUTHENTICATED", "Voice connection closed.")
		}
		if recoverable {
			result["resumeToken"] = h.voiceResumeToken(p, channel, epoch)
		}
		if native {
			result["nativeVoiceToken"] = p.session + "." + h.signNativeVoice(p.uid, p.session, channel, epoch)
		}
		return result
	})
	h.handle(p, "voice:resume", func(b M) any {
		channel, epoch := h.validateVoiceResume(p, b)
		result := s.ResumeVoice(p.uid, p.session, p.id, channel, epoch)
		native := B(b["nativeKeepalive"]) && nativeVoiceSessionActive(h.a.DB, p.uid, p.session, Now())
		h.bindVoice(p, channel, epoch, true, native)
		return result
	})
	h.handle(p, "voice:leave", func(b M) any {
		RID(b)
		result := M{}
		if b["resumeToken"] != nil {
			channel, epoch := h.validateVoiceResume(p, b)
			s.CancelVoiceResume(p.uid, channel, epoch)
		} else {
			result = s.VoiceAction(p.uid, p.id, "leave")
		}
		h.dropControls(p, false)
		p.mu.Lock()
		if b["epoch"] == nil || p.voiceEpoch == Str(b, "epoch") {
			p.voiceChannel = ""
			p.voiceEpoch = ""
			p.voiceRecoverable = false
			p.voiceNativeKeepalive = false
			p.preview = sharePreview{}
		}
		p.mu.Unlock()
		return result
	})
	h.handle(p, "voice:heartbeat", func(raw M) any {
		b := M{}
		for _, key := range []string{"eligible", "muted", "deafened", "sharing"} {
			if _, ok := raw[key]; ok {
				b[key] = VBool(raw, key)
			}
		}
		if raw["epoch"] != nil {
			b["epoch"] = VString(raw, "epoch", 1, 80, false)
		}
		result := s.VoiceAction(p.uid, p.id, "heartbeat", b)
		if room, ok := result["room"]; ok {
			h.EmitSocket(p.id, "voice:room", room)
		}
		return result
	})
	h.handle(p, "voice:state", func(b M) any {
		RID(b)
		VBool(b, "muted")
		VBool(b, "deafened")
		return s.VoiceAction(p.uid, p.id, "state", M{"muted": b["muted"], "deafened": b["deafened"], "epoch": b["epoch"]})
	})
	h.handle(p, "soundboard:play", func(b M) any { return h.a.playSound(p.uid, p.id, p.session, b) })
	h.handle(p, "share:start", func(b M) any {
		_, numeric := b["protocolVersion"].(float64)
		Check(numeric && Num(b, "protocolVersion") == 2, 428, "UPGRADE_REQUIRED", "Update Dorham to 0.5.0 before sharing your screen.")
		Strict(b, "requestId", "protocolVersion", "includeAudio", "height")
		rid := RID(b)
		audio := VBool(b, "includeAudio", true)
		height := VInt(b, "height", 1080, 1080, true)
		return s.Share(p.uid, p.id, rid, false, audio, height)
	})
	h.handle(p, "share:stop", func(b M) any {
		var epoch, lease string
		if b["epoch"] != nil {
			epoch = VString(b, "epoch", 1, 80, false)
		}
		if b["leaseId"] != nil {
			lease = VString(b, "leaseId", 1, 80, false)
		}
		result := s.share(p.uid, p.id, RID(b), true, false, epoch, lease)
		if B(result["stale"]) || h.a.DB.One("SELECT id FROM share_leases WHERE user_id=?", p.uid) != nil {
			return result
		}
		h.dropControls(p, true)
		p.mu.Lock()
		p.preview = sharePreview{}
		p.mu.Unlock()
		return result
	})
	h.handle(p, "share:preview", func(b M) any { return h.setSharePreview(p, b) })
	h.handle(p, "share:preview:get", func(b M) any { return h.getSharePreview(p, b) })
	h.handle(p, "share:audience", func(b M) any { return h.shareAudience(p, b) })
	h.handle(p, "share:pointer-policy", func(b M) any { return h.pointerPolicy(p, b) })
	h.handle(p, "share:pointer", func(b M) any { return h.sendPointer(p, b) })
	h.handle(p, "share:control", func(b M) any { return h.shareControl(p, b) })
	h.handle(p, "share:input", func(b M) any { return h.shareInput(p, b) })
	h.handle(p, "share:update", func(b M) any {
		Strict(b, "requestId", "leaseId", "expectedRevision", "frameRate", "includeAudio", "height")
		rid := RID(b)
		VString(b, "leaseId", 1, 80, false)
		VInt(b, "expectedRevision", 1, 9007199254740991)
		if _, ok := b["height"]; ok {
			height := VInt(b, "height", 720, 1080)
			Check(height == 720 || height == 1080, 400, "VALIDATION", "Invalid screen height.")
		}
		if _, ok := b["frameRate"]; ok {
			rate := VInt(b, "frameRate", 15, 30)
			Check(rate == 15 || rate == 30, 400, "VALIDATION", "Invalid frame rate")
		}
		if _, ok := b["includeAudio"]; ok {
			Check(!VBool(b, "includeAudio"), 400, "VALIDATION", "Audio may only be disabled")
		}
		return s.UpdateShare(p.uid, p.id, rid, b)
	})
	h.handle(p, "voice:sfu", func(b M) any {
		channel := VString(b, "channelId", 1, 80, false)
		if Str(b, "purpose") == "screenAudio" {
			return h.a.Media.ScreenAudioCredentials(p.uid, p.id, channel, VString(b, "leaseId", 1, 80, false))
		}
		return h.a.Media.Credentials(p.uid, p.id, channel)
	})
	h.handle(p, "voice:signal", func(b M) any { return h.signal(p, b) })
}
func (h *Hub) signal(p *peer, raw M) any {
	b := Clone(raw)
	channel := VString(b, "channelId", 1, 80, false)
	to := VString(b, "to", 1, 80, false)
	epoch := VString(b, "epoch", 1, 80, false)
	if value, ok := b["description"]; ok {
		d, yes := value.(map[string]any)
		Check(yes, 400, "VALIDATION", "Invalid description")
		VEnum(d, "type", []string{"offer", "answer", "pranswer", "rollback"})
		VString(d, "sdp", 0, 100000, false, true)
		b["description"] = corePick(d, "type", "sdp")
	}
	if value, ok := b["candidate"]; ok && value != nil {
		c, yes := value.(map[string]any)
		Check(yes, 400, "VALIDATION", "Invalid candidate")
		VString(c, "candidate", 0, 4096, false, true)
		for _, k := range []string{"sdpMid", "usernameFragment"} {
			if v, ok := c[k]; ok && v != nil {
				VString(c, k, 0, 128*1024, false)
			}
		}
		if v, ok := c["sdpMLineIndex"]; ok && v != nil {
			VInt(c, "sdpMLineIndex", -2147483648, 2147483647)
		}
		b["candidate"] = corePick(c, "candidate", "sdpMid", "sdpMLineIndex", "usernameFragment")
	}
	if value, ok := b["streams"]; ok {
		_, yes := value.([]any)
		Check(yes && len(Arr(value)) <= 3, 400, "VALIDATION", "Invalid streams")
		streams := []any{}
		for _, x := range Arr(value) {
			stream, yes := x.(map[string]any)
			Check(yes, 400, "VALIDATION", "Invalid stream")
			VString(stream, "streamId", 1, 80, false)
			VEnum(stream, "kind", []string{"audio", "screen"})
			VString(stream, "leaseId", 1, 80, false, true)
			streams = append(streams, corePick(stream, "streamId", "kind", "leaseId"))
		}
		b["streams"] = streams
	}
	if value, ok := b["subscription"]; ok {
		sub, yes := value.(map[string]any)
		Check(yes, 400, "VALIDATION", "Invalid subscription")
		VString(sub, "leaseId", 1, 80, false)
		VBool(sub, "enabled")
		b["subscription"] = corePick(sub, "leaseId", "enabled")
	}
	b = corePick(b, "channelId", "to", "epoch", "description", "candidate", "streams", "subscription")
	sender := h.a.DB.One("SELECT * FROM voice_members WHERE user_id=? AND socket_id=? AND channel_id=? AND epoch=?", p.uid, p.id, channel, epoch)
	Check(sender != nil, 403, "STALE_EPOCH", "Voice session is no longer current.")
	h.a.Service.Channel(h.a.DB, p.uid, channel)
	target := h.a.DB.One("SELECT * FROM voice_members WHERE user_id=? AND channel_id=?", to, channel)
	Check(target != nil, 404, "PEER_LEFT", "Peer left the room.")
	h.a.Service.Channel(h.a.DB, to, channel)
	for _, stream := range Arr(b["streams"]) {
		v := Obj(stream)
		if Str(v, "kind") == "screen" {
			Check(h.a.DB.One("SELECT id FROM share_leases WHERE id=? AND user_id=? AND channel_id=? AND expires_at>=?", v["leaseId"], p.uid, channel, Now()) != nil, 403, "SHARE_EXPIRED", "Screen-share authorization expired.")
		}
	}
	b["from"] = p.uid
	h.EmitSocket(Str(target, "socket_id"), "voice:signal", b)
	return M{}
}
func (h *Hub) spawnProbe(p *peer) {
	h.mu.RLock()
	if h.closed {
		h.mu.RUnlock()
		return
	}
	h.workWG.Add(1)
	h.mu.RUnlock()
	go func() {
		defer h.workWG.Done()
		h.probe(p)
	}()
}

func (h *Hub) probe(p *peer) {
	p.mu.Lock()
	if p.probing {
		p.mu.Unlock()
		return
	}
	p.probing = true
	p.mu.Unlock()
	start := time.Now()
	p.socket.Timeout(5*time.Second).EmitWithAck("connection:probe", M{"version": 1})(func(args []any, e error) {
		p.mu.Lock()
		p.probing = false
		if e != nil || len(args) == 0 || Num(Obj(args[0]), "version") != 1 {
			p.latency = nil
		} else {
			milliseconds := time.Since(start).Milliseconds()
			if milliseconds >= 0 && milliseconds <= 5000 {
				measuredAt := Now()
				p.latency = &PeerLatency{UserID: p.uid, Milliseconds: &milliseconds, MeasuredAt: &measuredAt}
			}
		}
		p.mu.Unlock()
		h.mu.RLock()
		closed := h.closed
		h.mu.RUnlock()
		if !closed {
			h.EmitSocket(p.id, "connection:latencies", h.latencies())
		}
	})
}
func (h *Hub) latencies() []PeerLatency {
	peers := h.snapshot()
	users := make(map[string]PeerLatency, len(peers))
	cutoff := Now() - 45000
	for _, p := range peers {
		prev, exists := users[p.uid]
		if !exists {
			prev = PeerLatency{UserID: p.uid}
			users[p.uid] = prev
		}
		p.mu.Lock()
		sample := p.latency
		p.mu.Unlock()
		if sample == nil || sample.MeasuredAt == nil || *sample.MeasuredAt < cutoff || sample.Milliseconds == nil {
			continue
		}
		if prev.Milliseconds == nil || *sample.Milliseconds < *prev.Milliseconds {
			users[p.uid] = *sample
		}
	}
	out := make([]PeerLatency, 0, len(users))
	for _, v := range users {
		out = append(out, v)
	}
	return out
}
func (h *Hub) latencyLoop() {
	defer h.loopWG.Done()
	ticker := time.NewTicker(15 * time.Second)
	defer ticker.Stop()
	for {
		select {
		case <-h.a.stop:
			return
		case <-ticker.C:
			h.DisconnectInvalid()
			for _, p := range h.snapshot() {
				h.spawnProbe(p)
			}
			h.emit("connection:latencies", h.latencies())
		}
	}
}
