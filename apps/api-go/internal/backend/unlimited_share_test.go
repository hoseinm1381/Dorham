package backend

import "testing"

func TestConcurrentScreenPublishersWithoutSlots(t *testing.T) {
	f := newCoreFixture(t)
	f.s.C.StandardShareSlots = 0
	names := []string{"owner", "admin", "admin2", "mod", "member", "second"}
	for _, name := range names {
		uid := f.users[name]
		f.s.JoinVoice(uid, name, f.voice, true)
		lease := Obj(f.s.Share(uid, name, ID(), false, false)["lease"])
		coreRequire(t, S(lease["tier"]) == "standard" && N(lease["maxFrameRate"]) == 30, "publisher must not be downgraded")
		same := Obj(f.s.Share(uid, name, ID(), false, false)["lease"])
		coreRequire(t, lease["id"] == same["id"], "one screen per publisher")
	}
	coreRequire(t, N(f.db.One("SELECT COUNT(*) AS n FROM share_leases WHERE channel_id=?", f.voice)["n"]) == int64(len(names)), "all simultaneous publishers")
}
