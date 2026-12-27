package backend

import (
	"path/filepath"
	"slices"
	"testing"
)

func TestConversationAudienceAuthorizationEdgeCases(t *testing.T) {
	dir := t.TempDir()
	c := LoadConfig()
	c.DataDir = dir
	c.AttachmentDir = filepath.Join(dir, "attachments")
	c.DatabaseURL = ""
	c.RateLimit = false
	c.TTSKeepWarm = false
	a := NewApp(c)
	defer a.Close()

	now := Now()
	ownerID, memberID, bannedID, mustChangeID, deniedRoleID, customAllowedID, outsiderID, guestID := ID(), ID(), ID(), ID(), ID(), ID(), ID(), ID()
	serverID := ID()
	textConvID, textChID := ID(), ID()
	voiceConvID, voiceChID := ID(), ID()
	dmConvID := ID()
	tagID, customRoleID := ID(), ID()

	a.DB.Tx(func(tx *DB) any {
		for _, u := range []struct {
			id, name          string
			banned, must, gst int
		}{
			{ownerID, "owner_a", 0, 0, 0},
			{memberID, "member_a", 0, 0, 0},
			{bannedID, "banned_a", 1, 0, 0},
			{mustChangeID, "must_a", 0, 1, 0},
			{deniedRoleID, "denied_a", 0, 0, 0},
			{customAllowedID, "custom_a", 0, 0, 0},
			{outsiderID, "outsider_a", 0, 0, 0},
			{guestID, "guest_a", 0, 0, 1},
		} {
			tx.Run("INSERT INTO users(id,username,display_name,password_hash,banned,must_change_password,guest,created_at) VALUES(?,?,?,?,?,?,?,?)",
				u.id, u.name, u.name, "hash", u.banned, u.must, u.gst, now)
		}
		tx.Run("INSERT INTO servers(id,name,owner_id,created_at) VALUES(?,?,?,?)", serverID, "AuthSrv", ownerID, now)
		tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", serverID, ownerID, "owner", now)
		for _, uid := range []string{memberID, bannedID, mustChangeID, deniedRoleID, customAllowedID, guestID} {
			tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", serverID, uid, "member", now)
		}
		// Text channel: member override denies view, but customRole grants view? Wait: override deny takes precedence over custom role!
		// Instead: set member override view=false on textChID, so owner sees it while member/guest/customAllowed cannot;
		// and test voiceChID with required tagID where owner + customAllowed (has tag) can view, while member cannot.
		tx.Run("INSERT INTO conversations(id,kind,created_at) VALUES(?,?,?)", textConvID, "channel", now)
		tx.Run("INSERT INTO channels(id,server_id,name,kind,conversation_id,created_at) VALUES(?,?,?,?,?,?)", textChID, serverID, "mods", "text", textConvID, now)
		tx.Run("INSERT INTO channel_overrides(channel_id,role,permissions,revision) VALUES(?,?,?,1)", textChID, "member", `{"view":false}`)

		tx.Run("INSERT INTO conversations(id,kind,created_at) VALUES(?,?,?)", voiceConvID, "channel", now)
		tx.Run("INSERT INTO channels(id,server_id,name,kind,conversation_id,tag_mode,created_at) VALUES(?,?,?,?,?,?,?)", voiceChID, serverID, "vip-voice", "voice", voiceConvID, "ALL", now)
		tx.Run("INSERT INTO tags(id,server_id,name,color) VALUES(?,?,?,?)", tagID, serverID, "VIP", "#ff0000")
		tx.Run("INSERT INTO channel_tags(channel_id,tag_id) VALUES(?,?)", voiceChID, tagID)
		tx.Run("INSERT INTO user_tags(user_id,tag_id) VALUES(?,?)", customAllowedID, tagID)
		tx.Run("INSERT INTO user_tags(user_id,tag_id) VALUES(?,?)", bannedID, tagID)
		tx.Run("INSERT INTO user_tags(user_id,tag_id) VALUES(?,?)", mustChangeID, tagID)
		tx.Run("INSERT INTO custom_roles(id,server_id,name,color,permissions) VALUES(?,?,?,?,?)", customRoleID, serverID, "Helper", "#00ff00", `{"view":true,"write":true}`)
		tx.Run("INSERT INTO member_roles(server_id,user_id,role_id) VALUES(?,?,?)", serverID, customAllowedID, customRoleID)

		// DM between ownerID and memberID (plus bannedID should not see even if in DM).
		tx.Run("INSERT INTO conversations(id,kind,created_at) VALUES(?,?,?)", dmConvID, "dm", now)
		tx.Run("INSERT INTO dm_members(conversation_id,user_id) VALUES(?,?)", dmConvID, ownerID)
		tx.Run("INSERT INTO dm_members(conversation_id,user_id) VALUES(?,?)", dmConvID, memberID)
		return nil
	})

	viewers := []M{
		{"socketId": "s-owner-1", "userId": ownerID},
		{"socketId": "s-owner-2", "userId": ownerID},
		{"socketId": "s-member", "userId": memberID},
		{"socketId": "s-banned", "userId": bannedID},
		{"socketId": "s-must", "userId": mustChangeID},
		{"socketId": "s-denied", "userId": deniedRoleID},
		{"socketId": "s-custom", "userId": customAllowedID},
		{"socketId": "s-outsider", "userId": outsiderID},
		{"socketId": "s-guest", "userId": guestID},
	}

	// 1. Text channel with member view=false override: ONLY owner's 2 sockets.
	gotText := a.Service.ConversationAudience(viewers, textConvID)
	slices.Sort(gotText)
	if !slices.Equal(gotText, []string{"s-owner-1", "s-owner-2"}) {
		t.Fatalf("text channel audience mismatch: got %v", gotText)
	}

	// 2. Voice channel with required VIP tag: owner (2 sockets) + customAllowed (has tag, not banned, no must_change_password).
	gotVoice := a.Service.ConversationAudience(viewers, voiceConvID)
	slices.Sort(gotVoice)
	if !slices.Equal(gotVoice, []string{"s-custom", "s-owner-1", "s-owner-2"}) {
		t.Fatalf("voice channel audience mismatch: got %v", gotVoice)
	}

	// 3. DM: ONLY owner (2 sockets) + member (1 socket).
	gotDM := a.Service.ConversationAudience(viewers, dmConvID)
	slices.Sort(gotDM)
	if !slices.Equal(gotDM, []string{"s-member", "s-owner-1", "s-owner-2"}) {
		t.Fatalf("DM audience mismatch: got %v", gotDM)
	}
}

func TestVoiceSnapshotAuthorizationAndRoomConsistency(t *testing.T) {
	dir := t.TempDir()
	c := LoadConfig()
	c.DataDir = dir
	c.AttachmentDir = filepath.Join(dir, "attachments")
	c.DatabaseURL = ""
	c.RateLimit = false
	c.TTSKeepWarm = false
	a := NewApp(c)
	defer a.Close()

	now := Now()
	u1, u2, outsider := ID(), ID(), ID()
	srv1, srv2 := ID(), ID()
	ch1, ch2 := ID(), ID()
	ep1 := ID()
	a.DB.Tx(func(tx *DB) any {
		for _, u := range []struct{ id, name string }{{u1, "vs_u1"}, {u2, "vs_u2"}, {outsider, "vs_out"}} {
			tx.Run("INSERT INTO users(id,username,display_name,password_hash,created_at) VALUES(?,?,?,?,?)", u.id, u.name, u.name, "hash", now)
		}
		tx.Run("INSERT INTO servers(id,name,owner_id,created_at) VALUES(?,?,?,?)", srv1, "S1", u1, now)
		tx.Run("INSERT INTO servers(id,name,owner_id,created_at) VALUES(?,?,?,?)", srv2, "S2", outsider, now)
		tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", srv1, u1, "owner", now)
		tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", srv1, u2, "member", now)
		tx.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", srv2, outsider, "owner", now)
		tx.Run("INSERT INTO channels(id,server_id,name,kind,created_at) VALUES(?,?,?,?,?)", ch1, srv1, "room1", "voice", now)
		tx.Run("INSERT INTO channels(id,server_id,name,kind,created_at) VALUES(?,?,?,?,?)", ch2, srv2, "room2", "voice", now)
		tx.Run("INSERT INTO coordinators(channel_id,epoch,expires_at) VALUES(?,0,0)", ch1)
		tx.Run("INSERT INTO coordinators(channel_id,epoch,expires_at) VALUES(?,0,0)", ch2)
		tx.Run("INSERT INTO voice_members(user_id,channel_id,socket_id,epoch,heartbeat,joined_at,session_started_at) VALUES(?,?,?,?,?,?,?)", u1, ch1, "s1", ep1, now, now, now)
		return nil
	})

	viewers := []M{
		{"socketId": "s1", "userId": u1, "channelId": ch1, "voiceEpoch": ep1},
		{"socketId": "s2-stale", "userId": u2, "channelId": ch1, "voiceEpoch": "old-ep"},
		{"socketId": "s-out", "userId": outsider, "channelId": "", "voiceEpoch": ""},
	}
	updates := a.Service.VoiceSnapshot(viewers)
	if len(updates) != 3 {
		t.Fatalf("expected 3 updates, got %d", len(updates))
	}
	// s1 sees ch1 in directory and gets non-nil room.
	if len(Arr(updates[0]["directory"])) != 1 || updates[0]["room"] == nil {
		t.Fatalf("u1 expected 1 dir room and non-nil room: %+v", updates[0])
	}
	// s2-stale sees ch1 in directory, but since u2 is not in voice_members, room must be explicit nil.
	if len(Arr(updates[1]["directory"])) != 1 {
		t.Fatalf("u2 expected 1 dir room: %+v", updates[1])
	}
	if room, exists := updates[1]["room"]; !exists || room != nil {
		t.Fatalf("u2 expected explicit nil room for stale voice socket, got exists=%v val=%v", exists, room)
	}
	// outsider in srv2 must NOT see srv1's voice room in directory.
	if len(Arr(updates[2]["directory"])) != 0 {
		t.Fatalf("outsider leaked srv1 voice directory: %+v", updates[2]["directory"])
	}
	if _, hasRoom := updates[2]["room"]; hasRoom {
		t.Fatalf("outsider with empty channelId should not include room key: %+v", updates[2])
	}
}
