package backend

import (
	"dorham.local/backend/internal/sysutil"
	"encoding/hex"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync/atomic"
)

type mediaPrefix struct {
	max   int
	bytes []byte
}

func (p *mediaPrefix) Write(b []byte) (int, error) {
	if len(p.bytes) < p.max {
		n := p.max - len(p.bytes)
		if n > len(b) {
			n = len(b)
		}
		p.bytes = append(p.bytes, b[:n]...)
	}
	return len(b), nil
}
func mediaSignature(name string, p []byte) bool {
	hex := hex.EncodeToString(p)
	ext := strings.ToLower(filepath.Ext(name))
	if validatedExtensions[ext] && (strings.HasPrefix(hex, "4d5a") || strings.HasPrefix(hex, "7f454c46")) {
		return false
	}
	switch ext {
	case ".pdf":
		return strings.HasPrefix(string(p), "%PDF-")
	case ".png":
		return strings.HasPrefix(hex, "89504e470d0a1a0a")
	case ".jpg", ".jpeg":
		return strings.HasPrefix(hex, "ffd8ff")
	case ".gif":
		return strings.HasPrefix(string(p), "GIF8")
	case ".zip":
		return strings.HasPrefix(hex, "504b")
	case ".7z":
		return strings.HasPrefix(hex, "377abcaf271c")
	case ".webp":
		return len(p) >= 12 && string(p[8:12]) == "WEBP"
	}
	return true
}
func mediaMIME(name string, p []byte) string {
	ext := strings.ToLower(filepath.Ext(name))
	if !mediaSignature(name, p) {
		return ""
	}
	switch ext {
	case ".png":
		return "image/png"
	case ".jpg", ".jpeg":
		return "image/jpeg"
	case ".gif":
		if len(p) >= 6 && (string(p[:6]) == "GIF87a" || string(p[:6]) == "GIF89a") {
			return "image/gif"
		}
	case ".webp":
		if len(p) >= 12 && string(p[:4]) == "RIFF" && string(p[8:12]) == "WEBP" {
			return "image/webp"
		}
	case ".mp4":
		if len(p) >= 8 && string(p[4:8]) == "ftyp" {
			return "video/mp4"
		}
	case ".webm":
		if len(p) >= 4 && hex.EncodeToString(p[:4]) == "1a45dfa3" && strings.Contains(string(p), "webm") {
			return "video/webm"
		}
	}
	return ""
}

var mediaRangeRE = regexp.MustCompile(`^bytes=(\d*)-(\d*)$`)

func mediaByteRange(header string, size int64) (start, end int64, present bool, err error) {
	if header == "" {
		return 0, size - 1, false, nil
	}
	match := mediaRangeRE.FindStringSubmatch(header)
	if match == nil || (match[1] == "" && match[2] == "") {
		return 0, 0, false, fmt.Errorf("range")
	}
	end = size - 1
	if match[1] != "" {
		start, err = strconv.ParseInt(match[1], 10, 64)
		if err != nil {
			return
		}
		if match[2] != "" {
			end, err = strconv.ParseInt(match[2], 10, 64)
			if err != nil {
				return
			}
			if end >= size {
				end = size - 1
			}
		}
	} else {
		var suffix int64
		suffix, err = strconv.ParseInt(match[2], 10, 64)
		if err != nil {
			return
		}
		if suffix == 0 {
			return 0, 0, false, fmt.Errorf("range")
		}
		start = size - suffix
		if start < 0 {
			start = 0
		}
	}
	if start >= size || end < start || start < 0 {
		return 0, 0, false, fmt.Errorf("range")
	}
	return start, end, true, nil
}
func (m *Media) serveAttachment(r *Request, preview bool) any {
	id := mediaID(r.Param("id"))
	release := m.reader(id)
	defer release()
	row := m.available(r.UID(), id)
	filename := m.file(id, false)
	f, e := os.Open(filename)
	if e == nil {
		defer f.Close()
	}
	var info os.FileInfo
	if e == nil {
		info, e = f.Stat()
	}
	invalid := func() {
		if !preview {
			m.a.DB.Run("UPDATE attachments SET state='unavailable' WHERE id=?", id)
		}
		Fail(410, "FILE_UNAVAILABLE", "This attachment is missing or corrupted.")
	}
	if e != nil || !info.Mode().IsRegular() || info.Size() != Num(row, "size") {
		invalid()
	}
	mime := func() string {
		mime := ""
		key := fmt.Sprintf("%s/%d/%d/%s", Str(row, "digest"), info.Size(), info.ModTime().UnixNano(), sysutil.FileVersion(info))
		m.verifyMu.Lock()
		defer m.verifyMu.Unlock()
		{
			m.mu.Lock()
			cached := m.checked[id]
			m.mu.Unlock()
			if cached.Key == key && cached.Expires > Now() && cached.Info != nil && os.SameFile(cached.Info, info) && sysutil.FileVersion(info) != "" {
				mime = cached.MIME
				atomic.AddInt64(&m.verificationHits, 1)
			}
		}
		if mime == "" {
			digest, prefix, e := mediaHashReader(f)
			atomic.AddInt64(&m.verifiedReads, 1)
			if e != nil || digest == "" || digest != Str(row, "digest") {
				invalid()
			}
			mime = mediaMIME(Str(row, "name"), prefix)
			if mime == "" {
				mime = "application/octet-stream"
			}
			after, err := f.Stat()
			if err != nil || after.Size() != info.Size() || !after.ModTime().Equal(info.ModTime()) || sysutil.FileVersion(after) != sysutil.FileVersion(info) {
				invalid()
			}
			{
				m.mu.Lock()
				if len(m.checked) >= 64 {
					for k := range m.checked {
						delete(m.checked, k)
						break
					}
				}
				m.checked[id] = mediaChecked{Key: key, MIME: mime, Expires: Now() + 60000, Info: info}
				m.mu.Unlock()
			}
		}
		if preview {
			Check(mime != "application/octet-stream", 415, "PREVIEW_UNSUPPORTED", "This file cannot be previewed. Download it to view.")
		}
		return mime
	}()
	r.Header("X-Content-Type-Options", "nosniff")
	r.Header("Content-Security-Policy", "sandbox; default-src 'none'")
	if preview && r.Query("thumbnail") == "1" {
		Check(info.Size() <= 16*mediaMiB && strings.HasPrefix(mime, "image/"), 415, "PREVIEW_UNSUPPORTED", "A small preview is unavailable.")
		return attachmentThumbnail(r, f)
	}
	r.Header("Accept-Ranges", "bytes")
	etag := `"` + Str(row, "digest") + `"`
	r.Header("ETag", etag)
	start, end, present := int64(0), info.Size()-1, false
	rangeHeader := r.R.Header.Get("Range")
	if expected := r.R.Header.Get("If-Range"); expected == "" || expected == etag {
		start, end, present, e = mediaByteRange(rangeHeader, info.Size())
		if e != nil {
			r.Header("Content-Range", fmt.Sprintf("bytes */%d", info.Size()))
			r.W.WriteHeader(416)
			return nil
		}
	}
	if preview {
		r.Header("Content-Type", mime)
		r.Header("Content-Disposition", "inline")
		r.Header("Cache-Control", "private, no-store")
		r.Header("Referrer-Policy", "no-referrer")
	} else {
		r.Header("Content-Type", "application/octet-stream")
		r.Header("Cache-Control", "no-store")
		encoded := url.PathEscape(Str(row, "name"))
		encoded = strings.ReplaceAll(encoded, "'", "%27")
		encoded = strings.ReplaceAll(encoded, "(", "%28")
		encoded = strings.ReplaceAll(encoded, ")", "%29")
		r.Header("Content-Disposition", fmt.Sprintf("attachment; filename=\"download\"; filename*=UTF-8''%s", encoded))
	}
	r.Header("Content-Length", strconv.FormatInt(end-start+1, 10))
	if present {
		r.Header("Content-Range", fmt.Sprintf("bytes %d-%d/%d", start, end, info.Size()))
		r.W.WriteHeader(http.StatusPartialContent)
	} else {
		r.W.WriteHeader(http.StatusOK)
	}
	if r.R.Method != "HEAD" {
		_, _ = io.CopyN(r.W, io.NewSectionReader(f, start, end-start+1), end-start+1)
	}
	return nil
}
func (m *Media) cleanupAttachments(required int64, forceScan ...bool) {
	m.mu.Lock()
	if m.sweeping {
		m.mu.Unlock()
		return
	}
	m.sweeping = true
	m.mu.Unlock()
	defer func() { m.mu.Lock(); m.sweeping = false; m.mu.Unlock() }()
	a := m.a
	storage := m.storage()
	reclaimed := int64(0)
	for _, row := range a.DB.All("SELECT * FROM attachments WHERE state<>'removed' AND (state<>'reserved' OR (resume_until=0 AND created_at<?) OR (resume_until>0 AND resume_until<?)) ORDER BY CASE WHEN expires_at<? OR state<>'ready' THEN 0 ELSE 1 END,created_at LIMIT 100", Now()-15*60000, Now(), Now()) {
		id := Str(row, "id")
		m.mu.Lock()
		active := m.writers[id] || m.readers[id] > 0
		m.mu.Unlock()
		if active || !mediaUUID.MatchString(id) {
			continue
		}
		expired := Num(row, "expires_at") < Now() || Str(row, "state") != "ready"
		pressure := Num(storage, "bytes")-reclaimed+required > Num(storage, "budget") || Num(storage, "freeBytes")+reclaimed-required < Num(storage, "reserveBytes")
		if !expired && !pressure {
			continue
		}
		a.DB.Run("UPDATE attachments SET state='unavailable' WHERE id=?", id)
		removed := true
		for _, partial := range []bool{false, true} {
			e := os.Remove(m.file(id, partial))
			if e != nil && !os.IsNotExist(e) {
				removed = false
			}
		}
		if removed {
			reclaimed += Num(row, "size")
			a.DB.Run("UPDATE attachments SET state='removed' WHERE id=?", id)
		}
		if Str(row, "message_id") != "" && a.DB.One("SELECT id FROM messages WHERE id=?", row["message_id"]) != nil {
			event := a.DB.Tx(func(tx *DB) any {
				return a.Service.Event(tx, Str(row, "conversation_id"), "message", a.Service.MessageView(tx, Str(row, "message_id")))
			})
			a.Hub.Notify("conversation:event", event)
		}
	}
	// A bounded cursor prevents directory reconciliation from retaining all names.
	a.DB.Run("DELETE FROM attachment_usage WHERE id IN (SELECT id FROM attachment_usage WHERE created_at<? LIMIT 1000)", Now()-86400000)
	m.scanMu.Lock()
	defer m.scanMu.Unlock()
	if Now() < m.nextScan && (len(forceScan) == 0 || !forceScan[0]) {
		return
	}
	if m.scan == nil {
		m.scan, _ = os.Open(a.C.AttachmentDir)
	}
	if m.scan != nil {
		entries, e := m.scan.ReadDir(100)
		for _, entry := range entries {
			name := entry.Name()
			if entry.IsDir() || len(name) != 40 && len(name) != 41 {
				continue
			}
			ext := filepath.Ext(name)
			id := strings.TrimSuffix(name, ext)
			if !mediaUUID.MatchString(id) || (ext != ".bin" && ext != ".part") {
				continue
			}
			m.mu.Lock()
			active := m.writers[id] || m.readers[id] > 0
			m.mu.Unlock()
			if !active && a.DB.One("SELECT id FROM attachments WHERE id=?", id) == nil {
				os.Remove(filepath.Join(a.C.AttachmentDir, name))
			}
		}
		if e == io.EOF || len(entries) < 100 {
			m.scan.Close()
			m.scan = nil
			m.nextScan = Now() + 5*60000
		}
	}
}
