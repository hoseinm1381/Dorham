package backend

import (
	"os"
	"path/filepath"
)

// StorageStatus mirrors the exact JSON contract of /api/v1/metrics storage fields.
type StorageStatus struct {
	DatabaseBytes       *int64   `json:"databaseBytes"`
	DatabaseBudgetBytes *int64   `json:"databaseBudgetBytes"`
	AvatarBytes         int64    `json:"avatarBytes"`
	AvatarBudgetBytes   int64    `json:"avatarBudgetBytes"`
	Warnings            []string `json:"warnings"`
}

func (a *App) storageStatus() (StorageStatus, error) {
	status := StorageStatus{
		AvatarBudgetBytes: int64(a.C.MaxAvatarsMiB) * 1048576,
		Warnings:          []string{},
	}
	if a.DB.Dialect == "sqlite" {
		dbBytes := Num(a.DB.One("PRAGMA page_count"), "page_count") * Num(a.DB.One("PRAGMA page_size"), "page_size")
		dbBudget := int64(a.C.MaxDatabaseMiB) * 1048576
		status.DatabaseBytes = &dbBytes
		status.DatabaseBudgetBytes = &dbBudget
	}
	entries, e := os.ReadDir(filepath.Join(a.C.DataDir, "avatars"))
	if e != nil {
		return StorageStatus{}, e
	}
	for _, f := range entries {
		s, e := f.Info()
		if e != nil {
			return StorageStatus{}, e
		}
		status.AvatarBytes += s.Size()
	}
	if status.DatabaseBytes != nil && *status.DatabaseBytes*10 >= *status.DatabaseBudgetBytes*8 {
		status.Warnings = append(status.Warnings, "Database is at least 80% of its page budget. Prune data or migrate storage.")
	}
	if status.AvatarBytes*10 >= status.AvatarBudgetBytes*8 {
		status.Warnings = append(status.Warnings, "Avatar storage is at least 80% of its budget.")
	}
	return status, nil
}
