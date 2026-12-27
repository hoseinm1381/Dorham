//go:build windows

package sysutil

import (
	"os/exec"
	"syscall"
)

// HideWindow suppresses the console window when spawning helper subprocesses on Windows.
func HideWindow(cmd *exec.Cmd) { cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true} }
