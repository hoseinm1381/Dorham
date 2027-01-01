package backend

import (
	"path/filepath"
	"testing"
)

func TestChannelAndDirectoryConsistency(t *testing.T) {
	c := LoadConfig()
	c.DataDir = t.TempDir()
	c.AttachmentDir = filepath.Join(c.DataDir, "attachments")
	c.DatabaseURL = ""
	c.TTSKeepWarm = false
	c.RateLimit = false
	a := NewApp(c)
	defer a.Close()
	s := a.Service
	owner, gst, admin := ID(), ID(), ID()
	for _, u := range []struct {
		id, name string
		g, a     int
	}{{owner, "ownera", 0, 0}, {gst, "guesta", 1, 0}, {admin, "admina", 0, 1}} {
		a.DB.Run("INSERT INTO users(id,username,display_name,password_hash,guest,instance_admin,created_at) VALUES(?,?,?,?,?,?,?)", u.id, u.name, u.name, "hash", u.g, u.a, Now())
	}
	sid := Str(s.CreateServer(owner, ID(), "Demo"), "id")
	a.DB.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,?,?)", sid, gst, "member", Now())
	vc := Str(a.DB.One("SELECT conversation_id FROM channels WHERE server_id=? AND kind='voice'", sid), "conversation_id")
	tc := Str(a.DB.One("SELECT conversation_id FROM channels WHERE server_id=? AND kind='text'", sid), "conversation_id")
	dm := Str(s.DM(gst, ID(), owner), "id")
	s.ChangeServer(owner, ID(), sid, M{"allowGuests": false})
	t.Run("AudienceParity", func(t *testing.T) {
		for label, uid := range map[string]string{"admin": admin, "guest": gst} {
			canRead := serviceAttempt(func() { s.History(uid, tc, nil, nil) }) == nil
			live := len(s.ConversationAudience([]M{{"userId": uid, "socketId": "test"}}, tc)) > 0
			if live != canRead || canRead != (label == "admin") {
				t.Errorf("%s history=%v realtime=%v", label, canRead, live)
			}
		}
	})
	t.Run("DmConsistency", func(t *testing.T) {
		ok := serviceAttempt(func() { s.DM(gst, ID(), owner) }) == nil
		sent := serviceAttempt(func() { s.Send(gst, ID(), dm, "dm", nil, nil, false) }) == nil
		if ok || sent {
			t.Errorf("reopen=%v send_existing=%v", ok, sent)
		}
	})
	t.Run("ServerSearch", func(t *testing.T) {
		s.Send(owner, ID(), vc, "uniqueterm", nil, nil, false)
		one := s.SearchMessages(owner, vc, "", "uniqueterm", "", 9007199254740991)["messages"].([]M)
		all := s.SearchMessages(owner, "", sid, "uniqueterm", "", 9007199254740991)["messages"].([]M)
		if len(one) != 1 || len(all) != 1 {
			t.Errorf("voice text search=%d, server search=%d", len(one), len(all))
		}
	})
	t.Run("DirectoryPages", func(t *testing.T) {
		a.DB.Run("WITH RECURSIVE seq(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM seq WHERE i<252) INSERT INTO users(id,username,display_name,password_hash,created_at) SELECT 'addition'||i,'zname'||i,'participant','hash',? FROM seq", Now())
		first := s.Bootstrap(owner)
		next := userDirectoryPage(a.DB, Str(first, "usersCursor"))
		if len(first["users"].([]M)) != 250 || len(next["users"].([]M)) != 5 || next["usersCursor"] != nil {
			t.Fatalf("bad page boundaries")
		}
		for _, row := range next["users"].([]M) {
			if Str(row, "username") <= Str(first, "usersCursor") {
				t.Fatal("cursor did not advance")
			}
		}
	})
	t.Run("MentionAndIncomingSequences", func(t *testing.T) {
		s.Send(admin, ID(), tc, "@ownera hello", nil, nil, false)
		s.Send(owner, ID(), tc, "Thanks!", nil, nil, false)
		entry := Obj(Obj(s.Bootstrap(owner)["unread"])[tc])
		if Num(entry, "sequence") != 2 || Num(entry, "incomingSequence") != 1 || Num(entry, "mentionSequence") != 1 {
			t.Fatalf("unexpected cursors: %v", entry)
		}
	})
	t.Run("ReplyAtLimit", func(t *testing.T) {
		msg := Str(Obj(s.Send(owner, ID(), tc, "anchor", nil, nil, false)["payload"]), "id")
		s.C.MaxMessages = int(N(a.DB.One("SELECT count(*) AS n FROM messages")["n"]))
		for i := 0; i < 2; i++ {
			err := serviceAttempt(func() { s.Send(owner, ID(), tc, "reply", msg, nil, false) })
			if err != nil {
				t.Errorf("try=%d cap=%d err=%v", i+1, s.C.MaxMessages, err)
			}
		}
	})
}

func TestRejectedReservationKeepsExistingFiles(t *testing.T) {
	f := newMediaHTTP(t)
	f.m.a.C.AttachmentBudgetMiB = 1
	data := make([]byte, 1024*1024)
	copy(data, []byte("\x89PNG\r\n\x1a\n"))
	req := M{"conversationId": "dm", "name": "image.png", "size": len(data), "requestId": ID()}
	id := Str(mediaHTTPJSON(t, f.call("owner", "POST", "/api/v1/attachments", req, ""), 200), "id")
	mediaHTTPJSON(t, f.call("owner", "POST", "/api/v1/attachments/"+id+"/content", data, "application/octet-stream"), 200)
	f.m.a.Service.Send("owner", ID(), "dm", "", ServiceUndefined{}, []string{id}, false)
	dl := "/api/v1/attachments/" + id + "/download"
	before := f.call("peer", "GET", dl, nil, "").Code
	f.m.a.DB.Run("INSERT INTO attachment_usage(id,user_id,bytes,created_at) VALUES(?,?,?,?)", ID(), "peer", 300*mediaMiB, Now())
	resp := f.call("peer", "POST", "/api/v1/attachments", M{"conversationId": "dm", "name": "quota.txt", "size": 1, "requestId": ID()}, "")
	after := f.call("peer", "GET", dl, nil, "").Code
	if before != 200 || after != 200 || resp.Code != 429 {
		t.Errorf("before download HTTP%d, rejected reservation HTTP%d %s, after download HTTP%d", before, resp.Code, resp.Body.String(), after)
	}
	again := mediaHTTPJSON(t, f.call("owner", "POST", "/api/v1/attachments", req, ""), 200)
	if Str(again, "state") != "ready" || f.call("peer", "GET", dl, nil, "").Code != 200 {
		t.Fatal("duplicate reservation evicted its own file")
	}
	f.m.a.DB.Run("DELETE FROM attachment_usage WHERE user_id='peer'")
	req2 := M{"conversationId": "dm", "name": "larger.txt", "size": 2 * mediaMiB, "requestId": ID()}
	mediaHTTPJSON(t, f.call("peer", "POST", "/api/v1/attachments", req2, ""), 507)
	if f.call("peer", "GET", dl, nil, "").Code != 200 {
		t.Fatal("failed storage allocation evicted file")
	}
	req2["size"] = 1
	mediaHTTPJSON(t, f.call("peer", "POST", "/api/v1/attachments", req2, ""), 200)
	if f.call("peer", "GET", dl, nil, "").Code != 410 {
		t.Fatal("accepted upload expected to reclaim budget")
	}
}
