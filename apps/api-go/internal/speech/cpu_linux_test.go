//go:build linux

package speech

import (
	"dorham.local/backend/internal/kit"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
	"time"
)

func TestSpeechDelegatedRoot(t *testing.T) {
	got, e := speechDelegatedRoot("0::/system.slice/dorham.service/app\n")
	if e != nil || got != "/sys/fs/cgroup/system.slice/dorham.service" {
		t.Fatal(got, e)
	}
	for _, value := range []string{"0::/system.slice/dorham.service", "0::/app", "0::/a/../b/app", "1:cpu:/a/app"} {
		if _, e := speechDelegatedRoot(value); e == nil {
			t.Fatalf("accepted %s", value)
		}
	}
}

// Explicit opt-in: these tests need a disposable delegated systemd service.
func cpuKernelOptIn(t *testing.T) string {
	t.Helper()
	if os.Getenv("DORHAM_TTS_CPU_TEST") != "1" {
		t.Skip("requires isolated delegated Linux service")
	}
	dir := os.Getenv("DORHAM_TTS_CPU_EVIDENCE")
	if !filepath.IsAbs(dir) || !strings.HasPrefix(filepath.Base(dir), "dorham-tts-cpu-") {
		t.Fatal("invalid owned CPU evidence directory")
	}
	if e := os.MkdirAll(dir, 0700); e != nil {
		t.Fatal(e)
	}
	return dir
}
func cpuEvidence(t *testing.T, dir, name string, value any) {
	t.Helper()
	data, e := json.MarshalIndent(value, "", "  ")
	if e != nil {
		t.Fatal(e)
	}
	if e = os.WriteFile(filepath.Join(dir, name), data, 0600); e != nil {
		t.Fatal(e)
	}
}
func cpuStats(path string) map[string]int64 {
	out := map[string]int64{}
	data, _ := os.ReadFile(filepath.Join(path, "cpu.stat"))
	for _, line := range strings.Split(string(data), "\n") {
		p := strings.Fields(line)
		if len(p) == 2 {
			out[p[0]], _ = strconv.ParseInt(p[1], 10, 64)
		}
	}
	return out
}

func TestSpeechCPUHelper(t *testing.T) {
	if os.Getenv("DORHAM_TTS_CPU_HELPER") != "1" {
		t.Skip("helper subprocess only")
	}
	dir := cpuKernelOptIn(t)
	membership, e := os.ReadFile("/proc/self/cgroup")
	if e != nil {
		t.Fatal(e)
	}
	cpuEvidence(t, dir, fmt.Sprintf("pid-%d.json", os.Getpid()), kit.M{"pid": os.Getpid(), "cgroup": string(membership), "phase": "first user code after Go runtime startup"})
	var children []*exec.Cmd
	if os.Getenv("DORHAM_TTS_CPU_CHILD") != "1" {
		for i := 0; i < 4; i++ {
			cmd := exec.Command(os.Args[0], "-test.run=^TestSpeechCPUHelper$")
			cmd.Env = append(os.Environ(), "DORHAM_TTS_CPU_CHILD=1")
			if e := cmd.Start(); e != nil {
				t.Fatal(e)
			}
			children = append(children, cmd)
		}
	}
	end := time.Now().Add(18 * time.Second)
	var n uint64
	for time.Now().Before(end) {
		for i := 0; i < 4096; i++ {
			n = n*6364136223846793005 + 1
		}
	}
	if n == 42 {
		t.Log(n)
	}
	for _, cmd := range children {
		if e := cmd.Wait(); e != nil {
			t.Fatal(e)
		}
	}
}

func TestSpeechCPUKernelQuotaAndDescendants(t *testing.T) {
	dir := cpuKernelOptIn(t)
	cmd := exec.Command(os.Args[0], "-test.run=^TestSpeechCPUHelper$")
	cmd.Env = append(os.Environ(), "DORHAM_TTS_CPU_HELPER=1")
	group, release, e := prepareSpeechCPU(cmd, 30)
	if e != nil {
		t.Fatal(e)
	}
	defer release()
	defer group.kill()
	for _, path := range []string{filepath.Dir(group.path), filepath.Join(filepath.Dir(group.path), "app")} {
		data, e := os.ReadFile(filepath.Join(path, "cpu.max"))
		if e != nil || !strings.HasPrefix(string(data), "max ") {
			t.Fatalf("API/parent CPU unexpectedly limited: %s %q %v", path, data, e)
		}
	}
	before := cpuStats(group.path)
	started := time.Now()
	if e = cmd.Start(); e != nil {
		t.Fatal(e)
	}
	release()
	done := make(chan error, 1)
	go func() { done <- cmd.Wait() }()
	type sample struct {
		Elapsed float64 `json:"elapsedSeconds"`
		CPUUsec int64   `json:"cpuUsec"`
		Percent float64 `json:"hostPercent"`
	}
	var samples []sample
	lastAt := started
	lastCPU := before["usage_usec"]
	for {
		select {
		case e = <-done:
			if e != nil {
				t.Fatal(e)
			}
			goto finished
		case <-time.After(time.Second):
			now := time.Now()
			stat := cpuStats(group.path)
			percent := float64(stat["usage_usec"]-lastCPU) / now.Sub(lastAt).Seconds() / 10000 / float64(group.cpus)
			samples = append(samples, sample{now.Sub(started).Seconds(), stat["usage_usec"] - before["usage_usec"], percent})
			if percent > 30.8 {
				t.Fatalf("TTS CPU cap exceeded over >=1 second: %.3f%%", percent)
			}
			lastCPU = stat["usage_usec"]
			lastAt = now
		}
	}
finished:
	after := cpuStats(group.path)
	elapsed := time.Since(started).Seconds()
	usage := after["usage_usec"] - before["usage_usec"]
	percent := float64(usage) / elapsed / 10000 / float64(group.cpus)
	if percent > 30.4 || percent < 25 {
		t.Fatalf("CPU quota did not saturate/enforce: %.3f%%", percent)
	}
	if after["nr_throttled"] <= before["nr_throttled"] {
		t.Fatal("CPU throttle counter did not advance")
	}
	files, _ := filepath.Glob(filepath.Join(dir, "pid-*.json"))
	if len(files) != 5 {
		t.Fatalf("expected parent and four descendants, got %d", len(files))
	}
	for _, file := range files {
		data, _ := os.ReadFile(file)
		var record kit.M
		if e = json.Unmarshal(data, &record); e != nil {
			t.Fatal(e)
		}
		if !strings.Contains(kit.Str(record, "cgroup"), "/tts/worker-") {
			t.Fatalf("descendant born outside TTS cgroup: %s", data)
		}
	}
	cpuEvidence(t, dir, "kernel-load.json", kit.M{"passed": true, "percentOfHost": percent, "elapsedSeconds": elapsed, "usageUsec": usage, "cpuCount": group.cpus, "quotaUsec": group.quotaUsec, "periodUsec": group.periodUsec, "processesVerified": 5, "apiAndParentUncapped": true, "throttledPeriods": after["nr_throttled"] - before["nr_throttled"], "samples": samples})
}

func TestSpeechCPUKernelRetirementKillsDescendants(t *testing.T) {
	dir := filepath.Join(cpuKernelOptIn(t), "dorham-tts-cpu-retirement")
	if e := os.Mkdir(dir, 0700); e != nil {
		t.Fatal(e)
	}
	cmd := exec.Command(os.Args[0], "-test.run=^TestSpeechCPUHelper$")
	cmd.Env = append(os.Environ(), "DORHAM_TTS_CPU_HELPER=1", "DORHAM_TTS_CPU_EVIDENCE="+dir)
	group, release, e := prepareSpeechCPU(cmd, 30)
	if e != nil {
		t.Fatal(e)
	}
	defer release()
	defer group.kill()
	if e = cmd.Start(); e != nil {
		t.Fatal(e)
	}
	release()
	done := make(chan error, 1)
	go func() { done <- cmd.Wait() }()
	deadline := time.Now().Add(8 * time.Second)
	for {
		files, _ := filepath.Glob(filepath.Join(dir, "pid-*.json"))
		if len(files) == 5 {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("retirement test descendants did not start")
		}
		time.Sleep(100 * time.Millisecond)
	}
	group.kill()
	select {
	case err := <-done:
		if err == nil {
			t.Fatal("busy parent survived cgroup retirement")
		}
	case <-time.After(3 * time.Second):
		t.Fatal("TTS parent survived retirement")
	}
	deadline = time.Now().Add(3 * time.Second)
	for {
		events, err := os.ReadFile(filepath.Join(group.path, "cgroup.events"))
		if err != nil {
			t.Fatal(err)
		}
		if strings.Contains(string(events), "populated 0") {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("TTS descendants survived retirement")
		}
		time.Sleep(50 * time.Millisecond)
	}
	cpuEvidence(t, filepath.Dir(dir), "retirement.json", kit.M{"passed": true, "processesStarted": 5, "populatedAfterKill": 0})
}
