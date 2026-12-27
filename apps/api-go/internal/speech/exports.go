package speech

import (
	"os/exec"

	"dorham.local/backend/internal/kit"
)

// CPUGroup represents an isolated cgroup v2 CPU quota for the TTS worker subprocess.
type CPUGroup = speechCPUGroup

// PrepareCPU configures cgroup v2 CPU throttling for cmd before execution.
func PrepareCPU(cmd *exec.Cmd, percent int) (*CPUGroup, func(), error) {
	return prepareSpeechCPU(cmd, percent)
}

// Kill terminates all processes inside the CPU cgroup and cleans it up.
func (g *speechCPUGroup) Kill() { g.kill() }

// Metrics returns diagnostic cgroup v2 quota/throttling metrics.
func (g *speechCPUGroup) Metrics() kit.M { return g.metrics() }

// Quota computes cgroup v2 cpu.max quota and period in microseconds.
func Quota(percent, cpus int) (int64, int64, error) { return speechCPUQuota(percent, cpus) }

// OnlineCPUs parses a Linux sysfs CPU range string (e.g. "0-3,5").
func OnlineCPUs(value string) (int, error) { return speechOnlineCPUs(value) }
