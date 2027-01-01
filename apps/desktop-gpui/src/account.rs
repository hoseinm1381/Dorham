use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use voice::{Action, Signal};
use worker::GuestLanding;

// Resolve only against rooms the snapshot exposes to this guest. A server
// invite has no channel id and should prefer text, regardless of rail order.
fn guest_destination<'a>(landing: &GuestLanding, rooms: &'a [Room]) -> (Option<&'a Room>, bool) {
    if landing.server_id.is_empty() {
        return (None, true);
    }
    let mut visible = rooms.iter().filter(|r| r.server == landing.server_id);
    if let Some(channel) = landing.channel_id.as_deref()
        && let Some(target) = visible.clone().find(|r| r.channel == channel)
    {
        return (Some(target), false);
    }
    let fallback = visible
        .clone()
        .find(|r| !r.voice)
        .or_else(|| visible.next());
    (fallback, landing.channel_id.is_some() || fallback.is_none())
}

#[cfg(test)]
mod guest_tests {
    use super::{GuestLanding, Snapshot, guest_destination, json};

    #[test]
    fn guest_prefers_invited_conversation_and_never_uses_another_servers_room() {
        let snapshot: Snapshot = serde_json::from_value(json!({
            "servers":[{"id":"other"},{"id":"invited"}],
            "channels":[
                {"serverId":"other","id":"outside","kind":"text","conversationId":"other-chat"},
                {"serverId":"invited","id":"voice","kind":"voice","conversationId":"voice-chat"},
                {"serverId":"invited","id":"hidden","kind":"text","conversationId":"hidden-chat",
                    "permissions":{"view":false}},
                {"serverId":"invited","id":"general","kind":"text","conversationId":"text-chat"},
                {"serverId":"invited","id":"special","kind":"text","conversationId":"selected-chat"}
            ]
        }))
        .unwrap();
        let rooms = snapshot.rooms();
        let resolve = |server: &str, channel: Option<&str>| {
            let landing = GuestLanding {
                server_id: server.into(),
                channel_id: channel.map(str::to_owned),
            };
            let (target, unavailable) = guest_destination(&landing, &rooms);
            (target.map(|r| r.id.as_str()), unavailable)
        };
        assert_eq!(
            resolve("invited", Some("voice")),
            (Some("voice-chat"), false)
        );
        assert_eq!(
            resolve("invited", Some("special")),
            (Some("selected-chat"), false)
        );
        assert_eq!(resolve("invited", None), (Some("text-chat"), false));
        for missing in ["outside", "hidden", "deleted"] {
            assert_eq!(resolve("invited", Some(missing)), (Some("text-chat"), true));
        }
        assert_eq!(resolve("missing", Some("outside")), (None, true));
        assert_eq!(resolve("", None), (None, true));
    }
}
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    activity: activities::Preferences,
    preferences: settings::Preferences,
    tts_muted: bool,
    flagged: HashMap<String, String>,
    recent: Vec<String>,
    collapsed: HashSet<String>,
    folders: Vec<spaces::Folder>,
    drafts: HashMap<String, String>,
    pending: Option<Pending>,
    queue: Vec<Pending>,
    replies: HashMap<String, String>,
    edits: HashMap<String, chat::Edit>,
    room: String,
    audio: sound::Settings,
    hidden_members: bool,
    transfers: Vec<transfer::Job>,
    folder: Option<std::path::PathBuf>,
    hide_still: bool,
    quality: Option<(u32, u32)>,
    bandwidth: Option<u64>,
}
#[derive(Default)]
pub struct Local {
    pub collapsed: HashSet<String>,
    pub folders: Vec<spaces::Folder>,
    pub profile_issue: Option<String>,
    pub vault: Option<vault::Vault>,
    pub restoring: bool,
    draft_change: u64,
    typing: Option<Instant>,
}
impl Local {
    pub fn reset(&mut self) {
        *self = Self {
            vault: self.vault.take(),
            ..Default::default()
        };
    }
}
pub enum Prompt {
    Deaf,
    Help,
    Logout,
    Audio,
    Transfer(Value),
    Switch(String),
}
#[derive(Default)]
pub struct Realtime {
    pub live: Option<voice::Live>,
    pub id: u64,
    pub socket: bool,
    pub online: HashSet<String>,
    pub peak: u32,
    pub since: Option<Instant>,
    pub last_stats: Option<Instant>,
    pub latencies: Value,
    pub directory: Vec<Value>,
    pub call: voice::Call,
    session_cue: voice::SessionCue,
    pub settings: sound::Settings,
    pub audio_check: sound::check::Check,
    pub audio_list: Option<bool>,
    pub transfer: Value,
    pub sending: Option<broadcast::State>,
    pub stage: bool,
    pub chat: bool,
    pub focus: String,
    pub prompt: Option<Prompt>,
    pub typing: HashMap<String, Instant>,
    pub devices: sound::Devices,
    pub last_voice: Option<String>,
}
impl Desktop {
    pub fn save_local(&mut self, cx: &App) {
        self.persist_local(cx);
    }
    pub fn persist_local(&mut self, cx: &App) -> bool {
        if let Some(message) = &self.local.profile_issue {
            self.error = message.clone();
            return false;
        }
        let (Some(me), Some(v)) = (&self.me, &self.local.vault) else {
            return false;
        };
        let mut drafts = self.drafts.clone();
        let text = self.composer.read(cx).value().to_string();
        if !self.current.is_empty() {
            if text.is_empty() {
                drafts.remove(&self.current);
            } else {
                drafts.insert(self.current.clone(), text);
            }
        }
        let saved = Saved {
            tts_muted: self.speech.disabled,
            flagged: self.chat.browse.flagged.clone(),
            recent: self.chat.browse.recent.clone(),
            activity: self.activity.preferences.clone(),
            preferences: self.preferences.clone(),
            collapsed: self.local.collapsed.clone(),
            folders: self.local.folders.clone(),
            drafts,
            pending: None,
            queue: self.chat.queue.clone(),
            replies: self.chat.replies.clone(),
            edits: self.chat.edits.clone(),
            room: self.current.clone(),
            audio: self.rt.settings.clone(),
            hidden_members: !self.show_members,
            transfers: self.files.queue.clone(),
            folder: self.files.folder.clone(),
            hide_still: self.screens.hide_still,
            quality: self.screens.quality.map(|q| (q.height, q.fps)),
            bandwidth: self.screens.bandwidth,
        };
        if let Err(e) = v.save_scoped(&self.origin, &me.id, "account", &saved) {
            self.error = e;
            false
        } else {
            true
        }
    }
    pub fn restore_rows(&mut self, id: &str) {
        let (Some(me), Some(v)) = (&self.me, &self.local.vault) else {
            return;
        };
        if !self.rooms.iter().any(|r| r.id == id) {
            return;
        }
        if let Ok(session) = v.read()
            && session.origin == self.origin
            && session.account == me.id
            && let Some(h) = v.get_history(&session, id)
        {
            self.feed
                .restore(h.messages, h.has_more, true, !self.error.is_empty());
        }
    }
    pub fn composing(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.me.is_none() || self.current.is_empty() {
            return;
        }
        let active = !self.composer.read(cx).value().is_empty();
        if self.rt.socket
            && ((!active && self.local.typing.is_some())
                || active
                    && self
                        .local
                        .typing
                        .is_none_or(|t| t.elapsed() > Duration::from_secs(2)))
        {
            self.rpc(
                "typing",
                "typing",
                json!({"conversationId":self.current,"active":active}),
            );
            self.local.typing = active.then(Instant::now)
        }
        self.update_composer_changed();
        self.local.draft_change += 1;
        let id = self.local.draft_change;
        cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(330))
                .await;
            let _ = this.update_in(cx, |v, _, cx| {
                if v.local.draft_change == id {
                    v.save_local(cx)
                }
            });
        })
        .detach();
    }
    pub fn accept_snapshot(
        &mut self,
        s: Snapshot,
        landing: Option<GuestLanding>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first = self.me.as_ref().is_none_or(|u| u.id != s.me.id);
        self.busy = false;
        self.local.restoring = false;
        self.access.page = auth::Page::Login;
        self.rooms = s.rooms();
        self.rt.directory = s.voice_presence.clone();
        if first {
            self.friends = None;
            self.server.clear();
            self.members.clear();
            self.current.clear();
            self.feed.clear(false, false, !self.error.is_empty());
            self.drafts.clear();
            self.chat = Default::default();
            self.local.profile_issue = None;
            #[cfg(feature = "loopback-test")]
            if std::env::var_os("DORHAM_FIXTURE_LIGHT").is_some() {
                self.preferences.theme = "light".into()
            }
            let stored = self
                .local
                .vault
                .as_ref()
                .map(|v| v.load_scoped::<Saved>(&self.origin, &s.me.id, "account"));
            if let Some(Err(_)) = &stored {
                self.local.profile_issue=Some("Windows couldn’t read your saved preferences or drafts. Reopen Dorham to retry. Your saved sign-in and local data have been kept.".into());
            }
            if matches!(stored, Some(Ok(None)))
                && let Some(v) = &self.local.vault
            {
                self.files.folder = v.initial_download_folder(&self.origin, &s.me.id);
            }
            if let Some(Ok(Some(state))) = stored {
                self.speech.disabled = state.tts_muted;
                self.chat.browse.flagged = state.flagged;
                self.chat.browse.recent = state.recent;
                self.activity.preferences = state.activity;
                self.preferences = state.preferences;
                self.local.collapsed = state.collapsed;
                self.local.folders = state.folders;
                self.drafts = state.drafts;
                self.show_members = !state.hidden_members;
                self.chat.queue = state
                    .pending
                    .into_iter()
                    .chain(state.queue)
                    .filter(|p| p.sender == s.me.id)
                    .collect();
                self.chat.replies = state.replies;
                self.chat.edits = state.edits;
                self.rt.settings = state.audio;
                self.rt.settings.normalize();
                self.files.folder = state.folder;
                self.files
                    .restore(state.transfers, self.local.vault.as_ref());
                self.screens.hide_still = state.hide_still;
                self.screens.quality = state.quality.map(|(h, f)| capture::Settings::quality(h, f));
                self.screens.bandwidth = state.bandwidth;
                if self.rooms.iter().any(|r| r.id == state.room) {
                    self.current = state.room
                }
            }
        }
        self.me = Some(s.me.clone());
        self.snapshot = s;
        self.drafts
            .retain(|id, _| self.rooms.iter().any(|r| &r.id == id));
        if let Some(invite) = landing {
            self.navigate_after = None;
            let (room, unavailable) = guest_destination(&invite, &self.rooms);
            let next = room.map(|r| r.id.clone()).unwrap_or_default();
            if first {
                self.current.clear();
            }
            // Opening a voice channel's conversation never activates the mic.
            self.open(next, w, cx);
            if self.current.is_empty()
                && self
                    .snapshot
                    .servers
                    .iter()
                    .any(|s| s.id == invite.server_id)
            {
                self.server = invite.server_id;
                let _ = self.tx.send(Command::Members(self.server.clone()));
            }
            if unavailable {
                // A history response clears the ordinary chat error, so put
                // recovery guidance in the server or join sheet instead.
                if self.server.is_empty() {
                    self.open_panel("create", json!({"join":true}), w, cx);
                    self.panel.error = self
                        .tr("The invited server is unavailable. Try another invitation.")
                        .into();
                } else {
                    self.open_panel("server", Value::Null, w, cx);
                    self.panel.error = self.tr("The invited channel is unavailable. Choose another channel or ask for a new invite.").into();
                }
            }
            return;
        }
        // A presence or directory refresh must not select the first chat over Friends.
        if self.friends.is_some() && self.navigate_after.is_none() {
            return;
        }
        let next = self
            .rooms
            .iter()
            .find(|r| r.id == self.current)
            .or(self.rooms.first())
            .map(|r| r.id.clone())
            .unwrap_or_default();
        let next = if let Some(into) = self.navigate_after.take() {
            self.rooms
                .iter()
                .find(|r| {
                    (into["id"] == r.server
                        && (!into["channelId"].is_string() || into["channelId"] == r.channel))
                        || into["dm"] == r.id
                })
                .map(|r| r.id.clone())
                .unwrap_or(next)
        } else {
            next
        };
        if first || next != self.current {
            if first {
                self.current.clear()
            }
            if next.is_empty() && !self.legacy {
                self.show_friends(w, cx)
            } else {
                self.open(next, w, cx)
            }
        } else if !self.server.is_empty() {
            let _ = self.tx.send(Command::Members(self.server.clone()));
        }
    }
    pub(crate) fn refresh_catalog(&self) {
        self.request(
            "features",
            "GET",
            concat!(
                "/features?platform=windows&version=",
                env!("CARGO_PKG_VERSION")
            ),
            None,
        )
    }
    pub fn request(
        &self,
        tag: &str,
        method: &str,
        path: impl Into<String>,
        mut body: Option<Value>,
    ) {
        if let Some(Value::Object(b)) = &mut body {
            b.entry("requestId")
                .or_insert_with(|| json!(uuid::Uuid::new_v4().to_string()));
        }
        let _ = self.tx.send(Command::Request(
            tag.into(),
            method.into(),
            path.into(),
            body,
        ));
    }
    pub fn action(&self, c: Action) {
        if let Some(h) = &self.rt.live {
            h.send(c)
        }
    }
    pub fn configure_audio(&self) {
        self.action(Action::Configure(self.rt.settings.clone()))
    }
    pub fn rpc(&self, tag: &str, name: &str, body: Value) {
        let err = match &self.rt.live {
            Some(h) => h.rpc(tag, name, body).err(),
            None => Some("Dorham disconnected. Try again."),
        };
        if let Some(e) = err {
            let sig = if !tag.is_empty() {
                Signal::Reply(tag.into(), Err(e.into()))
            } else {
                Signal::Error(e.into())
            };
            let ev = Event::Realtime(self.rt.id, sig);
            // Deliver local rejection errors via the dedicated bounded error channel
            // so a full `events` queue (e.g. 1024/1024) never drops them or blocks GPUI.
            if let Err(async_channel::TrySendError::Full(ev)) = self.rpc_errors.try_send(ev)
                && self.event_sender.try_send(ev).is_err()
            {
                self.rpc_overflow
                    .store(true, std::sync::atomic::Ordering::Release);
            }
        }
    }
    pub fn result(&mut self, tag: &str, r: wire::Reply, _w: &mut Window, _cx: &mut Context<Self>) {
        if tag.starts_with("activity/") {
            self.activity_background(tag, r, _w, _cx);
            return;
        }
        if let Some(id) = tag.strip_prefix("loss/") {
            if self.panel.kind == "connection" && self.rt.call.connected && id == self.stats_tag() {
                self.panel.data = r.unwrap_or_default();
                _cx.notify()
            }
            return;
        }
        if tag.starts_with("ui/") {
            self.panel_result(tag, r, _w, _cx);
            return;
        }
        if tag.starts_with("chat/") {
            self.chat_response(tag, r, _w, _cx);
            return;
        }
        if tag.starts_with("assist/") {
            self.assist_result(tag, r, _cx);
            return;
        }
        if tag.starts_with("share:") {
            match r {
                Ok(data) => self.screen_event(tag, data, _cx),
                Err(e) => {
                    if !(tag.starts_with("share:preview/") || tag.starts_with("share:audience/")) {
                        self.error = e
                    }
                }
            }
            return;
        }
        let v = match r {
            Ok(v) => v,
            Err(e) => {
                if !matches!(
                    tag,
                    "typing" | "voice-state" | "transfer" | "presence" | "recovery-status"
                ) {
                    self.error = e
                }
                return;
            }
        };
        match tag {
            "allowance" => self.files.usage = v,
            "features" => self.catalog = v,
            "recovery-status" => self.access.recovery.receive(v["prompt"] == true),
            "presence" => {
                self.rt.online = v["online"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|u| u.as_str().map(str::to_string))
                    .collect();
                self.rt.latencies = v["latencies"].clone()
            }
            "recovered" => {
                self.access.page = auth::Page::Login;
                self.busy = false;
                self.access.message = "Password reset. Sign in with your new password.".into();
            }
            "transfer" => self.rt.transfer = v["target"].clone(),
            "refresh" => {
                let _ = self.tx.send(Command::Reload);
            }
            _ => {}
        }
    }
    pub fn realtime(&mut self, s: Signal, w: &mut Window, cx: &mut Context<Self>) {
        match s {
            Signal::Refresh => {
                let _ = self.tx.send(Command::Renew);
            }
            Signal::Meter(n) => self.rt.peak = n,
            Signal::MemberCue(epoch, cue) => {
                if self.rt.call.connected && self.rt.call.epoch == epoch && !self.rt.call.deaf() {
                    self.sound_cue(cue)
                }
            }
            Signal::Online(online) => {
                if !online {
                    self.reset_assist();
                }
                self.rt.socket = online;
                if online {
                    self.rt.since = Some(Instant::now())
                } else {
                    self.rt.since = None;
                    self.rt.latencies = Value::Null;
                }
                if online {
                    // A saturated UI pipe can coalesce Down/Up to Up. Treat
                    // each delivered Up as a fresh connection in either case.
                    // Socket.IO does not replay state:changed notifications missed
                    // while disconnected. Reconcile membership before draining chat.
                    self.chat.synced = false;
                    let _ = self.tx.send(Command::Reload);
                    self.fetch_invites();
                    self.request("presence", "GET", "/presence", None);
                    self.drive_files(cx);
                    self.fetch_thumbs();
                    let _ = self.tx.send(Command::Poll);
                }
            }
            Signal::Call(call) => {
                if self.rt.call.epoch != call.epoch || call.deaf() || !call.connected {
                    self.stop_speech()
                }
                if call.active() {
                    self.rt.transfer = Value::Null;
                }
                if !call.active() && !call.connecting {
                    self.reset_assist();
                    self.rt.sending = None;
                    self.rt.stage = false;
                    self.rt.focus.clear();
                }
                if self.rt.call.epoch != call.epoch {
                    self.rt.sending = None;
                    self.screens.busy = false;
                    self.screens.preview = false;
                }
                if let Some(cue) = self.rt.session_cue.update(&call) {
                    self.sound_cue(cue)
                } else if call.connected
                    && self.rt.call.connected
                    && call.muted() != self.rt.call.muted()
                {
                    self.sound_cue(if call.muted() { "mute" } else { "unmute" })
                }
                let refresh_activity = self.rt.call.deaf() != call.deaf()
                    || self.rt.call.connected != call.connected
                    || self.rt.call.epoch != call.epoch;
                self.rt.call = call;
                if refresh_activity {
                    self.activity_tick(w, cx)
                }
                self.screen_sync(w, cx);
            }
            Signal::Publishing(epoch, data) => {
                if epoch == self.rt.call.epoch {
                    self.screens.busy = false;
                    self.rt.sending = data;
                    self.screen_sync(w, cx)
                }
            }
            Signal::Error(e) => {
                self.screens.busy = false;
                self.error = e
            }
            Signal::Reply(tag, r) => self.result(&tag, r, w, cx),
            Signal::Push(name, data) => match name.as_str() {
                "features:changed" => self.refresh_catalog(),
                tag if ["game:", "chess:", "music:", "soundboard:"]
                    .iter()
                    .any(|prefix| tag.starts_with(prefix)) =>
                {
                    self.activity_push(tag, &data, w, cx)
                }
                tag if tag.starts_with("voice:tts") => self.speech_push(tag, data, cx),
                tag if tag.starts_with("share:") => self.screen_event(tag, data, cx),
                "presence" => {
                    if let Some(id) = data["userId"].as_str() {
                        if data["online"] == true {
                            self.rt.online.insert(id.into());
                        } else {
                            self.rt.online.remove(id);
                        }
                    }
                }
                "voice:directory" => {
                    if let Value::Array(rooms) = data {
                        self.rt.directory = rooms;
                        let other = !self.rt.call.active()
                            && self.rt.directory.iter().any(|r| {
                                self.voice_members(r)
                                    .iter()
                                    .any(|(u, _)| u.id == self.snapshot.me.id)
                            });
                        if other {
                            self.rpc("transfer", "voice:transfer-target", json!({}));
                        } else if !self.rt.call.active() {
                            self.rt.transfer = Value::Null
                        }
                    }
                }
                "connection:latencies" => self.rt.latencies = data,
                "state:changed" => {
                    let _ = self.tx.send(Command::Reload);
                }
                "conversation:event" => {
                    if data["kind"] == "message"
                        && let (Some(id), Some(at)) = (
                            data["conversationId"].as_str(),
                            data["payload"]["createdAt"].as_i64(),
                        )
                    {
                        self.snapshot.record_dm(&mut self.rooms, id, at);
                    }
                    if let Some((title, body)) = self.settings_alert(&data, w) {
                        self.sound_cue("message");
                        if self.preferences.desktop_alerts
                            && let Some(room) = data["conversationId"].as_str()
                        {
                            self.windows_notice(room, title, body)
                        }
                    }
                    if data["payload"]["sequence"] == data["sequence"]
                        && let (Some(id), Some(seq)) =
                            (data["conversationId"].as_str(), data["sequence"].as_u64())
                        && self.rooms.iter().any(|r| r.id == id)
                    {
                        let seen = self.snapshot.unread[id]["sequence"]
                            .as_u64()
                            .unwrap_or_default();
                        self.snapshot.unread[id]["sequence"] = json!(seen.max(seq));
                        if data["payload"]["author"]["id"] == self.snapshot.me.id {
                            self.chat.browse.reads.insert(id.into(), seen.max(seq));
                        } else if !self
                            .snapshot
                            .blocked_users
                            .iter()
                            .any(|u| data["payload"]["author"]["id"] == u.id)
                        {
                            let item = &mut self.snapshot.unread[id];
                            item["incomingSequence"] = json!(
                                item["incomingSequence"]
                                    .as_u64()
                                    .unwrap_or_default()
                                    .max(seq)
                            );
                            if data["payload"]["mentions"]
                                .as_array()
                                .is_some_and(|mentions| {
                                    mentions.iter().any(|m| m["userId"] == self.snapshot.me.id)
                                })
                            {
                                item["mentionSequence"] = json!(
                                    item["mentionSequence"]
                                        .as_u64()
                                        .unwrap_or_default()
                                        .max(seq)
                                );
                            }
                        }
                    }
                    if data["conversationId"] == self.current {
                        if data["kind"] == "message"
                            && let Ok(m) =
                                serde_json::from_value::<Message>(data["payload"].clone())
                        {
                            let tail = self.feed.at_bottom();
                            self.rt.typing.remove(&m.author.id);
                            let has_room = self.has_current_room();
                            self.feed.merge_rows(
                                &self.current,
                                vec![m],
                                false,
                                has_room,
                                !self.error.is_empty(),
                            );
                            self.fetch_invites();
                            self.fetch_thumbs();
                            if tail {
                                self.feed.scroll_to_bottom()
                            }
                        }
                        let _ = self.tx.send(Command::Poll);
                    }
                }
                "typing" if data["conversationId"] == self.current => {
                    if let Some(id) = data["userId"].as_str() {
                        if data["active"] == true {
                            self.rt.typing.insert(id.into(), Instant::now());
                        } else {
                            self.rt.typing.remove(id);
                        }
                    }
                }
                _ => {}
            },
            #[cfg(any(test, feature = "loopback-test"))]
            Signal::Audio(frames) => {
                // The window fixture consumes decoded frames silently.
                let _ = frames;
            }
        }
    }
    pub fn offline_bar(&self, cx: &Context<Self>) -> Div {
        div()
            .px_3()
            .py_1()
            .bg(rgb(0x383128))
            .text_color(rgb(0xf0cd91))
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(self.tr("Offline · Saved messages are available. Reconnecting…"))
            .child(
                button("reconnect", self.tr("Retry now"), false).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.route = "Connecting…";
                        v.access.offline = false;
                        v.access.started = Some(Instant::now());
                        let _ = v.tx.send(Command::Connect);
                        cx.notify()
                    },
                )),
            )
    }
}
