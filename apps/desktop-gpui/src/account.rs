use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use voice::{Action, Signal};
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    activity: activities::Preferences,
    preferences: settings::Preferences,
    tts_muted: bool,
    flagged: HashMap<String, String>,
    recent: Vec<String>,
    collapsed: HashSet<String>,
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
}
#[derive(Default)]
pub struct Local {
    pub collapsed: HashSet<String>,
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
    pub settings: sound::Settings,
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
            self.rows = h.messages;
            self.more = h.has_more;
            self.loading = false;
            self.scroll.scroll_to_bottom()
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
    pub fn accept_snapshot(&mut self, s: Snapshot, w: &mut Window, cx: &mut Context<Self>) {
        let first = self.me.as_ref().is_none_or(|u| u.id != s.me.id);
        self.busy = false;
        self.local.restoring = false;
        self.access.page = auth::Page::Login;
        self.rooms = s.rooms();
        self.rt.directory = s.voice_presence.clone();
        if first {
            self.server.clear();
            self.members.clear();
            self.current.clear();
            self.rows.clear();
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
                self.files.folder = state.folder;
                self.files.restore(state.transfers);
                self.screens.hide_still = state.hide_still;
                self.screens.quality = state.quality.map(|(h, f)| capture::Settings::quality(h, f));
                if self.rooms.iter().any(|r| r.id == state.room) {
                    self.current = state.room
                }
            }
        }
        self.me = Some(s.me.clone());
        self.snapshot = s;
        self.drafts
            .retain(|id, _| self.rooms.iter().any(|r| &r.id == id));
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
            self.open(next, w, cx)
        } else if !self.server.is_empty() {
            let _ = self.tx.send(Command::Members(self.server.clone()));
        }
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
        if let Some(h) = &self.rt.live {
            h.rpc(tag, name, body);
        }
    }
    pub fn result(&mut self, tag: &str, r: wire::Reply, _w: &mut Window, _cx: &mut Context<Self>) {
        if tag.starts_with("activity/") {
            self.activity_background(tag, r, _w, _cx);
            return;
        }
        if let Some(id) = tag.strip_prefix("loss/") {
            if id == self.panel.id && self.panel.kind == "connection" && self.rt.call.connected {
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
                if !matches!(tag, "typing" | "voice-state" | "transfer" | "presence")
                    && !tag.starts_with("heartbeat/")
                {
                    self.error = e
                }
                return;
            }
        };
        match tag {
            "allowance" => self.files.usage = v,
            "features" => self.catalog = v,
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
                let reconnect = online && !self.rt.socket;
                self.rt.socket = online;
                if reconnect {
                    self.rt.since = Some(Instant::now())
                } else if !online {
                    self.rt.since = None;
                    self.rt.latencies = Value::Null;
                }
                if reconnect {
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
                    self.rt.sending = None;
                    self.rt.stage = false;
                    self.rt.focus.clear();
                }
                if self.rt.call.epoch != call.epoch {
                    self.rt.sending = None;
                    self.screens.busy = false;
                    self.screens.preview = false;
                }
                if call.connected != self.rt.call.connected {
                    self.sound_cue(if call.connected { "join" } else { "leave" })
                } else if call.connected && call.muted() != self.rt.call.muted() {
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
                        }
                    }
                    if data["conversationId"] == self.current {
                        if data["kind"] == "message"
                            && let Ok(m) =
                                serde_json::from_value::<Message>(data["payload"].clone())
                        {
                            let tail =
                                self.scroll.max_offset().y + self.scroll.offset().y < px(32.);
                            self.rt.typing.remove(&m.author.id);
                            merge(&mut self.rows, &self.current, vec![m]);
                            self.fetch_invites();
                            self.fetch_thumbs();
                            if tail {
                                self.scroll.scroll_to_bottom()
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
