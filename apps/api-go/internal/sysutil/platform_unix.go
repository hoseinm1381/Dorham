//go:build !windows

package sysutil

import (
	"os"
	"strconv"
	"strings"
	"syscall"
)

// CPUUsage holds process user and system CPU time in microseconds.
type CPUUsage struct {
	User   int64
	System int64
}

// ProcessAlive reports whether the process with pid is still running.
func ProcessAlive(pid int) bool {
	e := syscall.Kill(pid, 0)
	return e == nil || e == syscall.EPERM
}

// ProcessCPU returns current process user/system CPU time in microseconds.
func ProcessCPU() CPUUsage {
	var usage syscall.Rusage
	if syscall.Getrusage(syscall.RUSAGE_SELF, &usage) != nil {
		return CPUUsage{}
	}
	return CPUUsage{
		User:   usage.Utime.Sec*1000000 + int64(usage.Utime.Usec),
		System: usage.Stime.Sec*1000000 + int64(usage.Stime.Usec),
	}
}

// ProcessRSS returns the current process resident set size in bytes.
func ProcessRSS() uint64 {
	data, e := os.ReadFile("/proc/self/statm")
	if e != nil {
		return 0
	}
	parts := strings.Fields(string(data))
	if len(parts) < 2 {
		return 0
	}
	pages, _ := strconv.ParseUint(parts[1], 10, 64)
	return pages * uint64(os.Getpagesize())
}
