package backend

import (
	"bytes"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestCategoriesAndVoiceTextChat(t *testing.T) {
	f := newCoreFixture(t)
	a := &App{C: f.s.C, DB: f.db, Service: f.s, Mux: http.NewServeMux()}
	a.registerCore()
	tokens := map[string]string{}
	for _, name := range []string{"owner", "member"} {
		token := Token()
		tokens[name] = token
		f.db.Run("INSERT INTO sessions(id,user_id,access_hash,csrf,native,access_expires,expires_at,created_at) VALUES(?,?,?,?,1,?,?,?)", ID(), f.users[name], Hash(token), Token(), Now()+600000, Now()+600000, Now())
	}
	call := func(who, method, path string, body M) (int, M) {
		var data []byte
		if body != nil {
			data = []byte(JSON(body))
		}
		r := httptest.NewRequest(method, path, bytes.NewReader(data))
		r.Header.Set("Authorization", "Bearer "+tokens[who])
		if body != nil {
			r.Header.Set("Content-Type", "application/json")
		}
		w := httptest.NewRecorder()
		a.middleware(a.Mux).ServeHTTP(w, r)
		var parsed M
		if w.Body.Len() > 0 {
			parsed = Obj(Parse(w.Body.String()))
		}
		return w.Code, parsed
	}

	// Default voice channel "Lounge" should have a conversationId and accept messages
	status, boot := call("owner", "GET", "/api/v1/bootstrap", nil)
	if status != 200 {
		t.Fatalf("bootstrap status %d", status)
	}
	var voiceCh M
	for _, item := range Arr(boot["channels"]) {
		ch := Obj(item)
		if S(ch["kind"]) == "voice" {
			voiceCh = ch
			break
		}
	}
	if voiceCh == nil || S(voiceCh["conversationId"]) == "" {
		t.Fatalf("expected voice channel to have conversationId, got %#v", voiceCh)
	}

	status, msgEvent := call("member", "POST", "/api/v1/messages", M{
		"conversationId": S(voiceCh["conversationId"]),
		"content":        "Hello from voice text chat!",
		"requestId":      ID(),
	})
	if status != 200 || S(msgEvent["kind"]) != "message" {
		t.Fatalf("expected voice text message to succeed, got %d %#v", status, msgEvent)
	}

	// Create a category
	status, cat := call("owner", "POST", "/api/v1/servers/"+f.server+"/categories", M{
		"name":      "Gaming",
		"requestId": ID(),
	})
	if status != 200 || S(cat["id"]) == "" {
		t.Fatalf("create category failed: %d %#v", status, cat)
	}
	catID := S(cat["id"])

	// Non-admin member cannot create category
	status, _ = call("member", "POST", "/api/v1/servers/"+f.server+"/categories", M{
		"name":      "Nope",
		"requestId": ID(),
	})
	if status != 403 {
		t.Fatalf("expected 403 for member creating category, got %d", status)
	}

	// Create channel inside category
	status, createdCh := call("owner", "POST", "/api/v1/servers/"+f.server+"/channels", M{
		"name":       "valorant",
		"kind":       "voice",
		"categoryId": catID,
		"requestId":  ID(),
	})
	if status != 200 || S(createdCh["id"]) == "" || S(createdCh["conversationId"]) == "" {
		t.Fatalf("create categorized voice channel failed: %d %#v", status, createdCh)
	}
	newChID := S(createdCh["id"])

	// Rename category
	status, _ = call("owner", "PATCH", "/api/v1/categories/"+catID, M{
		"name":      "Squads",
		"requestId": ID(),
	})
	if status != 200 {
		t.Fatalf("rename category failed: %d", status)
	}

	// Verify bootstrap includes category and channel.categoryId
	status, boot = call("owner", "GET", "/api/v1/bootstrap", nil)
	if status != 200 {
		t.Fatalf("bootstrap after category failed: %d", status)
	}
	foundCat := false
	for _, item := range Arr(boot["categories"]) {
		c := Obj(item)
		if S(c["id"]) == catID && S(c["name"]) == "Squads" {
			foundCat = true
		}
	}
	if !foundCat {
		t.Fatalf("expected renamed category in bootstrap: %#v", boot["categories"])
	}
	foundCh := false
	for _, item := range Arr(boot["channels"]) {
		c := Obj(item)
		if S(c["id"]) == newChID && S(c["categoryId"]) == catID {
			foundCh = true
		}
	}
	if !foundCh {
		t.Fatalf("expected channel assigned to category in bootstrap")
	}

	// Delete category -> channel becomes uncategorized (categoryId == nil)
	status, _ = call("owner", "PATCH", "/api/v1/categories/"+catID, M{
		"delete":    true,
		"requestId": ID(),
	})
	if status != 200 {
		t.Fatalf("delete category failed: %d", status)
	}
	status, boot = call("owner", "GET", "/api/v1/bootstrap", nil)
	for _, item := range Arr(boot["channels"]) {
		c := Obj(item)
		if S(c["id"]) == newChID && S(c["categoryId"]) != "" {
			t.Fatalf("expected channel categoryId cleared after category delete, got %#v", c["categoryId"])
		}
	}
}
