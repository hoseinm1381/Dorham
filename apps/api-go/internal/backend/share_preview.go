package backend

import (
	"bytes"
	"encoding/base64"
	"image/jpeg"
)

const maxSharePreviewLength = 36 * 1024

// Keep at most one still per sharing connection. The current lease and voice
// epoch gate both writes and reads, so a stopped share can never be fetched.
type sharePreview struct {
	lease, epoch, image string
	storedAt            int64
}

func (h *Hub) setSharePreview(p *peer, b M) M {
	Strict(b, "requestId", "leaseId", "image")
	lease := VString(b, "leaseId", 1, 80, false)
	encoded := VString(b, "image", 0, maxSharePreviewLength, false)
	member, owner := h.pointerContext(p, lease)
	Check(Str(owner, "socket_id") == p.id, 403, "FORBIDDEN", "Only the sharer can update a preview.")
	channel, epoch := Str(member, "channel_id"), Str(member, "epoch")
	h.a.Service.Channel(h.a.DB, p.uid, channel)
	if encoded != "" {
		now := Now()
		Check(now-p.previewAt >= 500, 429, "RATE_LIMIT", "Wait a moment before updating the preview.")
		p.previewAt = now // The event handler serializes actions for each peer.
		raw, err := base64.StdEncoding.Strict().DecodeString(encoded)
		Check(err == nil, 400, "VALIDATION", "Invalid screen preview.")
		config, err := jpeg.DecodeConfig(bytes.NewReader(raw))
		Check(err == nil && config.Width > 0 && config.Width <= 640 && config.Height > 0 && config.Height <= 360, 400, "VALIDATION", "Invalid screen preview dimensions.")
	}
	p.mu.Lock()
	next := sharePreview{}
	if encoded != "" {
		next = sharePreview{lease, epoch, encoded, Now()}
	}
	changed := p.preview.lease != next.lease || p.preview.image != next.image
	p.preview = next
	p.mu.Unlock()
	if changed {
		for _, other := range h.a.DB.All("SELECT socket_id FROM voice_members WHERE channel_id=? AND heartbeat>=?", channel, Now()-30000) {
			// The invalidation carries no image and cannot expose it via socket replay.
			h.EmitSocket(Str(other, "socket_id"), "share:preview:changed", M{"leaseId": lease})
		}
	}
	return M{}
}

func (h *Hub) getSharePreview(p *peer, b M) M {
	Strict(b, "requestId", "leaseId")
	lease := VString(b, "leaseId", 1, 80, false)
	member, owner := h.pointerContext(p, lease)
	h.a.Service.Channel(h.a.DB, p.uid, Str(member, "channel_id"))
	image := ""
	if sharer := h.pointerPeer(Str(owner, "socket_id")); sharer != nil {
		sharer.mu.Lock()
		if sharer.preview.lease == lease && sharer.preview.epoch == Str(owner, "epoch") {
			image = sharer.preview.image
		}
		sharer.mu.Unlock()
	}
	return M{"image": image}
}
