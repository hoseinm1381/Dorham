package backend

import (
	"database/sql"
	"encoding/json"
	"io"
	"net/url"
	"os"
	"path/filepath"
	"sync"
	"time"
)

func backupRestoreVerifiedAt() *time.Time {
	path := os.Getenv("DORHAM_RESTORE_RECEIPT")
	if path == "" {
		path = "/var/lib/dorham-ops/last-verified-restore.json"
	}
	file, err := os.Open(path)
	if err != nil {
		return nil
	}
	defer file.Close()
	var receipt struct {
		Schema     int       `json:"schema"`
		VerifiedAt time.Time `json:"verifiedAt"`
	}
	if json.NewDecoder(io.LimitReader(file, 4096)).Decode(&receipt) != nil ||
		receipt.Schema != 1 || receipt.VerifiedAt.IsZero() || receipt.VerifiedAt.After(time.Now()) {
		return nil
	}
	utc := receipt.VerifiedAt.UTC()
	return &utc
}

// OfflineBackupE shares the existing instance lock but starts no HTTP, game,
// speech or voice lifecycle. In particular it does not clear voice_members or
// alter persisted games before taking the recovery snapshot.
func OfflineBackupE(c Config, destination string) (retErr error) {
	defer func() {
		if v := recover(); v != nil {
			if e, ok := v.(error); ok {
				retErr = e
			} else {
				retErr = RecoverError(v)
			}
		}
	}()
	if c.DatabaseURL != "" {
		return APIError{Status: 400, Code: "BACKUP", Message: "PostgreSQL backups require pg_dump"}
	}
	info, e := os.Stat(filepath.Join(c.DataDir, "dorham.sqlite"))
	if e != nil || !info.Mode().IsRegular() {
		return APIError{Status: 400, Code: "BACKUP", Message: "Existing Dorham SQLite database required"}
	}
	a := &App{C: c}
	if err := a.acquireLock(); err != nil {
		return err
	}
	defer os.Remove(a.lockPath)
	// Open read-only and do not invoke startup migrations or page/WAL policy.
	// A backup must capture an older schema before any upgrade transforms it.
	sourcePath := filepath.ToSlash(filepath.Join(c.DataDir, "dorham.sqlite"))
	if len(sourcePath) > 1 && sourcePath[1] == ':' {
		sourcePath = "/" + sourcePath
	}
	source := (&url.URL{Scheme: "file", Path: sourcePath}).String() + "?mode=ro"
	raw, err := sql.Open("sqlite", source)
	if err != nil {
		return err
	}
	defer raw.Close()
	db := &DB{raw: raw, mu: &sync.Mutex{}, Dialect: "sqlite"}
	if db.One("SELECT version FROM schema_migrations LIMIT 1") == nil {
		return APIError{Status: 400, Code: "BACKUP", Message: "Dorham database required"}
	}
	db.Backup(destination)
	return os.Chmod(destination, 0600)
}

// OfflineBackup wraps OfflineBackupE for callers expecting panic-on-error behavior.
func OfflineBackup(c Config, destination string) {
	if err := OfflineBackupE(c, destination); err != nil {
		panic(err)
	}
}
