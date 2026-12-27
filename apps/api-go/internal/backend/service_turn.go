package backend

import "dorham.local/backend/internal/turn"

const CloudflareTurnTTL = turn.CloudflareTTL

type CloudflareTurn struct {
	*turn.Client
}

func NewCloudflareTurn(keyID, apiToken string) *CloudflareTurn {
	return &CloudflareTurn{Client: turn.NewClient(keyID, apiToken)}
}

func (t *CloudflareTurn) ForUser(uid string) []M {
	servers, err := t.Client.ForUser(uid)
	if err != nil {
		Fail(503, "TURN_UNAVAILABLE", "The media relay is unavailable. Please retry shortly or contact the server owner.")
	}
	out := make([]M, len(servers))
	for i, s := range servers {
		row := M{"urls": s.URLs}
		if s.Username != "" {
			row["username"] = s.Username
		}
		if s.Credential != "" {
			row["credential"] = s.Credential
		}
		out[i] = row
	}
	return out
}
