//go:build linux

package backend

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"

	"dorham.local/backend/internal/speech"
)

func backendCPUStats(dir string) map[string]int64 {
	out := map[string]int64{}
	data, e := os.ReadFile(filepath.Join(dir, "cpu.stat"))
	if e != nil {
		return out
	}
	for _, line := range strings.Split(strings.TrimSpace(string(data)), "\n") {
		fields := strings.Fields(line)
		if len(fields) == 2 {
			if n, err := strconv.ParseInt(fields[1], 10, 64); err == nil {
				out[fields[0]] = n
			}
		}
	}
	return out
}

func TestSpeechCPUPiperColdWarmIdleAndMaximumText(t *testing.T) {
	if os.Getenv("DORHAM_TTS_CPU_KERNEL_TEST") != "1" || os.Getenv("DORHAM_TTS_CPU_REAL_PIPER") != "1" {
		t.Skip("real Piper kernel test explicitly enabled only")
	}
	dir := os.Getenv("DORHAM_TTS_CPU_EVIDENCE")
	w := &mediaSpeechWorker{idle: 1, lastUsed: Now(), cpuPercent: 30, timeout: 300 * time.Second}
	defer w.close()
	texts := []string{"Hello. This is the English cold start under the speech CPU limit.", "Hello again. Warm speech still works.", "سلام، این یک آزمایش فارسی با محدودیت پردازنده است.", strings.Repeat("Clear speech remains available. ", 20)[:400], "سلام دوستان. Hello friends. خوش آمدید. Welcome."}
	var results []M
	for index, text := range texts {
		cold := false
		membership, e := os.ReadFile("/proc/self/cgroup")
		if e != nil {
			t.Fatal(e)
		}
		root, e := speech.DelegatedRoot(string(membership))
		if e != nil {
			t.Fatal(e)
		}
		beforeCPU := backendCPUStats(filepath.Join(root, "tts"))["usage_usec"]
		start := time.Now()
		var mu sync.Mutex
		var samples []M
		stop := make(chan struct{})
		finished := make(chan struct{})
		go func() {
			defer close(finished)
			for {
				select {
				case <-stop:
					return
				case <-time.After(time.Second):
					w.mu.Lock()
					g := w.isolation
					w.mu.Unlock()
					if g != nil {
						mu.Lock()
						samples = append(samples, M{"atSeconds": time.Since(start).Seconds(), "stats": backendCPUStats(g.Path())})
						mu.Unlock()
					}
				}
			}
		}()
		data, e := w.synthesize(text, func() { cold = true })
		close(stop)
		<-finished
		if e != nil {
			t.Fatalf("real Piper case %d failed: %v", index, e)
		}
		if len(data) < 1024 || !bytes.HasPrefix(data, []byte("RIFF")) {
			t.Fatal("invalid real speech WAV")
		}
		hash := sha256.Sum256(data)
		elapsed := time.Since(start).Seconds()
		usedCPU := backendCPUStats(w.isolation.Path())["usage_usec"] - beforeCPU
		percent := float64(usedCPU) / elapsed / 10000 / float64(w.isolation.CPUs())
		if elapsed >= 1 && percent > 30.8 {
			t.Fatalf("real Piper CPU exceeded quota including cold start: %.3f%%", percent)
		}
		results = append(results, M{"case": index, "characters": len([]rune(text)), "seconds": elapsed, "cpuUsec": usedCPU, "percentOfHost": percent, "cold": cold, "bytes": len(data), "sha256": hex.EncodeToString(hash[:]), "samples": samples})
		if index == 0 && !cold || index > 0 && cold {
			t.Fatalf("unexpected cold/warm state: case %d cold=%v", index, cold)
		}
		if index == 0 {
			membership, _ := os.ReadFile(fmt.Sprintf("/proc/%d/cgroup", w.cmd.Process.Pid))
			if !strings.Contains(string(membership), "/tts/worker-") {
				t.Fatal("real Python outside TTS cap")
			}
			if dir != "" {
				b, _ := json.MarshalIndent(M{"pid": w.cmd.Process.Pid, "cgroup": string(membership)}, "", "  ")
				_ = os.WriteFile(filepath.Join(dir, "python-membership.json"), b, 0600)
			}
		}
	}
	w.mu.Lock()
	w.lastUsed = Now() - 2
	w.mu.Unlock()
	w.cleanup()
	if Bool(w.metrics(), "running") {
		t.Fatal("idle cleanup failed")
	}
	cold := false
	data, e := w.synthesize("سلام. Speech restarts after idle.", func() { cold = true })
	if e != nil || !cold || len(data) < 1024 {
		t.Fatalf("cold restart failed: %v", e)
	}
	if dir != "" {
		b, _ := json.MarshalIndent(M{"passed": true, "results": results, "idleRetirementAndColdRestart": true, "timeoutSeconds": 300, "worker": w.metrics()}, "", "  ")
		_ = os.WriteFile(filepath.Join(dir, "real-piper.json"), b, 0600)
	}
}
