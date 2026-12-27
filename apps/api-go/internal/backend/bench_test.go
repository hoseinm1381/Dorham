package backend

import (
	"fmt"
	"testing"
)

func BenchmarkHubLatencies50Peers(b *testing.B) {
	h := &Hub{peers: map[string]*peer{}}
	now := Now()
	for i := 0; i < 50; i++ {
		uid := fmt.Sprintf("u-%d", i)
		sid := fmt.Sprintf("s-%d", i)
		p := &peer{id: sid, uid: uid}
		if i%2 == 0 {
			ms := int64(20 + i)
			ts := now
			p.latency = &PeerLatency{UserID: uid, Milliseconds: &ms, MeasuredAt: &ts}
		}
		h.peers[sid] = p
	}
	b.ReportAllocs()
	b.ResetTimer()
	for b.Loop() {
		_ = h.latencies()
	}
}

func BenchmarkDBMetrics(b *testing.B) {
	d := &DB{stats: &dbStats{}}
	b.ReportAllocs()
	b.ResetTimer()
	for b.Loop() {
		_ = d.Metrics()
	}
}
