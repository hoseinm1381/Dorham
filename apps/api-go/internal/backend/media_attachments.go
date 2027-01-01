package backend

import (
	"crypto/sha256"
	"dorham.local/backend/internal/sysutil"
	"encoding/hex"
	"io"
	"os"
	"strings"
	"unicode/utf8"
)

var validatedExtensions = map[string]bool{".pdf": true, ".txt": true, ".md": true, ".csv": true, ".json": true, ".zip": true, ".7z": true, ".png": true, ".jpg": true, ".jpeg": true, ".webp": true, ".gif": true, ".mp3": true, ".ogg": true, ".wav": true, ".mp4": true, ".webm": true}

func mediaRetention(size int64) int64 {
	if size <= 10*mediaMiB {
		return 7 * 86400000
	}
	return 86400000
}
func (m *Media) storage() M {
	row := m.a.DB.One("SELECT COALESCE(SUM(size),0) AS bytes FROM attachments WHERE state IN ('reserved','ready')")
	free, e := sysutil.FreeBytes(m.a.C.AttachmentDir)
	mediaMust(e)
	return M{"bytes": Num(row, "bytes"), "budget": int64(m.a.C.AttachmentBudgetMiB) * mediaMiB, "freeBytes": free, "reserveBytes": int64(m.a.C.UploadReserveMiB) * mediaMiB}
}
func (m *Media) Storage() M { return m.storage() }
func (m *Media) ResolveTicket(token, id string) string {
	if len(token) != 43 {
		return ""
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	ticket, ok := m.tickets[Hash(token)]
	if !ok || ticket.File != id || ticket.Expires <= Now() {
		return ""
	}
	return ticket.Session
}
func (m *Media) available(uid, id string) M {
	row := m.a.DB.One("SELECT a.* FROM attachments a JOIN messages m ON m.id=a.message_id WHERE a.id=? AND a.state='ready' AND a.expires_at>? AND m.deleted=0", id, Now())
	Check(row != nil, 410, "FILE_UNAVAILABLE", "This attachment has expired or is unavailable.")
	m.a.Service.Conversation(m.a.DB, uid, Str(row, "conversation_id"))
	return row
}
func (m *Media) reader(id string) func() {
	m.mu.Lock()
	count := 0
	for _, n := range m.readers {
		count += n
	}
	if count >= 4 {
		m.mu.Unlock()
		Fail(429, "DOWNLOAD_BUSY", "Downloads are busy. Retry shortly.")
	}
	m.readers[id]++
	m.mu.Unlock()
	return func() {
		m.mu.Lock()
		defer m.mu.Unlock()
		m.readers[id]--
		if m.readers[id] <= 0 {
			delete(m.readers, id)
		}
	}
}

// Reserve budget and retire old files in one transaction. Physical deletion
// must wait for commit, including when there are too few eligible files.
func (m *Media) retireForBudget(tx *DB, needed int64) {
	if needed <= 0 {
		return
	}
	for _, row := range tx.All("SELECT id,size FROM attachments WHERE state='ready' ORDER BY CASE WHEN expires_at<=? THEN 0 ELSE 1 END,created_at,id LIMIT 100", Now()) {
		id := Str(row, "id")
		m.mu.Lock()
		active := m.writers[id] || m.readers[id] > 0
		m.mu.Unlock()
		if active || !mediaUUID.MatchString(id) {
			continue
		}
		tx.Run("UPDATE attachments SET state='unavailable' WHERE id=?", id)
		needed -= Num(row, "size")
		if needed <= 0 {
			return
		}
	}
	Fail(507, "UPLOAD_STORAGE", "File storage has insufficient free space.")
}

func (m *Media) registerAttachments() {
	a := m.a
	a.Route("POST", "/api/v1/attachments", true, func(r *Request) any {
		Check(!Bool(r.User, "guest"), 403, "GUEST_UPLOAD", "Guests cannot upload files.")
		b := r.Body
		cid, name, rid, size := Str(b, "conversationId"), strings.TrimSpace(Str(b, "name")), mediaRequest(Str(b, "requestId")), Num(b, "size")
		valid := name != "." && name != ".." && !strings.ContainsAny(name, "\u202a\u202b\u202c\u202d\u202e") && cid != "" && len(cid) <= 80 && utf8.RuneCountInString(name) > 0 && utf8.RuneCountInString(name) <= 180 && size >= 1 && size <= 100*mediaMiB && F(b["size"]) == float64(size)
		switch b["size"].(type) {
		case jsonNumber, float64, int, int64:
		default:
			valid = false
		}
		if _, ok := b["name"].(string); !ok {
			valid = false
		}
		if _, ok := b["conversationId"].(string); !ok {
			valid = false
		}
		for _, c := range name {
			if c < 32 || c == 127 || c == '/' || c == '\\' {
				valid = false
			}
		}
		Check(valid, 400, "VALIDATION", "Invalid attachment metadata.")
		storage := m.storage()
		reserved := false
		result := a.DB.Tx(func(tx *DB) any {
			a.Service.Conversation(tx, r.UID(), cid, true)
			old := tx.One("SELECT * FROM attachments WHERE user_id=? AND request_id=?", r.UID(), rid)
			if old != nil {
				Check(Str(old, "conversation_id") == cid && Str(old, "name") == name && Num(old, "size") == size, 409, "IDEMPOTENCY_CONFLICT", "Upload identifier already has different input.")
				return M{"id": old["id"], "state": old["state"], "expiresAt": Num(old, "expires_at"), "resumable": Num(old, "resume_until") > 0}
			}
			usage := tx.One("SELECT COALESCE(SUM(bytes),0) AS bytes FROM attachment_usage WHERE user_id=? AND created_at>?", r.UID(), Now()-86400000)
			Check(Num(usage, "bytes")+size <= uploadAllowance(tx, r.UID()), 429, "UPLOAD_QUOTA", "Your rolling daily upload allowance has been reached.")
			global := Num(tx.One("SELECT COALESCE(SUM(bytes),0) AS bytes FROM attachment_usage WHERE created_at>?", Now()-86400000), "bytes")
			Check(global+size <= int64(a.C.UploadHardMiB)*mediaMiB, 429, "UPLOAD_GLOBAL_HARD", "The shared daily upload allowance has been reached.")
			Check(global+size <= int64(a.C.UploadSoftMiB)*mediaMiB || size <= int64(a.C.UploadSmallMiB)*mediaMiB, 429, "UPLOAD_SMALL_ONLY", "Only files up to 2 MiB are allowed after the shared normal allowance is used. Compress pictures or try again later.")
			Check(tx.One("SELECT id FROM attachments WHERE user_id=? AND state='reserved'", r.UID()) == nil, 429, "UPLOAD_BUSY", "Finish or cancel your current upload first.")
			Check(Num(tx.One("SELECT COUNT(*) AS count FROM attachment_usage WHERE user_id=? AND created_at>?", r.UID(), Now()-86400000), "count") < 200, 429, "UPLOAD_COUNT", "At most 200 uploads are allowed per day.")
			pending := Num(tx.One("SELECT COALESCE(SUM(size),0) AS bytes FROM attachments WHERE state='reserved'"), "bytes")
			allocated := Num(tx.One("SELECT COALESCE(SUM(size),0) AS bytes FROM attachments WHERE state IN ('reserved','ready')"), "bytes")
			Check(Num(storage, "freeBytes")-pending-size >= Num(storage, "reserveBytes"), 507, "UPLOAD_STORAGE", "File storage has insufficient free space.")
			m.retireForBudget(tx, allocated+size-Num(storage, "budget"))
			id, now := ID(), Now()
			expires := now + mediaRetention(size)
			resumeUntil := int64(0)
			if B(b["resumable"]) {
				resumeUntil = now + 6*3600000
			}
			tx.Run("INSERT INTO attachments(id,user_id,conversation_id,request_id,name,size,state,created_at,expires_at,resume_until) VALUES(?,?,?,?,?,?,?,?,?,?)", id, r.UID(), cid, rid, name, size, "reserved", now, expires, resumeUntil)
			tx.Run("INSERT INTO attachment_usage(id,user_id,bytes,created_at) VALUES(?,?,?,?)", id, r.UID(), size, now)
			reserved = true
			return M{"id": id, "state": "reserved", "expiresAt": expires, "resumable": resumeUntil > 0}
		})
		if reserved {
			m.cleanupAttachments(0)
		}
		return result
	})
	a.Route("POST", "/api/v1/attachments/{id}/content", true, func(r *Request) any {
		id := mediaID(r.Param("id"))
		Check(!Bool(r.User, "guest"), 403, "GUEST_UPLOAD", "Guests cannot upload files.")
		m.mu.Lock()
		busy := len(m.writers) >= a.C.UploadConcurrency || m.writers[id]
		if !busy {
			m.writers[id] = true
		}
		m.mu.Unlock()
		Check(!busy, 429, "UPLOAD_BUSY", "Uploads are busy. Retry shortly.")
		owned, complete := false, false
		defer func() {
			m.mu.Lock()
			delete(m.writers, id)
			m.mu.Unlock()
			if owned && !complete {
				a.DB.Run("UPDATE attachments SET state='unavailable' WHERE id=? AND user_id=? AND state='reserved'", id, r.UID())
				os.Remove(m.file(id, true))
			}
		}()
		row := a.DB.One("SELECT * FROM attachments WHERE id=? AND user_id=?", id, r.UID())
		Check(row != nil, 404, "NOT_FOUND", "Upload is unavailable.")
		a.Service.Conversation(a.DB, r.UID(), Str(row, "conversation_id"), true)
		if Str(row, "state") == "ready" {
			return M{"id": id, "state": "ready"}
		}
		owned = Str(row, "state") == "reserved"
		Check(owned && Num(row, "created_at")+15*60000 >= Now(), 410, "UPLOAD_EXPIRED", "Upload reservation expired.")
		size := Num(row, "size")
		Check(r.R.ContentLength == size && strings.Split(r.R.Header.Get("Content-Type"), ";")[0] == "application/octet-stream", 400, "UPLOAD_SIZE", "Send exactly the reserved bytes as application/octet-stream.")
		f, e := os.OpenFile(m.file(id, true), os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0600)
		mediaMust(e)
		defer f.Close()
		h := sha256.New()
		prefix := &mediaPrefix{max: 16}
		n, e := io.Copy(io.MultiWriter(f, h, prefix), io.LimitReader(r.R.Body, size+1))
		if e != nil || n != size {
			Fail(400, "UPLOAD_SIZE", "Upload was incomplete.")
		}
		mediaMust(f.Close())
		Check(mediaSignature(Str(row, "name"), prefix.bytes), 400, "FILE_TYPE", "File contents do not match the supported file type.")
		mediaMust(os.Rename(m.file(id, true), m.file(id, false)))
		a.DB.Run("UPDATE attachments SET state='ready',digest=? WHERE id=? AND state='reserved'", hex.EncodeToString(h.Sum(nil)), id)
		complete = true
		return M{"id": id, "state": "ready"}
	})
	a.Route("PATCH", "/api/v1/attachments/{id}/content", true, func(r *Request) any { return m.uploadChunk(r) })
	a.Route("GET", "/api/v1/attachments/{id}/transfer", true, func(r *Request) any {
		id := mediaID(r.Param("id"))
		row := m.resumableUpload(r, id)
		r.Header("Cache-Control", "no-store")
		if Str(row, "state") == "ready" {
			return M{"offset": Num(row, "size"), "state": "ready"}
		}
		return M{"offset": m.uploadOffset(id), "state": "reserved"}
	})
	a.Route("DELETE", "/api/v1/attachments/{id}", true, func(r *Request) any {
		id := mediaID(r.Param("id"))
		mediaRequest(Str(r.Body, "requestId"))
		m.mu.Lock()
		busy := m.writers[id]
		m.mu.Unlock()
		Check(!busy, 409, "UPLOAD_BUSY", "Cancel the active transfer before removing the reservation.")
		a.DB.Run("UPDATE attachments SET state='unavailable' WHERE id=? AND user_id=? AND message_id IS NULL", id, r.UID())
		m.cleanupAttachments(0)
		return M{"success": true}
	})
	a.Route("GET", "/api/v1/attachments/{id}/status", true, func(r *Request) any {
		row := a.DB.One("SELECT * FROM attachments WHERE id=? AND user_id=? AND message_id IS NULL AND state='ready' AND expires_at>?", r.Param("id"), r.UID(), Now())
		Check(row != nil, 410, "FILE_UNAVAILABLE", "This draft attachment has expired or is unavailable.")
		a.Service.Conversation(a.DB, r.UID(), Str(row, "conversation_id"), true)
		return M{"id": row["id"], "name": row["name"], "size": Num(row, "size"), "expiresAt": Num(row, "expires_at"), "available": true}
	})
	// Looking up a lost reservation must not reserve another slot or charge the daily limit.
	a.Route("GET", "/api/v1/uploads/reservation/{requestId}", true, func(r *Request) any {
		request := mediaRequest(r.Param("requestId"))
		row := a.DB.One("SELECT id FROM attachments WHERE user_id=? AND request_id=? AND message_id IS NULL AND state IN ('reserved','ready')", r.UID(), request)
		return M{"id": Str(row, "id")}
	})
	a.Route("GET", "/api/v1/uploads/usage", true, func(r *Request) any {
		limit := uploadAllowance(a.DB, r.UID())
		if Bool(r.User, "guest") {
			limit = 0
		}
		return M{"usedBytes": Num(a.DB.One("SELECT COALESCE(SUM(bytes),0) AS bytes FROM attachment_usage WHERE user_id=? AND created_at>?", r.UID(), Now()-86400000), "bytes"), "limitBytes": limit, "maxFileBytes": 100 * mediaMiB, "sharedUsedBytes": Num(a.DB.One("SELECT COALESCE(SUM(bytes),0) AS bytes FROM attachment_usage WHERE created_at>?", Now()-86400000), "bytes"), "softBytes": int64(a.C.UploadSoftMiB) * mediaMiB, "hardBytes": int64(a.C.UploadHardMiB) * mediaMiB, "smallFileBytes": int64(a.C.UploadSmallMiB) * mediaMiB}
	})
	a.Route("POST", "/api/v1/attachments/{id}/preview", true, func(r *Request) any {
		mediaRequest(Str(r.Body, "requestId"))
		Check(len(r.Body) == 1, 400, "VALIDATION", "Unexpected preview input.")
		id := mediaID(r.Param("id"))
		m.available(r.UID(), id)
		m.mu.Lock()
		defer m.mu.Unlock()
		now := Now()
		owned := []string{}
		order := m.ticketOrder[:0]
		for _, k := range m.ticketOrder {
			t, ok := m.tickets[k]
			if !ok {
				continue
			}
			if t.Expires <= now {
				delete(m.tickets, k)
				continue
			}
			order = append(order, k)
			if t.Session == Str(r.Session, "id") {
				owned = append(owned, k)
			}
		}
		m.ticketOrder = order
		for len(owned) >= 32 {
			delete(m.tickets, owned[0])
			owned = owned[1:]
		}
		for len(m.tickets) >= 512 && len(m.ticketOrder) > 0 {
			delete(m.tickets, m.ticketOrder[0])
			m.ticketOrder = m.ticketOrder[1:]
		}
		ticket, expires := Token(), now+5*60000
		key := Hash(ticket)
		m.tickets[key] = mediaTicket{Str(r.Session, "id"), id, expires}
		m.ticketOrder = append(m.ticketOrder, key)
		return M{"path": "/api/v1/attachments/" + id + "/media?media_ticket=" + ticket, "expiresAt": expires}
	})
	a.Route("GET", "/api/v1/attachments/{id}/download", true, func(r *Request) any { return m.serveAttachment(r, false) })
	a.Route("GET", "/api/v1/attachments/{id}/media", true, func(r *Request) any { return m.serveAttachment(r, true) })
}
