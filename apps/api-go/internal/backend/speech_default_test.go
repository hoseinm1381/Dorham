package backend

import "testing"

func TestKhadijahResetOnce(t *testing.T) {
	d := OpenDB(Config{DataDir: t.TempDir(), MaxDatabaseMiB: 64})
	defer d.Close()
	add := func(id string) {
		d.Run("INSERT INTO users(id,username,display_name,password_hash,created_at) VALUES(?,?,?,'unused',1)", id, id, id)
	}
	add("existing")
	add("plususer")
	d.Run("UPDATE users SET speech_voice='male'")
	d.Run("UPDATE users SET speech_plus=1 WHERE id='plususer'")
	d.Run("DELETE FROM schema_migrations WHERE version=25")
	d.migrate()
	add("newuser")
	for _, id := range []string{"existing", "plususer", "newuser"} {
		row := d.One("SELECT speech_voice,speech_plus FROM users WHERE id=?", id)
		if Str(row, "speech_voice") != "khadijah" || Bool(row, "speech_plus") {
			t.Fatal(id, row)
		}
	}
	d.Run("UPDATE users SET speech_voice='male',speech_plus=1 WHERE id='plususer'")
	d.migrate()
	row := d.One("SELECT speech_voice,speech_plus FROM users WHERE id='plususer'")
	if Str(row, "speech_voice") != "male" || !Bool(row, "speech_plus") {
		t.Fatal("repeated reset", row)
	}
	for _, v := range localSpeechVoiceCatalog("") {
		if Bool(v, "default") != (Str(v, "id") == "khadijah") {
			t.Fatal(v)
		}
	}
}
