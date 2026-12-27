package turn

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	"net/http"
	"net/url"
	"regexp"
	"sync"
	"time"
)

// CloudflareTTL is the requested Cloudflare TURN credential TTL in seconds.
const CloudflareTTL int64 = 86400

// ErrUnavailable is returned when TURN credentials cannot be safely obtained.
var ErrUnavailable = errors.New("TURN_UNAVAILABLE")

// IceServer is a typed WebRTC ICE server entry whose JSON matches the legacy wire format.
type IceServer struct {
	URLs       []string `json:"urls"`
	Username   string   `json:"username,omitempty"`
	Credential string   `json:"credential,omitempty"`
}

func cloneServers(rows []IceServer) []IceServer {
	out := make([]IceServer, len(rows))
	for i, r := range rows {
		urls := make([]string, len(r.URLs))
		copy(urls, r.URLs)
		out[i] = IceServer{
			URLs:       urls,
			Username:   r.Username,
			Credential: r.Credential,
		}
	}
	return out
}

type cacheEntry struct {
	until   int64
	done    chan struct{}
	servers []IceServer
	failed  bool
}

// Client fetches, validates, and single-flight caches per-user Cloudflare TURN credentials.
type Client struct {
	keyID, apiToken string
	HTTPClient      *http.Client
	BaseURL         string
	Now             func() int64
	mu              sync.Mutex
	cache           map[string]*cacheEntry
	order           []string
}

// NewClient creates a bounded, redirect-denying Cloudflare TURN client.
func NewClient(keyID, apiToken string) *Client {
	return &Client{
		keyID:    keyID,
		apiToken: apiToken,
		HTTPClient: &http.Client{
			Timeout: 5 * time.Second,
			CheckRedirect: func(*http.Request, []*http.Request) error {
				return fmt.Errorf("redirect denied")
			},
		},
		BaseURL: "https://rtc.live.cloudflare.com",
		Now:     func() int64 { return time.Now().UnixMilli() },
		cache:   map[string]*cacheEntry{},
	}
}

// ForUser returns an isolated copy of validated ICE servers for uid, coalescing concurrent lookups.
func (t *Client) ForUser(uid string) ([]IceServer, error) {
	now := t.Now()
	t.mu.Lock()
	if old := t.cache[uid]; old != nil && old.until > now {
		t.mu.Unlock()
		<-old.done
		if old.failed {
			return nil, ErrUnavailable
		}
		return cloneServers(old.servers), nil
	}
	order := t.order[:0]
	for _, id := range t.order {
		if e := t.cache[id]; e != nil && e.until > now {
			order = append(order, id)
		} else {
			delete(t.cache, id)
		}
	}
	t.order = order
	if len(t.cache) >= 100 && len(t.order) > 0 {
		delete(t.cache, t.order[0])
		t.order = t.order[1:]
	}
	entry := &cacheEntry{until: now + 60000, done: make(chan struct{})}
	t.cache[uid] = entry
	t.order = append(t.order, uid)
	t.mu.Unlock()

	entry.servers, entry.failed = t.generate()
	close(entry.done)
	if entry.failed {
		return nil, ErrUnavailable
	}
	return cloneServers(entry.servers), nil
}

var cloudflareURLPattern = regexp.MustCompile(`^(stun|turn|turns):(?:stun|turn)\.cloudflare\.com:(3478|443|80|5349)(\?transport=(udp|tcp))?$`)

func (t *Client) generate() (servers []IceServer, failed bool) {
	// Provider payloads can contain credentials. Never leak underlying transport/JSON
	// errors or panic values across the safe generic ErrUnavailable boundary.
	failed = true
	defer func() {
		if recover() != nil {
			log.Print("dorham: cloudflare TURN generation recovered from panic")
			servers = nil
			failed = true
		}
	}()
	req, err := http.NewRequest(
		http.MethodPost,
		t.BaseURL+"/v1/turn/keys/"+url.PathEscape(t.keyID)+"/credentials/generate-ice-servers",
		bytes.NewBufferString(`{"ttl":86400}`),
	)
	if err != nil {
		return
	}
	req.Header.Set("Authorization", "Bearer "+t.apiToken)
	req.Header.Set("Content-Type", "application/json")
	res, err := t.HTTPClient.Do(req)
	if err != nil {
		return
	}
	defer res.Body.Close()
	if res.StatusCode < 200 || res.StatusCode >= 300 {
		return
	}
	data, err := io.ReadAll(io.LimitReader(res.Body, 65537))
	if err != nil || len(data) > 65536 {
		return
	}
	var parsed struct {
		IceServers []struct {
			URLs       json.RawMessage `json:"urls"`
			Username   *string         `json:"username"`
			Credential *string         `json:"credential"`
		} `json:"iceServers"`
	}
	if json.Unmarshal(data, &parsed) != nil || len(parsed.IceServers) < 1 || len(parsed.IceServers) > 8 {
		return
	}
	servers = []IceServer{}
	relay := false
	for _, r := range parsed.IceServers {
		var urls []string
		var single string
		if json.Unmarshal(r.URLs, &single) == nil {
			urls = []string{single}
		} else if json.Unmarshal(r.URLs, &urls) != nil || len(urls) < 1 || len(urls) > 12 {
			return nil, true
		}
		if r.Username != nil && (len(*r.Username) < 1 || len(*r.Username) > 2048) {
			return nil, true
		}
		if r.Credential != nil && (len(*r.Credential) < 1 || len(*r.Credential) > 2048) {
			return nil, true
		}
		valid := []string{}
		hasRelay := false
		for _, u := range urls {
			if cloudflareURLPattern.MatchString(u) {
				valid = append(valid, u)
				if (len(u) >= 5 && u[:5] == "turn:") || (len(u) >= 6 && u[:6] == "turns:") {
					hasRelay = true
				}
			}
		}
		if len(valid) == 0 {
			continue
		}
		if hasRelay && (r.Username == nil || r.Credential == nil) {
			return nil, true
		}
		srv := IceServer{URLs: valid}
		if r.Username != nil {
			srv.Username = *r.Username
		}
		if r.Credential != nil {
			srv.Credential = *r.Credential
		}
		servers = append(servers, srv)
		relay = relay || hasRelay
	}
	if !relay {
		return nil, true
	}
	return servers, false
}
