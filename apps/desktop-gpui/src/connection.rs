//! Live connection details. Samples come from the same probe and audio packets
//! as the active session. Poll media counters only while the sheet is open.
use super::*;
use gpui_component::tooltip::Tooltip;
use livekit::webrtc::stats::RtcStats;
use serde_json::{Value, json};
use std::time::Instant;
use visual::{icon, label};
use widgets::{column, row};

pub(crate) const DIRECT: &str = "Direct";
pub(crate) const BACKUP: &str = "Backup";

// Only numeric measurements leave the media task. The raw report can include
// network addresses, participant identifiers and encoder implementation names.
#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Measurements {
    packet_loss: Option<f64>,
    share_loss: Option<f64>,
    round_trip_ms: Option<u64>,
    speech_loss: Option<f64>,
    stream_freezes: Option<u64>,
    encoded_width: Option<u32>,
    encoded_height: Option<u32>,
    encoded_fps: Option<f64>,
}

#[derive(Default)]
struct VoiceTracks {
    microphones: std::collections::HashSet<String>,
    screens: std::collections::HashSet<String>,
    mixed: bool,
}

fn sample_media(stats: impl IntoIterator<Item = RtcStats>, tracks: &VoiceTracks) -> Measurements {
    let mut m = Measurements::default();
    let (mut received, mut lost, mut samples, mut concealed) = (0u64, 0u64, 0u64, 0u64);
    let (mut share_received, mut share_lost) = (0u64, 0u64);
    for report in stats {
        match report {
            RtcStats::InboundRtp(s) if s.stream.kind == "audio" => {
                let audio = s.inbound;
                if tracks.screens.contains(&audio.track_identifier) {
                    share_received = share_received.saturating_add(s.received.packets_received);
                    share_lost = share_lost.saturating_add(s.received.packets_lost.max(0) as u64);
                    continue;
                }
                if tracks.mixed && !tracks.microphones.contains(&audio.track_identifier) {
                    continue;
                }
                received = received.saturating_add(s.received.packets_received);
                lost = lost.saturating_add(s.received.packets_lost.max(0) as u64);
                if audio.total_samples_received > 0
                    && audio.concealed_samples <= audio.total_samples_received
                {
                    samples = samples.saturating_add(audio.total_samples_received);
                    concealed = concealed.saturating_add(audio.concealed_samples)
                }
            }
            RtcStats::InboundRtp(s) if s.stream.kind == "video" && s.inbound.frames_decoded > 0 => {
                m.stream_freezes = Some(
                    m.stream_freezes
                        .unwrap_or_default()
                        .saturating_add(s.inbound.freeze_count.into()),
                )
            }
            RtcStats::CandidatePair(s) if m.round_trip_ms.is_none() => {
                let pair = s.candidate_pair;
                let seconds = pair.current_round_trip_time;
                if pair.nominated
                    && pair.state == Some(livekit::webrtc::stats::IceCandidatePairState::Succeeded)
                    && seconds.is_finite()
                    && seconds > 0.
                {
                    m.round_trip_ms = Some((seconds * 1000.).round() as u64);
                }
            }
            RtcStats::OutboundRtp(s) if s.stream.kind == "video" => {
                let video = s.outbound;
                if video.frame_width == 0 || video.frame_height == 0 || video.frames_encoded == 0 {
                    continue;
                }
                let fps = video.frames_per_second;
                let fps = (fps.is_finite() && fps > 0.).then_some(fps);
                // Prefer active layers with measured motion, then the largest.
                if (fps.is_some(), video.frame_width)
                    <= (m.encoded_fps.is_some(), m.encoded_width.unwrap_or_default())
                {
                    continue;
                }
                m.encoded_width = Some(video.frame_width);
                m.encoded_height = Some(video.frame_height);
                m.encoded_fps = fps;
            }
            _ => {}
        }
    }
    let total = received.saturating_add(lost);
    let share_total = share_received.saturating_add(share_lost);
    m.share_loss = (share_total > 0).then(|| 100. * share_lost as f64 / share_total as f64);
    m.packet_loss = (total > 0).then(|| 100. * lost as f64 / total as f64);
    m.speech_loss = (samples > 0).then(|| concealed as f64 / samples as f64);
    m
}
pub async fn voice_loss(room: std::sync::Arc<livekit::Room>) -> Value {
    use livekit::prelude::{TrackKind, TrackSource};
    let Ok(Ok(stats)) =
        tokio::time::timeout(std::time::Duration::from_secs(2), room.get_stats()).await
    else {
        return Value::Null;
    };
    let mut tracks = VoiceTracks::default();
    for participant in room.remote_participants().into_values() {
        let music = media::uid(&participant.identity().to_string()) == "dorham-music";
        for publication in participant.track_publications().into_values() {
            if publication.kind() != TrackKind::Audio {
                continue;
            }
            let Some(track) = publication.track() else {
                continue;
            };
            if !music && publication.source() == TrackSource::Microphone {
                tracks.microphones.insert(track.rtc_track().id());
                tracks.microphones.insert(publication.sid().to_string());
            } else {
                if publication.source() == TrackSource::ScreenshareAudio {
                    tracks.screens.insert(track.rtc_track().id());
                    tracks.screens.insert(publication.sid().to_string());
                }
                tracks.mixed = true;
            }
        }
    }
    // A single transport reports inbound and outbound traffic together.
    json!(sample_media(
        stats
            .subscriber_stats
            .into_iter()
            .chain(stats.publisher_stats),
        &tracks
    ))
}

fn diagnostics(call: &voice::Call, mode: &str, mut measured: Measurements, sharing: bool) -> Value {
    if !call.connected {
        measured = Measurements::default()
    }
    if !sharing {
        measured.encoded_width = None;
        measured.encoded_height = None;
        measured.encoded_fps = None;
    }
    let mode = match mode {
        "push" => "push",
        "toggle" => "toggle",
        "open" => "open",
        _ => "unknown",
    };
    // Never serialize the call object, device choices, route, or raw samples.
    json!({
        "version":env!("CARGO_PKG_VERSION"),"active":call.active(),"connected":call.connected,
        "muted":call.muted(),"serverMuted":call.restricted,"deafened":call.deaf(),"serverDeafened":call.silenced,
        "mode":mode,"micBlocked":!call.mic_error.is_empty(),"sharing":sharing && call.connected,
        "roundTripMs":measured.round_trip_ms,"packetLoss":measured.packet_loss,
        "shareLoss":measured.share_loss,"speechLoss":measured.speech_loss,"streamFreezes":measured.stream_freezes,
        "encodedWidth":measured.encoded_width,"encodedHeight":measured.encoded_height,"encodedFps":measured.encoded_fps
    })
}
fn elapsed(t: u64) -> String {
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}
fn ping_ms(samples: &Value, uid: &str) -> Option<u64> {
    samples.as_array()?.iter().find(|r| r["userId"] == uid)?["milliseconds"]
        .as_u64()
        .filter(|n| *n <= 5000)
}
// Keep the same thresholds as ConnectionPing in the web and Tauri clients.
fn ping_color(n: u64, light: bool) -> u32 {
    match (n, light) {
        (0..=149, false) => 0x70deb7,
        (150..=299, false) => 0xf2bd66,
        (_, false) => 0xff898d,
        (0..=149, true) => 0x11684f,
        (150..=299, true) => 0x895001,
        (_, true) => 0xad2034,
    }
}
impl Desktop {
    pub fn ping(&self, uid: &str) -> Option<u64> {
        if !self.rt.socket || self.route == "Offline" {
            return None;
        }
        ping_ms(&self.rt.latencies, uid)
    }
    pub fn ping_badge(&self, uid: &str) -> Div {
        let Some(n) = self.ping(uid) else {
            return div();
        };
        self.ping_value(n)
    }
    pub fn member_latency(&self, uid: &str) -> Stateful<Div> {
        let sample = self.ping(uid);
        let tip = if sample.is_some() {
            self.tr("Chat server round trip on the fastest recent connection. Voice latency can differ.")
        } else {
            self.tr("Ping unavailable")
        };
        let badge = if let Some(n) = sample {
            self.ping_value(n)
        } else {
            let muted = self.palette().muted;
            row()
                .gap_1()
                .child(icon("activity", 11., muted))
                .child(label("—").text_color(rgb(muted)))
        };
        badge
            .id(format!("member-ping-{uid}"))
            .flex_none()
            .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
    }
    fn ping_value(&self, n: u64) -> Div {
        let color = ping_color(n, self.palette().light);
        row()
            .gap_1()
            .flex_none()
            .child(icon("activity", 11., color))
            .child(
                label(format!("{n} ms"))
                    .text_size(px(10.))
                    .text_color(rgb(color)),
            )
    }
    pub fn connection_link(&self, cx: &Context<Self>) -> Stateful<Div> {
        let (glyph, color) = match self.route {
            "Offline" => ("signal-zero", 0xff9199),
            _ if !self.rt.socket => ("rotate-cw", 0xf4c172),
            BACKUP => ("radio-tower", 0xf4c172),
            _ => ("signal", 0x76dfbb),
        };
        let details = self.tr("Connection details");
        let s = if self.rt.socket || self.route == "Offline" {
            self.tr(self.route)
        } else {
            self.tr("Reconnecting")
        };
        let latency = self
            .ping(&self.snapshot.me.id)
            .map(|p| format!(" · {p} ms"))
            .unwrap_or_default();
        let title = format!("{details} · {s}{latency}");
        row()
            .id("connection-details")
            .gap_1()
            .cursor_pointer()
            .child(icon(glyph, 12., color))
            .child(
                label(s)
                    .text_size(px(10.))
                    .truncate()
                    .text_color(rgb(color)),
            )
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .on_click(cx.listener(|v, _, w, cx| v.open_panel("connection", Value::Null, w, cx)))
    }
    fn route_blocked(&self) -> Option<&'static str> {
        if self.rt.call.active() || self.rt.call.connecting || self.rt.call.dm.is_object() {
            Some("Leave the call before switching routes.")
        } else if self.busy
            || self.files.running()
            || (self.rt.socket
                && self.route != "Offline"
                && (!self.chat.queue.is_empty() || !self.chat.edits.is_empty()))
        {
            Some("Finish edits, transfers and queued messages first.")
        } else {
            None
        }
    }
    pub fn route_switch(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(reason) = self.route_blocked() {
            self.panel.error = self.tr(reason).into();
            cx.notify();
            return;
        }
        let alt = self.origin == api::ORIGIN
            && self.route != BACKUP
            && (self.route != "Offline" || !self.access.relay);
        self.save_local(cx);
        if self.tx.send(Command::Route(alt)).is_err() {
            self.panel.error = self
                .tr("Could not start the connection. Please reopen Dorham.")
                .into();
            cx.notify();
            return;
        }
        self.access.route_requested = Some(alt);
        self.access.offline = false;
        self.access.started = Some(Instant::now());
        self.chat.synced = false;
        self.rt.socket = false;
        self.rt.since = None;
        self.route = "Connecting…";
        self.close_panel(w, cx)
    }
    pub(crate) fn stats_tag(&self) -> String {
        let lease = self
            .rt
            .sending
            .as_ref()
            .and_then(|s| s.lease["id"].as_str())
            .unwrap_or_default();
        format!("{}-{}-{lease}", self.panel.id, self.windows_call())
    }
    fn measurements(&self) -> Measurements {
        if !self.rt.call.connected || self.panel.choices["statsTag"] != self.stats_tag() {
            return Measurements::default();
        }
        serde_json::from_value(self.panel.data.clone()).unwrap_or_default()
    }
    pub fn update_connection(&mut self) {
        if self.panel.kind != "connection" {
            return;
        }
        if self.panel.choices["devices"] != true {
            self.rt.devices = sound::devices();
            self.panel.choices["devices"] = json!(true)
        }
        let tag = self.stats_tag();
        if self.panel.choices["statsTag"] != tag {
            self.rt.last_stats = None;
            self.panel.data = Value::Null;
            self.panel.choices["statsTag"] = json!(tag)
        }
        if !self.rt.call.connected {
            self.panel.data = Value::Null;
            return;
        }
        if self
            .rt
            .last_stats
            .is_none_or(|t| t.elapsed().as_secs() >= 2)
        {
            self.rt.last_stats = Some(Instant::now());
            self.action(voice::Action::GetAudioStats(tag));
        }
    }
    pub fn connection_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let relay = self.route == BACKUP;
        let live = self.rt.socket && self.route != "Offline";
        let (color, state) = if self.route == "Offline" {
            (0xff9199, "Offline")
        } else if !live {
            (0xffc36c, "Reconnecting")
        } else if relay {
            (0xffc36c, BACKUP)
        } else {
            (0x75dfb8, DIRECT)
        };
        let name = if self.origin != api::ORIGIN {
            self.tr("Custom server")
        } else {
            "Dorham"
        };
        let mut card = column()
            .text_color(rgb(0xf1f1fc))
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(rgb(0x16171f))
            .child(
                row()
                    .child(div().rounded_full().bg(rgb(color)).size(px(8.)))
                    .child(label(self.tr(state)).text_color(rgb(color)))
                    .child(
                        div()
                            .flex_1()
                            .text_right()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    ),
            );
        let call = &self.rt.call;
        let values = self.measurements();
        let fallback = self.tr("Unavailable");
        let line = |key: &'static str, value: Option<String>| {
            let value = value.unwrap_or_else(|| fallback.to_owned());
            row()
                .flex_none()
                .child(muted(self.tr(key)))
                .child(div().min_w_0().flex_1().text_right().child(value))
        };
        card = card
            .flex_none()
            .gap_2()
            .child(line(
                "Chat round trip",
                self.ping(&self.snapshot.me.id).map(|p| format!("{p} ms")),
            ))
            .child(line(
                "Connected for",
                self.rt
                    .since
                    .filter(|_| live)
                    .map(|t| elapsed(t.elapsed().as_secs())),
            ));
        d = d.child(card);
        let mode = self.windows_mic_mode();
        let status = if call.connecting {
            "Connecting…"
        } else if !call.active() {
            "Not in a call"
        } else if !call.connected {
            "Reconnecting"
        } else {
            "Connected"
        };
        let preferred = |current: &String, devices: &[String]| {
            if current.is_empty() {
                self.tr("System default").to_owned()
            } else if self.panel.choices["devices"] != true {
                self.tr("Checking devices…").to_owned()
            } else if devices.contains(current) {
                current.clone()
            } else {
                self.tr("Saved device unavailable").to_owned()
            }
        };
        let mut voice = column()
            .flex_none()
            .p_3()
            .rounded_lg()
            .bg(rgb(0x16171f))
            .child(line("Voice", Some(self.tr(status).into())))
            .child(line(
                "Voice input mode",
                Some(
                    self.tr(match mode {
                        "toggle" => "Toggle mute",
                        "push" => "Push to talk",
                        _ => "Open microphone",
                    })
                    .into(),
                ),
            ))
            .child(line(
                "Preferred input",
                Some(preferred(&self.rt.settings.input, &self.rt.devices.inputs)),
            ))
            .child(line(
                "Preferred output",
                Some(preferred(
                    &self.rt.settings.output,
                    &self.rt.devices.outputs,
                )),
            ));
        if call.active() {
            let mic = if call.restricted {
                "A moderator has muted your microphone."
            } else if !call.mic_error.is_empty() {
                "Microphone unavailable."
            } else if !call.connected {
                "Reconnecting"
            } else if call.muted() {
                "Microphone muted"
            } else {
                "Microphone enabled"
            };
            let output = if call.silenced {
                "Deafened by moderator"
            } else if call.deaf() {
                "Deafened"
            } else if !call.connected {
                "Reconnecting"
            } else {
                "Listening"
            };
            voice = voice
                .child(line("Microphone", Some(self.tr(mic).into())))
                .child(line("Speakers", Some(self.tr(output).into())))
                .child(widgets::separator())
                .child(line(
                    "Voice round trip",
                    values.round_trip_ms.map(|n| format!("{n} ms")),
                ))
                .child(line(
                    "Voice packet loss",
                    values.packet_loss.map(|n| format!("{n:.1}%")),
                ))
                .child(line(
                    "Concealed audio",
                    values.speech_loss.map(|n| format!("{:.1}%", 100. * n)),
                ))
                .child(line(
                    "Video freezes",
                    values.stream_freezes.map(|n| n.to_string()),
                ));
            if let Some(loss) = values.share_loss {
                voice = voice.child(line(
                    "Shared audio packet loss",
                    Some(format!("{loss:.1}%")),
                ));
            }
        }
        d = d.child(voice);
        if let Some(share) = self.rt.sending.as_ref() {
            let q = share.options.quality;
            let encoded = values
                .encoded_width
                .zip(values.encoded_height)
                .map(|(width, height)| {
                    let fps = values
                        .encoded_fps
                        .map(|n| format!("{n:.1} FPS"))
                        .unwrap_or_else(|| self.tr("FPS unavailable").into());
                    format!("{width} × {height} · {fps}")
                });
            let audio = self.tr(
                if share.options.selection.audio_scope == capture::AudioScope::None {
                    "No shared sound"
                } else {
                    "Sharing sound"
                },
            );
            let preview = self.tr(if share.options.still {
                "Preview visible to this call"
            } else {
                "Preview off"
            });
            d = d.child(
                column()
                    .flex_none()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(0x16171f))
                    .child(label(self.tr("Live share quality")))
                    .child(line(
                        "Requested",
                        Some(format!("{}p · {} FPS", q.height, q.fps)),
                    ))
                    .child(line("Encoded video", encoded))
                    .child(muted(format!("{audio} · {preview}"))),
            );
        }
        d = d.child(
            button("private-report", self.tr("Copy private diagnostics"), false)
                .flex_none()
                .on_click(cx.listener(|v, _, _, cx| {
                    let report = diagnostics(
                        &v.rt.call,
                        v.windows_mic_mode(),
                        v.measurements(),
                        v.rt.sending.is_some(),
                    );
                    cx.write_to_clipboard(ClipboardItem::new_string(report.to_string()));
                    v.panel.notice = v.tr("Copied").into();
                    cx.notify()
                })),
        );
        if live && let Some(requested) = self.access.fallback {
            d = d.child(
                muted(self.tr(if requested {
                    "The backup route was unavailable. Dorham reconnected directly."
                } else {
                    "The direct connection failed. Dorham switched to the backup route."
                }))
                .text_color(rgb(0xffcd86)),
            )
        }
        if let Some(blocked) = self.route_blocked() {
            d = d.child(muted(self.tr(blocked)))
        } else {
            let switch = if self.origin != api::ORIGIN || self.route == "Offline" {
                "Reconnect"
            } else if relay {
                "Retry direct connection"
            } else {
                "Switch to backup"
            };
            if self.origin == api::ORIGIN {
                d=d.child(muted(self.tr("If the selected route is unavailable, Dorham tries the other route automatically.")))
            }
            d = d.child(self.panel.submit(self.tr(switch), cx))
        }
        d
    }
}
#[cfg(test)]
mod tests {
    use super::{Measurements, VoiceTracks, diagnostics, elapsed, ping_ms, sample_media};
    use livekit::webrtc::stats::RtcStats;
    use serde_json::json;
    #[test]
    fn sampled_media_separates_microphone_video_and_selected_transport() {
        let input = json!([
            {"type":"candidate-pair","state":"succeeded","nominated":false,"currentRoundTripTime":0.001},
            {"type":"candidate-pair","state":"failed","nominated":true,"currentRoundTripTime":0.01},
            {"type":"candidate-pair","state":"succeeded","nominated":true,"currentRoundTripTime":0.0836},
            {"type":"inbound-rtp","kind":"audio","trackIdentifier":"mic","totalSamplesReceived":1000,"concealedSamples":35,"packetsLost":1,"packetsReceived":99},
            {"type":"inbound-rtp","kind":"audio","trackIdentifier":"screen","totalSamplesReceived":1000,"concealedSamples":500,"packetsLost":40,"packetsReceived":60},
            {"type":"inbound-rtp","kind":"video","framesDecoded":40,"freezeCount":3,"frameWidth":640,"frameHeight":480},
            {"type":"outbound-rtp","kind":"video","framesEncoded":250,"frameWidth":1280,"frameHeight":720,"framesPerSecond":14.8}
        ]);
        let data = serde_json::from_value::<Vec<RtcStats>>(input).unwrap();
        let measured = sample_media(
            data,
            &VoiceTracks {
                microphones: ["mic".into()].into_iter().collect(),
                screens: ["screen".into()].into_iter().collect(),
                mixed: true,
            },
        );
        assert_eq!(measured.round_trip_ms, Some(84));
        assert_eq!(measured.share_loss, Some(40.));
        assert_eq!(measured.packet_loss, Some(1.));
        assert_eq!(measured.speech_loss, Some(0.035));
        assert_eq!(measured.stream_freezes, Some(3));
        assert_eq!(measured.encoded_width, Some(1280));
        assert_eq!(measured.encoded_height, Some(720));
        assert_eq!(measured.encoded_fps, Some(14.8));
    }
    #[test]
    fn private_report_excludes_identifiers_and_clears_stale_values() {
        let call = crate::voice::Call {
            channel: "private-room".into(),
            mic_error: "device-name".into(),
            room: json!({"url":"secret"}),
            ..Default::default()
        };
        let values = Measurements {
            round_trip_ms: Some(95),
            encoded_height: Some(480),
            ..Default::default()
        };
        let report = diagnostics(&call, "secret-mode", values, true);
        assert!(report["roundTripMs"].is_null() && report["encodedHeight"].is_null());
        assert_eq!(report["micBlocked"], true);
        for secret in ["secret", "private-room", "device-name"] {
            assert!(!report.to_string().contains(secret))
        }
        let report = diagnostics(
            &crate::voice::Call {
                connected: true,
                ..call
            },
            "push",
            values,
            false,
        );
        assert_eq!(report["roundTripMs"], 95);
        assert!(report["encodedHeight"].is_null());
        assert_eq!(report["mode"], "push");
    }
    #[test]
    fn missing_stats_do_not_claim_zero_loss_or_freezes() {
        let input = json!([{"type":"inbound-rtp","kind":"audio"},{"type":"inbound-rtp","kind":"video"},{"type":"outbound-rtp","kind":"video"},{"type":"candidate-pair","nominated":true,"state":"succeeded"}]);
        let measured = sample_media(
            serde_json::from_value::<Vec<RtcStats>>(input).unwrap(),
            &VoiceTracks::default(),
        );
        assert!(
            json!(measured)
                .as_object()
                .unwrap()
                .values()
                .all(|v| v.is_null())
        );
    }
    #[test]
    fn roster_ping_tracks_the_correct_member_and_rejects_bad_samples() {
        let samples = json!([
            {"userId":"a","milliseconds":65},
            {"userId":"b","milliseconds":308},
            {"userId":"c","milliseconds":null},
            {"userId":"d","milliseconds":5001},
            {"userId":"e","milliseconds":-2}
        ]);
        assert_eq!(ping_ms(&samples, "b"), Some(308));
        assert_eq!(ping_ms(&samples, "a"), Some(65));
        for id in ["c", "d", "e", "offline"] {
            assert_eq!(ping_ms(&samples, id), None)
        }
        for light in [true, false] {
            let color = |n| super::ping_color(n, light);
            assert_eq!(color(0), color(149));
            assert_ne!(color(149), color(150));
            assert_eq!(color(150), color(299));
            assert_ne!(color(299), color(300));
            assert_eq!(color(300), color(5000));
        }
    }
    #[test]
    fn loss_and_probe_use_real_audio_only() {
        fn loss_ratio(samples: impl IntoIterator<Item = RtcStats>) -> Option<f64> {
            sample_media(samples, &VoiceTracks::default()).packet_loss
        }
        let sample = |kind: &str, lost: i64, received: u64| {
            serde_json::from_value::<RtcStats>(json!({"type":"inbound-rtp","kind":kind,"packetsLost":lost,"packetsReceived":received})).unwrap()
        };
        assert_eq!(loss_ratio([sample("video", 20, 40)]), None);
        assert_eq!(
            loss_ratio([
                sample("audio", 1, 49),
                sample("audio", -2, 50),
                sample("video", 15, 1)
            ]),
            Some(1.)
        );
        assert_eq!(elapsed(3723), "01:02:03");
        let samples = json!([{"userId":"a","milliseconds":null},{"userId":"b","milliseconds":0}]);
        assert_eq!(ping_ms(&samples, "a"), None);
        assert_eq!(ping_ms(&samples, "b"), Some(0));
    }
}
