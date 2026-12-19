# Android 2.7.4 media checks

The comparison targets the Android paths in the 2.6.4 bundle. The table maps each behavior to a native implementation. Run MediaParityTest with the Android unit tests for the listed pure checks. Build and execution results are recorded separately by the release owner.

| Behavior | Implementation and evidence | Acceptance check |
| --- | --- | --- |
| Preserve voice during bulk transfers | Calls.pauseFiles, live networkPressure for SFU and mesh, speech fetch flag. MediaParityTest covers the policy truth table. | On poor Wi-Fi, during a TTS fetch and with data saver on, verify a pending file waits then resumes. |
| Show who speaks | Calls.updateSpeakers updates the call bar and active participant cards from the native audio meter. | Speak on two devices and check both active indicators and the music level. |
| Personal volume | Calls.applyLevels, voiceVolumeKey and persisted 0–200 sliders. Test checks account separation. | Set different levels, rejoin and add a new participant. Confirm restored levels and TTS gain. |
| Connection ping | Calls.receive accepts connection:latencies, bindPing updates labels, ping supplies a text suffix. Test covers null and missing samples. | Verify chat, roster and profile with a second online user. |
| Media diagnostics | qualitySummary, MeshMetrics and subscriberQuality separate transport RTT from the API timing. Live dialog refresh and aggregated 30-second quality reporting follow the previous app. Test uses two synthetic media records. | Check jitter, loss and freeze counts when streams are active. Copy diagnostics and check for aggregate values only. |
| Recovery | Calls.recover uses the same server epoch and bounded retries. Media rejoins after a nonterminal disconnection and never restarts screen capture automatically. | Briefly disconnect Wi-Fi, verify the microphone state and terminate the session from a second device. |
| Join and leave cues | Calls.receive compares human member IDs and uses the app cue settings. | Join, leave and toggle Do Not Disturb. Verify that mute changes do not sound like joins. |
| Loading and segmented TTS | Calls.play uses local bilingual WAVs and authenticated bounded downloads. speechPath accepts UUID and UUID-tts-N, tested with valid and invalid suffixes. | Trigger a cold and a multi-part message, then mute and block the sender. Chat progress is handled by the chat layer. |
| Soundboard status | MediaPanels reacts to soundboard:changed, features:changed and reconnect while the sheet is visible. | Disable sounds from a second device. Check the visible sheet, enable sounds again and play an eligible clip. |
| Screen settings | Calls.shareSettings persists quality and bitrate, calls share:update and setShareQuality without another capture prompt. Tests cover six modes, server limits and audio budget. | Change frame rate, bitrate and height mid-stream. Stop audio and change quality again. |
| Room previews | Calls.publishStill and showStill run only on a supporting room. Room sharing requires the preview checkbox. Lease changes and disabling clear the previous still. | On another device preview the share before watching. Disable previews and verify the image can no longer be fetched. |
| Multiview | Calls offers stream replacement at the limit of three. DorhamMediaPlugin handles tap-to-focus, aspect-aware PiP and restoration of secondary tiles. | Watch three live feeds, replace a feed, focus a secondary tile and enter and leave PiP. |
| Live music state | MediaPanels coalesces music:changed and reconnect, with polling while disconnected. Player refresh retains the library query and defers while editing. | Have a second DJ skip, reorder or pause. Check the visible panel and the current search. |
| Favorites and Radio | Per-account favorite keys, radio-only and favorites filters, pagination. Tested by libraryFiltersAndAlbumBatch. | Favorite a track, restart, filter by favorites and compare with the radio tab. |
| Album search and add | libraryMatches and albumTrackIds include the album and track IDs. An exact album name unlocks import of its track IDs. | Search for a complete album and inspect the queue. Try the DJ play-next option. |
| Schedule, list and cancel | MusicTools.listeningParties reads events and uses schedule and cancelEvent. musicSchedule checks the same date and title bounds as music_schedule.go. | As a DJ choose a populated shared playlist, schedule in local time, reopen and cancel. |
| Community quota | MusicTools.communityMusic reads allowance.usedBytes and limitBytes. Refresh follows successful uploads. | Upload licensed content with an eligible test account and verify the new allowance. |

Device audio, Bluetooth, real screen capture, loss recovery, simultaneous clients and OS PiP require physical acceptance. Unit checks do not prove these device behaviors.
