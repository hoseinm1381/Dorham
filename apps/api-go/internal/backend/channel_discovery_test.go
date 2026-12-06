package backend

import "testing"

func TestPublicChannelDiscoveryAndAccess(t *testing.T) {
	f := newCoreFixture(t)
	owner, member, outside := f.users["owner"], f.users["member"], f.users["outside"]
	coreRequire(t, len(f.s.SearchPublicChannels(outside, "")) == 0, "existing channels should start private")
	coreWantError(t, "FORBIDDEN", func() {
		f.s.ChangeChannel(member, ID(), f.text, M{"publicId": "active-chat"})
	})
	f.s.ChangeChannel(owner, ID(), f.text, M{"name": "Friday Games", "publicId": "friday-games"})
	coreWantError(t, "PUBLIC_ID_TAKEN", func() {
		f.s.ChangeChannel(owner, ID(), f.voice, M{"publicId": "friday-games"})
	})
	for _, query := range []string{"friday-games", "FRIDAY", "games"} {
		results := f.s.SearchPublicChannels(outside, query)
		coreRequire(t, len(results) == 1 && S(results[0]["publicId"]) == "friday-games" && !B(results[0]["joined"]), "discover by name or ID")
	}
	coreRequire(t, len(f.s.SearchPublicChannels(outside, "%")) == 0, "SQL wildcard must be literal")
	f.s.ChangeChannel(owner, ID(), f.text, M{"role": "member", "permissions": M{"view": false}, "expectedRevision": 0})
	coreRequire(t, len(f.s.SearchPublicChannels(outside, "friday-games")) == 0, "hide channels that became private")
	coreWantError(t, "NOT_FOUND", func() { f.s.JoinPublicChannel(outside, ID(), "friday-games") })
	coreRequire(t, f.db.One("SELECT user_id FROM members WHERE server_id=? AND user_id=?", f.server, outside) == nil, "failed lookup must not grant membership")
	f.s.ChangeChannel(owner, ID(), f.text, M{"role": "member", "permissions": M{"view": true}, "expectedRevision": 1})
	result := f.s.JoinPublicChannel(outside, ID(), "friday-games")
	coreRequire(t, S(result["id"]) == f.server && S(result["channelId"]) == f.text, "join should return the selected channel")
	coreRequire(t, B(f.s.SearchPublicChannels(outside, "friday-games")[0]["joined"]), "existing members can open the channel")
	f.s.ChangeChannel(owner, ID(), f.text, M{"publicId": ""})
	coreRequire(t, len(f.s.SearchPublicChannels(outside, "friday-games")) == 0, "unlist takes effect immediately")
	coreWantError(t, "NOT_FOUND", func() { f.s.JoinPublicChannel(outside, ID(), "friday-games") })
}

func TestChannelInvitePreviewPermissionsAndUse(t *testing.T) {
	f := newCoreFixture(t)
	owner, outside := f.users["owner"], f.users["outside"]
	code := Token()
	f.s.Invite(owner, ID(), f.server, code, 1, 1, f.text)
	preview := f.s.InvitePreview(outside, code)
	coreRequire(t, S(preview["kind"]) == "text" && S(preview["channelName"]) != "" && !B(preview["joined"]), "preview exposes the invited destination")
	coreRequire(t, N(f.db.One("SELECT remaining FROM invites WHERE hash=?", Hash(code))["remaining"]) == 1, "preview never consumes an invite")
	f.s.ChangeChannel(owner, ID(), f.text, M{"role": "member", "permissions": M{"view": false}, "expectedRevision": 0})
	coreRequire(t, S(f.s.InvitePreview(outside, code)["channelName"]) == "", "hide restricted channel titles")
	f.s.JoinInvite(outside, ID(), code)
	coreWantError(t, "INVITE_EXPIRED", func() { f.s.InvitePreview(outside, code) })
}
