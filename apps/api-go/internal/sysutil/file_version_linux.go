//go:build linux

package sysutil

import (
	"fmt"
	"os"
	"syscall"
)

// FileVersion returns a change-time fingerprint (dev/ino/ctime) that invalidates
// cached results even when mtime and size are restored.
func FileVersion(info os.FileInfo) string {
	if st, ok := info.Sys().(*syscall.Stat_t); ok {
		return fmt.Sprintf("%d/%d/%d/%d", st.Dev, st.Ino, st.Ctim.Sec, st.Ctim.Nsec)
	}
	return ""
}
