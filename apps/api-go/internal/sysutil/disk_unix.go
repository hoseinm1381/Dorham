//go:build !windows

package sysutil

import "syscall"

// FreeBytes returns the available disk space in bytes at path.
func FreeBytes(path string) (int64, error) {
	var s syscall.Statfs_t
	e := syscall.Statfs(path, &s)
	return int64(s.Bavail) * int64(s.Bsize), e
}
