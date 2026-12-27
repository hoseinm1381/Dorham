package backend

import (
	"fmt"
	"os"
	"path/filepath"
	"strconv"
	"strings"
)

type Config struct {
	DataDir, DatabaseURL, Host, PublicURL                                                                                    string
	Port, MaxUsers, MaxOnline, MaxVoice, RoomShares, GlobalShares, RetentionDays, MaxMessages, MaxDatabaseMiB, MaxAvatarsMiB int
	Origins, StunURLs, TurnURLs, TrustedProxies                                                                              []string
	Secure, Production, RegistrationOpen, GuestsEnabled                                                                      bool
	BootstrapSecret, MediaTransport, LivekitURL, LivekitAPIURL, LivekitKey, LivekitSecret                                    string
	ScreenMaxBitrate, ScreenMaxFrameRate, StandardShareSlots, MaxGuests                                                      int
	TurnUsername, TurnPassword, TurnSecret, CloudflareTurnKeyID, CloudflareTurnAPIToken                                      string
	AttachmentDir                                                                                                            string
	AttachmentBudgetMiB, UploadReserveMiB, UploadConcurrency, UploadSoftMiB, UploadHardMiB, UploadSmallMiB                   int
	MediaAdmissionSecret                                                                                                     string
	TTSIdleSeconds, TTSAudioCacheMiB, TTSCPUPercent, TTSTimeoutSeconds                                                       int
	TTSKeepWarm                                                                                                              bool
	TTSDefaultVoice                                                                                                          string
	// Test overrides are accepted only by explicitly enabled, loopback-only fixtures.
	RateLimit bool
}

func env(k, d string) string {
	if v, ok := os.LookupEnv(k); ok {
		return v
	}
	return d
}

func envDefault(k, d string) string {
	if value := os.Getenv(k); value != "" {
		return value
	}
	return d
}

func envInt(k string, d int, zero ...bool) int {
	var err error
	n := envIntE(k, d, len(zero) > 0 && zero[0], &err)
	if err != nil {
		panic(err)
	}
	return n
}

func envIntE(k string, d int, zero bool, firstErr *error) int {
	if *firstErr != nil {
		return d
	}
	s := env(k, "")
	if s == "" {
		return d
	}
	n, e := strconv.Atoi(s)
	if e != nil || n < 0 || (n == 0 && !zero) {
		*firstErr = fmt.Errorf("invalid %s", k)
		return d
	}
	return n
}

func envList(k, d string) []string {
	out := []string{}
	for _, v := range strings.Split(env(k, d), ",") {
		if v = strings.TrimSpace(v); v != "" {
			out = append(out, v)
		}
	}
	return out
}

func absolute(s string) string {
	v, e := filepath.Abs(s)
	if e != nil {
		panic(e)
	}
	return v
}

func absoluteE(s string, firstErr *error) string {
	if *firstErr != nil {
		return s
	}
	v, e := filepath.Abs(s)
	if e != nil {
		*firstErr = e
		return s
	}
	return v
}

// LoadConfigE parses and validates server configuration from environment variables.
func LoadConfigE() (Config, error) {
	var err error
	production := env("NODE_ENV", "") == "production"
	host := "127.0.0.1"
	if production {
		host = "0.0.0.0"
	}
	data := absoluteE(envDefault("DATA_DIR", "./data"), &err)
	c := Config{
		DataDir:                data,
		DatabaseURL:            env("DATABASE_URL", ""),
		Host:                   envDefault("HOST", host),
		Port:                   envIntE("SERVER_PORT", 3001, false, &err),
		PublicURL:              envDefault("PUBLIC_URL", "http://localhost:3001"),
		Origins:                envList("ALLOWED_ORIGINS", "http://localhost:5173,http://localhost:3001,capacitor://localhost,https://localhost,dorham://app"),
		Secure:                 production || env("COOKIE_SECURE", "") == "true",
		Production:             production,
		RateLimit:              true,
		BootstrapSecret:        env("BOOTSTRAP_ADMIN_SECRET", ""),
		RegistrationOpen:       env("REGISTRATION_OPEN", "") != "false",
		MaxUsers:               envIntE("MAX_USERS", 250, false, &err),
		MaxOnline:              envIntE("MAX_ONLINE_USERS", 50, false, &err),
		MaxVoice:               envIntE("MAX_VOICE_PARTICIPANTS", 16, false, &err),
		RoomShares:             envIntE("MAX_ROOM_SHARES", 0, true, &err),
		GlobalShares:           envIntE("MAX_GLOBAL_SHARES", 0, true, &err),
		RetentionDays:          envIntE("MESSAGE_RETENTION_DAYS", 90, false, &err),
		MaxMessages:            envIntE("MAX_MESSAGES", 50000, false, &err),
		MaxDatabaseMiB:         envIntE("MAX_DATABASE_MIB", 256, false, &err),
		MaxAvatarsMiB:          envIntE("MAX_AVATARS_MIB", 16, false, &err),
		StunURLs:               envList("STUN_URLS", ""),
		TurnURLs:               envList("TURN_URLS", ""),
		TurnUsername:           env("TURN_USERNAME", ""),
		TurnPassword:           env("TURN_PASSWORD", ""),
		TurnSecret:             env("TURN_SECRET", ""),
		CloudflareTurnKeyID:    env("CLOUDFLARE_TURN_KEY_ID", ""),
		CloudflareTurnAPIToken: env("CLOUDFLARE_TURN_API_TOKEN", ""),
		MediaTransport:         env("MEDIA_TRANSPORT", "mesh"),
		LivekitURL:             env("LIVEKIT_URL", ""),
		LivekitAPIURL:          env("LIVEKIT_API_URL", ""),
		LivekitKey:             env("LIVEKIT_API_KEY", ""),
		LivekitSecret:          env("LIVEKIT_API_SECRET", ""),
		ScreenMaxBitrate:       envIntE("SCREEN_MAX_BITRATE", 1500000, false, &err),
		ScreenMaxFrameRate:     envIntE("SCREEN_MAX_FRAME_RATE", 30, false, &err),
		StandardShareSlots:     envIntE("STANDARD_SHARE_SLOTS", 3, false, &err),
		TrustedProxies:         envList("TRUSTED_PROXIES", ""),
		GuestsEnabled:          env("GUESTS_ENABLED", "") != "false",
		MaxGuests:              envIntE("MAX_GUESTS", 100, false, &err),
		AttachmentDir:          absoluteE(envDefault("ATTACHMENT_DIR", filepath.Join(data, "attachments")), &err),
		AttachmentBudgetMiB:    envIntE("ATTACHMENT_BUDGET_MIB", 2048, false, &err),
		UploadReserveMiB:       envIntE("UPLOAD_FREE_RESERVE_MIB", 2048, false, &err),
		UploadConcurrency:      envIntE("UPLOAD_CONCURRENCY", 2, false, &err),
		UploadSoftMiB:          envIntE("UPLOAD_DAILY_SOFT_MIB", 512, false, &err),
		UploadHardMiB:          envIntE("UPLOAD_DAILY_HARD_MIB", 1024, false, &err),
		UploadSmallMiB:         envIntE("UPLOAD_SMALL_FILE_MIB", 2, false, &err),
		MediaAdmissionSecret:   env("MEDIA_ADMISSION_SECRET", ""),
		TTSKeepWarm:            env("TTS_KEEP_WARM", "true") != "false",
		TTSIdleSeconds:         envIntE("TTS_IDLE_SECONDS", 180, false, &err),
		TTSAudioCacheMiB:       envIntE("TTS_AUDIO_CACHE_MIB", 8, false, &err),
		TTSCPUPercent:          envIntE("TTS_CPU_PERCENT", 0, true, &err),
		TTSTimeoutSeconds:      envIntE("TTS_TIMEOUT_SECONDS", 0, true, &err),
		TTSDefaultVoice:        env("TTS_DEFAULT_VOICE", "khadijah"),
	}
	if err != nil {
		return Config{}, err
	}
	if c.TTSCPUPercent > 100 {
		return Config{}, fmt.Errorf("TTS_CPU_PERCENT must be between 0 and 100")
	}
	if c.TTSTimeoutSeconds == 0 {
		c.TTSTimeoutSeconds = 60
		if c.TTSCPUPercent > 0 {
			c.TTSTimeoutSeconds = 300
		}
	}
	if c.TTSTimeoutSeconds > 3600 {
		return Config{}, fmt.Errorf("TTS_TIMEOUT_SECONDS must be at most 3600")
	}
	if (c.CloudflareTurnKeyID == "") != (c.CloudflareTurnAPIToken == "") {
		return Config{}, APIError{Status: 500, Code: "CONFIG", Message: "Both Cloudflare TURN credentials required"}
	}
	if c.MediaTransport != "mesh" && c.MediaTransport != "livekit" {
		return Config{}, APIError{Status: 500, Code: "CONFIG", Message: "Invalid MEDIA_TRANSPORT"}
	}
	if c.MediaTransport == "livekit" && (c.LivekitURL == "" || c.LivekitKey == "" || c.LivekitSecret == "") {
		return Config{}, APIError{Status: 500, Code: "CONFIG", Message: "LiveKit credentials required"}
	}
	if c.ScreenMaxBitrate < 64000 || c.ScreenMaxBitrate > 10000000 || c.ScreenMaxFrameRate > 30 {
		return Config{}, APIError{Status: 500, Code: "CONFIG", Message: "Invalid screen publishing policy"}
	}
	if c.AttachmentDir == c.DataDir || c.AttachmentDir == filepath.VolumeName(c.AttachmentDir)+string(filepath.Separator) {
		return Config{}, APIError{Status: 500, Code: "CONFIG", Message: "ATTACHMENT_DIR must be a dedicated directory"}
	}
	if c.UploadHardMiB < c.UploadSoftMiB || c.UploadSmallMiB > 100 {
		return Config{}, APIError{Status: 500, Code: "CONFIG", Message: "Invalid shared upload policy"}
	}
	if c.MediaAdmissionSecret != "" && len(c.MediaAdmissionSecret) < 32 {
		return Config{}, APIError{Status: 500, Code: "CONFIG", Message: "Invalid media admission secret"}
	}
	if c.TTSIdleSeconds > 3600 || c.TTSAudioCacheMiB > 64 {
		return Config{}, APIError{Status: 500, Code: "CONFIG", Message: "Invalid TTS budget"}
	}
	if production && !strings.HasPrefix(c.PublicURL, "https://") {
		return Config{}, APIError{Status: 500, Code: "CONFIG", Message: "Production PUBLIC_URL must use HTTPS"}
	}
	return c, nil
}

// LoadConfig parses configuration and panics on invalid startup settings.
func LoadConfig() Config {
	c, err := LoadConfigE()
	if err != nil {
		panic(err)
	}
	return c
}
