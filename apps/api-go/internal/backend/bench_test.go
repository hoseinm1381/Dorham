package backend

import (
	"fmt"
	"path/filepath"
	"testing"
)

func BenchmarkHubLatencies50Peers(b *testing.B) {
	h := &Hub{peers: map[string]*peer{}}
	now := Now()
	for i := 0; i < 50; i++ {
		uid := fmt.Sprintf("u-%d", i)
		sid := fmt.Sprintf("s-%d", i)
		p := &peer{id: sid, uid: uid}
		if i%2 == 0 {
			ms := int64(20 + i)
			ts := now
			p.latency = &PeerLatency{UserID: uid, Milliseconds: &ms, MeasuredAt: &ts}
		}
		h.peers[sid] = p
	}
	b.ReportAllocs()
	b.ResetTimer()
	for b.Loop() {
		_ = h.latencies()
	}
}

func BenchmarkDBMetrics(b *testing.B) {
	d := &DB{stats: &dbStats{}}
	b.ReportAllocs()
	b.ResetTimer()
	for b.Loop() {
		_ = d.Metrics()
	}
}

func BenchmarkVoiceSnapshot50Viewers5Rooms(b *testing.B) {
	dir := b.TempDir()
	c := LoadConfig()
	c.DataDir = dir
	c.AttachmentDir = filepath.Join(dir, "attachments")
	c.DatabaseURL = ""
	c.RateLimit = false
	c.TTSKeepWarm = false
	a := NewApp(c)
	defer a.Close()

	now := Now()
	ownerID := ID()
	serverID := ID()
	roomIDs := make([]string, 5)
	a.DB.Tx(func(tx *DB) any {
		tx.Run("INSERT INTO users(id,username,display_name,password_hash,created_at) VALUES(?,?,?,?,?)", ownerID, "bench_owner", "Owner", "hash", now)
		tx.Run("INSERT INTO servers(id,name,owner_id,created_at) VALUES(?,?,?,?)", serverID, "BenchServer", ownerID, now)
		tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", serverID, ownerID, "owner", now)
		for i := range roomIDs {
			rid := ID()
			roomIDs[i] = rid
			tx.Run("INSERT INTO channels(id,server_id,name,kind,created_at) VALUES(?,?,?,?,?)", rid, serverID, fmt.Sprintf("voice-%d", i), "voice", now)
			tx.Run("INSERT INTO coordinators(channel_id,epoch,expires_at) VALUES(?,0,0)", rid)
		}
		return nil
	})

	viewers := make([]M, 50)
	for i := 0; i < 50; i++ {
		uid := ID()
		sid := fmt.Sprintf("sock-%d", i)
		rid := ""
		ep := ""
		if i < 25 {
			rid = roomIDs[i%len(roomIDs)]
			ep = ID()
		}
		a.DB.Tx(func(tx *DB) any {
			tx.Run("INSERT INTO users(id,username,display_name,password_hash,created_at) VALUES(?,?,?,?,?)", uid, fmt.Sprintf("bench_u_%d", i), "User", "hash", now)
			tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", serverID, uid, "member", now)
			if rid != "" {
				tx.Run("INSERT INTO voice_members(user_id,channel_id,socket_id,epoch,heartbeat,joined_at,session_started_at) VALUES(?,?,?,?,?,?,?)", uid, rid, sid, ep, now, now, now)
			}
			return nil
		})
		viewers[i] = M{"socketId": sid, "userId": uid, "channelId": rid, "voiceEpoch": ep}
	}

	// Measure DB queries per single VoiceSnapshot call once before timed loop.
	readsBefore := a.DB.Metrics().Reads
	_ = a.Service.VoiceSnapshot(viewers)
	readsPerCall := a.DB.Metrics().Reads - readsBefore

	b.ReportAllocs()
	b.ResetTimer()
	for b.Loop() {
		_ = a.Service.VoiceSnapshot(viewers)
	}
	b.ReportMetric(float64(readsPerCall), "queries/op")
}

func BenchmarkConversationAudience50ViewersChannel(b *testing.B) {
	dir := b.TempDir()
	c := LoadConfig()
	c.DataDir = dir
	c.AttachmentDir = filepath.Join(dir, "attachments")
	c.DatabaseURL = ""
	c.RateLimit = false
	c.TTSKeepWarm = false
	a := NewApp(c)
	defer a.Close()

	now := Now()
	ownerID := ID()
	serverID := ID()
	convID := ID()
	a.DB.Tx(func(tx *DB) any {
		tx.Run("INSERT INTO users(id,username,display_name,password_hash,created_at) VALUES(?,?,?,?,?)", ownerID, "ca_owner", "Owner", "hash", now)
		tx.Run("INSERT INTO servers(id,name,owner_id,created_at) VALUES(?,?,?,?)", serverID, "CAServer", ownerID, now)
		tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", serverID, ownerID, "owner", now)
		tx.Run("INSERT INTO conversations(id,kind,created_at) VALUES(?,?,?)", convID, "channel", now)
		tx.Run("INSERT INTO channels(id,server_id,name,kind,conversation_id,created_at) VALUES(?,?,?,?,?,?)", ID(), serverID, "general", "text", convID, now)
		return nil
	})

	viewers := make([]M, 50)
	for i := 0; i < 50; i++ {
		uid := ID()
		sid := fmt.Sprintf("sock-%d", i)
		a.DB.Tx(func(tx *DB) any {
			tx.Run("INSERT INTO users(id,username,display_name,password_hash,created_at) VALUES(?,?,?,?,?)", uid, fmt.Sprintf("ca_u_%d", i), "User", "hash", now)
			if i < 40 {
				tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", serverID, uid, "member", now)
			}
			return nil
		})
		viewers[i] = M{"socketId": sid, "userId": uid}
	}

	readsBefore := a.DB.Metrics().Reads
	_ = a.Service.ConversationAudience(viewers, convID)
	readsPerCall := a.DB.Metrics().Reads - readsBefore

	b.ReportAllocs()
	b.ResetTimer()
	for b.Loop() {
		_ = a.Service.ConversationAudience(viewers, convID)
	}
	b.ReportMetric(float64(readsPerCall), "queries/op")
}

func BenchmarkConversationAudience50ViewersDM(b *testing.B) {
	dir := b.TempDir()
	c := LoadConfig()
	c.DataDir = dir
	c.AttachmentDir = filepath.Join(dir, "attachments")
	c.DatabaseURL = ""
	c.RateLimit = false
	c.TTSKeepWarm = false
	a := NewApp(c)
	defer a.Close()

	now := Now()
	dmConvID := ID()
	viewers := make([]M, 50)
	a.DB.Tx(func(tx *DB) any {
		tx.Run("INSERT INTO conversations(id,kind,created_at) VALUES(?,?,?)", dmConvID, "dm", now)
		return nil
	})
	for i := 0; i < 50; i++ {
		uid := ID()
		sid := fmt.Sprintf("sock-%d", i)
		a.DB.Tx(func(tx *DB) any {
			tx.Run("INSERT INTO users(id,username,display_name,password_hash,created_at) VALUES(?,?,?,?,?)", uid, fmt.Sprintf("dm_u_%d", i), "User", "hash", now)
			if i < 2 {
				tx.Run("INSERT INTO dm_members(conversation_id,user_id) VALUES(?,?)", dmConvID, uid)
			}
			return nil
		})
		viewers[i] = M{"socketId": sid, "userId": uid}
	}

	readsBefore := a.DB.Metrics().Reads
	_ = a.Service.ConversationAudience(viewers, dmConvID)
	readsPerCall := a.DB.Metrics().Reads - readsBefore

	b.ReportAllocs()
	b.ResetTimer()
	for b.Loop() {
		_ = a.Service.ConversationAudience(viewers, dmConvID)
	}
	b.ReportMetric(float64(readsPerCall), "queries/op")
}
