package backend

func screenHDBitrate(db *DB, c Config) int64 {
	bitrate := N(featureSetting(db, "screen")["bitrate"])
	if bitrate == 0 {
		return int64(c.ScreenMaxBitrate)
	}
	return min(bitrate, int64(c.ScreenMaxBitrate))
}

func (a *App) refreshHDBitrate() {
	changed := a.DB.Tx(func(tx *DB) any {
		bitrate := screenHDBitrate(tx, a.C)
		return tx.One("UPDATE share_leases SET quality_bitrate=?,policy_revision=policy_revision+1 WHERE quality_height=1080 AND quality_bitrate<>? RETURNING id", bitrate, bitrate) != nil
	})
	if changed == true {
		a.Hub.Notify("voice:changed", M{})
	}
}
