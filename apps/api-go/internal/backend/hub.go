package backend

import (
	sio "github.com/zishang520/socket.io/servers/socket/v3"
	sioTypes "github.com/zishang520/socket.io/v3/pkg/types"
	"log"
	"net/http"
	"sync"
	"time"
)

// PeerLatency mirrors the exact JSON wire format of connection:latencies entries.
type PeerLatency struct {
	UserID       string `json:"userId"`
	Milliseconds *int64 `json:"milliseconds"`
	MeasuredAt   *int64 `json:"measuredAt"`
}

type peer struct {
	socket                                            *sio.Socket
	id, uid, session                                  string
	mu                                                sync.Mutex
	eventMu                                           sync.Mutex
	voiceChannel, gameWatching, directoryKey, roomKey string
	gameVersion                                       string
	gameView                                          M
	voiceEpoch                                        string
	voiceRecoverable                                  bool
	voiceNativeKeepalive                              bool
	screenWatching                                    map[string]bool
	screenWatchingEpoch                               string
	screenWatchingUntil                               int64
	pointerLease, pointerEpoch                        string
	pointerAt                                         int64
	controlRequestAt                                  int64
	preview                                           sharePreview
	previewAt                                         int64
	windowStart                                       int64
	eventCount                                        int
	latency                                           *PeerLatency
	probing                                           bool
}
type Hub struct {
	a                 *App
	server            *sio.Server
	mu                sync.RWMutex
	peers             map[string]*peer
	capacity          instanceCapacity
	voiceResumeKey    string
	detachedVoice     map[string]detachedVoice
	voiceRefresh      revisionFlight
	closed            bool
	workWG            sync.WaitGroup
	loopWG            sync.WaitGroup
	metricMu          sync.Mutex
	chatDelivery      [len(chatDeliveryBuckets)]int64
	connectionSamples int64
	concealmentTotal  int64
	freezeTotal       int64
	actions           map[string]M
	disconnects       map[string]int64
	maintenance       M
	directCalls       directCalls
	controls          shareControls
}

func NewHub(a *App) *Hub {
	opts := sio.DefaultServerOptions()
	opts.SetCors(&sioTypes.Cors{Origin: func(origin string) bool { return a.allowed(origin) }, Credentials: true, Methods: []string{"GET", "POST"}})
	opts.SetMaxHttpBufferSize(128 * 1024)
	// Detect silent loss within 20s, before a 30s voice lease can expire.
	opts.SetPingInterval(10 * time.Second)
	opts.SetPingTimeout(10 * time.Second)
	recovery := &sio.ConnectionStateRecovery{}
	recovery.SetMaxDisconnectionDuration(120000)
	recovery.SetSkipMiddlewares(false)
	opts.SetConnectionStateRecovery(recovery)
	return &Hub{a: a, server: sio.NewServer(nil, opts), peers: map[string]*peer{}, capacity: readCapacity(a.DB, a.C), voiceResumeKey: Token(), detachedVoice: map[string]detachedVoice{}}
}

func (h *Hub) updateCapacity(capacity instanceCapacity) {
	h.mu.Lock()
	defer h.mu.Unlock()
	if capacity.Revision > h.capacity.Revision {
		h.capacity = capacity
	}
}

func (h *Hub) Register() {
	h.a.Route("POST", "/api/v1/voice/native-heartbeat", false, h.nativeVoiceHeartbeat)
	h.a.Mux.Handle("/socket.io/", h.server.ServeHandler(nil))
	h.server.Use(func(s *sio.Socket, next func(*sio.ExtendedError)) {
		h.mu.Lock()
		if h.closed {
			h.mu.Unlock()
			next(sio.NewExtendedError("Server is shutting down.", nil))
			return
		}
		h.workWG.Add(1)
		h.mu.Unlock()
		defer h.workWG.Done()
		defer func() {
			if v := recover(); v != nil {
				next(sio.NewExtendedError(RecoverError(v).Message, nil))
			}
		}()
		handshake := s.Handshake()
		auth := Obj(handshake.Auth)
		raw := Str(auth, "token")
		if raw == "" {
			req := &http.Request{Header: handshake.Headers.Header()}
			if c, e := req.Cookie("dorham_session"); e == nil {
				raw = c.Value
			}
		}
		u, session := h.a.resolveSession(raw)
		Check(u != nil && !Bool(u, "must_change_password"), 401, "UNAUTHENTICATED", "Please sign in and replace any temporary password.")
		if Str(auth, "token") == "" {
			Check(Equal(Str(auth, "csrf"), Str(session, "csrf")), 403, "CSRF", "Invalid session proof.")
		}
		uid := Str(u, "id")
		h.mu.RLock()
		full := int64(len(h.peers)) >= h.capacity.Connections
		h.mu.RUnlock()
		Check(!full, 409, "CAPACITY", "This instance is at its online capacity.")
		s.SetData(&peer{socket: s, id: string(s.Id()), uid: uid, session: Str(session, "id"), windowStart: Now()})
		next(nil)
	})
	h.server.On("connection", func(args ...any) {
		s := args[0].(*sio.Socket)
		p, ok := s.Data().(*peer)
		if !ok {
			s.Disconnect(true)
			return
		}
		h.mu.Lock()
		if h.closed {
			h.mu.Unlock()
			s.Disconnect(true)
			return
		}
		if int64(len(h.peers)) >= h.capacity.Connections {
			h.mu.Unlock()
			s.Emit("capacity", M{"message": "Online capacity reached."})
			s.Disconnect(true)
			return
		}
		h.peers[p.id] = p
		h.workWG.Add(1)
		h.mu.Unlock()
		defer h.workWG.Done()
		h.emit("presence", M{"userId": p.uid, "online": true})
		h.safe(func() { h.a.Games.Presence(p.uid, true) })
		h.handlers(p)
		s.On("disconnect", func(reason ...any) {
			label := "unknown"
			if len(reason) > 0 {
				label = S(reason[0])
			}
			h.recordDisconnect(label)
			h.disconnected(p, label)
		})
		h.spawnProbe(p)
	})
	h.a.Route("GET", "/api/v1/presence", true, func(r *Request) any { return M{"online": h.Users(), "latencies": h.latencies()} })
	h.loopWG.Add(2)
	go h.controlLoop()
	go h.latencyLoop()
}
func (h *Hub) snapshot() []*peer {
	h.mu.RLock()
	defer h.mu.RUnlock()
	out := make([]*peer, 0, len(h.peers))
	for _, p := range h.peers {
		out = append(out, p)
	}
	return out
}
func (h *Hub) Users() []string {
	out := []string{}
	seen := map[string]bool{}
	for _, p := range h.snapshot() {
		if !seen[p.uid] {
			seen[p.uid] = true
			out = append(out, p.uid)
		}
	}
	return out
}
func (h *Hub) Online(uid string) bool {
	for _, p := range h.snapshot() {
		if p.uid == uid {
			return true
		}
	}
	return false
}
func (h *Hub) Viewers() []M {
	out := []M{}
	for _, p := range h.snapshot() {
		p.mu.Lock()
		out = append(out, M{"socketId": p.id, "userId": p.uid, "sessionId": p.session, "channelId": p.voiceChannel, "voiceEpoch": p.voiceEpoch, "voiceChannel": p.voiceChannel, "gameWatching": p.gameWatching})
		p.mu.Unlock()
	}
	return out
}
func (h *Hub) SessionForSocket(id string) string {
	h.mu.RLock()
	defer h.mu.RUnlock()
	if p := h.peers[id]; p != nil {
		return p.session
	}
	return ""
}
func (h *Hub) EmitSocket(id, event string, payload any) {
	h.mu.RLock()
	p := h.peers[id]
	h.mu.RUnlock()
	if p != nil {
		_ = p.socket.Emit(event, payload)
	}
}
func (h *Hub) EmitUser(uid, event string, payload any) {
	for _, p := range h.snapshot() {
		if p.uid == uid {
			_ = p.socket.Emit(event, payload)
		}
	}
}
func (h *Hub) emit(event string, payload any) {
	for _, p := range h.snapshot() {
		_ = p.socket.Emit(event, payload)
	}
}
func (h *Hub) valid(p *peer) {
	if !voiceSessionActive(h.a.DB, p.session, Now()) {
		p.socket.Disconnect(true)
		Fail(401, "UNAUTHENTICATED", "Session expired.")
	}
}
func (h *Hub) DisconnectInvalid() {
	for _, p := range h.snapshot() {
		func() {
			defer func() {
				if r := recover(); r != nil {
					if _, isAPI := r.(APIError); !isAPI {
						log.Printf("dorham: hub session validation panic: %s", safePanicSummary(r))
					}
				}
			}()
			h.valid(p)
		}()
	}
	h.checkDetachedVoice()
}
func (h *Hub) DisconnectSession(id string) {
	for _, p := range h.snapshot() {
		if p.session == id {
			p.socket.Disconnect(true)
		}
	}
	h.cancelDetachedVoice(id)
	h.maintainDirectCalls()
}
func (h *Hub) safe(fn func()) {
	defer func() {
		if v := recover(); v != nil {
			log.Printf("realtime cleanup failed: %T", v)
		}
	}()
	fn()
}
func (h *Hub) disconnected(p *peer, reason string) {
	p.mu.Lock()
	detached := detachedVoice{uid: p.uid, session: p.session, channel: p.voiceChannel, epoch: p.voiceEpoch, until: Now() + 30000, native: p.voiceNativeKeepalive}
	preserveVoice := p.voiceRecoverable && detached.epoch != "" && transientVoiceDisconnect(reason)
	p.mu.Unlock()
	h.mu.Lock()
	if h.peers[p.id] != p {
		h.mu.Unlock()
		return
	}
	delete(h.peers, p.id)
	if h.closed {
		h.mu.Unlock()
		return
	}
	if preserveVoice {
		h.detachedVoice[detached.epoch] = detached
	}
	h.workWG.Add(1)
	h.mu.Unlock()
	defer h.workWG.Done()
	h.safe(func() {
		if !preserveVoice && detached.native && detached.epoch != "" && reason == "server namespace disconnect" {
			// An expired access token can close the WebView socket while the Android
			// foreground service is still in the authenticated call.
			if h.a.DB.One("SELECT id FROM sessions WHERE id=? AND native=1 AND access_expires<?", detached.session, Now()) != nil &&
				nativeVoiceSessionActive(h.a.DB, detached.uid, detached.session, Now()) {
				preserveVoice = true
				h.mu.Lock()
				if !h.closed {
					h.detachedVoice[detached.epoch] = detached
				}
				h.mu.Unlock()
			}
		}
		h.dropControls(p, false)
		h.directCallDisconnected(p, reason)
		if preserveVoice && !detached.native {
			h.a.Service.holdVoice(detached, p.id)
		}
		if !preserveVoice && h.a.DB.One("SELECT channel_id FROM voice_members WHERE socket_id=?", p.id) != nil {
			h.a.Service.VoiceAction(p.uid, p.id, "leave")
		}
		if !h.Online(p.uid) {
			h.emit("presence", M{"userId": p.uid, "online": false})
			h.a.Games.Presence(p.uid, false)
		}
		h.a.Games.ReconcileVoice()
	})
}
func (h *Hub) Close() {
	h.mu.Lock()
	h.closed = true
	h.mu.Unlock()
	h.workWG.Wait()
	h.loopWG.Wait()
	done := make(chan struct{})
	h.server.Close(func(error) { close(done) })
	select {
	case <-done:
	case <-time.After(5 * time.Second):
	}
	h.mu.Lock()
	h.peers = map[string]*peer{}
	h.mu.Unlock()
}
func (h *Hub) Notify(kind string, payload any) {
	b := Obj(payload)
	switch kind {
	case "conversation:event":
		audience := h.a.Service.ConversationAudience(h.Viewers(), Str(b, "conversationId"))
		for _, id := range audience {
			h.EmitSocket(id, kind, payload)
		}
	case "voice:move":
		id := Str(b, "socketId")
		h.mu.RLock()
		p := h.peers[id]
		h.mu.RUnlock()
		if p != nil {
			p.mu.Lock()
			p.voiceChannel = ""
			p.voiceEpoch = ""
			p.voiceRecoverable = false
			p.mu.Unlock()
			h.EmitSocket(id, "voice:move", M{"channelId": b["channelId"]})
		}
	case "voice:changed", "voice:state:changed":
		h.refreshVoice()
		if kind == "voice:changed" {
			h.a.Games.ReconcileVoice()
			h.a.Media.Synchronize()
		}
	default:
		h.emit(kind, payload)
	}
}
func (h *Hub) musicChanged(channel string) {
	h.refreshVoice()
	for _, viewer := range h.Viewers() {
		if Str(viewer, "channelId") == channel {
			h.EmitSocket(Str(viewer, "socketId"), "music:changed", M{"channelId": channel})
		}
	}
}

func (h *Hub) refreshVoice() {
	h.mu.Lock()
	if h.closed {
		h.mu.Unlock()
		return
	}
	h.workWG.Add(1)
	h.mu.Unlock()
	defer h.workWG.Done()
	h.voiceRefresh.Run(h.refreshVoicePass)
}
func (h *Hub) refreshVoicePass() {
	started := Now()
	updates := h.a.Service.VoiceSnapshot(h.Viewers())
	for _, update := range updates {
		id := Str(update, "socketId")
		h.mu.RLock()
		p := h.peers[id]
		h.mu.RUnlock()
		if p == nil {
			continue
		}
		directoryKey := JSON(update["directory"])
		p.mu.Lock()
		sendDirectory := p.directoryKey != directoryKey
		p.directoryKey = directoryKey
		p.mu.Unlock()
		if sendDirectory {
			h.EmitSocket(id, "voice:directory", update["directory"])
		}
		room, exists := update["room"]
		if !exists {
			continue
		}
		if room == nil {
			p.mu.Lock()
			epoch := Str(update, "voiceEpoch")
			if p.voiceEpoch != epoch || p.voiceChannel != Str(update, "channelId") {
				p.mu.Unlock()
				continue
			}
			p.voiceChannel = ""
			p.voiceEpoch = ""
			p.voiceRecoverable = false
			p.roomKey = ""
			p.preview = sharePreview{}
			p.mu.Unlock()
			_ = p.socket.Emit("voice:removed", M{"epoch": epoch})
			continue
		}
		r := Merge(Obj(room))
		shares := []any{}
		for _, v := range Arr(r["shares"]) {
			x := Merge(Obj(v))
			delete(x, "expiresAt")
			shares = append(shares, x)
		}
		r["shares"] = shares
		key := JSON(r)
		p.mu.Lock()
		changed := p.roomKey != key
		p.roomKey = key
		if p.preview.lease != "" && p.preview.storedAt < started && Str(r, "channelId") == p.voiceChannel && p.preview.epoch == p.voiceEpoch {
			active := false
			for _, share := range shares {
				if Str(Obj(share), "id") == p.preview.lease {
					active = true
					break
				}
			}
			if !active {
				p.preview = sharePreview{}
			}
		}
		p.mu.Unlock()
		if changed {
			h.EmitSocket(id, "voice:room", room)
		}
	}
}
