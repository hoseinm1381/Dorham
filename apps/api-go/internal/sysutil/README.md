# `internal/sysutil`

OS-conditional system helpers isolated from `internal/backend` so build-tag files (`linux`, `windows`, `!windows`, `!linux`) stay in one place:

- **Disk space**: `FreeBytes(path)` (`disk_unix.go`, `disk_windows.go`)
- **File change-time fingerprint**: `FileVersion(info)` (`file_version_linux.go`, `file_version_other.go`)
- **Subprocess window hiding**: `HideWindow(cmd)` (`process_unix.go`, `process_windows.go`)
- **Host & cgroup v2 memory headroom**: `MemoryHeadroom()` (`memory_linux.go`, `memory_other.go`)
- **Process liveness, CPU & RSS metrics**: `ProcessAlive`, `ProcessCPU`, `ProcessRSS` (`platform_unix.go`, `platform_windows.go`)

Always verify both Windows (`npm run build:api:go`) and Linux (`npm run build:api:go -- --linux`) builds after editing this package.
