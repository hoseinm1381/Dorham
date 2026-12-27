//go:build !linux

package sysutil

import "os"

// FileVersion fails closed on platforms without a reliable change-time fingerprint.
func FileVersion(info os.FileInfo) string { return "" }
