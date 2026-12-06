package backend

import (
	"regexp"
	"strings"
)

var publicChannelID = regexp.MustCompile(`^[a-z0-9][a-z0-9-]{2,31}$`)

func channelOpenToNewMember(tx *DB, channel M) bool {
	override := tx.One("SELECT permissions FROM channel_overrides WHERE channel_id=? AND role='member'", channel["id"])
	permissions := M{}
	if override != nil {
		permissions = Obj(Parse(S(override["permissions"])))
	}
	p := ResolveCustomPermissions("member", nil, permissions)
	if !B(p["view"]) {
		return false
	}
	return S(channel["kind"]) != "voice" || (!B(channel["locked"]) && tx.One("SELECT tag_id FROM channel_tags WHERE channel_id=? LIMIT 1", channel["id"]) == nil)
}

func (s *Service) SearchPublicChannels(uid, query string) []M {
	term := strings.ToLower(strings.TrimSpace(query))
	like := "%" + strings.NewReplacer("!", "!!", "%", "!%", "_", "!_").Replace(term) + "%"
	return s.DB.Tx(func(tx *DB) any {
		tx = tx.Snapshot()
		out := []M{}
		guest := B(tx.One("SELECT guest FROM users WHERE id=?", uid)["guest"])
		for _, row := range tx.All(`
			SELECT c.*,s.name AS server_name,s.icon AS server_icon,
				CASE WHEN m.user_id IS NULL THEN 0 ELSE 1 END AS joined
			FROM channels c JOIN servers s ON s.id=c.server_id
			LEFT JOIN members m ON m.server_id=s.id AND m.user_id=?
			WHERE c.public_id IS NOT NULL AND (?=0 OR s.allow_guests=1)
			  AND NOT EXISTS (SELECT 1 FROM server_bans b WHERE b.user_id=? AND b.server_id=s.id)
			  AND (c.public_id LIKE ? ESCAPE '!' OR LOWER(c.name) LIKE ? ESCAPE '!')
			ORDER BY CASE WHEN c.public_id=? THEN 0 ELSE 1 END,c.public_id LIMIT 200
		`, uid, serviceBoolInt(guest), uid, like, like, term) {
			if !channelOpenToNewMember(tx, row) {
				continue
			}
			if B(row["joined"]) && serviceAttempt(func() { s.Channel(tx, uid, S(row["id"])) }) != nil {
				continue
			}
			out = append(out, M{"publicId": row["public_id"], "name": row["name"], "kind": row["kind"], "serverName": row["server_name"], "serverIcon": row["server_icon"], "joined": B(row["joined"])})
			if len(out) == 30 {
				break
			}
		}
		return out
	}).([]M)
}

func (s *Service) JoinPublicChannel(uid, rid, publicID string) M {
	r := s.Mutate(uid, rid, "channel.public.join", M{"publicId": publicID}, func(tx *DB) any {
		channel := tx.One("SELECT * FROM channels WHERE public_id=?", publicID)
		Check(channel != nil && channelOpenToNewMember(tx, channel), 404, "NOT_FOUND", "This public channel is unavailable.")
		server := S(channel["server_id"])
		s.ensureInvitedMember(tx, uid, server)
		s.Channel(tx, uid, S(channel["id"]))
		return M{"id": server, "channelId": channel["id"]}
	})
	s.Notify("state:changed", M{})
	return serviceResult(r)
}

func (s *Service) InvitePreview(uid, code string) M {
	return serviceResult(s.DB.Tx(func(tx *DB) any {
		tx = tx.Snapshot()
		row := tx.One(`SELECT i.channel_id,i.expires_at,s.id AS server_id,s.name,s.icon
			FROM invites i JOIN servers s ON s.id=i.server_id
			WHERE i.hash=? AND i.expires_at>=? AND i.remaining>0`, Hash(code), Now())
		Check(row != nil, 404, "INVITE_EXPIRED", "Invite is invalid, expired, or exhausted.")
		server := S(row["server_id"])
		s.checkInviteAccess(tx, uid, server)
		joined := tx.One("SELECT user_id FROM members WHERE user_id=? AND server_id=?", uid, server) != nil
		preview := M{"serverName": row["name"], "serverIcon": row["icon"], "expiresAt": N(row["expires_at"]), "joined": joined}
		if id := S(row["channel_id"]); id != "" {
			channel := tx.One("SELECT * FROM channels WHERE id=? AND server_id=?", id, server)
			if channel != nil && (joined && serviceAttempt(func() { s.Channel(tx, uid, id) }) == nil || !joined && channelOpenToNewMember(tx, channel)) {
				preview["channelName"] = channel["name"]
				preview["kind"] = channel["kind"]
			}
		}
		return preview
	}))
}
