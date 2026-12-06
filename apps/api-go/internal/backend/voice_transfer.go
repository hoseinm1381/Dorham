package backend

func (s *Service) VoiceTransferTarget(uid, socket string) M {
	member := s.DB.One("SELECT channel_id,epoch,muted,deafened FROM voice_members WHERE user_id=? AND socket_id<>? AND heartbeat>=?", uid, socket, Now()-30000)
	if member == nil {
		return M{"target": nil}
	}
	channel := Str(member, "channel_id")
	access := s.Channel(s.DB, uid, channel)
	return M{"target": M{"channelId": channel, "name": access["name"], "epoch": member["epoch"], "muted": B(member["muted"]), "deafened": B(member["deafened"])}}
}
