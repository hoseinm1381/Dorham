package backend

import (
	"bufio"
	"bytes"
	"dorham.local/backend/internal/sysutil"
	"encoding/base64"
	"encoding/json"
	"errors"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"time"

	"dorham.local/backend/internal/speech"
)

type mediaWorkerReply struct {
	data  []byte
	err   error
	ready bool
}
type mediaSpeechWorker struct {
	mu                        sync.Mutex
	cmd                       *exec.Cmd
	input                     io.WriteCloser
	replies                   chan mediaWorkerReply
	updates                   chan int
	exited                    chan struct{}
	closed, busy              bool
	lastUsed, idle            int64
	starts, idleStops         int
	start                     func() *exec.Cmd
	cpuPercent                int
	timeout                   time.Duration
	isolation                 *speech.CPUGroup
	keepWarm, ready, pressure bool
	memoryStops               int
	nextWarm                  int64
	memory                    func() (int64, int64, bool)
}

func (w *mediaSpeechWorker) launch() error {
	var cmd *exec.Cmd
	if w.start != nil {
		cmd = w.start()
	} else {
		python := os.Getenv("DORHAM_TTS_PYTHON")
		if python == "" {
			python = "/opt/dorham-tts/venv/bin/python"
		}
		if _, e := os.Stat(python); e != nil {
			return e
		}
		worker, e := filepath.Abs("deployment/tts-worker.py")
		if e != nil {
			return e
		}
		cmd = exec.Command(python, "-u", worker)
	}
	sysutil.HideWindow(cmd)
	if cmd.Env == nil {
		cmd.Env = os.Environ()
	}
	cmd.Env = mediaWorkerEnv(cmd.Env)
	in, e := cmd.StdinPipe()
	if e != nil {
		return e
	}
	out, e := cmd.StdoutPipe()
	if e != nil {
		in.Close()
		return e
	}
	cmd.Stderr = io.Discard
	group, release, e := speech.PrepareCPU(cmd, w.cpuPercent)
	if e != nil {
		in.Close()
		out.Close()
		return e
	}
	defer release()
	if e = cmd.Start(); e != nil {
		in.Close()
		out.Close()
		if group != nil {
			group.Kill()
		}
		return e
	}
	replies := make(chan mediaWorkerReply, 1)
	updates := make(chan int, 1)
	exited := make(chan struct{})
	w.cmd = cmd
	w.input = in
	w.replies = replies
	w.updates = updates
	w.exited = exited
	w.starts++
	w.ready = false
	w.isolation = group
	go func() {
		defer close(exited)
		scanner := bufio.NewScanner(out)
		scanner.Buffer(make([]byte, 4096), 4001000)
		for scanner.Scan() {
			var response struct {
				Audio    string `json:"audio"`
				Ready    bool   `json:"ready"`
				Progress *int   `json:"progress"`
			}
			data := scanner.Bytes()
			var err error
			var audio []byte
			decoded := json.Unmarshal(data, &response)
			if decoded == nil && response.Progress != nil && *response.Progress >= 0 && *response.Progress < 100 && response.Audio == "" && !response.Ready {
				// Progress has its own bounded latest-value slot. It must never
				// occupy or displace the terminal audio/error response.
				select {
				case updates <- *response.Progress:
				default:
					select {
					case <-updates:
					default:
					}
					select {
					case updates <- *response.Progress:
					default:
					}
				}
				continue
			}
			if decoded != nil || len(response.Audio) > 4000000 || (response.Audio == "" && !response.Ready) {
				err = errors.New("invalid speech response")
			} else if !response.Ready {
				audio, err = base64.StdEncoding.DecodeString(response.Audio)
				if len(audio) > 3000000 || !bytes.HasPrefix(audio, []byte("RIFF")) {
					err = errors.New("invalid speech audio")
				}
			}
			select {
			case replies <- mediaWorkerReply{data: audio, err: err, ready: response.Ready}:
			default:
			}
		}
		select {
		case replies <- mediaWorkerReply{err: errors.New("speech worker exited")}:
		default:
		}
		cmd.Wait()
	}()
	return nil
}
func mediaWorkerEnv(env []string) []string {
	out := []string{}
	for _, value := range env {
		if !strings.HasPrefix(value, "OMP_NUM_THREADS=") && !strings.HasPrefix(value, "OPENBLAS_NUM_THREADS=") {
			out = append(out, value)
		}
	}
	return append(out, "OMP_NUM_THREADS=1", "OPENBLAS_NUM_THREADS=1")
}

type speechWorkerRequest struct {
	Text     string `json:"text,omitempty"`
	Voice    string `json:"voice,omitempty"`
	Progress bool   `json:"progress,omitempty"`
	Warmup   bool   `json:"warmup,omitempty"`
}

func (w *mediaSpeechWorker) synthesize(text string, cold func()) ([]byte, error) {
	return w.request(speechWorkerRequest{Text: text}, cold)
}
func (w *mediaSpeechWorker) synthesizeProgress(text string, cold func(), progress func(int)) ([]byte, error) {
	return w.request(speechWorkerRequest{Text: text, Progress: true}, cold, progress)
}
func (w *mediaSpeechWorker) synthesizeVoiceProgress(voice, text string, cold func(), progress func(int)) ([]byte, error) {
	return w.request(speechWorkerRequest{Voice: voice, Text: text, Progress: true}, cold, progress)
}
func (w *mediaSpeechWorker) request(request speechWorkerRequest, cold func(), callbacks ...func(int)) ([]byte, error) {
	w.mu.Lock()
	if w.closed || w.busy {
		w.mu.Unlock()
		return nil, errors.New("speech unavailable")
	}
	if w.cmd != nil {
		select {
		case <-w.exited:
			w.retireLocked()
		default:
		}
	}
	wasCold := w.cmd == nil
	if w.keepWarm && !w.memorySafeLocked(wasCold) {
		w.pressure = true
		w.retireLocked()
		w.mu.Unlock()
		return nil, errors.New("speech memory pressure")
	}
	if wasCold {
		if e := w.launch(); e != nil {
			w.mu.Unlock()
			return nil, e
		}
	}
	w.pressure = false
	w.busy = true
	w.lastUsed = Now()
	input, replies, updates, exit := w.input, w.replies, w.updates, w.exited
	select {
	case <-updates:
	default:
	}
	w.mu.Unlock()
	defer func() { w.mu.Lock(); w.busy = false; w.lastUsed = Now(); w.mu.Unlock() }()
	if wasCold && cold != nil {
		cold()
	}
	_, e := io.WriteString(input, JSON(request)+"\n")
	if e != nil {
		w.mu.Lock()
		w.retireLocked()
		w.mu.Unlock()
		return nil, e
	}
	deadline := w.timeout
	if deadline <= 0 {
		deadline = 60 * time.Second
	}
	timer := time.NewTimer(deadline)
	defer timer.Stop()
	for {
		select {
		case percent := <-updates:
			if len(callbacks) > 0 && callbacks[0] != nil {
				callbacks[0](percent)
			}
		case reply := <-replies:
			if reply.err == nil && reply.ready != request.Warmup {
				return nil, errors.New("unexpected speech response")
			}
			if request.Warmup && reply.err == nil {
				w.mu.Lock()
				w.ready = w.cmd != nil
				w.mu.Unlock()
			}
			return reply.data, reply.err
		case <-exit:
			return nil, errors.New("speech exited")
		case <-timer.C:
			w.mu.Lock()
			w.retireLocked()
			w.mu.Unlock()
			return nil, errors.New("speech timeout")
		}
	}
}
func (w *mediaSpeechWorker) retireLocked() {
	if w.cmd == nil {
		return
	}
	w.input.Close()
	if w.isolation != nil {
		w.isolation.Kill()
	}
	w.cmd.Process.Kill()
	select {
	case <-w.exited:
	case <-time.After(2 * time.Second):
	}
	w.cmd = nil
	w.ready = false
	w.input = nil
	w.replies = nil
	w.updates = nil
	w.exited = nil
}
func (w *mediaSpeechWorker) cleanup() {
	w.mu.Lock()
	defer w.mu.Unlock()
	if w.cmd != nil {
		select {
		case <-w.exited:
			w.retireLocked()
			w.nextWarm = Now() + 30000
		default:
		}
	}
	if !w.closed && w.keepWarm && !w.memorySafeLocked(false) {
		w.pressure = true
		if w.cmd != nil {
			w.memoryStops++
			w.retireLocked()
		}
	}
	if !w.closed && !w.keepWarm && w.cmd != nil && !w.busy && Now()-w.lastUsed >= w.idle {
		w.idleStops++
		w.retireLocked()
	}
}
func (w *mediaSpeechWorker) metrics() M {
	w.mu.Lock()
	defer w.mu.Unlock()
	var pid any
	if w.cmd != nil {
		pid = w.cmd.Process.Pid
	}
	cpu := M{"enabled": w.cpuPercent > 0, "percentOfHost": w.cpuPercent}
	if w.isolation != nil {
		cpu = w.isolation.Metrics()
	}
	return M{"running": w.cmd != nil, "stopping": false, "pid": pid, "busy": w.busy, "starts": w.starts, "idleStops": w.idleStops, "idleSeconds": w.idle / 1000, "keepWarm": w.keepWarm, "modelsReady": w.ready, "memoryPressure": w.pressure, "memoryStops": w.memoryStops, "timeoutSeconds": int64(w.timeout / time.Second), "cpu": cpu}
}

const speechMemoryNotice = "TTS was unloaded to free server memory. Speech will resume when enough memory is available. Your text message was sent normally."

// The restart reserve includes room for both models, avoiding reload/evict loops.
func (w *mediaSpeechWorker) memorySafeLocked(launch bool) bool {
	read := w.memory
	if read == nil {
		read = sysutil.MemoryHeadroom
	}
	host, service, ok := read()
	if !ok {
		return runtime.GOOS != "linux"
	}
	reserve := int64(0)
	if launch || w.pressure {
		reserve = 512 * mediaMiB
	}
	return host >= 384*mediaMiB+reserve && service >= 192*mediaMiB+reserve
}
func (w *mediaSpeechWorker) underPressure() bool {
	w.mu.Lock()
	defer w.mu.Unlock()
	return w.pressure
}
func (w *mediaSpeechWorker) prewarm() {
	w.mu.Lock()
	if !w.keepWarm || w.closed || w.busy || w.ready || Now() < w.nextWarm || !w.memorySafeLocked(w.cmd == nil) {
		w.mu.Unlock()
		return
	}
	w.nextWarm = Now() + 60000
	w.mu.Unlock()
	_, err := w.request(speechWorkerRequest{Warmup: true}, nil)
	if err == nil {
		w.mu.Lock()
		w.pressure = false
		w.nextWarm = 0
		w.mu.Unlock()
	}
}
func (w *mediaSpeechWorker) close() {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.closed = true
	w.retireLocked()
}
