#![windows_subsystem = "windows"]
mod api;
mod assist_win;
mod auth;
const TITLE: &str = if cfg!(feature = "loopback-test") {
    concat!("Dorham ", env!("CARGO_PKG_VERSION"), " Fixture")
} else if cfg!(feature = "installed") {
    "Dorham"
} else {
    concat!("Dorham ", env!("CARGO_PKG_VERSION"), " Preview")
};
mod account;
mod activities;
mod art;
mod broadcast;
mod call_ui;
mod capture;
mod chat;
mod community;
mod connection;
mod emoji;
mod feed;
mod files_ui;
mod inbox;
#[cfg(test)]
mod live_test;
mod media;
mod messages;
mod model;
mod navigation;
mod panels;
mod people;
mod placement;
mod relay;
#[path = "../../desktop-tauri/src/route.rs"]
mod route;
mod settings;
mod sound;
mod spaces;
mod speech;
mod stream_ui;
mod transfer;
mod vault;
mod video;
mod visual;
mod voice;
mod widgets;
mod windows_ui;
mod wire;
mod worker;

use gpui::{div, prelude::*, px, rgb, *};
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
};
use model::*;
use std::collections::HashMap;
use worker::{Command, Event};

struct Desktop {
    windows: windows_ui::Integration,
    activity: activities::Activities,
    preferences: settings::Preferences,
    speech: speech::Speech,
    catalog: serde_json::Value,
    access: auth::Access,
    local: account::Local,
    rt: account::Realtime,
    screens: stream_ui::Screens,
    files: files_ui::Files,
    art: art::Art,
    origin: String,
    snapshot: Snapshot,
    legacy: bool,
    show_members: bool,
    server: String,
    members: Vec<model::Member>,
    logo: std::sync::Arc<Image>,
    #[cfg(feature = "loopback-test")]
    exercised: bool,
    event_sender: async_channel::Sender<Event>,
    rpc_errors: async_channel::Sender<Event>,
    rpc_overflow: std::sync::atomic::AtomicBool,
    tx: std::sync::mpsc::Sender<Command>,
    composer: Entity<TextareaState>,
    route: &'static str,
    error: String,
    busy: bool,
    me: Option<User>,
    rooms: Vec<Room>,
    current: String,
    feed: feed::Feed,
    drafts: HashMap<String, String>,
    chat: chat::Chat,
    panel: panels::Panel,
    friends: Option<people::Friends>,
    navigate_after: Option<serde_json::Value>,
    viewport: Size<Pixels>,
}

fn button(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .py_2()
        .rounded_md()
        .flex()
        .justify_center()
        .items_center()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .text_color(rgb(0xf6f7ff))
        .bg(rgb(if primary { 0x6355df } else { 0x303443 }))
        .hover(move |d| d.bg(rgb(if primary { 0x7667ef } else { 0x414759 })))
        .child(label)
}
fn muted(s: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(rgb(0xa6aec3)).child(s.into())
}
fn compose_text(
    input: &Entity<TextareaState>,
    text: String,
    w: &mut Window,
    cx: &mut Context<Desktop>,
) {
    input.update(cx, |v, cx| v.set_value(text, w, cx));
}
fn field(input: &Entity<InputState>, text: String, w: &mut Window, cx: &mut Context<Desktop>) {
    input.update(cx, |v, cx| v.set_value(text, w, cx));
}
impl Desktop {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let access = auth::Access::new(w, cx);
        let composer = cx.new(|cx| {
            TextareaState::new(w, cx)
                .placeholder("Write a message")
                .submit_on_enter(true)
                .auto_grow(1, 6)
        });
        cx.subscribe_in(&access.password, w, |this, _, e, w, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.login(w, cx)
            }
        })
        .detach();
        cx.subscribe_in(&composer, w, |this, _, e, w, cx| {
            if matches!(e, InputEvent::PressEnter { shift: false, .. }) {
                if !this.panel.active() {
                    this.send(w, cx)
                }
            } else if matches!(e, InputEvent::Change) {
                this.composing(w, cx);
            }
        })
        .detach();
        Self::timer(w, cx);
        Self::screen_timer(w, cx);
        let (tx, event_sender, events) = worker::start();
        let (rpc_errors, rpc_error_rx) = async_channel::bounded::<Event>(256);
        cx.spawn_in(w, async move |this, cx| {
            while let Ok(event) = rpc_error_rx.recv().await {
                if this
                    .update_in(cx, |this, w, cx| this.receive(event, w, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn_in(w, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update_in(cx, |this, w, cx| this.receive(event, w, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let _ = tx.send(Command::Connect);
        Self {
            windows: windows_ui::Integration::start(w, cx),
            activity: Default::default(),
            preferences: Default::default(),
            speech: Default::default(),
            catalog: Default::default(),
            access,
            local: Default::default(),
            rt: Default::default(),
            screens: Default::default(),
            files: Default::default(),
            art: Default::default(),
            origin: String::new(),
            snapshot: Default::default(),
            legacy: placement::legacy(),
            show_members: true,
            server: String::new(),
            members: vec![],
            logo: std::sync::Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../web/public/icon-192.png").to_vec(),
            )),
            #[cfg(feature = "loopback-test")]
            exercised: false,
            tx,
            event_sender,
            rpc_errors,
            rpc_overflow: std::sync::atomic::AtomicBool::new(false),
            composer,
            route: "Connecting…",
            busy: true,
            error: String::new(),
            me: None,
            rooms: vec![],
            current: String::new(),
            feed: feed::Feed::new(),
            drafts: HashMap::new(),
            chat: Default::default(),
            panel: Default::default(),
            friends: None,
            navigate_after: None,
            viewport: Default::default(),
        }
    }
    pub(crate) fn has_current_room(&self) -> bool {
        self.rooms.iter().any(|r| r.id == self.current)
    }
    pub fn portrait(&self, user: &User, size: f32, online: bool) -> Div {
        self.art.portrait(user, size, online, self.legacy)
    }
    fn render_feed_item(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let room = self.rooms.iter().find(|r| r.id == self.current);
        let header = self
            .feed
            .header_count(room.is_some(), !self.error.is_empty());
        if header == 1 && ix == 0 {
            if self.feed.more {
                return button("older", self.tr("Earlier messages"), false)
                    .on_click(cx.listener(|this, _, _, _| {
                        if let Some(first) = this.feed.rows.first() {
                            let _ = this.tx.send(Command::Older(first.sequence));
                        }
                    }))
                    .into_any_element();
            }
            if !self.feed.loading
                && self.error.is_empty()
                && let Some(r) = room
            {
                return self.intro(r).into_any_element();
            }
            return muted(self.tr(if self.feed.loading {
                "Loading messages…"
            } else {
                "Create a server, join with an invite, or start a conversation."
            }))
            .when(self.palette().light, |d| d.text_color(rgb(0x444955)))
            .into_any_element();
        }
        let row_idx = ix.saturating_sub(header);
        let Some(row) = self.feed.rows.get(row_idx) else {
            return div().into_any_element();
        };
        let previous = row_idx.checked_sub(1).and_then(|n| self.feed.rows.get(n));
        let grouped = previous.is_some_and(|p| messages::group_messages(p, row));
        self.message_row(row, grouped, cx).into_any_element()
    }
    fn open(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.friends.take().is_some() && !self.panel.active() {
            self.panel = Default::default();
        }
        self.files.cancel_review();
        if !self.current.is_empty() {
            self.drafts.insert(
                self.current.clone(),
                self.composer.read(cx).value().to_string(),
            );
        }
        compose_text(
            &self.composer,
            self.drafts.remove(&id).unwrap_or_default(),
            w,
            cx,
        );
        if self.current != id {
            self.chat.browse.pin_ids.clear();
            self.chat.browse.highlighted = None;
            self.chat.browse.pending.clear();
        }
        self.current = id.clone();
        if !id.is_empty() {
            self.chat.browse.recent.retain(|i| i != &id);
            self.chat.browse.recent.insert(0, id.clone());
            self.chat.browse.recent.truncate(32);
        }
        let title = self
            .rooms
            .iter()
            .find(|r| r.id == id)
            .map(|r| {
                format!(
                    "{} {}",
                    self.tr("Message"),
                    r.title.trim_start_matches("◖  ").replace("#  ", "#")
                )
            })
            .unwrap_or_else(|| self.tr("Write a message").into());
        self.composer
            .update(cx, |v, cx| v.set_placeholder(title, w, cx));
        if self.screens.expanded {
            self.expand_screen(w, false)
        }
        self.rt.stage = false;
        self.rt.typing.clear();
        let server = self
            .rooms
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.server.clone())
            .unwrap_or_default();
        if self.server != server {
            self.members.clear();
            self.server = server;
            if !self.server.is_empty() {
                let _ = self.tx.send(Command::Members(self.server.clone()));
            }
        }
        self.error.clear();
        let has_room = self.has_current_room();
        self.feed.clear(!id.is_empty(), has_room, false);
        self.restore_rows(&id);
        self.fetch_thumbs();
        self.save_local(cx);
        let _ = self.tx.send(Command::Open(id));
        self.refresh_pins();
        cx.notify()
    }
    fn receive(&mut self, e: Event, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .rpc_overflow
            .swap(false, std::sync::atomic::Ordering::AcqRel)
            && self.error.is_empty()
        {
            self.error = "Connection busy. Try again.".into();
        }
        match e {
            Event::Speech(generation, id, epoch, clip) => {
                self.play_speech(generation, id, epoch, clip)
            }
            Event::Pasted(user, room, r) if user == self.snapshot.me.id => {
                self.pasted(&room, r, cx)
            }
            Event::Transfer(job) => {
                self.file_event(job, cx);
                #[cfg(feature = "loopback-test")]
                self.fixture_file(w, cx);
            }
            Event::Picture(user, id, large, img) if user == self.snapshot.me.id => {
                if large {
                    if let Some((wanted, _, showing)) = &mut self.files.viewer
                        && wanted == &id
                    {
                        if img.is_some() {
                            *showing = img
                        } else if showing.is_none() {
                            self.error =
                                "Image preview unavailable. Save the file to view it.".into();
                            self.files.viewer = None
                        }
                    }
                } else if let Some(entry) = self.files.images.get_mut(&id) {
                    *entry = img;
                    self.feed.remeasure();
                }
            }
            Event::Members(id, members) if self.server == id => self.members = members,
            Event::Artwork(origin, path, image) if self.origin == origin => {
                if !self.art.accept(&path, image) {
                    return;
                }
            }
            Event::Profile(vault, origin, username, restoring) => {
                if restoring && self.origin.is_empty() {
                    self.art = art::Art::start(None, &origin, vault.clone(), &self.event_sender);
                }
                self.local.vault = Some(vault);
                self.origin = origin;
                self.local.restoring = restoring;
                if !username.is_empty() {
                    field(&self.access.user, username, w, cx);
                }
            }
            Event::Codes(codes) => {
                if !codes.is_empty() {
                    self.access.recovery = auth::Reminder::Dismissed;
                }
                self.access.codes = codes;
            }
            Event::Trying(relay) => {
                self.access.phase_started = std::time::Instant::now();
                self.access.relay = relay;
                if !self.access.offline {
                    self.access
                        .started
                        .get_or_insert_with(std::time::Instant::now);
                }
            }
            Event::PasswordRequired => {
                self.receive(Event::LoggedOut, w, cx);
                self.access.page = auth::Page::Password;
                self.local.restoring = true;
            }
            Event::Connected(name, origin, art, restoring) => {
                if let Some(requested) = self.access.route_requested.take() {
                    self.access.fallback =
                        (requested != (name == crate::connection::BACKUP)).then_some(requested);
                } else {
                    self.access.fallback = None;
                }
                self.access.started = None;
                self.access.offline = false;
                self.origin = origin;
                self.art = art;
                self.busy = false;
                self.route = name;
                self.local.restoring = restoring;
                self.error.clear();
                #[cfg(feature = "loopback-test")]
                if name == "Local test" && !restoring && self.me.is_none() {
                    field(&self.access.user, "preview_test".into(), w, cx);
                    field(
                        &self.access.password,
                        std::env::var("DORHAM_FIXTURE_PASSWORD").unwrap_or_default(),
                        w,
                        cx,
                    );
                    self.login(w, cx);
                }
            }
            Event::Offline => {
                self.busy = false;
                self.chat.synced = false;
                self.route = "Offline";
                self.access.started = None;
                self.access.offline = true;
                #[cfg(feature = "loopback-test")]
                if std::env::var_os("DORHAM_FIXTURE_OFFLINE").is_some()
                    && self
                        .me
                        .as_ref()
                        .is_some_and(|u| u.username == "preview_test")
                    && self.feed.rows.iter().any(|r| r.content == "سلام از دورهم")
                    && self.composer.read(cx).value().as_ref() == "saved offline draft"
                {
                    if let Some(p) = std::env::var_os("DORHAM_FIXTURE_PROFILE") {
                        self.test_restart(p, w, cx);
                    }
                }
                self.error = if self.me.is_some() {
                    String::new()
                } else {
                    "Unable to reach Dorham. Retrying automatically…".into()
                }
            }
            Event::ProfileLocked(e) => {
                self.busy = true;
                self.local.restoring = true;
                self.access.started = None;
                self.error = format!("{e} Retrying access to your saved sign-in…")
            }
            Event::Error(e) => {
                self.access.started = None;
                self.busy = false;
                self.error = e
            }
            Event::ReadError(id, e, denied) if id == self.current => {
                self.feed.loading = false;
                self.error = e;
                let has_room = self.has_current_room();
                if denied {
                    self.feed.clear(false, has_room, !self.error.is_empty());
                } else {
                    self.feed.ensure_synced(has_room, !self.error.is_empty());
                }
            }
            Event::SignedIn(s, online, landing) => {
                if self.me.as_ref().is_none_or(|u| u.id != s.me.id) {
                    self.clear_access_inputs(w, cx);
                }
                let reconnecting = !self.chat.synced || self.me.is_none();
                self.accept_snapshot(s, landing, w, cx);
                self.chat.browse.directory_pending.clear();
                self.chat.synced = online;
                if reconnecting && online {
                    self.refresh_pins();
                }
                self.fetch_directory();
                if self.access.recovery.request(
                    online
                        && !self.snapshot.me.guest
                        && !self.snapshot.me.must_change_password
                        && self.access.codes.is_empty(),
                ) {
                    self.request("recovery-status", "GET", "/auth/recovery", None);
                }
                if online {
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
                if online {
                    self.drive_outbox(cx);
                    self.resume_files(cx);
                }
            }
            Event::LoggedOut => {
                self.access.recovery = auth::Reminder::Unchecked;
                self.access.codes.clear();
                self.access.page = auth::Page::Login;
                self.access.message.clear();
                if let Some(h) = self.rt.live.take() {
                    h.stop()
                };
                self.rt = Default::default();
                self.close_picker(w, cx);
                self.screen_sync(w, cx);
                self.screens = Default::default();
                self.local.reset();
                self.art.shutdown();
                self.files = Default::default();
                self.server.clear();
                self.members.clear();
                self.busy = false;
                self.me = None;
                self.activity = Default::default();
                self.preferences = Default::default();
                self.speech = Default::default();
                self.catalog = Default::default();
                self.snapshot = Default::default();
                self.rooms.clear();
                self.error.clear();
                self.current.clear();
                self.friends = None;
                self.feed.clear(false, false, false);
                self.drafts.clear();
                self.chat = Default::default();
                self.panel = Default::default();
                self.navigate_after = None;
                compose_text(&self.composer, String::new(), w, cx);
                self.clear_access_inputs(w, cx);
            }
            Event::Rows(id, h, older, replace) if self.current == id => {
                if !older {
                    let seq = self.snapshot.unread[&id]["sequence"]
                        .as_u64()
                        .unwrap_or_default()
                        .max(
                            h.messages
                                .iter()
                                .map(|m| m.sequence)
                                .max()
                                .unwrap_or_default(),
                        );
                    self.snapshot.unread[&id]["sequence"] = serde_json::json!(seq);
                }
                let has_room = self.has_current_room();
                let prev_rows = self.feed.rows.len();
                let prev_header = self.feed.header_count(has_room, !self.error.is_empty());
                if replace {
                    self.feed.rows.clear();
                }
                let tail = self.feed.rows.is_empty() || self.feed.at_bottom();
                if self.feed.rows.is_empty() || older {
                    self.feed.more = h.has_more;
                }
                self.feed.loading = false;
                self.error.clear();
                merge_updates(
                    &mut self.feed.rows,
                    &id,
                    h.messages,
                    self.feed.more && !older,
                );
                if replace {
                    self.feed.reset(has_room, false);
                } else {
                    self.feed
                        .sync_after_merge(prev_rows, prev_header, older, has_room, false);
                }
                self.fetch_invites();
                self.fetch_thumbs();
                #[cfg(feature = "loopback-test")]
                if replace
                    && !self.exercised
                    && self.feed.rows.is_empty()
                    && self.chat.queue.is_empty()
                    && self.route == "Local test"
                    && self.rooms.len() > 1
                {
                    self.exercised = true;
                    let other = self.rooms[1].id.clone();
                    compose_text(&self.composer, "سلام از دورهم".into(), w, cx);
                    self.open(other, w, cx);
                    assert!(self.composer.read(cx).value().is_empty());
                    self.open(id, w, cx);
                    assert_eq!(self.composer.read(cx).value().as_ref(), "سلام از دورهم");
                    self.send(w, cx);
                }
                if tail && !older {
                    self.feed.scroll_to_bottom()
                }
            }
            Event::Sent(p, response, status) => self.receipt(p, response, status, w, cx),
            Event::Result(tag, r) => self.result(&tag, r, w, cx),
            Event::Live(id, h) => {
                self.rt.socket = false;
                self.rt.since = None;
                self.rt.id = id;
                self.rt.live = Some(h);
                self.action(voice::Action::MicMode(self.windows_voice_mode()));
                self.connect_files(cx);
                self.configure_audio();
            }
            Event::Realtime(id, s) if id == self.rt.id && self.me.is_some() => {
                self.realtime(s, w, cx)
            }
            _ => return,
        }
        #[cfg(feature = "loopback-test")]
        if self.exercised
            && self.rt.socket
            && self.chat.queue.is_empty()
            && std::env::var_os("DORHAM_FIXTURE_CALL").is_some()
        {
            if self.rt.last_voice.is_none()
                && let Some(r) = self.rooms.iter().find(|r| r.voice).cloned()
            {
                self.enter_voice(&r, w, cx);
            }
            if self.rt.call.connected
                && self.rt.stage
                && let Some(p) = std::env::var_os("DORHAM_FIXTURE_PROFILE")
            {
                let root = std::path::PathBuf::from(p);
                if !root.join("voice-ok").exists() {
                    let _ = std::fs::write(root.join("voice-ok"), b"connected");
                }
            }
        }
        cx.notify()
    }
}
impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.video_valid() {
            self.files.video = None;
        }
        if self.panel.kind != "settings-audio"
            && !matches!(self.rt.prompt, Some(account::Prompt::Audio))
        {
            self.rt.audio_check = Default::default();
            self.rt.audio_list = None;
        }
        let root = div()
            .size_full()
            .flex()
            .bg(rgb(self.palette().main))
            .text_size(px(if self.preferences.large_text {
                16.
            } else if self.legacy {
                13.
            } else {
                14.
            }))
            .text_color(rgb(self.palette().text))
            .font_family("Segoe UI")
            .capture_key_down(cx.listener(|v, ev: &KeyDownEvent, w, cx| v.shortcuts(ev, w, cx)));
        let error = div()
            .text_sm()
            .text_color(rgb(if self.palette().light && self.me.is_some() {
                0xa92730
            } else {
                0xffa49b
            }))
            .child(self.error.clone());
        let width = window.viewport_size().width;
        if self.viewport != window.viewport_size() {
            let at_bottom = self.feed.at_bottom();
            self.feed.remeasure();
            if at_bottom {
                self.feed.scroll_to_bottom()
            }
            self.viewport = window.viewport_size();
        }
        let Some(me) = &self.me else {
            return root
                .relative()
                .child(self.welcome(window, cx))
                .child(self.access_overlay(cx))
                .when(self.rt.prompt.is_some(), |d| d.child(self.call_prompt(cx)));
        };
        if self.rt.stage && self.screens.expanded {
            let room = self.rooms.iter().find(|r| r.id == self.current);
            return root
                .relative()
                .child(self.stage(room, width, window.viewport_size().height, cx))
                .child(self.assist_prompt(cx))
                .when(self.panel.active(), |d| d.child(self.render_panel(cx)))
                .when(self.picker_open(), |d| d.child(self.picker(cx)))
                .when(self.rt.prompt.is_some(), |d| d.child(self.call_prompt(cx)));
        }
        let room = self.rooms.iter().find(|r| r.id == self.current);
        let side = self.channels(me, room, cx, width < px(860.));
        let home = self.friends.is_some() && !self.rt.stage;
        self.feed
            .ensure_synced(room.is_some(), !self.error.is_empty());
        let view = cx.entity().clone();
        let feed = list(self.feed.list.clone(), move |ix, _w, cx| {
            view.update(cx, |this, cx| this.render_feed_item(ix, cx))
        })
        .flex_1()
        .min_h_0()
        .px_5()
        .py_3();
        let mut main = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(self.top(room, cx, width))
            .when_some(self.update_bar(cx), |d, bar| d.child(bar))
            .when(
                self.access.recovery == auth::Reminder::Visible
                    && self.chat.synced
                    && !self.snapshot.me.guest
                    && !self.rt.call.active()
                    && !self.rt.call.connecting
                    && self.access.codes.is_empty()
                    && !self.rt.stage,
                |d| d.child(self.recovery_bar(cx)),
            )
            .when(self.route == "Offline", |d| d.child(self.offline_bar(cx)))
            .when_some(self.local.profile_issue.clone(), |d, message| {
                d.child(
                    muted(message)
                        .px_3()
                        .py_2()
                        .bg(rgb(0x43332a))
                        .text_color(rgb(0xffcd95)),
                )
            })
            .when(self.rt.stage, |d| {
                d.child(self.stage(room, width, window.viewport_size().height, cx))
            })
            .when_some(self.friends.as_ref().filter(|_| home), |d, friends| {
                d.child(self.friends_page(friends, width, cx))
            })
            .when(!home && (!self.rt.stage || self.rt.chat), |d| d.child(feed))
            .when(!self.error.is_empty(), |d| {
                d.child(div().px_4().child(error))
            });
        if !home && (!self.rt.stage || self.rt.chat) {
            main = main.child(self.outbox(cx))
        }
        if self.rt.stage && !self.rt.chat {
        } else if room.is_some_and(|r| r.writable) {
            main = main.child(self.compose(cx));
        } else if room.is_some() {
            main = main.child(
                div().p_4().child(
                    muted(self.tr("Read only"))
                        .when(self.palette().light, |d| d.text_color(rgb(0x444955))),
                ),
            )
        }
        root.relative()
            .when(
                !home
                    && !self.picker_open()
                    && self.chat.browse.page.is_none()
                    && !self.panel.active()
                    && !self.files.open
                    && !self.files.review_active()
                    && !self
                        .files
                        .video
                        .as_ref()
                        .is_some_and(|video| video.expanded)
                    && self.rt.prompt.is_none()
                    && self.files.viewer.is_none(),
                |d| {
                    d.drag_over::<ExternalPaths>(|d, _, _, _| {
                        d.border_2().border_color(rgb(0x929aff)).bg(rgb(0x323751))
                    })
                    .on_drop(cx.listener(
                        |v, paths: &ExternalPaths, _, cx| v.stage_files(paths.paths(), cx),
                    ))
                },
            )
            .child(self.rail(cx))
            .child(side)
            .child(main)
            .when(home && width >= px(1080.), |d| {
                d.child(self.active_sidebar(cx))
            })
            .when(
                width >= px(1080.)
                    && self.show_members
                    && !self.server.is_empty()
                    && !self.screens.expanded,
                |d| d.child(self.roster(cx)),
            )
            .child(self.access_overlay(cx))
            .when(self.chat.browse.page.is_some(), |d| {
                d.child(self.render_chat_view(cx))
            })
            .when(self.panel.active(), |d| d.child(self.render_panel(cx)))
            .when(self.rt.prompt.is_some(), |d| d.child(self.call_prompt(cx)))
            .when(self.speech_prompt_visible(), |d| {
                d.child(self.speech_prompt_modal(cx))
            })
            .when(self.picker_open(), |d| d.child(self.picker(cx)))
            .when(self.files.open, |d| d.child(self.transfers_panel(cx)))
            .when(self.files.viewer.is_some(), |d| {
                d.child(self.picture_view(cx))
            })
            .when_some(
                self.files.video.as_ref().filter(|v| v.expanded),
                |d, video| {
                    d.child(
                        div()
                            .id("expanded-video")
                            .absolute()
                            .inset_0()
                            .occlude()
                            .bg(rgb(0x07080b))
                            .child(video.view.clone()),
                    )
                },
            )
            .when(self.files.review_active(), |d| {
                d.child(self.picture_review(cx))
            })
            .when(!self.access.codes.is_empty(), |d| {
                d.child(self.codes_view(cx))
            })
            .child(self.assist_prompt(cx))
    }
}
fn time_label(ms: i64) -> String {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let ticks = (ms as i128 + 11644473600000) * 10000;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
        {
            return String::new();
        }
    }
    format!(
        "{:02}/{:02}   {:02}:{:02}",
        local.wMonth, local.wDay, local.wHour, local.wMinute
    )
}
fn main() {
    use windows_sys::{
        Win32::{
            Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError},
            System::Threading::CreateMutexW,
        },
        core::w,
    };
    let mutex = unsafe {
        CreateMutexW(
            std::ptr::null(),
            0,
            if cfg!(feature = "loopback-test") {
                w!("Local\\DorhamGPUI25Fixture")
            } else if cfg!(feature = "installed") {
                w!("Local\\DorhamNative")
            } else {
                w!("Local\\DorhamGPUI25Preview")
            },
        )
    };
    if mutex.is_null() {
        return;
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            let title: Vec<u16> = TITLE.encode_utf16().chain([0]).collect();
            let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
            if !hwnd.is_null() {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                } else if IsWindowVisible(hwnd) == 0 {
                    ShowWindow(hwnd, SW_SHOW);
                }
                SetForegroundWindow(hwnd);
            }
            CloseHandle(mutex);
        }
        return;
    }
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(|cx| {
            gpui_component::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let bounds = placement::restore(cx);
            let opened = cx.open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some(TITLE.into()),
                        ..Default::default()
                    }),
                    window_bounds: Some(bounds),
                    window_min_size: Some(size(px(650.), px(440.))),
                    ..Default::default()
                },
                |w, cx| {
                    w.set_window_title(TITLE);
                    let view = cx.new(|cx| Desktop::new(w, cx));
                    let closing = view.downgrade();
                    w.on_window_should_close(cx, move |w, cx| {
                        let allow = closing
                            .update(cx, |v, cx| {
                                v.save_local(cx);
                                v.windows_close(w, cx)
                            })
                            .unwrap_or(true);
                        placement::save(w.window_bounds());
                        allow
                    });
                    cx.new(|cx| Root::new(view, w, cx))
                },
            );
            cx.spawn(async move |cx| {
                if let Err(e) = opened.await {
                    eprintln!("Windows renderer initialization failed: {e:#}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            cx.activate(true);
        });
    unsafe {
        CloseHandle(mutex);
    }
}
