package backend

import "testing"

func TestVoiceTransferRequiresCurrentSameAccountMembership(t *testing.T) {
	f := newCoreFixture(t)
	uid := f.users["owner"]
	original := f.s.JoinVoice(uid, "source", f.voice, true)
	epoch := Str(original, "epoch")

	if target := f.s.VoiceTransferTarget(f.users["member"], "other"); target["target"] != nil {
		t.Fatal("a second account received a transfer offer")
	}
	if target := f.s.VoiceTransferTarget(uid, "source"); target["target"] != nil {
		t.Fatal("the original socket received a transfer offer")
	}
	target := Obj(f.s.VoiceTransferTarget(uid, "destination")["target"])
	coreRequire(t, Str(target, "epoch") == epoch && Str(target, "channelId") == f.voice, "bad transfer offer: %v", target)

	coreWantError(t, "VOICE_TRANSFER_CHANGED", func() { f.s.joinVoice(uid, "destination", f.voice, true, ID()) })
	changed := f.s.joinVoice(uid, "destination", f.voice, true, epoch)
	coreRequire(t, Str(changed, "epoch") != epoch, "transferring did not rotate the membership")
	coreWantError(t, "VOICE_TRANSFER_CHANGED", func() { f.s.joinVoice(uid, "another", f.voice, true, epoch) })
	coreWantError(t, "NOT_IN_VOICE", func() { f.s.VoiceAction(uid, "source", "leave") })
	member := f.db.One("SELECT socket_id FROM voice_members WHERE user_id=?", uid)
	coreRequire(t, Str(member, "socket_id") == "destination", "stale source disconnected the destination")
}
