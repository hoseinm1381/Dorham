package backend

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strconv"
	"testing"
)

func TestTypedWireJSONContracts(t *testing.T) {
	// 1. PeerLatency must serialize nil pointers as JSON null (not omitted) for client compatibility.
	ms := int64(37)
	ts := int64(1735300000000)
	latencies := []PeerLatency{
		{UserID: "u1", Milliseconds: &ms, MeasuredAt: &ts},
		{UserID: "u2"},
	}
	raw, err := json.Marshal(latencies)
	if err != nil {
		t.Fatal(err)
	}
	var decoded []map[string]any
	if err := json.Unmarshal(raw, &decoded); err != nil {
		t.Fatal(err)
	}
	if len(decoded) != 2 {
		t.Fatalf("expected 2 entries, got %d", len(decoded))
	}
	if decoded[0]["userId"] != "u1" || N(decoded[0]["milliseconds"]) != 37 || N(decoded[0]["measuredAt"]) != ts {
		t.Fatalf("unexpected measured latency JSON: %s", raw)
	}
	if _, ok := decoded[1]["milliseconds"]; !ok || decoded[1]["milliseconds"] != nil {
		t.Fatalf("unmeasured latency must preserve explicit null milliseconds: %s", raw)
	}
	if _, ok := decoded[1]["measuredAt"]; !ok || decoded[1]["measuredAt"] != nil {
		t.Fatalf("unmeasured latency must preserve explicit null measuredAt: %s", raw)
	}

	// 2. StorageStatus must preserve explicit null databaseBytes on Postgres and empty array warnings.
	pgStatus := StorageStatus{AvatarBytes: 128, AvatarBudgetBytes: 1024, Warnings: []string{}}
	raw, err = json.Marshal(pgStatus)
	if err != nil {
		t.Fatal(err)
	}
	var storageMap map[string]any
	if err := json.Unmarshal(raw, &storageMap); err != nil {
		t.Fatal(err)
	}
	if v, ok := storageMap["databaseBytes"]; !ok || v != nil {
		t.Fatalf("Postgres storageStatus must emit databaseBytes: null, got %s", raw)
	}
	if w, ok := storageMap["warnings"].([]any); !ok || len(w) != 0 {
		t.Fatalf("warnings must be empty JSON array [], got %s", raw)
	}

	// 3. DBMetrics must preserve exact 8 camelCase keys.
	d := &DB{stats: &dbStats{}}
	d.stats.reads.Store(5)
	d.stats.cacheMiB.Store(16)
	raw, err = json.Marshal(d.Metrics())
	if err != nil {
		t.Fatal(err)
	}
	var dbMap map[string]any
	if err := json.Unmarshal(raw, &dbMap); err != nil {
		t.Fatal(err)
	}
	for _, key := range []string{"reads", "writeStatements", "commits", "mutexWaitMs", "queryMs", "commitMs", "runtimeVoiceInMemory", "pageCacheBudgetMiB"} {
		if _, ok := dbMap[key]; !ok {
			t.Fatalf("DBMetrics JSON missing key %q: %s", key, raw)
		}
	}

	// 4. speechWorkerRequest must preserve exact NDJSON payload keys for Python worker.
	reqWarmup := JSON(speechWorkerRequest{Warmup: true})
	if reqWarmup != `{"warmup":true}` {
		t.Fatalf("unexpected warmup payload: %s", reqWarmup)
	}
	reqVoice := JSON(speechWorkerRequest{Voice: "khadijah", Text: "سلام", Progress: true})
	var vMap map[string]any
	if err := json.Unmarshal([]byte(reqVoice), &vMap); err != nil {
		t.Fatal(err)
	}
	if vMap["voice"] != "khadijah" || vMap["text"] != "سلام" || vMap["progress"] != true {
		t.Fatalf("unexpected voice request payload: %s", reqVoice)
	}
	if _, hasWarmup := vMap["warmup"]; hasWarmup {
		t.Fatalf("voice request must omit warmup: %s", reqVoice)
	}
}

func TestHubLatenciesDeduplicatesAndFiltersStaleSamples(t *testing.T) {
	h := &Hub{peers: map[string]*peer{}}
	now := Now()
	stale := now - 60000
	fast, slow := int64(18), int64(95)
	h.peers["s1"] = &peer{id: "s1", uid: "u1", latency: &PeerLatency{UserID: "u1", Milliseconds: &slow, MeasuredAt: &now}}
	h.peers["s2"] = &peer{id: "s2", uid: "u1", latency: &PeerLatency{UserID: "u1", Milliseconds: &fast, MeasuredAt: &now}}
	h.peers["s3"] = &peer{id: "s3", uid: "u2", latency: &PeerLatency{UserID: "u2", Milliseconds: &fast, MeasuredAt: &stale}}

	rows := h.latencies()
	byUser := map[string]PeerLatency{}
	for _, r := range rows {
		byUser[r.UserID] = r
	}
	if byUser["u1"].Milliseconds == nil || *byUser["u1"].Milliseconds != 18 {
		t.Fatalf("expected fastest active latency 18ms for u1, got %+v", byUser["u1"])
	}
	if byUser["u2"].Milliseconds != nil || byUser["u2"].MeasuredAt != nil {
		t.Fatalf("expected stale latency for u2 to be filtered to nil, got %+v", byUser["u2"])
	}
}

func TestLoadConfigEValidationErrors(t *testing.T) {
	t.Run("rejects non-numeric port", func(t *testing.T) {
		t.Setenv("SERVER_PORT", "not-a-port")
		if _, err := LoadConfigE(); err == nil {
			t.Fatal("expected error for invalid SERVER_PORT")
		}
	})
	t.Run("rejects excessive TTS CPU percent", func(t *testing.T) {
		t.Setenv("TTS_CPU_PERCENT", "150")
		if _, err := LoadConfigE(); err == nil {
			t.Fatal("expected error for TTS_CPU_PERCENT > 100")
		}
	})
	t.Run("rejects mismatched Cloudflare TURN credentials", func(t *testing.T) {
		t.Setenv("CLOUDFLARE_TURN_KEY_ID", "only-key")
		t.Setenv("CLOUDFLARE_TURN_API_TOKEN", "")
		if _, err := LoadConfigE(); err == nil {
			t.Fatal("expected error for mismatched Cloudflare TURN credentials")
		}
	})
	t.Run("rejects non-HTTPS production public URL", func(t *testing.T) {
		t.Setenv("NODE_ENV", "production")
		t.Setenv("PUBLIC_URL", "http://insecure.example")
		if _, err := LoadConfigE(); err == nil {
			t.Fatal("expected error for non-HTTPS production PUBLIC_URL")
		}
	})
}

func TestAcquireLockAndOfflineBackupErrors(t *testing.T) {
	dir := t.TempDir()
	lockPath := filepath.Join(dir, "instance.lock")

	// Live PID conflict must fail cleanly with error (no panic).
	if err := os.WriteFile(lockPath, []byte(strconv.Itoa(os.Getpid())), 0600); err != nil {
		t.Fatal(err)
	}
	a := &App{C: Config{DataDir: dir}}
	if err := a.acquireLock(); err == nil {
		t.Fatal("expected lock conflict for active PID")
	}

	// Malformed lock must fail cleanly with error.
	if err := os.WriteFile(lockPath, []byte("corrupt"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := a.acquireLock(); err == nil {
		t.Fatal("expected error for corrupt lock file")
	}

	// OfflineBackupE rejects Postgres URL and missing SQLite database cleanly.
	if err := OfflineBackupE(Config{DatabaseURL: "postgres://localhost/db", DataDir: dir}, filepath.Join(dir, "out.sqlite")); err == nil {
		t.Fatal("expected error for PostgreSQL OfflineBackupE")
	}
	if err := OfflineBackupE(Config{DataDir: dir}, filepath.Join(dir, "out.sqlite")); err == nil {
		t.Fatal("expected error for missing SQLite database")
	}
}

func TestHubSpawnProbeSafeAfterClose(t *testing.T) {
	h := &Hub{peers: map[string]*peer{}, closed: true}
	// Must be a safe no-op and never touch nil socket or panic on workWG.
	h.spawnProbe(&peer{id: "s1", uid: "u1"})
	h.workWG.Wait()
}
