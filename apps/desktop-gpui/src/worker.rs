use crate::{
    api::{Api, ORIGIN},
    model::*,
    vault::{Session, Vault},
    voice,
};
use serde_json::Value;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

pub enum Command {
    Connect,
    Authenticate(&'static str, Value),
    Server(String),
    Route(bool),
    Logout,
    Reload,
    Open(String),
    Older(u64),
    Send(Pending),
    Members(String),
    Renew,
    Poll,
    Request(String, String, String, Option<Value>),
}
#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestLanding {
    pub server_id: String,
    pub channel_id: Option<String>,
}

fn guest_landing(mode: &str, data: &mut Value) -> Option<GuestLanding> {
    (mode == "guest").then(|| {
        let destination = data.get_mut("landing").map(Value::take).unwrap_or_default();
        serde_json::from_value(destination).unwrap_or_default()
    })
}

#[cfg(test)]
#[test]
fn only_guest_authentication_consumes_the_invitation() {
    let mut response = serde_json::json!({
        "landing": {"serverId":"alpha", "channelId":"voice-room"}
    });
    assert!(guest_landing("login", &mut response).is_none());
    let invite = guest_landing("guest", &mut response).unwrap();
    assert_eq!(invite.server_id, "alpha");
    assert_eq!(invite.channel_id.as_deref(), Some("voice-room"));
    assert!(response["landing"].is_null());
    let mut server = serde_json::json!({"landing":{"serverId":"beta","channelId":null}});
    let invite = guest_landing("guest", &mut server).unwrap();
    assert_eq!(invite.server_id, "beta");
    assert!(invite.channel_id.is_none());
}

pub enum Event {
    Speech(u64, String, String, Option<crate::speech::Clip>),
    Transfer(crate::transfer::Job),
    Pasted(String, String, Result<crate::transfer::Job, String>),
    Picture(String, String, bool, Option<std::sync::Arc<gpui::Image>>),
    Connected(&'static str, String, crate::art::Art, bool),
    Artwork(String, String, Option<std::sync::Arc<gpui::Image>>),
    Trying(bool),
    Offline,
    PasswordRequired,
    Codes(Vec<String>),
    Profile(Vault, String, String, bool),
    SignedIn(Snapshot, bool, Option<GuestLanding>),
    LoggedOut,
    Error(String),
    ProfileLocked(String),
    Rows(String, History, bool, bool),
    Sent(Pending, Result<Message, String>, u16),
    ReadError(String, String, bool),
    Members(String, Vec<Member>),
    Live(u64, voice::Live),
    Realtime(u64, voice::Signal),
    Result(String, Result<Value, String>),
}
type Pipe = async_channel::Sender<Event>;
#[derive(Clone, Debug, PartialEq, Eq)]
enum Read {
    Presence,
    Members(String),
    History(String, Option<u64>),
}
impl Read {
    fn same_lane(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
    fn run(&self, api: &mut Api, after: Option<u64>) -> Event {
        match self {
            Read::Presence => Event::Result("presence".into(), api.request("/presence", None)),
            Read::Members(id) => match api
                .request(&format!("/servers/{id}/members"), None)
                .and_then(|v| serde_json::from_value(v).map_err(|_| "Invalid member list".into()))
            {
                Ok(rows) => Event::Members(id.clone(), rows),
                Err(e) => Event::Error(e),
            },
            Read::History(id, before) => {
                let result = match (after, before) {
                    (Some(seq), None) => api.changes(id, seq).and_then(|v| match v {
                        Some(h) => Ok((h, false)),
                        None => api.history(id, None).map(|h| (h, true)),
                    }),
                    _ => api.history(id, *before).map(|h| (h, before.is_none())),
                };
                match result {
                    Ok((h, replace)) => Event::Rows(id.clone(), h, before.is_some(), replace),
                    Err(e) => Event::ReadError(
                        id.clone(),
                        e,
                        matches!(api.status.get(), 403 | 404)
                            && matches!(
                                api.last_code.borrow().as_str(),
                                "FORBIDDEN" | "NOT_FOUND" | "CONVERSATION_NOT_FOUND" | "NOT_MEMBER"
                            ),
                    ),
                }
            }
        }
    }
}
struct Reading {
    query: Read,
    epoch: u64,
    retry: bool,
    job: std::thread::JoinHandle<(Api, Event)>,
}
#[derive(Default)]
struct Reads {
    epoch: u64,
    running: Vec<Reading>,
    pending: std::collections::VecDeque<Read>,
}
impl Reads {
    fn invalidate(&mut self) {
        self.epoch += 1;
        self.pending.clear();
    }
    fn defer(&mut self, query: Read) {
        self.pending.retain(|old| match (old, &query) {
            (Read::History(old_id, older), Read::History(id, before)) => {
                old_id == id && older.is_some() != before.is_some()
            }
            _ => !old.same_lane(&query),
        });
        self.pending.push_back(query);
    }
}
#[test]
fn reads_coalesce_per_lane_without_losing_older_page_or_crossing_sessions() {
    let mut reads = Reads::default();
    for _ in 0..100 {
        reads.defer(Read::Presence);
        reads.defer(Read::Members("one".into()));
        reads.defer(Read::History("room".into(), None));
    }
    reads.defer(Read::History("room".into(), Some(10)));
    assert_eq!(reads.pending.len(), 4);
    reads.defer(Read::History("next".into(), None));
    assert_eq!(reads.pending.len(), 3);
    reads.invalidate();
    assert_eq!(reads.epoch, 1);
    assert!(reads.pending.is_empty());
}
struct Worker {
    pipe: Pipe,
    vault: Vault,
    api: Option<Api>,
    session: Session,
    active: String,
    history: Option<History>,
    backoff: u64,
    next: Instant,
    live: Option<voice::Live>,
    generation: u64,
    relay: bool,
    ready: bool,
    refresh_after: Instant,
    allowed: std::collections::HashSet<String>,
    landing: Option<GuestLanding>,
    reads: Reads,
    http_failures: u8,
}
fn origin(saved: &Session) -> String {
    if cfg!(feature = "loopback-test") {
        "http://127.0.0.1:38473".into()
    } else if saved.origin.is_empty() {
        ORIGIN.into()
    } else {
        saved.origin.clone()
    }
}
impl Worker {
    fn emit(&self, v: Event) {
        let _ = self.pipe.send_blocking(v);
    }
    fn snapshot(&mut self, s: Snapshot) {
        self.allowed = s.rooms().into_iter().map(|r| r.id).collect();
        if !self.allowed.contains(&self.active) {
            self.active.clear();
            self.history = None
        }
        // A failed bootstrap may retry. Consume the invitation only with
        // the first authenticated, account-checked snapshot, never a cache.
        let online = self.api.is_some() && self.ready;
        let landing = if online {
            self.landing.take().filter(|_| s.me.guest)
        } else {
            None
        };
        self.emit(Event::SignedIn(s, online, landing));
    }
    fn cached(&mut self) {
        let s = &self.session;
        self.emit(Event::Profile(
            self.vault.clone(),
            origin(s),
            s.username.clone(),
            !s.refresh.is_empty() && !s.revoked,
        ));
        if let Some(snapshot) = self.vault.snapshot(s) {
            self.snapshot(snapshot);
        }
    }
    fn later(&mut self, seconds: u64) {
        self.next = Instant::now() + Duration::from_secs(seconds)
    }
    fn offline(&mut self) {
        self.reads.invalidate();
        if let Some(client) = self.api.take() {
            self.session = client.session;
        }
        self.ready = false;
        self.emit(Event::Offline);
        self.later(self.backoff);
        self.backoff = (self.backoff * 2).min(30);
    }
    fn finish_live(&mut self) {
        self.reads.invalidate();
        if let Some(live) = self.live.take() {
            live.stop();
        }
        self.generation += 1;
    }
    fn live(&mut self) {
        if self.live.is_none() {
            self.generation += 1;
            let h = voice::start(
                self.session.origin.clone(),
                self.session.account.clone(),
                self.session.access.clone(),
                self.relay,
                self.pipe.clone(),
                self.generation,
                cfg!(feature = "loopback-test").then_some(440),
            );
            self.emit(Event::Live(self.generation, h.clone()));
            self.live = Some(h);
        }
        if let (Some(a), Some(h)) = (&mut self.api, &self.live) {
            h.auth.send_if_modified(|token| {
                if *token == a.session.access {
                    return false;
                }
                token.clone_from(&a.session.access);
                true
            });
            a.auth = Some(h.auth.clone());
        }
    }
    fn establish(&mut self) {
        self.reads.invalidate();
        if let Some(a) = self.api.take() {
            self.session = a.session;
        }
        let server = origin(&self.session);
        let auth = !self.session.refresh.is_empty() && !self.session.revoked;
        for relay in [self.relay, !self.relay] {
            // Changing the route tears down the old transport. A failed HTTP
            // read alone must never interrupt a working call or live stream.
            if (relay && server != ORIGIN)
                || (relay != self.relay && self.live.as_ref().is_some_and(voice::Live::in_call))
            {
                continue;
            }
            self.emit(Event::Trying(relay));
            let Ok(mut a) = Api::connect(&server, relay) else {
                continue;
            };
            if self.session.revoked {
                self.session = Session {
                    username: self.session.username.clone(),
                    origin: server.clone(),
                    ..Default::default()
                };
            }
            if let Err(msg) = a.attach(self.vault.clone(), self.session.clone()) {
                self.emit(Event::Error(msg));
                self.later(30);
                return;
            }
            if self.relay != relay {
                self.finish_live();
            }
            self.relay = relay;
            let name = if relay {
                crate::connection::BACKUP
            } else if cfg!(feature = "loopback-test") {
                "Local test"
            } else if server == ORIGIN {
                crate::connection::DIRECT
            } else {
                "Custom server"
            };
            self.emit(Event::Connected(
                name,
                server.clone(),
                crate::art::Art::start(Some(&a.client), &server, self.vault.clone(), &self.pipe),
                auth,
            ));
            self.api = Some(a);
            self.ready = true;
            if auth {
                self.reload()
            } else {
                self.later(30)
            }
            return;
        }
        self.offline();
    }
    fn sync(&mut self) {
        let Some(a) = &self.api else { return };
        self.session = a.session.clone();
        if self.session.revoked {
            self.landing = None;
            self.finish_live();
            self.active.clear();
            self.history = None;
            self.allowed.clear();
            self.emit(Event::LoggedOut);
            self.emit(Event::Profile(
                self.vault.clone(),
                origin(&self.session),
                self.session.username.clone(),
                false,
            ));
            self.emit(Event::Error(
                "Your sign-in is no longer valid on this server. Sign in to continue.".into(),
            ));
            self.api = None;
            self.ready = false;
            self.later(3);
        } else {
            self.observe_http(a.status.get());
        }
    }
    fn observe_http(&mut self, status: u16) {
        // One bad endpoint is not a route outage. Keep the socket and session
        // intact unless consecutive requests also fail at the transport layer.
        if status == 0 {
            self.http_failures = self.http_failures.saturating_add(1);
            if self.http_failures >= 2 {
                self.offline();
            }
        } else {
            self.http_failures = 0;
        }
    }
    fn accepted(&mut self, s: Snapshot) {
        if let Some(a) = &self.api {
            self.session = a.session.clone();
        }
        self.backoff = 2;
        self.http_failures = 0;
        self.ready = true;
        self.snapshot(s);
        self.live();
        self.refresh_after = Instant::now() + Duration::from_secs(60);
        self.later(5);
    }
    fn reload(&mut self) {
        let Some(a) = self.api.as_mut() else { return };
        match a.snapshot() {
            Ok(s) => self.accepted(s),
            Err(msg) => {
                if self
                    .api
                    .as_ref()
                    .is_some_and(|a| a.last_code.borrow().as_str() == "PASSWORD_CHANGE_REQUIRED")
                {
                    self.finish_live();
                    self.emit(Event::PasswordRequired);
                    self.later(60);
                    return;
                }
                self.emit(Event::Error(msg));
                self.sync();
                if self.api.is_some() {
                    self.ready = false;
                    self.later(10);
                }
            }
        }
    }
    fn rows(&mut self, before: Option<u64>) {
        let id = self.active.clone();
        if id.is_empty() || !self.allowed.contains(&id) {
            self.later(15);
            return;
        }
        self.later(15);
        self.read(Read::History(id, before), true)
    }
    fn read(&mut self, query: Read, retry: bool) {
        if let Read::History(id, _) = &query
            && (*id != self.active || !self.allowed.contains(id))
        {
            return;
        }
        if self.reads.running.iter().any(|r| r.query.same_lane(&query)) {
            self.reads.defer(query);
            return;
        }
        let Some(a) = self.api.as_mut() else { return };
        if a.session.revoked || a.session.refresh.is_empty() {
            return;
        }
        if let Err(e) = a.ensure_fresh() {
            self.emit(match query {
                Read::History(id, _) => Event::ReadError(id, e, false),
                _ => Event::Error(e),
            });
            self.sync();
            return;
        }
        self.session = a.session.clone();
        let mut reader = a.reader();
        let after = self.history.as_ref().map(|h| h.sequence);
        let task = query.clone();
        let job = std::thread::spawn(move || {
            let event = task.run(&mut reader, after);
            (reader, event)
        });
        self.reads.running.push(Reading {
            query,
            epoch: self.reads.epoch,
            retry,
            job,
        });
    }
    fn finish_reads(&mut self) {
        while let Some(ix) = self.reads.running.iter().position(|r| r.job.is_finished()) {
            let Reading {
                query,
                epoch,
                retry,
                job,
            } = self.reads.running.swap_remove(ix);
            if self.reads.epoch != epoch || self.api.is_none() {
                continue;
            }
            if let Read::History(id, _) = &query
                && (*id != self.active || !self.allowed.contains(id))
            {
                continue;
            }
            let Ok((reader, event)) = job.join() else {
                self.emit(Event::Error("Could not finish reading from Dorham.".into()));
                continue;
            };
            let status = reader.status.get();
            if retry
                && status == 401
                && reader.last_code.borrow().as_str() == "UNAUTHENTICATED"
                && let Some(a) = self.api.as_mut()
            {
                if a.session.access != reader.session.access || a.renew().is_ok() {
                    self.read(query, false);
                    continue;
                }
                self.sync();
                if self.reads.epoch != epoch {
                    continue;
                }
            }
            self.apply_read(event);
            self.observe_http(status);
        }
        while let Some(ix) = self
            .reads
            .pending
            .iter()
            .position(|q| !self.reads.running.iter().any(|r| r.query.same_lane(q)))
        {
            if let Some(q) = self.reads.pending.remove(ix) {
                self.read(q, true);
            }
        }
    }
    fn apply_read(&mut self, event: Event) {
        match &event {
            Event::Rows(id, h, older, replace) => {
                if !older {
                    if *replace {
                        self.history = Some(h.clone())
                    } else if let Some(current) = &mut self.history {
                        merge_updates(
                            &mut current.messages,
                            id,
                            h.messages.clone(),
                            current.has_more,
                        );
                        current.sequence = h.sequence;
                        let n = current.messages.len().saturating_sub(100);
                        if n > 0 {
                            current.messages.drain(..n);
                            current.has_more = true;
                        }
                    }
                    if (*replace || !h.messages.is_empty())
                        && let Some(cache) = &self.history
                    {
                        let _ = self.vault.save_history(&self.session, id, cache);
                    }
                }
                if self.ready {
                    self.later(if self.live.is_some() { 25 } else { 4 });
                }
                if !replace && !older && h.messages.is_empty() {
                    return;
                }
            }
            Event::ReadError(id, _, denied) => {
                if *denied {
                    self.history = None;
                    let _ = self.vault.save_history(
                        &self.session,
                        id,
                        &History {
                            messages: vec![],
                            sequence: 0,
                            has_more: false,
                        },
                    );
                    self.allowed.remove(id);
                }
                if self.ready {
                    self.later(10);
                }
            }
            _ => {}
        }
        self.emit(event)
    }
    fn handle(&mut self, c: Command) {
        match c {
            Command::Connect => {
                self.establish();
                return;
            }
            Command::Route(alternate) => {
                if self.live.as_ref().is_some_and(voice::Live::in_call) {
                    self.emit(Event::Error(
                        "Leave the call before switching routes.".into(),
                    ));
                    self.establish();
                    return;
                }
                if self.relay != alternate {
                    self.finish_live();
                    self.relay = alternate
                }
                self.establish();
                return;
            }
            Command::Server(value) => {
                if !self.session.refresh.is_empty() && !self.session.revoked {
                    self.emit(Event::Error("Sign out before switching servers.".into()));
                    return;
                }
                match crate::vault::origin(&value) {
                    Ok(server)
                        if !cfg!(feature = "loopback-test")
                            || server == "http://127.0.0.1:38473" =>
                    {
                        if let Err(e) = self.vault.sign_out(&server) {
                            self.emit(Event::Error(e));
                            return;
                        }
                        self.api = None;
                        self.landing = None;
                        self.session = Session {
                            origin: server,
                            ..Default::default()
                        };
                        self.relay = false;
                        self.cached();
                        self.establish();
                    }
                    _ => self.emit(Event::Error("Use an HTTPS Dorham address.".into())),
                }
                return;
            }
            Command::Logout => {
                let server = origin(&self.session);
                if let Err(e) = self.vault.sign_out(&server) {
                    self.emit(Event::Error(e));
                    return;
                }
                self.finish_live();
                self.landing = None;
                self.session = Session {
                    origin: server,
                    ..Default::default()
                };
                self.active.clear();
                self.history = None;
                self.allowed.clear();
                self.emit(Event::LoggedOut);
                if let Some(a) = &mut self.api {
                    a.store = None;
                    a.logout();
                    a.store = Some(self.vault.clone());
                }
                self.later(3);
                return;
            }
            Command::Open(id) => {
                self.active = id.clone();
                self.history = None;
                if !self.allowed.contains(&id) {
                    return;
                }
                if let Some(h) = self.vault.get_history(&self.session, &id) {
                    self.emit(Event::Rows(id.clone(), h.clone(), false, true));
                    self.history = Some(h);
                } else if self.api.is_none() {
                    self.emit(Event::ReadError(
                        id,
                        "This conversation has not been saved on this device yet.".into(),
                        false,
                    ));
                }
                self.rows(None);
                return;
            }
            _ => {}
        }
        let Some(a) = self.api.as_mut() else {
            let msg = "Offline. Reconnecting automatically…".to_string();
            match c {
                Command::Send(p) => self.emit(Event::Sent(p, Err(msg), 0)),
                Command::Request(tag, ..) => self.emit(Event::Result(tag, Err(msg))),
                Command::Reload | Command::Authenticate(..) => self.establish(),
                _ => {}
            }
            return;
        };
        match c {
            Command::Authenticate(mode, body) => {
                if mode == "password" {
                    match a.request("/auth/password", Some(&body)) {
                        Ok(_) => self.reload(),
                        Err(e) => self.emit(Event::Error(e)),
                    }
                    return;
                }
                if !a.session.refresh.is_empty() && !a.session.revoked {
                    self.reload();
                    return;
                }
                let path = match mode {
                    "register" => "/auth/register",
                    "guest" => "/auth/guest",
                    "recover" => "/auth/recover",
                    "login" => "/auth/login",
                    _ => return,
                };
                let result = a
                    .raw(path, Some(&body))
                    .map_err(|(_, s)| s)
                    .and_then(|mut data| {
                        if mode == "recover" {
                            return Ok(None);
                        }
                        let codes =
                            serde_json::from_value::<Vec<String>>(data["recoveryCodes"].take())
                                .unwrap_or_default();
                        let landing = guest_landing(mode, &mut data);
                        a.tokens(data)?;
                        Ok(Some((codes, landing)))
                    });
                match result {
                    Ok(Some((codes, landing))) => {
                        self.landing = landing;
                        self.session = a.session.clone();
                        self.emit(Event::Profile(
                            self.vault.clone(),
                            origin(&self.session),
                            self.session.username.clone(),
                            true,
                        ));
                        if !codes.is_empty() {
                            self.emit(Event::Codes(codes));
                        }
                        self.reload();
                        return;
                    }
                    Ok(None) => self.emit(Event::Result("recovered".into(), Ok(Value::Null))),
                    Err(e) => {
                        if !a.session.refresh.is_empty() {
                            self.session = a.session.clone();
                            self.cached();
                            self.ready = false;
                            self.later(3);
                        }
                        self.emit(Event::Error(e));
                    }
                }
            }
            Command::Members(id) => {
                self.read(Read::Members(id), true);
                return;
            }
            Command::Reload => {
                self.reload();
                return;
            }
            Command::Older(seq) => {
                self.rows(Some(seq));
                return;
            }
            Command::Poll => {
                self.rows(None);
                return;
            }
            Command::Send(p) => {
                if !self.ready || !self.allowed.contains(&p.room) {
                    self.emit(Event::Sent(
                        p,
                        Err("Waiting for a fresh conversation list.".into()),
                        0,
                    ));
                    return;
                }
                let response = a.send(&p);
                if response.is_ok() && p.room == self.active {
                    // Discard a pre-send page that might replace the just-confirmed row.
                    let query = Read::History(p.room.clone(), None);
                    if let Some(read) = self.reads.running.iter_mut().find(|r| r.query == query) {
                        read.epoch = u64::MAX;
                        self.reads.defer(query);
                    }
                }
                if let Ok(message) = &response
                    && p.room == self.active
                    && let Some(h) = &mut self.history
                {
                    merge_updates(&mut h.messages, &p.room, vec![message.clone()], h.has_more);
                    let _ = self.vault.save_history(&a.session, &p.room, h);
                }
                let status = a.status.get();
                self.emit(Event::Sent(p, response, status));
            }
            Command::Renew => {
                if !a.session.refresh.is_empty()
                    && let Err(e) = a.renew()
                {
                    self.emit(Event::Error(e))
                }
            }
            Command::Request(tag, method, path, body) => {
                if tag == "presence" && method == "GET" && path == "/presence" {
                    self.read(Read::Presence, true);
                    return;
                }
                let res = a.request_method(&method, &path, body.as_ref());
                self.emit(Event::Result(tag, res));
            }
            _ => return,
        }
        self.sync();
    }
    fn tick(&mut self) {
        if self.api.is_none() {
            self.establish()
        } else if self.session.refresh.is_empty() {
            self.later(30)
        } else if !self.ready {
            self.reload()
        } else if Instant::now() >= self.refresh_after {
            self.refresh_after = Instant::now() + Duration::from_secs(60);
            self.read(Read::Presence, true);
            self.rows(None);
        } else {
            self.rows(None)
        }
    }
}
pub fn start() -> (
    mpsc::Sender<Command>,
    async_channel::Sender<Event>,
    async_channel::Receiver<Event>,
) {
    let (tx, rx) = mpsc::channel();
    let (pipe, events) = async_channel::bounded(1024);
    let sender = pipe.clone();
    std::thread::spawn(move || {
        if rx.recv().is_err() {
            return;
        }
        loop {
            let result = Vault::open().and_then(|v| v.read().map(|s| (v, s)));
            let (vault, session) = match result {
                Ok(v) => v,
                Err(e) => {
                    let _ = pipe.send_blocking(Event::ProfileLocked(e));
                    if let Err(RecvTimeoutError::Disconnected) =
                        rx.recv_timeout(Duration::from_secs(3))
                    {
                        return;
                    }
                    continue;
                }
            };
            let mut worker = Worker {
                reads: Reads::default(),
                http_failures: 0,
                vault,
                pipe,
                session,
                api: None,
                active: String::new(),
                history: None,
                backoff: 2,
                next: Instant::now(),
                live: None,
                generation: 0,
                relay: false,
                ready: false,
                refresh_after: Instant::now(),
                allowed: Default::default(),
                landing: None,
            };
            let cleanup = worker.vault.clone();
            let server = worker.session.origin.clone();
            let account = worker.session.account.clone();
            std::thread::spawn(move || cleanup.prune_images(&server, &account));
            worker.cached();
            worker.establish();
            loop {
                worker.finish_reads();
                let mut wait = worker.next.saturating_duration_since(Instant::now());
                if !worker.reads.running.is_empty() {
                    wait = wait.min(Duration::from_millis(50));
                }
                match rx.recv_timeout(wait) {
                    Ok(c) => worker.handle(c),
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) if Instant::now() >= worker.next => {
                        worker.tick()
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
            worker.finish_live();
            return;
        }
    });
    (tx, sender, events)
}
