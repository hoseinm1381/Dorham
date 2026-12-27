package backend

import (
	"dorham.local/backend/internal/gamesengine"
	"log"
	"strings"
	"sync"
	"time"
)

// Games serializes engine lifecycle transitions; all persisted operations also
// use the shared DB transaction and mutation receipt so HTTP retries are safe.
type Games struct {
	a             *App
	mu            sync.Mutex
	aiMu          sync.Mutex
	aiClosed      bool
	stop          chan struct{}
	wake          chan struct{}
	wg            sync.WaitGroup
	once          sync.Once
	online        func(string) bool
	now           func() int64
	rates         map[string][2]int64
	observed      map[string]M
	chessObserved map[string]*ChessGame
	deadlineDirty map[string]bool
}

func NewGames(a *App) *Games {
	g := &Games{a: a, online: a.Hub.Online, now: gamesNow, stop: make(chan struct{}), wake: make(chan struct{}, 1), rates: map[string][2]int64{}, observed: map[string]M{}, chessObserved: map[string]*ChessGame{}}
	g.initialize()
	g.wg.Add(1)
	go g.loop()
	return g
}
func (g *Games) Close() {
	g.once.Do(func() {
		g.aiMu.Lock()
		g.aiClosed = true
		g.aiMu.Unlock()
		close(g.stop)
		g.wg.Wait()
		g.mu.Lock()
		g.mu.Unlock()
	})
}
func (g *Games) schedule() {
	select {
	case g.wake <- struct{}{}:
	default:
	}
}

func (g *Games) markGameDeadlineDirty(id string) {
	if g.deadlineDirty == nil {
		g.deadlineDirty = map[string]bool{}
	}
	g.deadlineDirty["game:"+id] = true
	g.schedule()
}
func (g *Games) markChessDeadlineDirty(id string) {
	if g.deadlineDirty == nil {
		g.deadlineDirty = map[string]bool{}
	}
	g.deadlineDirty["chess:"+id] = true
	g.schedule()
}

// Observations contain only fields needed for deadline scheduling and directory
// change detection. Pictures/albums, private game data and permission decisions
// stay out of this cache; transitions always load the persisted full state.
func gameObservation(s M) M {
	seats := []any{}
	for _, p := range gameSeats(s) {
		seats = append(seats, M{"id": p["id"], "left": false})
	}
	var state any
	if s["state"] != nil {
		engine := Obj(s["state"])
		state = M{"phase": engine["phase"], "deadline": engine["deadline"]}
	}
	return M{"id": s["id"], "status": s["status"], "hostId": s["hostId"], "kind": s["kind"], "createdAt": s["createdAt"], "updatedAt": s["updatedAt"], "pausedUntil": s["pausedUntil"], "seats": seats, "state": state}
}
func (g *Games) nearest() (nearest int64) {
	defer func() {
		if e := recover(); e != nil {
			log.Printf("game deadline query: %v", e)
			nearest = g.now() + 1000
		}
	}()
	g.mu.Lock()
	defer g.mu.Unlock()
	// Drawing changes wake this timer up to twenty times a second. The observed
	// snapshots are already updated after committed transitions; scheduling must
	// not reload/decode every drawing album just to read its deadline. Lightweight
	// ID reads retain FK-cascade cleanup and recover a cold cache without caching
	// any authorization decision. Actual due transitions still reload inside Tx.
	seenGames := map[string]bool{}
	for _, r := range g.a.DB.All("SELECT id,updated_at FROM game_sessions WHERE status<>'finished'") {
		id := S(r["id"])
		state := g.observed[id]
		if state == nil || g.deadlineDirty["game:"+id] || N(state["updatedAt"]) != N(r["updated_at"]) {
			row := g.a.DB.One("SELECT state FROM game_sessions WHERE id=? AND status<>'finished'", id)
			if row == nil {
				delete(g.deadlineDirty, "game:"+id)
				continue
			}
			state = gameObservation(Obj(Parse(S(row["state"]))))
			g.observed[id] = state
			delete(g.deadlineDirty, "game:"+id)
		}
		seenGames[id] = true
		d := gameDeadline(state)
		if nearest == 0 || d < nearest {
			nearest = d
		}
	}
	for id := range g.observed {
		if !seenGames[id] {
			delete(g.observed, id)
			delete(g.deadlineDirty, "game:"+id)
		}
	}
	seenChess := map[string]bool{}
	for _, r := range g.a.DB.All("SELECT id,updated_at FROM chess_games WHERE status<>'finished'") {
		id := S(r["id"])
		c := g.chessObserved[id]
		if c == nil || g.deadlineDirty["chess:"+id] || c.UpdatedAt != N(r["updated_at"]) {
			row := g.a.DB.One("SELECT state FROM chess_games WHERE id=? AND status<>'finished'", id)
			if row == nil {
				delete(g.deadlineDirty, "chess:"+id)
				continue
			}
			c = &ChessGame{}
			gameDecode(Parse(S(row["state"])), c)
			g.chessObserved[id] = c
			delete(g.deadlineDirty, "chess:"+id)
		}
		seenChess[id] = true
		d := chessDeadline(c)
		if nearest == 0 || d < nearest {
			nearest = d
		}
	}
	for id := range g.chessObserved {
		if !seenChess[id] {
			delete(g.chessObserved, id)
			delete(g.deadlineDirty, "chess:"+id)
		}
	}
	for key := range g.deadlineDirty {
		if strings.HasPrefix(key, "game:") && !seenGames[strings.TrimPrefix(key, "game:")] || strings.HasPrefix(key, "chess:") && !seenChess[strings.TrimPrefix(key, "chess:")] {
			delete(g.deadlineDirty, key)
		}
	}
	return nearest
}
func (g *Games) loop() {
	defer g.wg.Done()
	for {
		select {
		case <-g.stop:
			return
		default:
		}
		nearest := g.nearest()
		var timer *time.Timer
		var ch <-chan time.Time
		if nearest != 0 {
			wait := nearest - g.now()
			if wait < 1 {
				wait = 1
			}
			timer = time.NewTimer(time.Duration(wait) * time.Millisecond)
			ch = timer.C
		}
		select {
		case <-g.stop:
			if timer != nil {
				timer.Stop()
			}
			return
		case <-g.wake:
			if timer != nil {
				timer.Stop()
			}
		case <-ch:
			func() {
				defer func() {
					if e := recover(); e != nil {
						log.Printf("game timer: %v", e)
						select {
						case <-g.stop:
						case <-time.After(time.Second):
						}
					}
				}()
				g.mu.Lock()
				defer g.mu.Unlock()
				g.tick()
			}()
		}
	}
}
func (g *Games) requireVoice(tx *DB, uid, channel string) M {
	c := g.a.Service.Channel(tx, uid, channel)
	Check(S(c["kind"]) == "voice" && tx.One("SELECT user_id FROM voice_members WHERE user_id=? AND channel_id=?", uid, channel) != nil, 403, "VOICE_REQUIRED", "Join this voice channel to play or watch.")
	return c
}
func gameSeats(s M) []M {
	out := []M{}
	for _, v := range Arr(s["seats"]) {
		p := Obj(v)
		if !B(p["left"]) {
			out = append(out, p)
		}
	}
	return out
}
func gameSeat(s M, uid string) int {
	for i, v := range Arr(s["seats"]) {
		p := Obj(v)
		if S(p["id"]) == uid && !B(p["left"]) {
			return i
		}
	}
	return -1
}
func (g *Games) load(tx *DB, id string) M {
	r := tx.One("SELECT state FROM game_sessions WHERE id=?", id)
	Check(r != nil, 404, "NOT_FOUND", "Game not found.")
	return Obj(Parse(S(r["state"])))
}
func (g *Games) save(tx *DB, s M, roster bool) {
	s["updatedAt"] = g.now()
	state := JSON(s)
	Check(len(state) <= 768*1024, 413, "CAPACITY", "This game has reached its drawing limit.")
	tx.Run("INSERT INTO game_sessions(id,server_id,channel_id,host_id,kind,status,updated_at,state) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET host_id=excluded.host_id,status=excluded.status,updated_at=excluded.updated_at,state=excluded.state", s["id"], s["serverId"], s["channelId"], s["hostId"], s["kind"], s["status"], s["updatedAt"], state)
	if roster {
		tx.Run("DELETE FROM game_players WHERE game_id=?", s["id"])
		for _, p := range gameSeats(s) {
			tx.Run("INSERT INTO game_players(game_id,user_id) VALUES(?,?)", s["id"], p["id"])
		}
	}
	// Invalidation is safe before commit: nearest cannot pass the lifecycle
	// mutex until this transaction completes, then reloads committed data. A
	// rollback only causes one harmless reread, never a phantom deadline.
	g.markGameDeadlineDirty(S(s["id"]))
}
func (g *Games) allowed(tx *DB, uid string, s M) {
	g.a.Service.Member(tx, uid, S(s["serverId"]))
	if gameSeat(s, uid) < 0 {
		g.requireVoice(tx, uid, S(s["channelId"]))
	}
}
func (g *Games) summary(s M, uid string) M {
	return M{"id": s["id"], "channelId": s["channelId"], "kind": s["kind"], "hostId": s["hostId"], "hostName": s["hostName"], "status": s["status"], "players": len(gameSeats(s)), "maxPlayers": Obj(s["settings"])["maxPlayers"], "minPlayers": gamesengine.Limits[S(s["kind"])][0], "paused": N(s["pausedUntil"]) != 0, "seated": gameSeat(s, uid) >= 0}
}
func gameJoinable(s M) bool {
	return S(s["status"]) == "waiting" || (S(s["status"]) == "playing" && S(s["kind"]) == "poker" && S(Obj(s["state"])["phase"]) == "between")
}
