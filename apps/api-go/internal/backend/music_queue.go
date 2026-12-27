package backend

import (
	"math/rand/v2"
	"slices"
)

func requireMusicTrack(s musicState) {
	Check(s.Current != nil, 409, "MUSIC_IDLE", "Choose a track first.")
}
func allowedMusic(p musicPolicy, t musicTrack) bool {
	return (p.AllowExplicit || !t.Explicit) && (p.AllowUploads || t.Source != "upload")
}
func musicIDs(v any) []string {
	raw, ok := v.([]any)
	Check(ok && len(raw) <= 100, 400, "VALIDATION", "Choose up to 100 tracks.")
	ids := []string{}
	for _, item := range raw {
		id, ok := item.(string)
		Check(ok, 400, "VALIDATION", "Invalid track.")
		ids = append(ids, VID(id))
	}
	return ids
}
func getPlaylist(s musicState, id string) *musicPlaylist {
	for i := range s.Playlists {
		if s.Playlists[i].ID == id {
			return &s.Playlists[i]
		}
	}
	return nil
}
func changeMusicPlaylist(s *musicState, b M, action, uid string, p musicAccess) {
	Check(p.request || p.dj, 403, "MUSIC_REQUEST", "Playlist editing is unavailable for your role.")
	if action == "savePlaylist" {
		Check(len(s.Playlists) < 80, 409, "MUSIC_PLAYLIST", "This channel has reached its playlist limit.")
		list := musicPlaylist{ID: ID(), Name: VString(b, "name", 1, 60, true), Owner: uid, Shared: VBool(b, "shared"), Collaborative: VBool(b, "collaborative")}
		Check(!list.Shared || p.dj, 403, "MUSIC_DJ", "Only a DJ can share playlists.")
		if B(b["queue"]) {
			if s.Current != nil {
				list.Tracks = append(list.Tracks, s.Current.Track.ID)
			}
			for _, e := range s.Queue {
				list.Tracks = append(list.Tracks, e.Track.ID)
			}
		} else {
			list.Tracks = musicIDs(b["tracks"])
		}
		list.Tracks = list.Tracks[:min(len(list.Tracks), 100)]
		Check(len(list.Tracks) > 0, 400, "MUSIC_PLAYLIST", "Choose at least one track.")
		s.Playlists = append(s.Playlists, list)
		return
	}
	id := VString(b, "playlist", 1, 80, false)
	list := getPlaylist(*s, id)
	Check(list != nil && (list.Shared || list.Owner == uid), 404, "MUSIC_PLAYLIST", "Playlist was not found.")
	Check(!list.Original, 403, "MUSIC_ORIGINAL", "The official Dorham playlist is read-only.")
	privileged := list.Owner == uid || list.Shared && p.dj
	if action == "deletePlaylist" {
		Check(privileged, 403, "FORBIDDEN", "You cannot delete this playlist.")
		s.Playlists = slices.DeleteFunc(s.Playlists, func(p musicPlaylist) bool { return p.ID == id })
		if s.Autoplay == id {
			s.Autoplay = ""
		}
	} else {
		Check(privileged || list.Shared && list.Collaborative, 403, "FORBIDDEN", "You cannot edit this playlist.")
		if name := Str(b, "name"); name != "" {
			Check(privileged, 403, "FORBIDDEN", "You cannot rename this playlist.")
			list.Name = VString(b, "name", 1, 60, true)
		}
		list.Tracks = musicIDs(b["tracks"])
	}
}
func fairMusic(queue []musicEntry, current *musicEntry) []musicEntry {
	groups := map[string][]musicEntry{}
	order := []string{}
	for _, e := range queue {
		if _, ok := groups[e.Requester]; !ok {
			order = append(order, e.Requester)
		}
		groups[e.Requester] = append(groups[e.Requester], e)
	}
	if current != nil {
		if i := slices.Index(order, current.Requester); i >= 0 {
			order = append(slices.Delete(order, i, i+1), current.Requester)
		}
	}
	out := make([]musicEntry, 0, len(queue))
	for len(out) < len(queue) {
		for _, id := range order {
			if g := groups[id]; len(g) > 0 {
				out = append(out, g[0])
				groups[id] = g[1:]
			}
		}
	}
	return out
}
func (m *Music) selectTrack(s *musicState, e musicEntry) {
	if e.ID == "" {
		e.ID = ID()
	}
	s.Current = &e
	s.Position = 0
	s.Status = "buffering"
	s.Disconnected = false
	s.Votes = nil
	s.PreviousOrder = nil
}
func (m *Music) advance(tx *DB, channel string, s *musicState, natural bool) {
	if s.Current != nil {
		e := *s.Current
		if natural && s.Repeat == "track" && !e.Track.Live {
			e.ID = ID()
			m.selectTrack(s, e)
			return
		}
		if s.Policy.History {
			s.History = append([]musicEntry{e}, s.History...)
			s.History = s.History[:min(len(s.History), 40)]
		}
		if natural && s.Repeat == "queue" && !e.Track.Live && len(s.Queue) < 100 {
			e.ID = ID()
			s.Queue = append(s.Queue, e)
		}
	}
	for len(s.Queue) > 0 {
		e := s.Queue[0]
		s.Queue = s.Queue[1:]
		if _, ok := m.asset(tx, channel, e.Track.ID, e.Requester); ok && allowedMusic(s.Policy, e.Track) {
			m.selectTrack(s, e)
			return
		}
	}
	if natural && s.Autoplay != "" {
		list := getPlaylist(*s, s.Autoplay)
		if list != nil && list.Shared {
			previous := ""
			if s.Current != nil {
				previous = s.Current.Track.ID
			}
			eligible := []musicTrack{}
			for _, id := range list.Tracks {
				if a, ok := m.asset(tx, channel, id, ""); ok && id != previous && allowedMusic(s.Policy, a.musicTrack) && !a.Live {
					eligible = append(eligible, a.musicTrack)
				}
			}
			if len(eligible) > 0 {
				m.selectTrack(s, musicEntry{Track: eligible[rand.IntN(len(eligible))], Name: "Dorham Music"})
				return
			}
		}
	}
	s.Current = nil
	s.Status = "idle"
	s.Position = 0
	s.Votes = nil
	s.PreviousOrder = nil
}
