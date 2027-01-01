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
pub(crate) fn post(mut body: Value) -> Value {
    body["requestId"] = json!(Uuid::new_v4().to_string());
    body
}
pub(crate) fn new_account() -> Api {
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
    cues: Vec<&'static str>,
    connected: bool,
    mic_fault: bool,
    muted: bool,
    deaf: bool,
    channel: String,
    epoch: String,
    downs: u32,
    dm: Value,
    moderated: bool,
    online: bool,
    lease: Value,
    shares: Value,
    publications: usize,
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
            cues: Vec::new(),
            connected: false,
            mic_fault: false,
            muted: true,
            deaf: false,
            moderated: false,
            online: false,
            channel: String::new(),
            epoch: String::new(),
            downs: 0,
            dm: Value::Null,
            lease: Value::Null,
            shares: Value::Null,
            publications: 0,
            received: json!({}),
            last: String::new(),
        }
    }
    fn read(&mut self) {
        while let Ok(Event::Realtime(_, s)) = self.events.try_recv() {
            match s {
                Signal::Online(b) => {
                    if !b && self.online {
                        self.downs += 1
                    }
                    self.online = b
                }
                Signal::Call(call) => {
                    self.connected = call.connected;
                    self.muted = call.muted();
                    self.deaf = call.deaf();
                    self.moderated = call.restricted;
                    self.epoch = call.epoch;
                    self.channel = call.channel;
                    self.dm = call.dm;
                    self.shares = call.room["shares"].clone();
                    self.mic_fault = call.mic_error == "fixture mic lost";
                    assert!(
                        self.mic_fault || call.mic_error.is_empty(),
                        "{}",
                        call.mic_error
                    );
                }
                Signal::Publishing(_, data) => {
                    if data.is_some() {
                        self.publications += 1;
                    }
                    self.lease = data.map(|s| s.lease).unwrap_or_default()
                }
                Signal::Reply(tag, Ok(reply)) => self.received[tag] = reply,
                Signal::Error(e) => self.last = e,
                Signal::Reply(tag, Err(e)) => self.last = format!("{tag} {e}"),
                Signal::MemberCue(_, name) => self.cues.push(name),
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
    #[track_caller]
    fn receives(&mut self) {
        self.read();
        let before = self.audio;
        let step = format!(
            "receive remote voice at {} after {before} packets",
            std::panic::Location::caller()
        );
        self.wait(&step, |p| p.audio >= before + 15);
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
    one.live
        .rpc(
            "dm",
            "dm:call",
            json!({"action":"start","conversationId":conversation}),
        )
        .unwrap();
    two.wait("incoming call", |p| p.dm["phase"] == "incoming");
    two.live
        .rpc(
            "dm",
            "dm:call",
            json!({"action":"accept","id":two.dm["id"]}),
        )
        .unwrap();
    one.wait("direct call caller", |p| p.connected);
    two.wait("direct call recipient", |p| p.connected);
    let call_id = one.dm["id"].clone();
    let before = one.downs;
    one.live
        .rpc("transport", "fixture:drop-local-transport", json!({}))
        .unwrap();
    one.wait("direct call signaling interrupted", |p| p.downs > before);
    one.wait("direct call rebound", |p| p.online && p.connected);
    assert_eq!(one.dm["id"], call_id);
    assert!(one.dm.get("resumeToken").is_none());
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
    one.wait("publisher joined", |p| p.connected);
    two.live.send(Action::Join(ch.clone(), None));
    one.wait("viewer join sound", |p| p.cues.contains(&"join"));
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
    one.controls(true, false, false);
    one.wait("publisher muted before sharing", |p| p.muted && !p.deaf);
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
    let last_size = std::cell::Cell::new((0, 0));
    let frame = |p: &Peer, h| {
        p.live
            .frames
            .drain()
            .get(&a.session.account)
            .is_some_and(|im| {
                if last_size.replace((im.w, im.h)) != (im.w, im.h) {
                    eprintln!("Decoded remote frame {}x{} for {h}p", im.w, im.h);
                }
                // The encoder may align the non-macroblock width of 16:9 480p.
                im.w.abs_diff(Settings::quality(h, 15).width) <= if h == 480 { 6 } else { 0 }
                    && im.h == h
                    && im.image.as_bytes(0).is_some_and(|b| b[2] > b[0] + 30)
            })
    };
    two.wait("receive 720p", |p| frame(p, 720));
    two.live
        .send(Action::Watch(a.session.account.clone(), false));
    two.wait("unwatch without leaving voice", |p| {
        p.connected && p.channel == ch
    });
    std::thread::sleep(Duration::from_millis(450));
    two.live.frames.drain();
    two.live
        .send(Action::Watch(a.session.account.clone(), true));
    two.wait("reopen without leaving voice", |p| frame(p, 720));
    two.silent();
    one.controls(true, true, false);
    one.wait("deafen publisher during stream", |p| p.muted && p.deaf);
    two.live.frames.drain();
    two.wait("receive video after self-deafen", |p| frame(p, 720));
    one.silent();
    one.controls(false, false, false);
    one.wait("publisher listening and speaking", |p| !p.deaf && !p.muted);
    two.receives();
    one.controls(true, false, false);
    one.wait("mute publisher during stream", |p| p.muted && !p.deaf);
    two.silent();
    two.live.frames.drain();
    two.wait("receive video after self-mute", |p| frame(p, 720));
    assert_eq!(one.lease["id"], lease);
    one.controls(false, false, false);
    one.wait("publisher unmuted", |p| !p.muted);
    two.live
        .rpc("preview", "share:preview:get", json!({"leaseId":lease}))
        .unwrap();
    two.wait("blurred preview", |p| {
        p.received["preview"]["image"]
            .as_str()
            .is_some_and(|s| s.len() > 50)
    });
    two.live
        .rpc("watch", "share:audience", json!({"watching":[lease]}))
        .unwrap();
    two.wait("view recorded", |p| p.received["watch"].is_object());
    one.live
        .rpc("aud", "share:audience", json!({"watching":[]}))
        .unwrap();
    one.wait("audience", |p| {
        p.received["aud"]["viewers"][0] == b.session.account
    });
    one.live
        .rpc(
            "allow",
            "share:pointer-policy",
            json!({"leaseId":lease,"enabled":true}),
        )
        .unwrap();
    one.wait("allow pointer", |p| p.received["allow"]["enabled"] == true);
    two.live
        .rpc(
            "point",
            "share:pointer",
            json!({"leaseId":lease,"x":3300,"y":8400}),
        )
        .unwrap();
    two.wait("live pointer", |p| p.received["point"]["x"] == 3300);
    opt.quality = Settings::quality(480, 15);
    one.live.send(Action::Share(Command::Change(opt.clone())));
    let old_revision = one.lease["policyRevision"].as_u64().unwrap();
    one.wait("publish 480p within standard lease", |p| {
        p.lease["policyRevision"]
            .as_u64()
            .is_some_and(|rev| rev > old_revision)
            && p.lease["requestedFrameRate"] == 15
    });
    two.wait("receive 480p at 15 fps", |p| frame(p, 480));
    assert_eq!(one.lease["id"], lease);
    opt.quality = Settings::quality(1080, 30);
    one.live.send(Action::Share(Command::Change(opt.clone())));
    one.wait("seamless resolution change", |p| {
        p.lease["maxHeight"] == 1080 && p.lease["requestedFrameRate"] == 30
    });
    two.wait("receive 1080p", |p| frame(p, 1080));
    one.receives();
    two.receives();
    one.live.send(Action::Share(Command::Still(false)));
    std::thread::sleep(Duration::from_millis(650));
    two.live
        .rpc("cleared", "share:preview:get", json!({"leaseId":lease}))
        .unwrap();
    two.wait("clear preview", |p| p.received["cleared"]["image"] == "");
    one.live.send(Action::Share(Command::Stop));
    one.wait("stop share", |p| p.lease.is_null());
    two.wait("remove share", |p| {
        p.shares.as_array().is_some_and(|s| s.is_empty())
    });
    one.controls(true, true, false);
    one.wait("publisher deafened before sharing", |p| p.muted && p.deaf);
    opt.quality = Settings::quality(720, 15);
    opt.still = false;
    opt.selection.audio_scope = AudioScope::Application;
    two.live.frames.drain();
    one.live.send(Action::Share(Command::Start(opt)));
    one.wait("start share while deafened", |p| {
        p.lease["id"].is_string() && p.lease["id"] != lease
    });
    two.wait("discover new share", |p| {
        p.shares[0]["id"] == one.lease["id"]
    });
    two.live
        .send(Action::Watch(a.session.account.clone(), true));
    two.wait("receive new video from deafened publisher", |p| {
        frame(p, 720)
    });
    one.wait("apply critical link limits in place", |_| {
        crate::broadcast::WEAK_APPLIED.load(std::sync::atomic::Ordering::Acquire)
    });
    // The microphone is muted, only the synthetic shared track can be heard.
    two.receives();
    let before = one.publications;
    let downs = one.downs;
    let epoch = one.epoch.clone();
    one.live
        .rpc("transport", "fixture:drop-local-transport", json!({}))
        .unwrap();
    one.wait("screen publisher offline", |p| p.downs > downs);
    one.wait("screen automatically republished", |p| {
        p.online && p.connected && p.publications > before && p.lease["id"].is_string()
    });
    assert_eq!(one.epoch, epoch);
    two.live.frames.drain();
    two.wait("viewer automatically recovered after publisher drop", |p| {
        frame(p, 720)
    });
    let downs = two.downs;
    two.live
        .rpc("transport", "fixture:drop-local-transport", json!({}))
        .unwrap();
    two.wait("viewer offline", |p| p.downs > downs);
    two.wait("viewer reconnected", |p| p.online && p.connected);
    two.live.frames.drain();
    two.wait("video after viewer reconnect", |p| frame(p, 720));
    two.live.send(Action::FixtureFreezeVideo);
    std::thread::sleep(Duration::from_secs(1));
    two.live.frames.drain();
    two.wait("resume stalled receiver after first frame", |p| {
        frame(p, 720)
    });
    let before = one.publications;
    let lease = one.lease["id"].clone();
    one.live.send(Action::FixtureMediaLoss);
    one.wait("screen media down", |p| !p.connected);
    one.wait("publisher media recovered", |p| {
        p.connected && p.publications > before
    });
    assert_eq!(one.lease["id"], lease);
    two.live.frames.drain();
    two.wait("viewer decoded after media restart", |p| frame(p, 720));
    one.live.send(Action::FixtureMediaLoss);
    one.wait("interrupt before explicit stop", |p| !p.connected);
    let before = one.publications;
    one.live.send(Action::Share(Command::Stop));
    one.wait("stop share while deafened", |p| p.lease.is_null());
    one.wait("media recovered without share", |p| p.connected);
    two.wait("cancel released lease", |p| {
        p.shares.as_array().is_some_and(|s| s.is_empty())
    });
    one.read();
    assert_eq!(one.publications, before);
    one.controls(false, false, false);
    one.wait("resume voice after sharing", |p| !p.deaf && !p.muted);
    one.receives();
    two.receives();
    two.live.send(Action::Leave);
    one.wait("viewer leave sound", |p| p.cues.contains(&"leave"));
    assert_eq!(one.cues, ["join", "leave"]);
    one.live.send(Action::Leave);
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

// Exercise the same endpoints used by the member, permission and invitations
// panels against two real accounts scoped to this loopback database.
#[test]
#[ignore = "uses the private Go fixture"]
fn loopback_community_moderation_and_navigation() {
    let mut a = new_account();
    let mut b = new_account();
    let uid = b.session.account.clone();
    let created = a
        .request("/servers", Some(&post(json!({"name":"Permissions QA"}))))
        .unwrap();
    let sid = created["id"].as_str().unwrap();
    let cat = a
        .request(
            &format!("/servers/{sid}/categories"),
            Some(&post(json!({"name":"Private group"}))),
        )
        .unwrap();
    let room = a
        .request(
            &format!("/servers/{sid}/channels"),
            Some(&post(
                json!({"kind":"text","name":"projects","categoryId":cat["id"]}),
            )),
        )
        .unwrap();
    let (ch, cv) = (
        room["id"].as_str().unwrap(),
        room["conversationId"].as_str().unwrap(),
    );
    assert!(b.history(cv, None).is_err());
    let channel = format!("/channels/{ch}");
    let listing = format!("test-{}", &Uuid::new_v4().simple().to_string()[..10]);
    a.request_method("PATCH", &channel, Some(&post(json!({"publicId":listing}))))
        .unwrap();
    let found = b
        .request(&format!("/discovery/channels?q={listing}"), None)
        .unwrap();
    assert_eq!(found[0]["publicId"], listing);
    assert_eq!(found[0]["joined"], false);
    let invites = format!("/servers/{sid}/invites");
    let invite = a
        .request(
            &invites,
            Some(&post(json!({"channelId":ch,"hours":1,"uses":5}))),
        )
        .unwrap();
    let code = invite["code"].as_str().unwrap();
    let preview = format!("/invites/{code}/preview");
    assert_eq!(
        b.request(&preview, None).unwrap()["channelName"],
        "projects"
    );
    assert_eq!(
        b.request("/invites/join", Some(&post(json!({"code":code}))))
            .unwrap()["channelId"],
        ch
    );
    assert_eq!(b.request(&preview, None).unwrap()["joined"], true);
    assert_eq!(
        b.request(
            "/discovery/channels/join",
            Some(&post(json!({"publicId":listing})))
        )
        .unwrap()["channelId"],
        ch
    );
    a.request_method(
        "DELETE",
        &format!("{invites}/{code}"),
        Some(&post(json!({}))),
    )
    .unwrap();
    assert!(b.request(&preview, None).is_err());
    let mut send = Pending::new(&uid, cv, "two words");
    let m = b.send(&send).unwrap();
    assert_eq!(b.send(&send).unwrap().id, m.id);
    let mut reply = Pending::new(&a.session.account, cv, "reply");
    reply.reply = Some(m.id.clone());
    assert_eq!(a.send(&reply).unwrap().reply_to.as_ref(), Some(&m.id));
    send = Pending::new(&uid, cv, "after editing");
    send.edit = Some(m.id.clone());
    assert!(b.send(&send).unwrap().edited_at.is_some());
    let id = m.id.clone();
    let pin = format!("/conversations/{cv}/pins/{id}");
    assert!(
        b.request_method("PATCH", &pin, Some(&post(json!({"pinned":true}))))
            .is_err()
    );
    a.request_method("PATCH", &pin, Some(&post(json!({"pinned":true}))))
        .unwrap();
    assert_eq!(
        b.request(&format!("/conversations/{cv}/pins"), None)
            .unwrap()["messages"][0]["id"],
        id
    );
    let reacts = format!("/messages/{id}");
    for remove in [false, true] {
        let changed = a
            .request_method(
                "PATCH",
                &reacts,
                Some(&post(
                    json!({"emoji":":emoji-wink:","removeReaction":remove}),
                )),
            )
            .unwrap();
        assert_eq!(
            changed["payload"]["reactions"].as_array().unwrap().len(),
            usize::from(!remove)
        )
    }
    assert_eq!(
        a.request(&format!("/messages/search?server={sid}&q=editing"), None)
            .unwrap()["messages"][0]["id"],
        id
    );
    assert_eq!(
        b.request(&format!("/conversations/{cv}/messages?around={id}"), None)
            .unwrap()["messages"][0]["id"],
        id
    );
    a.request_method("PATCH", &pin, Some(&post(json!({"pinned":false}))))
        .unwrap();
    let perms = a
        .request(&format!("{channel}/overrides?role=member"), None)
        .unwrap();
    let change =
        json!({"role":"member","permissions":{"write":false},"expectedRevision":perms["revision"]});
    a.request_method("PATCH", &channel, Some(&post(change.clone())))
        .unwrap();
    assert!(
        a.request_method("PATCH", &channel, Some(&post(change)))
            .is_err()
    );
    assert!(b.send(&Pending::new(&uid, cv, "blocked")).is_err());
    assert!(
        !b.snapshot()
            .unwrap()
            .rooms()
            .iter()
            .find(|r| r.id == cv)
            .unwrap()
            .writable
    );
    let customs = format!("/servers/{sid}/roles");
    let role = a
        .request(
            &customs,
            Some(&post(
                json!({"name":"Reviewers","permissions":{"view":true},"color":"#af5100"}),
            )),
        )
        .unwrap();
    a.request(
        &customs,
        Some(&post(
            json!({"roleId":role["id"],"assigned":true,"userId":uid}),
        )),
    )
    .unwrap();
    let tags = format!("/servers/{sid}/tags");
    let tag = a
        .request(
            &tags,
            Some(&post(json!({"name":"Guests","color":"#3257be"}))),
        )
        .unwrap();
    a.request(
        &tags,
        Some(&post(
            json!({"tagId":tag["id"],"assigned":true,"userId":uid}),
        )),
    )
    .unwrap();
    let ss = a.snapshot().unwrap();
    let voice = ss.channels.iter().find(|v| v.kind == "voice").unwrap();
    a.request_method(
        "PATCH",
        &format!("/voice/{}/policy", voice.id),
        Some(&post(
            json!({"locked":false,"userLimit":4,"tagMode":"ALL","requiredTags":[tag["id"]]}),
        )),
    )
    .unwrap();
    let member = format!("/servers/{sid}/members/{uid}");
    assert_eq!(
        a.request(&format!("{member}/moderation"), None).unwrap()["actions"]["timeout"],
        true
    );
    for action in ["timeout", "untimeout"] {
        a.request(
            &format!("{member}/moderate"),
            Some(&post(json!({"action":action,"seconds":60,"reason":"QA"}))),
        )
        .unwrap();
    }
    let dm = a
        .request("/dms", Some(&post(json!({"userId":uid}))))
        .unwrap();
    let direct = dm["id"].as_str().unwrap();
    a.send(&Pending::new(&a.session.account, direct, "private"))
        .unwrap();
    b.request(
        &format!("/users/{}/block", a.session.account),
        Some(&post(json!({"blocked":true}))),
    )
    .unwrap();
    assert!(
        a.send(&Pending::new(&a.session.account, direct, "blocked"))
            .is_err()
    );
    b.request(
        &format!("/users/{}/block", a.session.account),
        Some(&post(json!({"blocked":false}))),
    )
    .unwrap();
    a.request(&format!("/dms/{direct}/close"), Some(&post(json!({}))))
        .unwrap();
    a.request_method("PATCH", &reacts, Some(&post(json!({"delete":true}))))
        .unwrap();
    assert!(b.history(cv, None).unwrap().messages[0].deleted);
    a.request(
        &format!("{member}/moderate"),
        Some(&post(json!({"action":"ban","reason":"QA"}))),
    )
    .unwrap();
    assert!(b.history(cv, None).is_err());
    assert_eq!(
        a.request(&format!("/servers/{sid}/bans"), None).unwrap()["bans"][0]["userId"],
        uid
    );
    a.request(
        &format!("{member}/moderate"),
        Some(&post(json!({"action":"unban","reason":"QA"}))),
    )
    .unwrap();
    assert!(
        a.request(&format!("/servers/{sid}/moderation-log"), None)
            .unwrap()["events"]
            .as_array()
            .unwrap()
            .len()
            >= 4
    );
    a.logout();
    b.logout()
}

#[test]
#[ignore = "uses the isolated Go and LiveKit fixtures"]
fn loopback_resume_transfer_moderation_and_ptt() {
    if std::env::var("DORHAM_MEDIA_TEST").as_deref() != Ok("1") {
        return;
    }
    let mut a = new_account();
    let mut b = new_account();
    let id = a
        .request("/servers", Some(&post(json!({"name":"Private handoff"}))))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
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
    let mut host = Peer::connect(&a, 440);
    let mut first = Peer::connect(&b, 660);
    host.wait("host online", |p| p.online);
    first.wait("first device online", |p| p.online);
    host.live.send(Action::Join(ch.clone(), None));
    first.live.send(Action::Join(ch.clone(), None));
    host.wait("host in SFU", |p| p.connected);
    first.wait("first device in SFU", |p| p.connected);
    host.controls(false, false, false);
    first
        .live
        .send(Action::MicMode(crate::voice::MicMode::Toggle));
    host.read();
    host.cues.clear();
    for muted in [false, true] {
        first.controls(muted, false, false);
        first.wait("mic choice applied", |p| p.muted == muted);
        if muted {
            host.silent();
        } else {
            host.receives();
        }
        first.live.send(Action::Leave);
        first.wait("left voice", |p| !p.connected && p.channel.is_empty());
        assert_eq!(first.muted, muted);
        host.silent();
        assert_eq!(host.cues, ["leave"]);
        first.live.send(Action::Join(ch.clone(), None));
        first.wait("rejoined voice", |p| p.connected);
        assert_eq!(first.muted, muted);
        if muted {
            host.silent();
        } else {
            host.receives();
        }
        assert_eq!(host.cues, ["leave", "join"]);
        host.cues.clear();
    }
    first.controls(false, false, false);
    host.receives();
    first.receives();
    let initial = first.epoch.clone();
    first
        .live
        .rpc("transport", "fixture:drop-local-transport", json!({}))
        .unwrap();
    first.wait("offline transition", |p| p.downs > 0);
    first.wait("resume signaling", |p| p.online && p.connected);
    first.receives();
    host.receives();
    assert_eq!(
        first.epoch, initial,
        "recovery must preserve the voice lease"
    );
    assert!(host.cues.is_empty(), "reconnect replayed {:?}", host.cues);
    first.live.send(Action::FixtureMicLoss);
    first.wait("mic failed", |p| p.mic_fault);
    first.wait("mic recovered", |p| !p.mic_fault && !p.muted);
    host.receives();
    first.live.send(Action::FixtureMicLoss);
    first.wait("second mic fault", |p| p.mic_fault);
    first.controls(true, false, false);
    first.wait("manual mute overrides retry", |p| p.muted && !p.mic_fault);
    host.silent();
    first.controls(false, false, false);
    host.receives();
    first.live.send(Action::FixtureMediaLoss);
    first.wait("media down", |p| !p.connected);
    first.wait("media restored", |p| p.connected);
    assert_eq!(first.epoch, initial);
    host.receives();
    first.receives();
    host.live.send(Action::GetAudioStats("qa".into()));
    host.wait("measure inbound voice", |p| {
        p.received.get("loss/qa").is_some()
    });
    assert!(
        host.received["loss/qa"]["packetLoss"]
            .as_f64()
            .is_some_and(|p| (0.0..=100.0).contains(&p)),
        "no audio packet stats"
    );
    let mut next = Peer::connect(&b, 880);
    next.wait("second device online", |p| p.online);
    next.wait("transfer offered", |p| {
        p.received["transfer"]["target"]["epoch"] == initial
    });
    let target = next.received["transfer"]["target"].clone();
    assert_eq!(target["muted"], false);
    next.live.send(Action::MicMode(crate::voice::MicMode::Push));
    next.live
        .send(Action::Join(ch.clone(), Some(target.clone())));
    next.wait("handoff joined", |p| p.connected);
    first.wait("old client removed", |p| {
        p.channel.is_empty() && !p.connected
    });
    assert_ne!(next.epoch, initial);
    assert!(
        next.muted,
        "push-to-talk mode must override the active mic at handoff"
    );
    next.receives();
    host.silent();
    first.last.clear();
    first.live.send(Action::Join(ch.clone(), Some(target)));
    first.wait("stale transfer rejected", |p| {
        p.last.contains("call changed")
    });
    assert!(!first.connected);
    next.controls(false, false, false);
    host.receives();
    next.live.send(Action::SafetyMute);
    next.wait("push-to-talk released", |p| p.muted);
    host.silent();
    next.controls(false, false, false);
    host.receives();
    let mut moderate = |action: &str| {
        a.request(
            &format!("/voice/{ch}/moderate"),
            Some(&post(json!({"userId":b.session.account,"action":action}))),
        )
        .unwrap();
    };
    moderate("mute");
    next.wait("moderation mute", |p| p.muted && p.moderated);
    host.silent();
    next.controls(false, false, false);
    next.wait("blocked unmute", |p| p.last.contains("moderator"));
    host.silent();
    moderate("unmute");
    next.wait("moderation lifted", |p| !p.moderated);
    assert!(next.muted);
    next.controls(false, false, false);
    host.receives();
    moderate("kick");
    next.wait("server disconnect", |p| {
        !p.connected && p.channel.is_empty()
    });
    host.silent();
    host.live.send(Action::Leave);
    host.wait("final leave", |p| p.channel.is_empty());
    a.logout();
    b.logout();
}
