package backend

import (
	"os"
	"path/filepath"
	"runtime"
	"sync"
	"testing"
)

func TestAppRepeatedStartupShutdownNoLeak(t *testing.T) {
	// Warm up one cycle so one-time package init goroutines don't skew delta.
	runCycle := func() {
		dir := t.TempDir()
		c := LoadConfig()
		c.DataDir = dir
		c.AttachmentDir = filepath.Join(dir, "attachments")
		c.DatabaseURL = ""
		c.RateLimit = false
		c.TTSKeepWarm = false
		a := NewApp(c)
		a.Close()
		// Calling Close twice must be idempotent.
		a.Close()
		if _, err := os.Stat(filepath.Join(dir, "instance.lock")); !os.IsNotExist(err) {
			t.Fatalf("instance.lock remained after shutdown: %v", err)
		}
	}

	runCycle()
	runtime.GC()
	before := runtime.NumGoroutine()

	for i := 0; i < 3; i++ {
		runCycle()
	}
	runtime.GC()
	after := runtime.NumGoroutine()
	if after > before+4 {
		t.Fatalf("goroutine leak across 3 startup/shutdown cycles: before=%d after=%d", before, after)
	}
}

func TestHubDisconnectedSafeAfterClose(t *testing.T) {
	// Even with a nil App/DB and a native peer disconnecting with "server namespace disconnect",
	// disconnected() must exit before touching DB once h.closed is true.
	p := &peer{
		id:                   "s-native",
		uid:                  "u-native",
		session:              "sess-1",
		voiceChannel:         "ch-1",
		voiceEpoch:           "ep-1",
		voiceNativeKeepalive: true,
	}
	h := &Hub{
		peers:         map[string]*peer{p.id: p},
		detachedVoice: map[string]detachedVoice{},
		closed:        true,
	}
	h.disconnected(p, "server namespace disconnect")
	if _, exists := h.peers[p.id]; exists {
		t.Fatal("expected disconnected peer to be removed from h.peers")
	}
}

func TestMusicCloseIdempotent(t *testing.T) {
	m := &Music{
		worker:    "stub",
		stop:      make(chan struct{}),
		processes: map[string]*musicProcess{},
	}
	m.close()
	m.close()
}

func TestConcurrentServiceReadsAndWrites(t *testing.T) {
	dir := t.TempDir()
	c := LoadConfig()
	c.DataDir = dir
	c.AttachmentDir = filepath.Join(dir, "attachments")
	c.DatabaseURL = ""
	c.RateLimit = false
	c.TTSKeepWarm = false
	a := NewApp(c)
	defer a.Close()

	// Seed owner, server, and 20 synthetic users.
	ownerID := ID()
	serverID := ID()
	textConvID := ID()
	voiceChID := ID()
	now := Now()
	a.DB.Tx(func(tx *DB) any {
		tx.Run("INSERT INTO users(id,username,display_name,password_hash,created_at) VALUES(?,?,?,?,?)", ownerID, "owner_conc", "Owner", "hash", now)
		tx.Run("INSERT INTO servers(id,name,owner_id,created_at) VALUES(?,?,?,?)", serverID, "ConcServer", ownerID, now)
		tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", serverID, ownerID, "owner", now)
		tx.Run("INSERT INTO conversations(id,kind,created_at) VALUES(?,?,?)", textConvID, "channel", now)
		tx.Run("INSERT INTO channels(id,server_id,name,kind,conversation_id,created_at) VALUES(?,?,?,?,?,?)", ID(), serverID, "general", "text", textConvID, now)
		tx.Run("INSERT INTO channels(id,server_id,name,kind,created_at) VALUES(?,?,?,?,?)", voiceChID, serverID, "lounge", "voice", now)
		tx.Run("INSERT INTO coordinators(channel_id,epoch,expires_at) VALUES(?,0,0)", voiceChID)
		return nil
	})

	userIDs := make([]string, 16)
	for i := range userIDs {
		uid := ID()
		userIDs[i] = uid
		a.DB.Tx(func(tx *DB) any {
			tx.Run("INSERT INTO users(id,username,display_name,password_hash,created_at) VALUES(?,?,?,?,?)", uid, "u_"+uid[:8], "User", "hash", now)
			tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", serverID, uid, "member", now)
			return nil
		})
	}

	start := make(chan struct{})
	var wg sync.WaitGroup
	errs := make(chan any, len(userIDs)*4)

	for i, uid := range userIDs {
		wg.Add(1)
		go func(idx int, uid string) {
			defer wg.Done()
			defer func() {
				if r := recover(); r != nil {
					errs <- r
				}
			}()
			<-start
			// Concurrent bootstrap, message send, voice join/leave, and directory snapshot.
			_ = a.Service.Bootstrap(uid)
			_ = a.Service.Send(uid, ID(), textConvID, "hello concurrent", nil, nil, false)
			sid := "sock-" + uid[:8]
			_ = a.Service.joinVoice(uid, sid, voiceChID, true, "")
			_ = a.Service.VoiceDirectory(uid)
			_ = a.Service.VoiceAction(uid, sid, "leave")
		}(i, uid)
	}
	close(start)
	wg.Wait()
	close(errs)

	for err := range errs {
		t.Fatalf("concurrent operation panicked: %v", err)
	}
}
