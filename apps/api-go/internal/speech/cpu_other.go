//go:build !linux

package speech

import (
	"dorham.local/backend/internal/kit"
	"errors"
	"os/exec"
)

type speechCPUGroup struct{}

func prepareSpeechCPU(_ *exec.Cmd, percent int) (*speechCPUGroup, func(), error) {
	if percent != 0 {
		return nil, func() {}, errors.New("TTS CPU isolation requires Linux cgroup v2")
	}
	return nil, func() {}, nil
}
func (g *speechCPUGroup) kill()          {}
func (g *speechCPUGroup) metrics() kit.M { return kit.M{"enabled": false} }
