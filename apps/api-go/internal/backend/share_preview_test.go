package backend

import (
	"bytes"
	"encoding/base64"
	"image"
	"image/jpeg"
	"testing"
)

func TestSharePreviewUsesTheCurrentVoiceRoomAndLease(t *testing.T) {
	a, server := integrationApp(t)
	owner, _, ownerToken, _ := integrationSession(a, true)
	viewer, _, viewerToken, _ := integrationSession(a, true)
	space := Str(a.Service.CreateServer(owner, ID(), "Preview test"), "id")
	channel := Str(a.DB.One("SELECT id FROM channels WHERE server_id=? AND kind='voice'", space), "id")
	a.DB.Run("INSERT INTO members(server_id,user_id,role,joined_at) VALUES(?,?,'member',?)", space, viewer, Now())
	withSocket := func(token string) func(string, M, string) M {
		socket, ok := integrationSocket(t, server.URL, "capacitor://localhost", "", M{"token": token})
		if !ok {
			t.Fatal("voice socket refused")
		}
		t.Cleanup(func() { _ = socket.Close() })
		return func(event string, data M, code string) M {
			t.Helper()
			result := voiceSocketAction(t, socket, event, data)
			if Bool(result, "ok") != (code == "") || Str(Obj(result["error"]), "code") != code {
				t.Fatalf("%s wanted %q, got %v", event, code, result)
			}
			return Obj(result["data"])
		}
	}
	sharer, guest := withSocket(ownerToken), withSocket(viewerToken)
	sharer("voice:join", M{"channelId": channel, "eligible": true}, "")
	lease := Str(Obj(sharer("share:start", M{"protocolVersion": 2, "height": 1080, "includeAudio": false}, "")["lease"]), "id")
	lookup := M{"leaseId": lease}
	sharer("share:preview", M{"leaseId": lease, "image": ""}, "")
	var still bytes.Buffer
	if err := jpeg.Encode(&still, image.NewRGBA(image.Rect(0, 0, 640, 360)), nil); err != nil {
		t.Fatal(err)
	}
	encoded := base64.StdEncoding.EncodeToString(still.Bytes())
	sharer("share:preview", M{"leaseId": lease, "image": encoded}, "")
	guest("share:preview:get", lookup, "NOT_IN_VOICE")
	guest("voice:join", M{"channelId": channel, "eligible": true}, "")
	if Str(guest("share:preview:get", lookup, ""), "image") != encoded {
		t.Fatal("late voice member did not receive the stored still")
	}
	guest("share:preview", M{"leaseId": lease, "image": ""}, "FORBIDDEN")
	sharer("share:preview", M{"leaseId": lease, "image": ""}, "")
	if Str(guest("share:preview:get", lookup, ""), "image") != "" {
		t.Fatal("disabled preview was still available")
	}
	sharer("share:stop", M{}, "")
	guest("share:preview:get", lookup, "SHARE_ENDED")
}
