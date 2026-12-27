# `internal/speech`

Self-contained TTS runtime helpers isolated from `internal/backend`:

- **Linux cgroup v2 CPU isolation** (`cpu.go`, `cpu_linux.go`, `cpu_other.go`): caps the Python `tts-worker.py` subprocess to a configured percentage of online host CPUs via `CLONE_INTO_CGROUP` before `exec`, preventing TTS synthesis from starving live voice traffic.
- Cross-platform no-op stub on non-Linux hosts (`cpu_other.go`).

Run isolated tests:
```powershell
go test ./internal/speech/...
```
