package backend

import (
	"os"
	"os/exec"

	"dorham.local/backend/internal/sysutil"
)

func mediaFreeBytes(path string) (int64, error)      { return sysutil.FreeBytes(path) }
func mediaFileVersion(info os.FileInfo) string       { return sysutil.FileVersion(info) }
func mediaHideWindow(cmd *exec.Cmd)                  { sysutil.HideWindow(cmd) }
func cacheMemoryHeadroom() (int64, int64, bool)      { return sysutil.MemoryHeadroom() }
func processAlive(pid int) bool                      { return sysutil.ProcessAlive(pid) }
func processRSS() uint64                             { return sysutil.ProcessRSS() }
func processCPU() M {
	u := sysutil.ProcessCPU()
	return M{"user": u.User, "system": u.System}
}
