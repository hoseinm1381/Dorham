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

fn loss_ratio(stats: impl IntoIterator<Item = RtcStats>) -> Option<f64> {
    let mut received = 0u64;
    let mut lost = 0u64;
    for sample in stats {
        if let RtcStats::InboundRtp(s) = sample
            && s.stream.kind == "audio"
        {
            received = received.saturating_add(s.received.packets_received);
            lost = lost.saturating_add(s.received.packets_lost.max(0) as u64);
        }
    }
    let total = received.saturating_add(lost);
    (total > 0).then(|| 100. * lost as f64 / total as f64)
}
pub async fn voice_loss(room: std::sync::Arc<livekit::Room>) -> Value {
    let stats = tokio::time::timeout(std::time::Duration::from_secs(2), room.get_stats()).await;
    json!(
        stats
            .ok()
            .and_then(Result::ok)
            .and_then(|v| loss_ratio(v.subscriber_stats))
    )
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
            || !self.chat.queue.is_empty()
            || !self.chat.edits.is_empty()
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
            && self.route != "Offline"
            && self.rt.socket;
        self.save_local(cx);
        if self.tx.send(Command::Route(alt)).is_err() {
            self.panel.error = "Could not start the connection. Please reopen Dorham.".into();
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
    pub fn update_connection(&mut self) {
        if self.panel.kind != "connection" {
            return;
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
            self.action(voice::Action::GetAudioStats(self.panel.id.clone()));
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
            self.origin.clone()
        } else {
            "Dorham".into()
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
        for (k, v) in [
            (
                "Latency",
                self.ping(&self.snapshot.me.id).map(|n| format!("{n} ms")),
            ),
            (
                "Voice packet loss",
                self.panel
                    .data
                    .as_f64()
                    .filter(|_| live && self.rt.call.connected)
                    .map(|l| format!("{l:.1}%")),
            ),
            (
                "Connected for",
                self.rt
                    .since
                    .filter(|_| live)
                    .map(|t| elapsed(t.elapsed().as_secs())),
            ),
        ] {
            card = card.child(
                row().child(muted(self.tr(k))).child(
                    div()
                        .flex_1()
                        .text_right()
                        .child(v.unwrap_or_else(|| "—".into())),
                ),
            )
        }
        d = d.child(card);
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
            let switch = if self.origin != api::ORIGIN || !live {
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
    use super::{elapsed, loss_ratio, ping_ms};
    use livekit::webrtc::stats::RtcStats;
    use serde_json::json;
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
