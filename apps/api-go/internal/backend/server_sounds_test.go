package backend

import (
	"bytes"
	"fmt"
	"mime/multipart"
	"net/http/httptest"
	"testing"
)

func TestServerSoundSlots(t *testing.T) {
	a, _ := integrationApp(t)
	user, _, token, _ := integrationSession(a, true)
	member, _, other, _ := integrationSession(a, true)
	server := Str(a.Service.CreateServer(user, ID(), "Sounds"), "id")
	second := Str(a.Service.CreateServer(user, ID(), "Separate"), "id")
	channel := Str(a.DB.One("SELECT id FROM channels WHERE server_id=? AND kind='voice'", server), "id")
	const prefix = "/api/v1/features/servers/"
	if n := N(a.DB.One("SELECT count(*) n FROM feature_catalog WHERE kind='sound' AND active=1 AND access='free' AND server_id IS NULL")["n"]); n != 37 {
		t.Fatal(n)
	}
	a.seedSoundboard()
	upload := func(auth, scope string, n, want int) string {
		t.Helper()
		var b bytes.Buffer
		writer := multipart.NewWriter(&b)
		writer.WriteField("label", fmt.Sprintf("Clip %d", n))
		file, _ := writer.CreateFormFile("file", "test.wav")
		wav := featureWAVFixture()
		wav[44] = byte(n)
		file.Write(wav)
		writer.Close()
		req := httptest.NewRequest("POST", prefix+scope+"/sounds", &b)
		req.Header.Set("Authorization", "Bearer "+auth)
		req.Header.Set("Content-Type", writer.FormDataContentType())
		w := httptest.NewRecorder()
		a.HTTP.Handler.ServeHTTP(w, req)
		if w.Code != want {
			t.Fatalf("upload %d got %d: %s", n, w.Code, w.Body.String())
		}
		return Str(Obj(Parse(w.Body.String())), "id")
	}
	upload(other, server, 1, 403)
	a.DB.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,'member',?)", server, member, Now())
	upload(other, server, 1, 403)
	first := upload(token, server, 1, 200)
	upload(token, server, 1, 409)
	for i := 2; i <= 16; i++ {
		upload(token, server, i, 200)
	}
	upload(token, server, 17, 409)
	separate := upload(token, second, 1, 200)
	visible := featureCatalogView(a.DB, member, M{}, map[string]bool{}, map[string]bool{server: true})
	count := 0
	for _, v := range visible {
		if Str(v, "id") == separate {
			t.Fatal("cross-server exposure")
		}
		if Bool(v, "serverCustom") && Bool(v, "usable") {
			count++
		}
	}
	if count != 16 {
		t.Fatalf("expected 16 playable sounds without a grant, got %d", count)
	}
	row := a.DB.One("SELECT * FROM feature_catalog WHERE id=?", first)
	if !catalogUsable(a.DB, user, row, server) || catalogUsable(a.DB, user, row, second) {
		t.Fatal("wrong sound scope")
	}
	w := integrationHTTP(a, "GET", "/api/v1/features/soundboard/"+channel, "", token, "", "", nil)
	if w.Code != 200 || !Bool(Obj(Parse(w.Body.String())), "manageSounds") || N(Obj(Parse(w.Body.String()))["usedSlots"]) != 16 {
		t.Fatal(w.Body.String())
	}
	for _, c := range []struct {
		auth, id string
		want     int
	}{{other, first, 403}, {token, separate, 404}, {token, first, 200}} {
		w = integrationHTTP(a, "DELETE", prefix+server+"/sounds/"+c.id, "", c.auth, "", "", nil)
		if w.Code != c.want {
			t.Fatal(w.Code, w.Body.String())
		}
	}
	a.DB.Run("UPDATE members SET role='administrator' WHERE server_id=? AND user_id=?", server, member)
	upload(other, server, 17, 200)
	if soundSlots(a.DB, server) != 16 || soundSlots(a.DB, second) != 1 {
		t.Fatal("quota")
	}
	w = integrationHTTP(a, "GET", catalogURL(a.DB.One("SELECT * FROM feature_catalog WHERE id=?", separate)), "", "", "", "", nil)
	if w.Code != 200 {
		t.Fatal("shared digest deleted", w.Code)
	}
}
