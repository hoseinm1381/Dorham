package sysutil

import (
	"os"
	"os/exec"
	"runtime"
	"testing"
)

func TestFreeBytes(t *testing.T) {
	free, err := FreeBytes(t.TempDir())
	if err != nil {
		t.Fatalf("FreeBytes failed: %v", err)
	}
	if free <= 0 {
		t.Fatalf("expected positive free bytes, got %d", free)
	}
}

func TestProcessMetricsAndLiveness(t *testing.T) {
	if !ProcessAlive(os.Getpid()) {
		t.Fatal("expected current process to be reported alive")
	}
	cpu := ProcessCPU()
	if cpu.User < 0 || cpu.System < 0 {
		t.Fatalf("unexpected negative CPU usage: %+v", cpu)
	}
	if rss := ProcessRSS(); rss == 0 {
		t.Fatalf("expected non-zero RSS on %s", runtime.GOOS)
	}
}

func TestFileVersionAndHideWindow(t *testing.T) {
	p := t.TempDir()
	info, err := os.Stat(p)
	if err != nil {
		t.Fatal(err)
	}
	ver := FileVersion(info)
	if runtime.GOOS == "linux" && ver == "" {
		t.Fatal("expected non-empty FileVersion on linux")
	}
	if runtime.GOOS != "linux" && ver != "" {
		t.Fatalf("expected fail-closed empty FileVersion on %s, got %q", runtime.GOOS, ver)
	}

	cmd := exec.Command("echo", "ok")
	HideWindow(cmd)
	if runtime.GOOS == "windows" && (cmd.SysProcAttr == nil || !cmd.SysProcAttr.HideWindow) {
		t.Fatal("expected HideWindow to set SysProcAttr.HideWindow on Windows")
	}

	_, _, ok := MemoryHeadroom()
	if runtime.GOOS != "linux" && ok {
		t.Fatalf("expected MemoryHeadroom ok=false on %s", runtime.GOOS)
	}
}
