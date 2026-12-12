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
                    assert!(call.mic_error.is_empty(), "{}", call.mic_error);
                }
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
