//! Native activities. The server owns every game and every shared music
//! mutation. Keep the active voice call and its media alive across panels.
use super::*;
use call_ui::control;
use gpui_component::tooltip::Tooltip;
use panels::{Panel, items, link, text};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};
use visual::{icon, label};
use widgets::{chip, column, heading, row, safe_key, separator};

mod arcade;
mod boards;
mod chess;
mod drawing;
#[cfg(test)]
mod fixtures;
mod guide;
mod lobbies;
mod music;
mod player;
mod playlists;
mod quick;
mod soundboard;
mod upload;
pub use player::{Audio, Mix};

const VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION_MAJOR"),
    ".",
    env!("CARGO_PKG_VERSION_MINOR"),
    ".",
    env!("CARGO_PKG_VERSION_PATCH")
);
const VIOLET: u32 = 0x9ea5ff;
const MINT: u32 = 0x6bddb1;
const GOLD: u32 = 0xffcc74;
const ROSE: u32 = 0xfd8499;
const BASE: u32 = 0x14161f;
const WELL: u32 = 0x272a36;
const BLUE: u32 = 0x79baff;
const TEAM: [u32; 4] = [0xf66076, 0x63d99d, 0xffca65, 0x6daaff];

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    volume: u16,
    restore: u16,
    muted_at_start: bool,
    duck: String,
    favorites: Vec<String>,
    sounds: u16,
    muted_clips: HashSet<String>,
    game_volume: u16,
    game_enabled: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            volume: 30,
            restore: 30,
            muted_at_start: false,
            duck: "off".into(),
            favorites: vec![],
            sounds: 45,
            muted_clips: HashSet::new(),
            game_volume: 60,
            game_enabled: false,
        }
    }
}
#[derive(Default)]
pub struct Activities {
    pub preferences: Preferences,
    pub directory: Value,
    lobbies: lobbies::LobbyState,
    connected: bool,
    channel: String,
    watch: String,
    retry_watch: Option<Instant>,
    changed: bool,
    refresh: Option<(String, Instant)>,
    last_fetch: Option<Instant>,
    received: Option<Instant>,
    pending: Option<(String, String, Value)>,
    confirmed: bool,
    scratch: drawing::Sketch,
    upload: Option<std::path::PathBuf>,
    music_muted: bool,
    removing: Option<Instant>,
    sleep: Option<Instant>,
    last_speech: Option<Instant>,
    player: player::Player,
    active_clip: Option<(String, String)>,
    last_cue: String,
}
fn number(v: &Value, key: &str) -> i64 {
    v[key].as_i64().unwrap_or_default()
}
fn num(v: &Value) -> i64 {
    v.as_i64().unwrap_or_default()
}
fn indicator(s: impl Into<SharedString>, color: u32) -> Div {
    div()
        .rounded_md()
        .bg(rgba((color << 8) | 0x1e))
        .px_2()
        .py_1()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(color))
        .child(s.into())
}
fn pane() -> Div {
    column().p_3().rounded_lg().bg(rgb(WELL)).flex_none()
}
fn pretty_time(ms: i64) -> String {
    let sec = ms.max(0) / 1000;
    if sec >= 3600 {
        format!("{}:{:02}:{:02}", sec / 3600, (sec / 60) % 60, sec % 60)
    } else {
        format!("{}:{:02}", sec / 60, sec % 60)
    }
}
fn player_name(view: &Value, seat: i64) -> String {
    usize::try_from(seat)
        .ok()
        .and_then(|i| view["seats"][i]["name"].as_str())
        .unwrap_or("Player")
        .to_string()
}
fn clock(v: &Value, received: Option<Instant>) -> i64 {
    number(v, "serverNow") + received.map_or(0, |t| t.elapsed().as_millis() as i64)
}
fn games_path(channel: &str) -> String {
    format!("/games?channelId={channel}&clientVersion={VERSION}")
}
fn game_path(id: &str, chess: bool) -> String {
    if chess {
        format!("/chess/{id}")
    } else {
        format!("/games/{id}?clientVersion={VERSION}")
    }
}
fn music_path(channel: &str) -> String {
    format!("/voice/{channel}/music")
}
fn activity_path(p: &Panel) -> Option<String> {
    let id = text(&p.target, "id");
    let channel = text(&p.target, "channelId");
    match p.kind.as_str() {
        "activity-games" if safe_key(channel) => Some(games_path(channel)),
        "activity-game" if safe_key(id) => Some(game_path(id, p.target["game"] == "chess")),
        "activity-music" if safe_key(channel) => Some(music_path(channel)),
        "activity-soundboard" if safe_key(channel) => {
            Some(format!("/features/soundboard/{channel}"))
        }
        _ => None,
    }
}
impl Desktop {
    fn activity_server(&self) -> &str {
        self.snapshot
            .channels
            .iter()
            .find(|r| r.id == self.rt.call.channel)
            .map(|r| r.server_id.as_str())
            .unwrap_or_default()
    }
    fn activity_ready(&self) -> bool {
        self.rt.socket
            && self.rt.call.connected
            && safe_key(&self.rt.call.channel)
            && !self.activity_server().is_empty()
    }
    fn activity_in_room(&self) -> bool {
        self.activity_ready() && self.panel.target["channelId"] == self.rt.call.channel
    }
    pub fn activity_buttons(&self, cx: &Context<Self>) -> Div {
        let d = row().gap_0().flex_none();
        if self.rt.call.channel.is_empty() {
            return d.child(
                control("activity", "gamepad-2", "Activities", false).on_click(
                    cx.listener(|v, _, w, cx| v.open_panel("activity", json!({}), w, cx)),
                ),
            );
        }
        let count = items(&self.activity.directory["games"]).len()
            + items(&self.activity.directory["chess"]).len();
        let music = self.rt.call.room["musicAvailable"] == true;
        d.child(
            control(
                "activity-games",
                "gamepad-2",
                self.tr("Games in this voice channel"),
                false,
            )
            .relative()
            .when(count > 0, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .size(px(8.))
                        .rounded_full()
                        .bg(rgb(MINT)),
                )
            })
            .on_click(cx.listener(|v, _, w, cx| v.open_panel("activity-games", json!({}), w, cx))),
        )
        .when(music, |d| {
            d.child(
                control("activity-music", "music", self.tr("Music"), false).on_click(
                    cx.listener(|v, _, w, cx| v.open_panel("activity-music", json!({}), w, cx)),
                ),
            )
        })
        .when(self.catalog["soundboard"] != false, |d| {
            d.child(
                control(
                    "activity-clips",
                    "audio-lines",
                    self.tr("Soundboard"),
                    false,
                )
                .on_click(
                    cx.listener(|v, _, w, cx| {
                        v.open_panel("activity-soundboard", json!({}), w, cx)
                    }),
                ),
            )
        })
    }
    pub fn setup_activity(
        &mut self,
        p: &mut Panel,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !p.kind.starts_with("activity") {
            return false;
        }
        if !p.target.is_object() {
            p.target = json!({})
        }
        if !p.target["channelId"].is_string() {
            p.target["channelId"] = json!(self.rt.call.channel)
        }
        if !p.target["serverId"].is_string() {
            p.target["serverId"] = json!(self.activity_server())
        }
        self.activity.lobbies.join = None;
        self.activity.last_fetch = None;
        self.activity.pending = None;
        self.activity.refresh = None;
        self.activity.scratch = Default::default();
        self.activity.upload = None;
        self.activity.changed = false;
        self.activity.retry_watch = None;
        self.activity.confirmed = false;
        self.activity.received = None;
        self.activity.last_cue.clear();
        p.width = 680.;
        p.icon = "gamepad-2";
        match p.kind.as_str() {
            "activity" => p.title = "Activities".into(),
            "activity-games" => {
                p.title = self.tr("Games").into();
                p.width = 786.;
                p.choices["group"] = json!("all");
            }
            "activity-setup" => self.setup_lobby(p),
            "activity-game" => self.setup_game(p, w, cx),
            "activity-music" => self.setup_music(p, w, cx),
            "activity-soundboard" => self.setup_soundboard(p, w, cx),
            _ => return false,
        }
        if let Some(path) = activity_path(p)
            && self.activity_ready()
            && p.target["channelId"] == self.rt.call.channel
        {
            p.busy = true;
            self.activity.last_fetch = Some(Instant::now());
            self.request(&format!("ui/{}/act-load", p.id), "GET", path, None)
        }
        true
    }
    fn call_strip(&self, cx: &Context<Self>) -> Div {
        let channel = self
            .snapshot
            .channels
            .iter()
            .find(|c| c.id == self.rt.call.channel)
            .map_or(self.tr("Voice channel"), |c| c.name.as_str());
        row()
            .px_2()
            .py_1()
            .rounded_lg()
            .bg(rgb(BASE))
            .min_w_0()
            .flex_none()
            .child(icon("radio", 16., MINT))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(channel.to_owned()),
            )
            .child(label(format!(
                "{} in voice",
                items(&self.rt.call.room["members"])
                    .iter()
                    .filter(|m| m["kind"] != "music")
                    .count()
            )))
            .child(self.mic("activity-mic", cx))
            .child(self.headphones("activity-deafen", cx))
            .when(self.panel.kind != "activity", |d| {
                d.child(
                    control("all-activities", "layout-grid", "All activities", false).on_click(
                        cx.listener(|v, _, w, cx| v.open_panel("activity", json!({}), w, cx)),
                    ),
                )
            })
    }
    pub fn activity_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        if self.rt.call.channel.is_empty() || p.target["channelId"] != self.rt.call.channel {
            let mut list = column().child(muted(if !self.rt.call.channel.is_empty() {
                "You changed voice channel. Reopen activities in your current call."
            } else {
                "Join a voice channel to play, listen or share sounds."
            }));
            for (ix, r) in self.rooms.iter().enumerate().filter(|(_, r)| r.voice) {
                let room = r.clone();
                list = list.child(
                    widgets::option(
                        ("activity-room", ix),
                        "radio",
                        format!(
                            "{}   ·   {}",
                            r.group,
                            r.title.trim_start_matches(['◖', ' '])
                        ),
                        false,
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.close_panel(w, cx);
                        v.enter_voice(&room, w, cx)
                    })),
                )
            }
            return d.child(list);
        }
        d = d.child(self.call_strip(cx));
        if !self.activity_ready() {
            return d.child(muted(
                "Reconnecting to voice. Controls return when the call is ready.",
            ));
        }
        if !p.error.is_empty() && self.activity.pending.is_some() {
            d = d.child(
                row()
                    .child(
                        button("act-retry", "Retry safely", true)
                            .on_click(cx.listener(|v, _, _, cx| v.retry_activity(cx))),
                    )
                    .child(button("act-resync", "Reload", false).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.activity.pending = None;
                            v.panel.error.clear();
                            v.reload_activity(cx)
                        },
                    ))),
            );
        } else if !p.error.is_empty() {
            d = d.child(
                button("act-reload", "Refresh", false)
                    .on_click(cx.listener(|v, _, _, cx| v.reload_activity(cx))),
            );
        }
        if p.data.is_null() && activity_path(p).is_some() {
            return d;
        }
        match p.kind.as_str() {
            "activity" => d
                .child(link(
                    "activity-games",
                    "gamepad-2",
                    self.tr("Games"),
                    json!({}),
                    cx,
                ))
                .when(self.rt.call.room["musicAvailable"] == true, |d| {
                    d.child(link(
                        "activity-music",
                        "list-music",
                        self.tr("Music"),
                        json!({}),
                        cx,
                    ))
                })
                .when(self.catalog["soundboard"] != false, |d| {
                    d.child(link(
                        "activity-soundboard",
                        "audio-lines",
                        self.tr("Soundboard"),
                        json!({}),
                        cx,
                    ))
                }),
            "activity-games" => self.catalog_view(d, cx),
            "activity-setup" => self.lobby_view(d, cx),
            "activity-game" => self.match_view(d, cx),
            "activity-music" => self.music_view(d, cx),
            "activity-soundboard" => self.soundboard_view(d, cx),
            _ => d,
        }
    }
    pub fn activity_submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.activity_in_room() || self.panel.busy {
            return;
        }
        match self.panel.kind.as_str() {
            "activity-setup" => self.create_game(cx),
            "activity-game" => self.submit_game_text(w, cx),
            "activity-music" => self.music_submit(w, cx),
            "activity-soundboard" => self.submit_clip(cx),
            _ => {}
        }
    }
    fn post_activity(&mut self, tag: &str, path: String, mut body: Value, cx: &mut Context<Self>) {
        if !self.activity_in_room() || self.panel.busy {
            return;
        }
        if !body["requestId"].is_string() {
            body["requestId"] = json!(uuid::Uuid::new_v4().to_string())
        }
        self.activity.pending = Some((tag.to_string(), path.clone(), body.clone()));
        self.panel_request(tag, "POST", path, Some(body), cx)
    }
    fn retry_activity(&mut self, cx: &mut Context<Self>) {
        if let Some((tag, path, body)) = self.activity.pending.clone() {
            self.post_activity(&tag, path, body, cx)
        }
    }
    fn reload_activity(&mut self, cx: &mut Context<Self>) {
        if !self.activity_in_room() || self.panel.busy {
            return;
        }
        // A manual retry reloads the board, never an earlier seat request.
        self.activity.lobbies.join = None;
        if let Some(path) = activity_path(&self.panel) {
            self.panel_request("act-load", "GET", path, None, cx)
        } else {
            self.panel.error.clear();
            cx.notify()
        }
    }
    fn background_activity(&mut self) {
        if self.panel.busy
            || !self.activity_in_room()
            || self
                .activity
                .refresh
                .as_ref()
                .is_some_and(|(_, t)| t.elapsed() < Duration::from_secs(12))
        {
            return;
        }
        let Some(path) = activity_path(&self.panel) else {
            return;
        };
        let tag = format!("activity/fetch/{}/{}", self.panel.id, uuid::Uuid::new_v4());
        self.activity.refresh = Some((tag.clone(), Instant::now()));
        self.activity.last_fetch = Some(Instant::now());
        self.activity.changed = false;
        self.request(&tag, "GET", path, None)
    }
    fn receive_activity(&mut self, value: Value, w: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        match self.panel.kind.as_str() {
            "activity-game" => {
                self.accept_game(value, w, cx);
                return;
            }
            "activity-games" => {
                self.activity.lobbies.request.clear();
                self.set_game_directory(value.clone())
            }
            "activity-music" => {
                let before = &self.panel.data["state"];
                let next = &value["state"];
                if number(next, "revision") < number(before, "revision") {
                    return;
                }
            }
            _ => {}
        }
        self.activity.last_fetch = Some(now);
        self.activity.received = Some(now);
        self.panel.data = value;
        cx.notify()
    }
    pub fn activity_result(
        &mut self,
        action: &str,
        value: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.panel.kind.starts_with("activity") {
            return;
        }
        if self.panel.target["channelId"] != self.rt.call.channel {
            return;
        }
        self.activity.pending = None;
        match action {
            "act-load" => {
                self.receive_activity(value, w, cx);
                self.complete_lobby_join(cx)
            }
            "act-create" => {
                let id = text(&value, "id");
                if !safe_key(id) {
                    self.panel.error = "Could not open this game. Check the lobby.".into();
                    return;
                }
                let game = self.panel.target["game"].clone();
                self.open_panel(
                    "activity-game",
                    json!({"id":id,"game":game,"created":true}),
                    w,
                    cx,
                );
                self.receive_activity(value, w, cx);
            }
            "act-game" => {
                self.activity.confirmed = false;
                self.receive_activity(value, w, cx);
                self.next_stroke(cx)
            }
            "act-back" => self.open_panel("activity-games", json!({}), w, cx),
            "act-member-load" | "act-member-write" | "act-music" | "act-music-upload" => {
                self.music_result(action, value, w, cx)
            }
            "act-soundboard" => self.reload_activity(cx),
            "act-server-upload" | "act-clip-remove" => {
                self.clear_activity_upload(w, cx);
                self.panel.choices["remove-clip"] = Value::Null;
                self.refresh_catalog();
                self.reload_activity(cx)
            }
            "act-clip-upload" => {
                self.panel.notice = "Sent for administrator approval.".into();
                self.clear_activity_upload(w, cx)
            }
            _ => {}
        }
        cx.notify()
    }
    pub fn activity_background(
        &mut self,
        tag: &str,
        r: wire::Reply,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if tag == "activity/detach" {
            return;
        }
        if let Some(ch) = tag.strip_prefix("activity/stop/") {
            if self.rt.call.channel == ch {
                self.activity.removing = None;
                if let Err(e) = r {
                    self.error = e;
                    cx.notify()
                }
            }
            return;
        }
        if let Some(key) = tag.strip_prefix("activity/audio/") {
            self.receive_audio(key, r, cx);
            return;
        }
        if tag.starts_with("activity/directory/") {
            if tag == self.activity.lobbies.request {
                self.activity.lobbies.request.clear();
                if let Ok(data) = r {
                    self.set_game_directory(data);
                    cx.notify()
                }
            }
            return;
        }
        if let Some(ch) = tag.strip_prefix("activity/clip/") {
            if self.rt.call.channel == ch && self.panel.kind == "activity-soundboard" {
                self.panel.choices["pending"] = json!(false);
                match r {
                    Ok(_) => self.panel.notice = "Playing in voice".into(),
                    Err(e) => {
                        self.panel.choices["until"] = json!(0);
                        self.panel.error = e;
                    }
                }
                cx.notify()
            }
            return;
        }
        if let Some(id) = tag.strip_prefix("activity/watch/") {
            if id == self.panel.id && self.activity_in_room() && self.panel.kind == "activity-game"
            {
                match r {
                    Ok(v) => self.receive_activity(v, w, cx),
                    Err(_) => {
                        self.activity.watch.clear();
                        self.activity.retry_watch = Some(Instant::now() + Duration::from_secs(10));
                        self.activity.changed = true
                    }
                }
            }
            return;
        }
        if self
            .activity
            .refresh
            .as_ref()
            .is_none_or(|(key, _)| key != tag)
        {
            return;
        }
        self.activity.refresh = None;
        if !self.activity_in_room() {
            return;
        }
        match r {
            Ok(v) => self.receive_activity(v, w, cx),
            Err(e) => {
                if self.panel.data.is_null() {
                    self.panel.error = e;
                    cx.notify()
                }
            }
        }
    }
    pub fn activity_push(
        &mut self,
        name: &str,
        data: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.activity_ready() {
            return;
        }
        if name == "soundboard:play" {
            self.receive_clip(data, w, cx);
            return;
        }
        if name == "soundboard:changed"
            && data["channelId"] == self.rt.call.channel
            && self.panel.kind == "activity-soundboard"
        {
            self.panel.data["enabled"] = data["enabled"].clone();
            cx.notify();
            return;
        }
        if name == "music:changed"
            && data["channelId"] == self.rt.call.channel
            && self.panel.kind == "activity-music"
        {
            self.activity.changed = true;
            return;
        }
        if !matches!(name, "game:changed" | "chess:changed" | "game:canvas") {
            return;
        }
        if data["channelId"] == self.rt.call.channel && data["directoryChanged"] == true {
            if self.panel.kind == "activity-games" {
                self.activity.changed = true
            } else {
                self.refresh_directory()
            }
        }
        if self.panel.kind != "activity-game"
            || self.panel.target["id"] != data["id"]
            || !self.activity_in_room()
        {
            return;
        }
        let current = &self.panel.data;
        if let Some(next) = data["revision"].as_i64()
            && next <= number(current, "revision")
        {
            return;
        }
        if let Some(next) = game_delta(current, data, name == "game:canvas") {
            self.accept_game(next, w, cx)
        } else {
            self.activity.changed = true;
            self.background_activity()
        }
    }
    fn refresh_directory(&mut self) {
        let id = &self.rt.call.channel;
        if self.activity_ready() {
            self.activity.lobbies.request =
                format!("activity/directory/{id}/{}", uuid::Uuid::new_v4());
            self.activity.lobbies.requested = Some(Instant::now());
            self.request(&self.activity.lobbies.request, "GET", games_path(id), None)
        }
    }
    pub fn activity_tick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.me.is_none() {
            return;
        }
        let channel = &self.rt.call.channel;
        let active = self.activity_ready();
        if self.activity.channel != *channel || self.activity.connected != active {
            if self.activity.channel != *channel {
                self.activity.directory = Value::Null;
                self.activity.music_muted = self.activity.preferences.muted_at_start;
                self.activity.sleep = None;
                self.activity.removing = None;
                self.activity.last_speech = None;
                self.activity.channel = channel.clone()
            }
            self.activity.lobbies = Default::default();
            self.activity.connected = active;
            self.activity.changed = active;
            self.activity.watch.clear();
            self.activity.retry_watch = None;
            if active {
                self.refresh_directory()
            }
        }
        self.lobby_tick(cx);
        self.sound_tick();
        self.music_tick(cx);
        let watching = if active
            && self.panel.kind == "activity-game"
            && self.panel.target["game"] != "chess"
            && self.activity_in_room()
        {
            text(&self.panel.target, "id").to_owned()
        } else {
            String::new()
        };
        if self.activity.watch != watching
            && (watching.is_empty()
                || self
                    .activity
                    .retry_watch
                    .is_none_or(|t| Instant::now() >= t))
        {
            self.activity.retry_watch = None;
            if !self.activity.watch.is_empty() && self.rt.socket {
                self.rpc(
                    "activity/detach",
                    "game:unwatch",
                    json!({"id":self.activity.watch}),
                )
            }
            if safe_key(&watching) {
                self.rpc(
                    &format!("activity/watch/{}", self.panel.id),
                    "game:watch",
                    json!({"id":watching,"clientVersion":VERSION,"deltas":true}),
                )
            }
            self.activity.watch = watching;
        }
        if !self.panel.kind.starts_with("activity") {
            if !self.activity.scratch.empty() {
                self.activity.scratch = Default::default()
            }
            return;
        }
        if active && activity_path(&self.panel).is_some() {
            if self.activity.changed
                || self
                    .activity
                    .last_fetch
                    .is_none_or(|t| t.elapsed() > Duration::from_secs(20))
            {
                self.background_activity()
            }
            if self.panel.kind == "activity-game" {
                self.next_stroke(cx);
                self.game_tick(w, cx)
            }
        }
        cx.notify()
    }
}
fn game_delta(v: &Value, notice: &Value, canvas: bool) -> Option<Value> {
    let rev = v["revision"].as_i64()?;
    if notice["id"] != v["id"] || notice["revision"].as_i64()? != rev + 1 {
        return None;
    }
    let mut next = v.clone();
    if canvas {
        let state = &mut next["state"];
        if state["token"] != notice["token"] || !state["picture"].is_object() {
            return None;
        }
        let picture = &mut state["picture"];
        if notice["type"] == "clear" {
            *picture = json!({"strokes":[],"points":0})
        } else if notice["type"] == "stroke" {
            let len = notice["stroke"]["points"].as_array()?.len();
            if !(1..=100).contains(&len) {
                return None;
            }
            picture["strokes"]
                .as_array_mut()?
                .push(notice["stroke"].clone());
            picture["points"] = json!(num(&picture["points"]) + len as i64);
        } else {
            return None;
        }
        next["serverNow"] = notice["serverNow"].clone();
    } else {
        let delta = &notice["delta"];
        if delta["from"].as_i64()? != rev {
            return None;
        }
        for (k, val) in delta["changed"].as_object()? {
            if matches!(k.as_str(), "id" | "kind" | "channelId" | "state") {
                return None;
            }
            next[k] = val.clone()
        }
        for k in items(&delta["removed"]) {
            next.as_object_mut()?.remove(k.as_str()?);
        }
        if let Some(patch) = delta["state"].as_object() {
            let state = next["state"].as_object_mut()?;
            for (k, val) in patch {
                state.insert(k.clone(), val.clone());
            }
        }
        for k in items(&delta["stateRemoved"]) {
            next["state"].as_object_mut()?.remove(k.as_str()?);
        }
    }
    next["revision"] = notice["revision"].clone();
    Some(next)
}
#[cfg(test)]
mod tests {
    use super::{game_delta, json};
    #[test]
    fn ignore_gaps_and_remove_private_fields() {
        let before = json!({"id":"one","revision":4,"state":{"word":"private","scores":[0]}});
        let mut d = json!({"id":"one","revision":5,"delta":{"from":4,"changed":{},"state":{"scores":[1]},"stateRemoved":["word"]}});
        let next = game_delta(&before, &d, false).unwrap();
        assert_eq!(next["state"]["scores"][0], 1);
        assert!(next["state"]["word"].is_null());
        d["revision"] = json!(6);
        assert!(game_delta(&before, &d, false).is_none());
    }
    #[test]
    fn canvas_strokes_need_same_turn() {
        let before = json!({"id":"one","revision":4,"state":{"token":"old","picture":{"points":0,"strokes":[]}}});
        let mut notice = json!({"id":"one","revision":5,"token":"old","type":"stroke","stroke":{"points":[[12,41]]},"serverNow":1234});
        assert_eq!(
            game_delta(&before, &notice, true).unwrap()["state"]["picture"]["points"],
            1
        );
        notice["token"] = json!("new");
        assert!(game_delta(&before, &notice, true).is_none());
    }
}
