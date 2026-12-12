//! End-to-end tests with a private Go database, a local SFU and synthesized
//! microphones. No desktop settings or real input/output devices are opened.
use super::{
    api::Api,
    model::{Pending, Snapshot},
    vault::{Session, Vault},
    voice::{self, Action, Signal},
    worker::Event,
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use uuid::Uuid;

const ORIGIN: &str = "http://127.0.0.1:38473";
fn post(mut body: Value) -> Value {
    body["requestId"] = json!(Uuid::new_v4().to_string());
    body
}
fn new_account() -> Api {
    let mut a = Api::connect(ORIGIN, false).unwrap();
    let user = format!("qa{}", &Uuid::new_v4().simple().to_string()[..10]);
    let data=a.request("/auth/register",Some(&post(json!({"username":user,"password":Uuid::new_v4().to_string(),"displayName":"Call tester"})))).unwrap();
    a.tokens(data).unwrap();
    a.snapshot().unwrap();
    a
}
struct Peer {
    live: voice::Live,
    events: async_channel::Receiver<Event>,
    audio: u32,
    connected: bool,
    muted: bool,
    deaf: bool,
    channel: String,
    dm: Value,
    moderated: bool,
    online: bool,
    lease: Value,
    shares: Value,
    received: Value,
    last: String,
}
impl Peer {
    fn connect(a: &Api, hz: u32) -> Self {
        let (tx, rx) = async_channel::unbounded();
        let live = voice::start(
            ORIGIN.into(),
            a.session.account.clone(),
            a.session.access.clone(),
            false,
            tx,
            1,
            Some(hz),
        );
        Self {
            live,
            events: rx,
            audio: 0,
            connected: false,
            muted: true,
            deaf: false,
            moderated: false,
            online: false,
            channel: String::new(),
            dm: Value::Null,
            lease: Value::Null,
            shares: Value::Null,
            received: json!({}),
            last: String::new(),
        }
    }
    fn read(&mut self) {
        while let Ok(Event::Realtime(_, s)) = self.events.try_recv() {
            match s {
                Signal::Online(b) => self.online = b,
                Signal::Call(call) => {
                    self.connected = call.connected;
                    self.muted = call.muted();
                    self.deaf = call.deaf();
                    self.moderated = call.restricted;
                    self.channel = call.channel;
                    self.dm = call.dm;
                    self.shares = call.room["shares"].clone();
                    assert!(call.mic_error.is_empty(), "{}", call.mic_error);
                }
                Signal::Publishing(_, data) => {
                    self.lease = data.map(|s| s.lease).unwrap_or_default()
                }
                Signal::Reply(tag, Ok(reply)) => self.received[tag] = reply,
                Signal::Error(e) => self.last = e,
                Signal::Reply(tag, Err(e)) => self.last = format!("{tag} {e}"),
                Signal::Audio(n) => self.audio = n,
                Signal::Refresh => panic!("authentication failed on fixture server"),
                _ => {}
            }
        }
    }
    fn wait(&mut self, step: &str, f: impl Fn(&Self) -> bool) {
        let now = Instant::now();
        loop {
            self.read();
            if f(self) {
                return;
            }
            assert!(
                now.elapsed() < Duration::from_secs(31),
                "Timed out at {step}. Online={} connected={} muted={} audio={} {}",
                self.online,
                self.connected,
                self.muted,
                self.audio,
                self.last
            );
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    fn controls(&mut self, muted: bool, deaf: bool, confirmed: bool) {
        self.live.send(Action::Controls {
            muted,
            deaf,
            confirmed,
        });
    }
    fn receives(&mut self) {
        self.read();
        let before = self.audio;
        self.wait("receive remote voice", |p| p.audio >= before + 15);
    }
    fn silent(&mut self) {
        std::thread::sleep(Duration::from_millis(650));
        self.read();
        let before = self.audio;
        std::thread::sleep(Duration::from_millis(800));
        self.read();
        assert!(
            self.audio <= before + 2,
            "voice received after mute or deafen"
        );
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        self.live.stop()
    }
}
#[test]
#[ignore = "uses the isolated Go and LiveKit fixtures"]
fn loopback_bidirectional_voice() {
    if std::env::var("DORHAM_MEDIA_TEST").as_deref() != Ok("1") {
        return;
    }
    let mut a = new_account();
    let mut b = new_account();
    let srv = a
        .request("/servers", Some(&post(json!({"name":"Private media QA"}))))
        .unwrap();
    let id = srv["id"].as_str().unwrap();
    let inv = a
        .request(
            &format!("/servers/{id}/invites"),
            Some(&post(json!({"uses":1,"hours":1}))),
        )
        .unwrap();
    b.request("/invites/join", Some(&post(json!({"code":inv["code"]}))))
        .unwrap();
    let ch = a
        .snapshot()
        .unwrap()
        .rooms()
        .into_iter()
        .find(|r| r.voice)
        .unwrap()
        .channel;
    let mut one = Peer::connect(&a, 440);
    let mut two = Peer::connect(&b, 660);
    one.wait("socket one", |p| p.online);
    two.wait("socket two", |p| p.online);
    one.live.send(Action::Join(ch.clone(), None));
    two.live.send(Action::Join(ch.clone(), None));
    one.wait("SFU one", |p| p.connected);
    two.wait("SFU two", |p| p.connected);
    assert_eq!(one.channel, ch);
    assert!(one.muted && two.muted);
    one.controls(false, false, false);
    two.controls(false, false, false);
    one.receives();
    two.receives();
    one.controls(true, false, false);
    one.wait("mute", |p| p.muted);
    two.silent();
    one.receives();
    one.controls(true, true, false);
    one.wait("deafen", |p| p.deaf);
    one.silent();
    one.controls(false, true, false);
    one.wait("warning", |p| p.last.starts_with("Confirm"));
    two.silent();
    one.controls(false, true, true);
    two.receives();
    one.silent();
    one.controls(false, false, false);
    one.receives();
    one.live.send(Action::Leave);
    two.live.send(Action::Leave);
    one.wait("leave A", |p| p.channel.is_empty());
    two.wait("leave B", |p| p.channel.is_empty());
    let dm = a
        .request("/dms", Some(&post(json!({"userId":b.session.account}))))
        .unwrap();
    let conversation = a.snapshot().unwrap().dms[0].id.clone();
    assert!(dm.is_object());
    std::thread::sleep(Duration::from_millis(550));
    one.live.rpc(
        "dm",
        "dm:call",
        json!({"action":"start","conversationId":conversation}),
    );
    two.wait("incoming call", |p| p.dm["phase"] == "incoming");
    two.live.rpc(
        "dm",
        "dm:call",
        json!({"action":"accept","id":two.dm["id"]}),
    );
    one.wait("direct call caller", |p| p.connected);
    two.wait("direct call recipient", |p| p.connected);
    one.receives();
    two.receives();
    one.live.send(Action::Leave);
    two.wait("remote hangup", |p| !p.connected && p.dm.is_null());
    one.live.send(Action::Join(ch.clone(), None));
    one.wait("rejoin", |p| p.connected);
    one.live.send(Action::Leave);
    one.wait("final leave", |p| p.channel.is_empty());
    one.live.stop();
    two.live.stop();
    a.logout();
    b.logout();
}

#[test]
#[ignore = "uses isolated Go backend"]
fn interrupted_renewal_restores_cached_account_and_history() {
    let mut a = new_account();
    let v = Vault::open().unwrap();
    a.attach(v.clone(), a.session.clone()).unwrap();
    a.request("/servers", Some(&post(json!({"name":"Offline room"}))))
        .unwrap();
    let snap = a.snapshot().unwrap();
    let id = snap.rooms()[0].id.clone();
    let msg = Pending::new(&snap.me.id, &id, "Restart offline");
    a.send(&msg).unwrap();
    let hist = a.history(&id, None).unwrap();
    v.save_history(&a.session, &id, &hist).unwrap();
    let proof = base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        [77u8; 32],
    );
    a.session.rotation = Some(post(json!({"retryProof":proof})));
    let old = a.session.clone();
    v.commit(&old).unwrap();
    a.store = None;
    a.renew().unwrap();
    let rotated = a.session.refresh.clone();
    drop(a);
    let restored = v.read().unwrap();
    assert!(restored.rotation.is_some());
    let cached: Snapshot = v.snapshot(&restored).unwrap();
    assert_eq!(cached.me.id, snap.me.id);
    assert_eq!(
        v.get_history(&restored, &id).unwrap().messages[0].content,
        msg.text
    );
    let mut other = Session {
        account: "other".into(),
        ..restored.clone()
    };
    assert!(v.get_history(&other, &id).is_none());
    other.origin = "https://example.test".into();
    let mut b = Api::connect(ORIGIN, false).unwrap();
    assert!(b.attach(v.clone(), other).is_err());
    b.attach(v.clone(), restored).unwrap();
    let snapshot = b.snapshot().unwrap();
    assert_eq!(snapshot.me.id, snap.me.id);
    assert_eq!(v.read().unwrap().refresh, rotated);
    assert!(v.read().unwrap().rotation.is_none());
    let saved = b.session.clone();
    b.logout();
    b.attach(v.clone(), saved).unwrap();
    assert!(b.renew().is_err());
    assert!(b.session.revoked);
    assert!(v.snapshot(&v.read().unwrap()).is_none());
    v.sign_out(ORIGIN).unwrap();
    assert!(v.read().unwrap().refresh.is_empty());
}

#[test]
#[ignore = "uses the isolated Go and LiveKit fixtures"]
fn loopback_native_screen() {
    use crate::{
        broadcast::{Command, Options},
        capture::{AudioScope, Kind, Selection, Settings, Source},
    };
    if std::env::var("DORHAM_MEDIA_TEST").as_deref() != Ok("1") {
        return;
    }
    let mut a = new_account();
    let mut b = new_account();
    let srv = a
        .request("/servers", Some(&post(json!({"name":"Private stream QA"}))))
        .unwrap();
    let id = srv["id"].as_str().unwrap();
    let inv = a
        .request(
            &format!("/servers/{id}/invites"),
            Some(&post(json!({"uses":1,"hours":1}))),
        )
        .unwrap();
    b.request("/invites/join", Some(&post(json!({"code":inv["code"]}))))
        .unwrap();
    let ch = a
        .snapshot()
        .unwrap()
        .rooms()
        .into_iter()
        .find(|r| r.voice)
        .unwrap()
        .channel;
    let mut one = Peer::connect(&a, 440);
    let mut two = Peer::connect(&b, 660);
    one.wait("publisher", |p| p.online);
    two.wait("viewer", |p| p.online);
    one.live.send(Action::Join(ch.clone(), None));
    two.live.send(Action::Join(ch.clone(), None));
    one.wait("publisher joined", |p| p.connected);
    two.wait("viewer joined", |p| p.connected);
    one.controls(false, false, false);
    two.controls(false, false, false);
    one.receives();
    two.receives();
    let mut opt = Options {
        selection: Selection {
            source: Source {
                id: "fixture".into(),
                name: "Synthetic lines".into(),
                handle: 0,
                pid: 0,
                kind: Kind::Window,
                minimized: false,
            },
            audio_scope: AudioScope::None,
        },
        quality: Settings::quality(720, 15),
        still: true,
        bitrate: 3_000_000,
    };
    one.live.send(Action::Share(Command::Start(opt.clone())));
    one.wait("start native screen", |p| p.lease["id"].is_string());
    let lease = one.lease["id"].clone();
    two.wait("discover share", |p| p.shares[0]["id"] == lease);
    assert!(
        two.live.frames.drain().is_empty(),
        "Video received without watching"
    );
    two.live
        .send(Action::Watch(a.session.account.clone(), true));
    let frame = |p: &Peer, h| {
        p.live
            .frames
            .drain()
            .get(&a.session.account)
            .is_some_and(|im| {
                im.w == h * 16 / 9
                    && im.h == h
                    && im.image.as_bytes(0).is_some_and(|b| b[2] > b[0] + 30)
            })
    };
    two.wait("receive 720p", |p| frame(p, 720));
    two.live
        .rpc("preview", "share:preview:get", json!({"leaseId":lease}));
    two.wait("blurred preview", |p| {
        p.received["preview"]["image"]
            .as_str()
            .is_some_and(|s| s.len() > 50)
    });
    two.live
        .rpc("watch", "share:audience", json!({"watching":[lease]}));
    two.wait("view recorded", |p| p.received["watch"].is_object());
    one.live
        .rpc("aud", "share:audience", json!({"watching":[]}));
    one.wait("audience", |p| {
        p.received["aud"]["viewers"][0] == b.session.account
    });
    one.live.rpc(
        "allow",
        "share:pointer-policy",
        json!({"leaseId":lease,"enabled":true}),
    );
    one.wait("allow pointer", |p| p.received["allow"]["enabled"] == true);
    two.live.rpc(
        "point",
        "share:pointer",
        json!({"leaseId":lease,"x":3300,"y":8400}),
    );
    two.wait("live pointer", |p| p.received["point"]["x"] == 3300);
    opt.quality = Settings::quality(1080, 30);
    one.live.send(Action::Share(Command::Change(opt)));
    one.wait("seamless resolution change", |p| {
        p.lease["maxHeight"] == 1080 && p.lease["requestedFrameRate"] == 30
    });
    two.wait("receive 1080p", |p| frame(p, 1080));
    one.receives();
    two.receives();
    one.live.send(Action::Share(Command::Still(false)));
    std::thread::sleep(Duration::from_millis(650));
    two.live
        .rpc("cleared", "share:preview:get", json!({"leaseId":lease}));
    two.wait("clear preview", |p| p.received["cleared"]["image"] == "");
    one.live.send(Action::Share(Command::Stop));
    one.wait("stop share", |p| p.lease.is_null());
    two.wait("remove share", |p| {
        p.shares.as_array().is_some_and(|s| s.is_empty())
    });
    one.receives();
    two.receives();
    one.live.send(Action::Leave);
    two.live.send(Action::Leave);
    one.wait("publisher left", |p| p.channel.is_empty());
    two.wait("viewer left", |p| p.channel.is_empty());
    a.logout();
    b.logout()
}

#[test]
#[ignore = "uses the isolated Go upload service"]
fn loopback_attachment_pause_cancel_and_verify() {
    use crate::transfer::{Endpoint, Intent, Job, Stage};
    use std::{fs, io::Write};
    use tokio::sync::watch;
    let mut a = new_account();
    a.request(
        "/servers",
        Some(&post(json!({"name":"Private transfer QA"}))),
    )
    .unwrap();
    let snap = a.snapshot().unwrap();
    let room = &snap.rooms()[0].id;
    let (auth, token) = watch::channel(a.session.access.clone());
    let (renew, _) = std::sync::mpsc::channel();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let net = Endpoint::new(ORIGIN, token, false, renew).unwrap();
    let root = std::env::current_dir()
        .unwrap()
        .join(format!("upload-test-{}", Uuid::new_v4()));
    fs::create_dir(&root).unwrap();
    let source = root.join("26MB.txt");
    {
        let mut f = fs::File::create(&source).unwrap();
        for i in 0..26 {
            f.write_all(&vec![b'a' + i; 1024 * 1024]).unwrap()
        }
    }
    let work = |job: Job, at: u64, mode: Intent| {
        let (stop, rx) = watch::channel(Intent::Run);
        runtime.block_on(job.execute(&net, rx, false, |j| {
            if j.done >= at {
                stop.send_replace(mode);
            }
        }))
    };
    let cancel = |job: Job| {
        let (_hold, rx) = watch::channel(Intent::Cancel);
        runtime.block_on(job.execute(&net, rx, false, |_| {}))
    };
    let mut unknown = Job::attach(room, source.clone()).unwrap();
    unknown.started = true;
    let bytes = a.request("/uploads/usage", None).unwrap()["usedBytes"].clone();
    assert_eq!(cancel(unknown).state, Stage::Cancelled);
    assert_eq!(
        a.request("/uploads/usage", None).unwrap()["usedBytes"],
        bytes,
        "Cancel must never create a new reservation"
    );
    let mut unknown = Job::attach(room, source.clone()).unwrap();
    unknown.started = true;
    let v=a.request("/attachments",Some(&json!({"requestId":unknown.key,"conversationId":room,"name":unknown.name,"size":unknown.size,"resumable":true}))).unwrap();
    let mut other = new_account();
    assert_eq!(
        other
            .request(&format!("/uploads/reservation/{}", unknown.key), None)
            .unwrap()["id"],
        ""
    );
    other.logout();
    let unknown = cancel(unknown);
    assert_eq!(v["id"], unknown.remote);
    assert_eq!(unknown.state, Stage::Cancelled);
    let discarded = work(
        Job::attach(room, source.clone()).unwrap(),
        128 * 1024,
        Intent::Cancel,
    );
    assert_eq!(discarded.state, Stage::Cancelled, "{}", discarded.error);
    assert!(
        a.request(&format!("/attachments/{}/transfer", discarded.remote), None)
            .is_err()
    );
    let partial = work(
        Job::attach(room, source.clone()).unwrap(),
        512 * 1024,
        Intent::Pause,
    );
    assert_eq!(partial.state, Stage::Paused, "{}", partial.error);
    assert!(partial.done > 0 && partial.done < partial.size);
    let id = partial.remote.clone();
    let restored = serde_json::from_slice::<Job>(&serde_json::to_vec(&partial).unwrap()).unwrap();
    let ready = work(restored, u64::MAX, Intent::Run);
    assert_eq!(ready.state, Stage::Ready, "{}", ready.error);
    assert_eq!(id, ready.remote);
    let mut p = Pending::new(&snap.me.id, room, "");
    p.files.push(ready.remote.clone());
    let msg = a.send(&p).unwrap();
    assert_eq!(msg.attachments.len(), 1);
    let dest = root.join("received.txt");
    let down = Job::download(room, dest.clone(), &ready.name, &id, ready.size).unwrap();
    let partial = work(down, 128 * 1024, Intent::Pause);
    assert_eq!(partial.state, Stage::Paused, "{}", partial.error);
    assert!(!dest.exists());
    let saved = work(partial, u64::MAX, Intent::Run);
    assert_eq!(saved.state, Stage::Saved, "{}", saved.error);
    assert_eq!(ready.hash, saved.hash);
    assert_eq!(fs::metadata(&dest).unwrap().len(), 26 * 1024 * 1024);
    assert!(Job::download(room, dest.clone(), &ready.name, &id, ready.size).is_err());
    fs::remove_file(dest).unwrap();
    fs::remove_file(source).unwrap();
    fs::remove_dir(root).unwrap();
    drop(auth);
    a.logout();
}
