package backend

import (
	"fmt"
	"os"
	"path/filepath"
	"strconv"
	"strings"

	"dorham.local/backend/internal/sysutil"
)

func (a *App) acquireLock() error {
	a.lockPath = filepath.Join(a.C.DataDir, "instance.lock")
	for attempt := 0; attempt < 2; attempt++ {
		f, e := os.OpenFile(a.lockPath, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0600)
		if e == nil {
			_, writeErr := f.WriteString(strconv.Itoa(os.Getpid()))
			closeErr := f.Close()
			if writeErr != nil {
				return writeErr
			}
			return closeErr
		}
		if !os.IsExist(e) {
			return e
		}
		data, e := os.ReadFile(a.lockPath)
		if e != nil {
			return e
		}
		pid, e := strconv.Atoi(strings.TrimSpace(string(data)))
		if e != nil || pid <= 0 {
			return fmt.Errorf("invalid instance.lock: verify the previous server before removing it")
		}
		if sysutil.ProcessAlive(pid) {
			return fmt.Errorf("another server already owns this data directory")
		}
		if e = os.Remove(a.lockPath); e != nil {
			return e
		}
	}
	return fmt.Errorf("could not acquire instance lock")
}
