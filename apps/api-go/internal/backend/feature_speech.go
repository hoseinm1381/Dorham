package backend

import (
	"bytes"
	"context"
	"encoding/base64"
	"encoding/binary"
	"encoding/json"
	"errors"
	"io"
	"log"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/gorilla/websocket"
)

const maxSpeechPlusAudio = 2 * 1024 * 1024

var speechPlusClient = &http.Client{
	CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
}
var speechPlusRequests = make(chan struct{}, 1)

func speechEndpointToken(endpoint string) (string, bool) {
	var approved map[string]string
	if json.Unmarshal([]byte(os.Getenv("DORHAM_TTS_PLUS_ENDPOINTS")), &approved) != nil {
		return "", false
	}
	token, ok := approved[endpoint]
	return token, ok
}

func speechEnabled(value M) bool {
	if !Bool(value, "enabled") {
		return false
	}
	endpoint := Str(value, "endpoint")
	token, approved := speechEndpointToken(endpoint)
	return approved && (endpoint != openAIRealtimeSpeechEndpoint || strings.TrimSpace(token) != "")
}

func validateSpeechSettings(value M) M {
	Strict(value, "enabled", "endpoint", "model", "voice", "label", "timeoutSeconds", "monthlyCharacters", "globalMonthlyCharacters", "requestId")
	enabled := VBool(value, "enabled")
	endpoint := VString(value, "endpoint", 0, 300, true)
	if endpoint != "" {
		u, err := url.Parse(endpoint)
		token, approved := speechEndpointToken(endpoint)
		https := err == nil && u.Scheme == "https" && u.Host != "" && u.User == nil && u.Fragment == "" && u.RawQuery == "" && !u.ForceQuery
		realtime := endpoint == openAIRealtimeSpeechEndpoint && strings.TrimSpace(token) != ""
		Check(approved && (https || realtime), 400, "VALIDATION", "Choose a server-approved HTTPS speech or OpenAI Realtime endpoint.")
	}
	model := VString(value, "model", 0, 100, true)
	voice := VString(value, "voice", 0, 100, true)
	label := VString(value, "label", 1, 60, true)
	Check(endpoint != openAIRealtimeSpeechEndpoint || model == "" || strings.HasPrefix(model, "gpt-realtime-"), 400, "VALIDATION", "Choose a GPT Realtime model for the Realtime endpoint.")
	Check(!enabled || endpoint != "" && model != "" && voice != "", 400, "VALIDATION", "Configure an endpoint, model and voice before enabling TTS Plus.")
	monthly := VInt(value, "monthlyCharacters", 400, 1000000)
	global := VInt(value, "globalMonthlyCharacters", monthly, 10000000)
	return M{"enabled": enabled, "endpoint": endpoint, "model": model, "voice": voice, "label": label, "timeoutSeconds": VInt(value, "timeoutSeconds", 2, 15), "monthlyCharacters": monthly, "globalMonthlyCharacters": global}
}

func synthesizePlus(value M, text string, report func(*speechTokenUsage)) ([]byte, error) {
	select {
	case speechPlusRequests <- struct{}{}:
		defer func() { <-speechPlusRequests }()
	default:
		return nil, errors.New("speech provider is busy")
	}
	endpoint := Str(value, "endpoint")
	token, approved := speechEndpointToken(endpoint)
	if !approved {
		return nil, errors.New("speech provider is not configured")
	}
	ctx, cancel := context.WithTimeout(context.Background(), time.Duration(N(value["timeoutSeconds"]))*time.Second)
	defer cancel()
	if endpoint == openAIRealtimeSpeechEndpoint {
		return synthesizeRealtimeSpeech(ctx, websocket.DefaultDialer, token, Str(value, "model"), Str(value, "voice"), text, report)
	}
	payload := M{"model": value["model"], "voice": value["voice"], "input": text, "response_format": "wav"}
	body, err := json.Marshal(payload)
	if err != nil {
		return nil, err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, endpoint, bytes.NewReader(body))
	if err != nil {
		return nil, err
	}
	req.Header.Set("Content-Type", "application/json")
	if token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	resp, err := speechPlusClient.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return nil, errors.New("speech provider request failed")
	}
	data, err := io.ReadAll(io.LimitReader(resp.Body, maxSpeechPlusAudio+1))
	if err != nil || len(data) > maxSpeechPlusAudio || !validPlusWAV(data) {
		return nil, errors.New("invalid speech provider WAV")
	}
	return data, nil
}

func validPlusWAV(data []byte) bool {
	if len(data) < 44 || string(data[:4]) != "RIFF" || string(data[8:12]) != "WAVE" || int64(binary.LittleEndian.Uint32(data[4:])) != int64(len(data)-8) {
		return false
	}
	var bytesPerSecond, blockAlign int
	for offset := 12; offset+8 <= len(data); {
		kind := string(data[offset : offset+4])
		size := int(binary.LittleEndian.Uint32(data[offset+4:]))
		offset += 8
		if size > len(data)-offset {
			return false
		}
		body := data[offset : offset+size]
		switch kind {
		case "fmt ":
			if len(body) < 16 || binary.LittleEndian.Uint16(body) != 1 || binary.LittleEndian.Uint16(body[14:]) != 16 {
				return false
			}
			channels := int(binary.LittleEndian.Uint16(body[2:]))
			rate := int(binary.LittleEndian.Uint32(body[4:]))
			blockAlign = channels * 2
			bytesPerSecond = rate * blockAlign
			if channels < 1 || channels > 2 || rate < 8000 || rate > 48000 || int(binary.LittleEndian.Uint16(body[12:])) != blockAlign || int(binary.LittleEndian.Uint32(body[8:])) != bytesPerSecond {
				return false
			}
		case "data":
			return bytesPerSecond > 0 && size > 0 && size%blockAlign == 0 && size <= 45*bytesPerSecond
		}
		offset += size + size%2
	}
	return false
}

type speechPlusStats struct {
	requests, errors, fallbacks atomic.Int64
	retryAfter                  atomic.Int64
}

type localSpeechVoiceSpec struct {
	ID            string `json:"id"`
	Label         string `json:"label"`
	LabelFa       string `json:"labelFa,omitempty"`
	Description   string `json:"description,omitempty"`
	DescriptionFa string `json:"descriptionFa,omitempty"`
	Badge         string `json:"badge,omitempty"`
	Gender        string `json:"gender,omitempty"`
	Bilingual     bool   `json:"bilingual,omitempty"`
	Engine        string `json:"engine,omitempty"`
	File          string `json:"file,omitempty"`
	PreviewFile   string `json:"previewFile,omitempty"`
}

var defaultLocalSpeechVoices = []localSpeechVoiceSpec{
	{ID: "female", Label: "Female", LabelFa: "زن", Description: "Natural Persian voice", DescriptionFa: "صدای طبیعی فارسی", Gender: "female", Engine: "pocket", File: "female_short.f32.bin", PreviewFile: "female.wav"},
	{ID: "male", Label: "Male", LabelFa: "مرد", Description: "Clear broadcast-style Persian voice", DescriptionFa: "صدای مردانه و واضح فارسی", Gender: "male", Engine: "pocket", File: "male_news.f32.bin", PreviewFile: "male.wav"},
	{ID: "khadijah", Label: "Khadijah", LabelFa: "خدیجه", Description: "Bilingual Persian & English voice", DescriptionFa: "صدای دوزبانه فارسی و انگلیسی", Badge: "FA/EN", Gender: "female", Bilingual: true, Engine: "khadijah", PreviewFile: "khadijah.wav"},
	{ID: "seyed_mohamad", Label: "Seyed Mohamad", LabelFa: "سیدمحمد", Description: "Cloned friend voice · just for fun", DescriptionFa: "صدای کلون‌شده دوستان · برای شوخی", Badge: "Fake", Gender: "male", Engine: "pocket", File: "sm_cand3_strong.f32.bin", PreviewFile: "seyed_mohamad.wav"},
}

var (
	speechVoiceIDPattern = regexp.MustCompile(`^[a-z0-9][a-z0-9_-]{0,47}$`)
	speechPreviewPattern = regexp.MustCompile(`^[a-z0-9][a-z0-9_-]{0,47}\.wav$`)
	speechVoicesCacheMu  sync.Mutex
	speechVoicesCacheMod time.Time
	speechVoicesCacheVal []localSpeechVoiceSpec
)

func speechVoicesFilePath() string {
	if p := strings.TrimSpace(os.Getenv("DORHAM_TTS_VOICES_FILE")); p != "" {
		return p
	}
	models := strings.TrimSpace(os.Getenv("DORHAM_TTS_MODELS"))
	if models == "" {
		models = "/opt/dorham-tts/voices"
	}
	return filepath.Join(filepath.Dir(models), "pocket", "voices.json")
}

func speechPreviewsDirPath() string {
	if p := strings.TrimSpace(os.Getenv("DORHAM_TTS_PREVIEWS_DIR")); p != "" {
		return p
	}
	models := strings.TrimSpace(os.Getenv("DORHAM_TTS_MODELS"))
	if models == "" {
		models = "/opt/dorham-tts/voices"
	}
	return filepath.Join(filepath.Dir(models), "previews")
}

func loadLocalSpeechVoices() []localSpeechVoiceSpec {
	path := speechVoicesFilePath()
	info, err := os.Stat(path)
	if err != nil || info.IsDir() {
		return defaultLocalSpeechVoices
	}
	speechVoicesCacheMu.Lock()
	defer speechVoicesCacheMu.Unlock()
	if len(speechVoicesCacheVal) > 0 && info.ModTime().Equal(speechVoicesCacheMod) {
		return speechVoicesCacheVal
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		return defaultLocalSpeechVoices
	}
	var parsed []localSpeechVoiceSpec
	if json.Unmarshal(raw, &parsed) != nil {
		return defaultLocalSpeechVoices
	}
	out := make([]localSpeechVoiceSpec, 0, len(parsed))
	seen := map[string]bool{}
	for _, v := range parsed {
		v.ID = strings.ToLower(strings.TrimSpace(v.ID))
		if v.ID == "" || v.ID == "plus" || v.ID == "standard" || seen[v.ID] || !speechVoiceIDPattern.MatchString(v.ID) {
			continue
		}
		if strings.TrimSpace(v.Label) == "" {
			v.Label = v.ID
		}
		seen[v.ID] = true
		out = append(out, v)
	}
	if len(out) == 0 {
		return defaultLocalSpeechVoices
	}
	speechVoicesCacheMod = info.ModTime()
	speechVoicesCacheVal = out
	return out
}

func localSpeechVoiceIDs() []string {
	list := loadLocalSpeechVoices()
	ids := make([]string, 0, len(list))
	for _, v := range list {
		ids = append(ids, v.ID)
	}
	return ids
}

func normalizeLocalSpeechVoice(voice, fallback string) string {
	ids := localSpeechVoiceIDs()
	for _, id := range ids {
		if voice == id {
			return id
		}
	}
	for _, id := range ids {
		if fallback == id {
			return id
		}
	}
	return "khadijah"
}

func localSpeechVoiceCatalog(defaultVoice string) []M {
	def := normalizeLocalSpeechVoice(defaultVoice, "khadijah")
	specs := loadLocalSpeechVoices()
	items := make([]M, 0, len(specs))
	for _, v := range specs {
		item := M{
			"id":      v.ID,
			"label":   v.Label,
			"default": def == v.ID,
		}
		if v.LabelFa != "" {
			item["labelFa"] = v.LabelFa
		}
		if v.Description != "" {
			item["description"] = v.Description
		}
		if v.DescriptionFa != "" {
			item["descriptionFa"] = v.DescriptionFa
		}
		if v.Badge != "" {
			item["badge"] = v.Badge
		}
		if v.Gender != "" {
			item["gender"] = v.Gender
		}
		if v.Bilingual {
			item["bilingual"] = true
		}
		preview := strings.TrimSpace(v.PreviewFile)
		if preview == "" {
			preview = v.ID + ".wav"
		}
		if speechPreviewPattern.MatchString(preview) {
			item["previewUrl"] = "/api/v1/speech/previews/" + preview
		}
		items = append(items, item)
	}
	return items
}

func (a *App) registerSpeechPlus() {
	a.Route("GET", "/api/v1/speech/previews/{file}", false, func(r *Request) any {
		file := strings.TrimSpace(r.Param("file"))
		Check(speechPreviewPattern.MatchString(file), 400, "VALIDATION", "Invalid preview file.")
		candidates := []string{
			filepath.Join(speechPreviewsDirPath(), file),
			filepath.Join("apps", "web", "dist", "speech-previews", file),
			filepath.Join("/opt/dorham/apps/web/dist/speech-previews", file),
		}
		for _, p := range candidates {
			data, err := os.ReadFile(p)
			if err == nil && len(data) > 44 && string(data[:4]) == "RIFF" && string(data[8:12]) == "WAVE" {
				r.Header("Cache-Control", "public, max-age=3600")
				r.Header("Content-Type", "audio/wav")
				r.Header("Content-Length", S(len(data)))
				r.W.WriteHeader(200)
				r.W.Write(data)
				return nil
			}
		}
		Fail(404, "NOT_FOUND", "Speech preview not found.")
		return nil
	})
	a.Route("PUT", "/api/v1/features/speech", true, func(r *Request) any {
		Strict(r.Body, "voice", "requestId")
		allowed := append([]string{"standard", "plus"}, localSpeechVoiceIDs()...)
		voice := VEnum(r.Body, "voice", allowed)
		defaultVoice := normalizeLocalSpeechVoice(a.C.TTSDefaultVoice, "khadijah")
		return a.DB.Tx(func(tx *DB) any {
			requireLiveSession(tx, r)
			if voice == "plus" {
				Check(featureAvailable(tx, r.UID(), "ttsPlus") && speechEnabled(featureSetting(tx, "speech")), 403, "FEATURE_REQUIRED", "TTS Plus is unavailable.")
				tx.Run("UPDATE users SET speech_plus=1 WHERE id=?", r.UID())
				return M{"success": true, "voice": "plus"}
			}
			selected := defaultVoice
			if voice != "standard" {
				selected = normalizeLocalSpeechVoice(voice, defaultVoice)
			}
			tx.Run("UPDATE users SET speech_plus=0,speech_voice=? WHERE id=?", selected, r.UID())
			return M{"success": true, "voice": selected}
		})
	})
	a.Route("POST", "/api/v1/admin/features/speech/preview", true, func(r *Request) any {
		var value M
		featureAdmin(r, func(tx *DB) any {
			Strict(r.Body, "settings", "text", "requestId")
			value = validateSpeechSettings(Obj(r.Body["settings"]))
			return nil
		})
		sample := VString(r.Body, "text", 1, 120, true)
		data, err := synthesizePlus(value, sample, nil)
		switch {
		case errors.Is(err, errRealtimeSpeechRegion):
			Fail(502, "SPEECH_PROVIDER_REGION", "The provider refused requests from this server's region.")
		case errors.Is(err, errRealtimeSpeechCredential):
			Fail(502, "SPEECH_PROVIDER_AUTH", "The provider refused authorization for this server credential.")
		case errors.Is(err, errRealtimeSpeechQuota):
			Fail(502, "SPEECH_PROVIDER_QUOTA", "The provider reported a quota or rate limit.")
		case errors.Is(err, errRealtimeSpeechMismatch):
			Fail(502, "SPEECH_PREVIEW_TEXT_CHANGED", "The speech transcript differed from the preview text.")
		}
		Check(err == nil, 502, "SPEECH_PREVIEW_FAILED", "The speech provider could not return a WAV preview.")
		return M{"wav": base64.StdEncoding.EncodeToString(data)}
	})
}

func reservePlusSpeech(tx *DB, uid, text, month string) M {
	if !featureAvailable(tx, uid, "ttsPlus") || !Bool(tx.One("SELECT speech_plus FROM users WHERE id=?", uid), "speech_plus") {
		return nil
	}
	value := featureSetting(tx, "speech")
	if !speechEnabled(value) {
		return nil
	}
	chars := int64(TextLen(strings.TrimSpace(text)))
	used := N(tx.One("SELECT characters FROM feature_speech_usage WHERE user_id=? AND month=?", uid, month)["characters"])
	total := N(tx.One("SELECT COALESCE(SUM(characters),0) AS total FROM feature_speech_usage WHERE month=?", month)["total"])
	if used+chars > N(value["monthlyCharacters"]) || total+chars > N(value["globalMonthlyCharacters"]) {
		return nil
	}
	tx.Run("INSERT INTO feature_speech_usage(user_id,month,characters) VALUES(?,?,?) ON CONFLICT(user_id,month) DO UPDATE SET characters=feature_speech_usage.characters+excluded.characters", uid, month, chars)
	return value
}

func (s *mediaSpeech) runPlus(job mediaSpeechJob) {
	defer func() {
		if r := recover(); r != nil {
			log.Printf("dorham: tts plus job panic: %s", safePanicSummary(r))
			s.progress(job, 100, "finished")
		}
	}()
	if len(s.audience(job)) == 0 {
		s.progress(job, 100, "finished")
		return
	}
	s.progress(job, 0, "preparing")
	var data []byte
	if s.plusStats.retryAfter.Load() <= Now() {
		text := Str(job.Message, "content")
		month := speechMeterMonth()
		settings := Obj(s.m.a.DB.Tx(func(tx *DB) any { return reservePlusSpeech(tx, job.UID, text, month) }))
		if len(settings) > 0 {
			s.plusStats.requests.Add(1)
			var usage *speechTokenUsage
			audio, err := synthesizePlus(settings, text, func(reported *speechTokenUsage) { usage = reported })
			recordSpeechMeter(s.m.a.DB, job.UID, month, Str(settings, "model"), Str(settings, "endpoint") == openAIRealtimeSpeechEndpoint, usage)
			if err != nil {
				s.plusStats.errors.Add(1)
				if !errors.Is(err, errRealtimeSpeechMismatch) {
					s.plusStats.retryAfter.Store(Now() + 30000)
				}
			} else if featureAvailable(s.m.a.DB, job.UID, "ttsPlus") && speechEnabled(featureSetting(s.m.a.DB, "speech")) {
				data = audio
			}
		}
	}
	if len(data) > 0 {
		if s.waitFirst(job) {
			s.publish(job, data, 0, 1)
		}
		s.progress(job, 100, "finished")
		return
	}
	s.plusStats.fallbacks.Add(1)
	s.mu.Lock()
	if !s.closed && s.queued < 4 {
		s.queued++
		s.jobs <- job
		s.mu.Unlock()
		return
	}
	s.mu.Unlock()
	s.progress(job, 100, "finished")
	s.notice(job.UID, "Speech is busy. Your text message was sent normally.")
}
