package backend

import (
	"bytes"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"runtime"
	"slices"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

// TestLocalBackendLoadProgressive exercises realistic HTTP/DB/signaling workflows
// against an isolated temporary SQLite instance at 10, 25, 50, and 100 concurrent
// synthetic users.
//
// Scope boundary: this tests backend HTTP, auth/session, SQLite transactions,
// permission changes, presence, and voice signaling state ONLY. It does NOT test
// LiveKit SFU WebRTC media transport or real audio/video capacity.
func TestLocalBackendLoadProgressive(t *testing.T) {
	if os.Getenv("DORHAM_LOCAL_LOAD") != "1" {
		t.Skip("set DORHAM_LOCAL_LOAD=1 to run progressive local load test")
	}

	levels := []int{10, 25, 50, 100}
	for _, nUsers := range levels {
		t.Run(fmt.Sprintf("users_%d", nUsers), func(t *testing.T) {
			runLocalLoadLevel(t, nUsers)
		})
	}
}

func runLocalLoadLevel(t *testing.T, nUsers int) {
	t.Helper()
	dir := t.TempDir()
	c := LoadConfig()
	c.DataDir = dir
	c.AttachmentDir = filepath.Join(dir, "attachments")
	c.DatabaseURL = ""
	c.RateLimit = false
	c.TTSKeepWarm = false
	c.MaxUsers = max(250, nUsers+20)
	c.MaxOnline = max(250, nUsers+20)
	c.MaxVoice = max(64, nUsers)

	runtime.GC()
	goroutinesBefore := runtime.NumGoroutine()
	var memBefore runtime.MemStats
	runtime.ReadMemStats(&memBefore)

	a := NewApp(c)
	srv := httptest.NewServer(a.HTTP.Handler)

	now := Now()
	ownerID := ID()
	serverID := ID()
	textConv1, textConv2 := ID(), ID()
	textCh1, textCh2 := ID(), ID()
	voiceChs := make([]string, 4)

	a.DB.Tx(func(tx *DB) any {
		tx.Run("INSERT INTO users(id,username,display_name,password_hash,created_at) VALUES(?,?,?,?,?)", ownerID, "load_owner", "Owner", "hash", now)
		tx.Run("INSERT INTO servers(id,name,owner_id,created_at) VALUES(?,?,?,?)", serverID, "LoadServer", ownerID, now)
		tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", serverID, ownerID, "owner", now)
		tx.Run("INSERT INTO conversations(id,kind,created_at) VALUES(?,?,?)", textConv1, "channel", now)
		tx.Run("INSERT INTO conversations(id,kind,created_at) VALUES(?,?,?)", textConv2, "channel", now)
		tx.Run("INSERT INTO channels(id,server_id,name,kind,conversation_id,created_at) VALUES(?,?,?,?,?,?)", textCh1, serverID, "general", "text", textConv1, now)
		tx.Run("INSERT INTO channels(id,server_id,name,kind,conversation_id,created_at) VALUES(?,?,?,?,?,?)", textCh2, serverID, "random", "text", textConv2, now)
		for i := range voiceChs {
			vc := ID()
			voiceChs[i] = vc
			tx.Run("INSERT INTO channels(id,server_id,name,kind,user_limit,created_at) VALUES(?,?,?,?,?,?)", vc, serverID, fmt.Sprintf("voice-%d", i), "voice", nUsers, now)
			tx.Run("INSERT INTO coordinators(channel_id,epoch,expires_at) VALUES(?,0,0)", vc)
		}
		return nil
	})

	type synthUser struct {
		id, token, sessionID string
	}
	users := make([]synthUser, nUsers)
	for i := 0; i < nUsers; i++ {
		uid := ID()
		sid := ID()
		rawToken := Token()
		a.DB.Tx(func(tx *DB) any {
			tx.Run("INSERT INTO users(id,username,display_name,password_hash,created_at) VALUES(?,?,?,?,?)", uid, fmt.Sprintf("load_u_%d", i), fmt.Sprintf("User %d", i), "hash", now)
			tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", serverID, uid, "member", now)
			tx.Run("INSERT INTO sessions(id,user_id,access_hash,csrf,native,access_expires,expires_at,created_at) VALUES(?,?,?,?,1,?,?,?)",
				sid, uid, Hash(rawToken), Token(), now+3600000, now+86400000, now)
			return nil
		})
		users[i] = synthUser{id: uid, token: rawToken, sessionID: sid}
	}

	client := &http.Client{
		Timeout: 10 * time.Second,
		Transport: &http.Transport{
			MaxIdleConns:        nUsers * 2,
			MaxIdleConnsPerHost: nUsers * 2,
		},
	}
	defer client.CloseIdleConnections()

	doReq := func(method, path, token string, body any) (int, time.Duration, error) {
		var rBody *bytes.Reader
		if body != nil {
			b, _ := json.Marshal(body)
			rBody = bytes.NewReader(b)
		} else {
			rBody = bytes.NewReader(nil)
		}
		req, err := http.NewRequest(method, srv.URL+path, rBody)
		if err != nil {
			return 0, 0, err
		}
		req.Header.Set("Authorization", "Bearer "+token)
		if body != nil {
			req.Header.Set("Content-Type", "application/json")
		}
		st := time.Now()
		resp, err := client.Do(req)
		dur := time.Since(st)
		if err != nil {
			return 0, dur, err
		}
		resp.Body.Close()
		return resp.StatusCode, dur, nil
	}

	var latMu sync.Mutex
	latencies := make([]time.Duration, 0, nUsers*8)
	record := func(d time.Duration) {
		latMu.Lock()
		latencies = append(latencies, d)
		latMu.Unlock()
	}

	readsStart := a.DB.Metrics().Reads
	writesStart := a.DB.Metrics().WriteStatements
	var errCount atomic.Int64
	var opsCount atomic.Int64

	startGate := make(chan struct{})
	var wg sync.WaitGroup
	tStart := time.Now()

	// Concurrent user workflow: session/bootstrap -> send message -> switch channel read ->
	// presence check -> voice join/snapshot/leave -> second cycle (reconnect simulation).
	for idx, u := range users {
		wg.Add(1)
		go func(i int, user synthUser) {
			defer wg.Done()
			<-startGate

			// 1. Session restore & bootstrap.
			code, d, err := doReq("GET", "/api/v1/bootstrap", user.token, nil)
			opsCount.Add(1)
			record(d)
			if err != nil || code != 200 {
				errCount.Add(1)
			}

			// 2. Simultaneous message writes across 2 channels.
			conv := textConv1
			if i%2 == 1 {
				conv = textConv2
			}
			code, d, err = doReq("POST", "/api/v1/messages", user.token, M{
				"conversationId": conv,
				"content":        fmt.Sprintf("load msg from user %d", i),
				"requestId":      ID(),
			})
			opsCount.Add(1)
			record(d)
			if err != nil || (code != 200 && code != 201) {
				errCount.Add(1)
			}

			// 3. Channel switch & message history read.
			otherConv := textConv2
			if i%2 == 1 {
				otherConv = textConv1
			}
			code, d, err = doReq("GET", "/api/v1/conversations/"+otherConv+"/messages", user.token, nil)
			opsCount.Add(1)
			record(d)
			if err != nil || code != 200 {
				errCount.Add(1)
			}

			// 4. Presence & latencies read.
			code, d, err = doReq("GET", "/api/v1/presence", user.token, nil)
			opsCount.Add(1)
			record(d)
			if err != nil || code != 200 {
				errCount.Add(1)
			}

			// 5. Voice signaling join -> snapshot -> leave (2 cycles for reconnect simulation).
			vc := voiceChs[i%len(voiceChs)]
			for cycle := 0; cycle < 2; cycle++ {
				sockID := fmt.Sprintf("load-sock-%d-%d", i, cycle)
				st := time.Now()
				func() {
					defer func() {
						if recover() != nil {
							errCount.Add(1)
						}
					}()
					_ = a.Service.joinVoice(user.id, sockID, vc, true, "")
					_ = a.Service.VoiceAction(user.id, sockID, "leave")
				}()
				opsCount.Add(2)
				record(time.Since(st))
			}
		}(idx, u)
	}

	// Concurrent permission update by owner during load.
	wg.Add(1)
	go func() {
		defer wg.Done()
		<-startGate
		a.DB.Tx(func(tx *DB) any {
			tx.Run("INSERT INTO channel_overrides(channel_id,role,permissions,revision) VALUES(?,?,?,1) ON CONFLICT(channel_id,role) DO UPDATE SET revision=revision+1", textCh2, "member", `{"view":true,"write":true}`)
			return nil
		})
	}()

	close(startGate)
	wg.Wait()
	elapsed := time.Since(tStart)

	var memPeak runtime.MemStats
	runtime.ReadMemStats(&memPeak)
	goroutinesDuring := runtime.NumGoroutine()
	dbMetrics := a.DB.Metrics()

	srv.Close()
	a.Close()
	runtime.GC()
	goroutinesAfter := runtime.NumGoroutine()
	var memAfter runtime.MemStats
	runtime.ReadMemStats(&memAfter)

	slices.Sort(latencies)
	pct := func(p float64) time.Duration {
		if len(latencies) == 0 {
			return 0
		}
		idx := int(float64(len(latencies)-1) * p)
		return latencies[idx]
	}

	rps := float64(opsCount.Load()) / elapsed.Seconds()
	t.Logf(
		"LOAD[%d users]: ops=%d errs=%d elapsed=%s rps=%.1f p50=%s p95=%s p99=%s dbReads=%d dbWrites=%d dbWaitMs=%.1f heapPeakMiB=%.1f heapAfterMiB=%.1f goroutines(before=%d,during=%d,after=%d)",
		nUsers,
		opsCount.Load(),
		errCount.Load(),
		elapsed.Round(time.Millisecond),
		rps,
		pct(0.50).Round(time.Microsecond),
		pct(0.95).Round(time.Microsecond),
		pct(0.99).Round(time.Microsecond),
		dbMetrics.Reads-readsStart,
		dbMetrics.WriteStatements-writesStart,
		dbMetrics.MutexWaitMs,
		float64(memPeak.HeapAlloc)/1048576,
		float64(memAfter.HeapAlloc)/1048576,
		goroutinesBefore,
		goroutinesDuring,
		goroutinesAfter,
	)

	if errCount.Load() != 0 {
		t.Fatalf("load level %d users had %d errors", nUsers, errCount.Load())
	}
	if goroutinesAfter > goroutinesBefore+6 {
		t.Fatalf("goroutines did not return to steady state after %d users: before=%d after=%d", nUsers, goroutinesBefore, goroutinesAfter)
	}
}
