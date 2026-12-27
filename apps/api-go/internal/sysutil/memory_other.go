//go:build !linux

package sysutil

// MemoryHeadroom returns ok=false on non-Linux hosts without cgroup v2.
func MemoryHeadroom() (int64, int64, bool) { return 0, 0, false }
