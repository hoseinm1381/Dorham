//go:build windows

package sysutil

import (
	"os/exec"
	"testing"
)

func TestHideWindowWindows(t *testing.T) {
	cmd := exec.Command("cmd", "/c", "echo", "ok")
	HideWindow(cmd)
	if cmd.SysProcAttr == nil || !cmd.SysProcAttr.HideWindow {
		t.Fatal("expected HideWindow to set SysProcAttr.HideWindow on Windows")
	}
}
