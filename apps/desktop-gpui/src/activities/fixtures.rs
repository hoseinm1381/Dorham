//! End-to-end activities test. The local fixture runs its own Go database,
//! LiveKit instance and TURN server. Test tones never open Windows devices.
use super::{
    VERSION, arcade, game_delta, game_path, games_path, items, music_path, number, player, quick,
    soundboard, text,
};
use crate::{
    api::Api,
    live_test::{new_account, post},
    transfer,
    voice::{self, Action, Signal},
    worker::Event,
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const FIXTURE: &str = "http://127.0.0.1:38473";

struct Probe {
    live: voice::Live,
    events: async_channel::Receiver<Event>,
    epoch: String,
    music: bool,
}
impl Drop for Probe {
    fn drop(&mut self) {
        self.live.stop()
    }
}
impl Probe {
    fn connect(a: &Api, hz: u32) -> Self {
        assert_eq!(a.origin, FIXTURE);
        let (send, events) = async_channel::unbounded();
        let live = voice::start(
            FIXTURE.to_owned(),
            a.session.account.clone(),
            a.session.access.clone(),
            false,
            send,
            1,
            Some(hz),
        );
        Self {
            live,
            events,
            epoch: String::new(),
            music: false,
        }
    }
    fn receive(&self, what: &str, accept: impl Fn(&Signal) -> bool) -> Signal {
        let start = Instant::now();
        loop {
            if let Ok(Event::Realtime(_, s)) = self.events.try_recv() {
                if accept(&s) {
                    return s;
                }
                match s {
                    Signal::Error(e) => panic!("Fixture voice error during {what}: {e}"),
                    Signal::Refresh => panic!("Local account disconnected during {what}"),
                    _ => {}
                }
            } else {
                std::thread::sleep(Duration::from_millis(12));
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "Timed out during {what}"
            );
        }
    }
    fn join(&mut self, room: &str) {
        self.receive("fixture socket", |e| matches!(e, Signal::Online(true)));
        self.live.send(Action::Join(room.to_owned(), None));
        let Signal::Call(call) = self.receive(
            "fixture voice",
            |e| matches!(e,Signal::Call(c) if c.connected&&c.channel==room),
        ) else {
            unreachable!()
        };
        assert!(call.muted() && !call.deaf() && !call.epoch.is_empty());
        self.epoch = call.epoch;
        self.music = call.room["musicAvailable"] == true;
    }
    fn rpc(&self, name: &str, body: Value) -> Result<Value, String> {
        self.live.rpc(name, name, body).map_err(str::to_string)?;
        let Signal::Reply(_, r) =
            self.receive(name, |s| matches!(s,Signal::Reply(tag,_) if tag==name))
        else {
            unreachable!()
        };
        r
    }
    fn notice(&self, name: &str, match_data: impl Fn(&Value) -> bool) -> Value {
        let Signal::Push(_, v) = self.receive(
            name,
            |s| matches!(s,Signal::Push(tag,data) if tag==name&&match_data(data)),
        ) else {
            unreachable!()
        };
        v
    }
    fn watch(&self, id: &str) -> Value {
        self.rpc(
            "game:watch",
            json!({"id":id,"clientVersion":VERSION,"deltas":true}),
        )
        .expect("subscribe to a game")
    }
    fn unwatch(&self, id: &str) {
        self.rpc("game:unwatch", json!({"id":id})).unwrap();
    }
}

fn check_soundboard(accounts: &mut [Api], peers: &[Probe], channel: &str, server: &str) {
    let route = format!("/features/soundboard/{channel}");
    let cfg = accounts[0].request("/features", None).unwrap();
    let clip = items(&cfg["catalog"])
        .iter()
        .find(|c| soundboard::room_clip(c, server) && c["usable"] == true)
        .expect("fixture seeds free soundboard sounds");
    let id = text(clip, "id");
    assert_eq!(accounts[1].request(&route, None).unwrap()["enabled"], true);
    let sound = json!({"id":id});
    // A non-moderator cannot turn the room's soundboard off.
    assert!(
        accounts[1]
            .request_method("PUT", &route, Some(&post(json!({"enabled":false}))))
            .is_err()
    );
    for enable in [false, true] {
        accounts[0]
            .request_method("PUT", &route, Some(&post(json!({"enabled":enable}))))
            .unwrap();
        peers[1].notice("soundboard:changed", |v| {
            v["channelId"] == channel && v["enabled"] == enable
        });
        assert_eq!(
            peers[0].rpc("soundboard:play", sound.clone()).is_ok(),
            enable
        );
    }
    let data = peers[1].notice("soundboard:play", |v| {
        v["channelId"] == channel && v["id"] == id
    });
    assert_eq!(data["epoch"], peers[1].epoch);
    assert_eq!(data["senderId"], accounts[0].session.account);
    assert_eq!(data["url"], clip["url"]);
    let path = text(&data, "url");
    let hash = soundboard::catalog_digest(path, id).expect("catalog path and digest");
    let (renew, _) = std::sync::mpsc::channel();
    let endpoint = transfer::Endpoint::from_live(FIXTURE, &peers[1].live, false, renew).unwrap();
    assert!(
        peers[0].rpc("soundboard:play", sound).is_err(),
        "repeated playback must observe cooldown"
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let bytes = runtime
        .block_on(soundboard::load_clip(endpoint.clone(), path, &hash))
        .expect("public audio must load on the same origin");
    assert!(player::valid_clip(&bytes));
    assert!(
        runtime
            .block_on(soundboard::load_clip(endpoint, path, &"0".repeat(64)))
            .is_none()
    );
}
fn check_music(a: &mut Api, channel: &str, available: bool) {
    let route = music_path(channel);
    let data = a.request(&route, None);
    if !available {
        assert!(data.is_err());
        return;
    }
    let data = data.expect("voice advertises a music player");
    assert!(data["state"]["policy"].is_object());
    assert_eq!(data["canDJ"], true);
    let community = format!("{route}/community");
    let created = a
        .request(
            &community,
            Some(&post(
                json!({"action":"create","name":"Private local music","public":false}),
            )),
        )
        .unwrap();
    let after = a.request(&community, None).unwrap();
    assert!(
        items(&after["lists"])
            .iter()
            .any(|entry| entry["owned"] == true
                && entry["id"] == created["id"]
                && entry["public"] == false)
    );
    a.request(
        &community,
        Some(&post(json!({"action":"delete","list":created["id"]}))),
    )
    .unwrap();
    for repeat in ["track", "queue", "off"] {
        a.request(
            &route,
            Some(&post(json!({"action":"repeat","value":repeat}))),
        )
        .unwrap();
        assert_eq!(a.request(&route, None).unwrap()["state"]["repeat"], repeat)
    }
}
/// Use the same command constructor and routing helpers as the GPUI buttons.
fn command(a: &mut Api, s: &Value, kind: &str, action: Option<Value>) -> Value {
    let path = game_path(text(s, "id"), s["position"].is_object());
    let body = post(arcade::command_body(&s["revision"], kind, action));
    // Keep an accelerated test run below the fixture's per-player limit.
    std::thread::sleep(Duration::from_millis(54));
    a.request(&path, Some(&body))
        .unwrap_or_else(|e| panic!("Fixture {} / {kind}: {e}", text(s, "kind")))
}
fn snapshot(a: &mut Api, state: &Value) -> Value {
    a.request(
        &game_path(text(state, "id"), state["position"].is_object()),
        None,
    )
    .unwrap()
}
fn action(a: &mut Api, s: &Value, body: Value) -> Value {
    command(a, s, "action", Some(body))
}
fn check_four(accounts: &mut [Api], peers: &[Probe], mut v: Value) {
    let id = text(&v, "id").to_owned();
    let before = peers[2].watch(&id);
    assert_eq!(before["self"], -1);
    let path = game_path(&id, false);
    let attempt = post(arcade::command_body(
        &before["revision"],
        "action",
        Some(json!({"type":"drop","column":0})),
    ));
    assert!(
        accounts[2].request(&path, Some(&attempt)).is_err(),
        "spectator cannot drop a counter"
    );
    for (n, column) in [0, 1, 0, 1, 0, 1, 0].into_iter().enumerate() {
        v = action(
            &mut accounts[n % 2],
            &v,
            json!({"type":"drop","column":column}),
        );
        if n == 0 {
            let change = peers[2].notice("game:changed", |e| {
                e["id"] == id && e["revision"] == v["revision"]
            });
            let projected =
                game_delta(&before, &change, false).expect("one-revision spectator delta");
            assert_eq!(projected["self"], -1);
            assert_eq!(projected["state"], v["state"]);
            assert!(
                accounts[0]
                    .request(
                        &path,
                        Some(&post(arcade::command_body(
                            &before["revision"],
                            "action",
                            Some(json!({"type":"drop","column":2}))
                        )))
                    )
                    .is_err()
            );
        }
    }
    assert_eq!(v["status"], "finished");
    assert_eq!(v["state"]["winner"], 0);
    assert_eq!(items(&v["state"]["winning"]).len(), 4);
    peers[2].unwatch(&id);
}
fn check_drawing(accounts: &mut [Api], peers: &[Probe], v: &Value) {
    let id = text(v, "id");
    let artist = number(&v["state"], "drawer") as usize;
    let other = 1 - artist;
    let private = snapshot(&mut accounts[artist], v);
    let secret = &private["state"]["word"];
    assert!(secret.is_string());
    let watched = peers[other].watch(id);
    assert!(watched["state"]["word"].is_null());
    let token = &private["state"]["token"];
    let stroke = json!({"type":"stroke","token":token,"stroke":{"color":"#20232b","width":7,"points":[[12,40],[491,500],[999,1000]]}});
    let painted = action(&mut accounts[artist], &private, stroke.clone());
    let message = peers[other].notice("game:canvas", |data| {
        data["id"] == id && data["revision"] == painted["revision"]
    });
    let view = game_delta(&watched, &message, true).expect("project the artist's stroke");
    assert_eq!(view["state"]["picture"], painted["state"]["picture"]);
    assert!(view["state"]["word"].is_null());
    let undone = action(
        &mut accounts[artist],
        &painted,
        json!({"type":"undo","token":token}),
    );
    assert_eq!(undone["state"]["picture"]["points"], 0);
    let painted = action(&mut accounts[artist], &undone, stroke);
    let cleared = action(
        &mut accounts[artist],
        &painted,
        json!({"type":"clear","token":token}),
    );
    assert_eq!(cleared["state"]["picture"]["points"], 0);
    let reveal = action(
        &mut accounts[other],
        &cleared,
        json!({"type":"guess","text":secret,"token":token}),
    );
    assert_eq!(reveal["state"]["word"], *secret);
    assert_eq!(reveal["state"]["phase"], "reveal");
    peers[other].unwatch(id);
}
fn check_telephone(accounts: &mut [Api], mut v: Value) {
    for phase in ["write", "draw", "describe"] {
        let fresh = snapshot(&mut accounts[3], &v);
        assert!(
            fresh["state"]["previous"].is_null() && fresh["state"]["picture"].is_null(),
            "spectators must not see unfinished albums"
        );
        for (seat, a) in accounts.iter_mut().take(3).enumerate() {
            let view = snapshot(a, &v);
            assert_eq!(view["state"]["phase"], phase);
            let token = &view["state"]["token"];
            let body = if phase == "draw" {
                assert!(view["state"]["previous"]["text"].is_string());
                v = action(
                    a,
                    &view,
                    json!({"type":"stroke","token":token,"stroke":{"width":3,"color":"#4a86e8","points":[[20,40]]}}),
                );
                json!({"type":"submit","token":token})
            } else {
                if phase == "describe" {
                    assert_eq!(view["state"]["previous"]["picture"]["points"], 1)
                }
                json!({"type":"submit","token":token,"text":format!("Page {seat}")})
            };
            v = action(a, &v, body)
        }
    }
    assert_eq!(v["status"], "finished");
    assert_eq!(v["state"]["phase"], "reveal");
    assert_eq!(items(&v["state"]["albums"]).len(), 3);
}
fn check_people(accounts: &mut [Api], peers: &[Probe], v: &Value) {
    let s = &v["state"];
    match text(v, "kind") {
        "four" => check_four(accounts, peers, v.clone()),
        "telephone" => check_telephone(accounts, v.clone()),
        "drawing" => check_drawing(accounts, peers, v),
        "words" => {
            let team = number(s, "team") as usize;
            let captain = snapshot(&mut accounts[team], v);
            let other = snapshot(&mut accounts[team + 2], v);
            assert!(items(&other["state"]["roles"]).iter().all(Value::is_null));
            let good = items(&captain["state"]["roles"])
                .iter()
                .position(|v| v == &team)
                .unwrap();
            let clue = action(
                &mut accounts[team],
                v,
                json!({"type":"clue","token":s["token"],"text":"Fixtureword","count":1}),
            );
            let word = action(
                &mut accounts[team + 2],
                &clue,
                json!({"type":"word","token":clue["state"]["token"],"index":good}),
            );
            assert_eq!(word["state"]["revealed"][good], true);
            let next = action(
                &mut accounts[team + 2],
                &word,
                json!({"type":"pass","token":word["state"]["token"]}),
            );
            assert_ne!(next["state"]["team"], s["team"]);
        }
        "poker" => {
            let turn = number(s, "turn") as usize;
            let hand = snapshot(&mut accounts[turn], v);
            let other = snapshot(&mut accounts[1 - turn], v);
            assert!(hand["state"]["controls"].is_object());
            assert!(other["state"]["controls"].is_null());
            assert!(
                items(&other["state"]["holes"][turn])
                    .iter()
                    .all(|c| c == &-1)
            );
            let done = action(&mut accounts[turn], v, json!({"type":"fold"}));
            assert_eq!(done["state"]["phase"], "between");
            let next = action(&mut accounts[0], &done, json!({"type":"next"}));
            assert_eq!(next["state"]["hand"], 2)
        }
        "domino" => {
            let turn = number(s, "turn") as usize;
            let hand = snapshot(&mut accounts[turn], v);
            let choice = &hand["state"]["legal"][0];
            let after = action(
                &mut accounts[turn],
                v,
                json!({"type":"tile","tile":choice["tile"],"end":choice["end"]}),
            );
            assert_eq!(items(&after["state"]["chain"]).len(), 1)
        }
        "ludo" => {
            let rolled = action(&mut accounts[0], v, json!({"type":"roll"}));
            assert!((1..=6).contains(&number(&rolled["state"], "die")));
            if let Some(piece) = items(&rolled["state"]["legal"]).first() {
                let moved = action(
                    &mut accounts[0],
                    &rolled,
                    json!({"type":"token","piece":piece}),
                );
                assert_eq!(
                    moved["state"]["tokens"][0][piece.as_u64().unwrap() as usize],
                    0
                );
            }
        }
        "color-sequence" => {
            assert_eq!(s["phase"], "quick-watch");
            assert_eq!(s["sequence"].as_str().unwrap().len(), 3)
        }
        "memory-match" => {
            assert!(items(&s["cards"]).iter().all(Value::is_null));
            let first = action(&mut accounts[0], v, quick::pick(0, s));
            assert!(first["state"]["cards"][0].is_number());
            action(&mut accounts[0], &first, quick::pick(1, &first["state"]));
        }
        "number-hunt" => {
            let picked = action(&mut accounts[0], v, quick::pick(25, s));
            assert_eq!(picked["state"]["last"]["choice"], 25)
        }
        "treasure-grid" => {
            let picked = action(&mut accounts[0], v, quick::pick(9, s));
            assert!(picked["state"]["tiles"][9].is_number())
        }
        "rps" | "high-low" | "odd-one" | "target-dice" => {
            let first = action(&mut accounts[0], v, quick::pick(0, s));
            assert_eq!(first["state"]["ownEntry"], 0);
            let second = snapshot(&mut accounts[1], v);
            assert!(second["state"]["entries"].is_null() && second["state"]["ownEntry"].is_null());
            // The token makes two simultaneous submissions safe despite a stale revision.
            let reveal = action(&mut accounts[1], v, quick::pick(1, s));
            assert_eq!(reveal["state"]["phase"], "quick-reveal");
            assert_eq!(items(&reveal["state"]["gains"]).len(), 2)
        }
        _ => panic!("Missing fixture case"),
    }
}

fn table(
    accounts: &mut [Api],
    peers: &[Probe],
    channel: &str,
    server: &str,
    game: &arcade::Game,
    elixer: bool,
) {
    let mut defaults = arcade::lobby_defaults(game, false);
    if elixer {
        defaults["mode"] = json!("elixer")
    }
    let (path, body) = arcade::game_setup(game.key, channel, server, &defaults);
    let mut session = accounts[0]
        .request(&path, Some(&post(body)))
        .unwrap_or_else(|e| panic!("Fixture create {}: {e}", game.key));
    let channel_list = accounts[1].request(&games_path(channel), None).unwrap();
    let collection = if game.key == "chess" {
        "chess"
    } else {
        "games"
    };
    assert!(
        items(&channel_list[collection])
            .iter()
            .any(|entry| entry["id"] == session["id"])
    );
    let id = session["id"].clone();
    assert!(super::lobbies::offers_join(
        &channel_list,
        &accounts[1].session.account,
        channel,
        text(&session, "id")
    ));
    for seat in 1..game.min as usize {
        let watch = snapshot(&mut accounts[seat], &session);
        assert_eq!(watch["canPlay"], true);
        assert!(super::lobbies::confirmed_seat(
            &watch,
            text(&session, "id"),
            channel,
            game.key
        ));
        session = command(&mut accounts[seat], &watch, "join", None);
    }
    let lobby = snapshot(&mut accounts[0], &session);
    assert_eq!(lobby["id"], id);
    if game.key == "chess" {
        assert_eq!(lobby["status"], "playing");
        let choices = items(&lobby["actions"]);
        let choice = if elixer {
            choices.iter().find(|c| c["buy"] == "p").unwrap()
        } else {
            choices
                .iter()
                .find(|c| c["from"] == 52 && c["to"] == 36)
                .unwrap()
        };
        let moved = action(&mut accounts[0], &lobby, choice.clone());
        assert_eq!(moved["position"]["turn"], 1);
        let black = snapshot(&mut accounts[1], &moved);
        assert!(!items(&black["actions"]).is_empty());
        let offer = command(&mut accounts[1], &black, "offerDraw", None);
        let done = command(&mut accounts[0], &offer, "acceptDraw", None);
        assert_eq!(done["status"], "finished");
    } else {
        assert_eq!(lobby["canStart"], true);
        let playing = command(&mut accounts[0], &lobby, "start", None);
        assert_eq!(playing["status"], "playing");
        check_people(accounts, peers, &playing);
        for a in accounts.iter_mut().take(game.min as usize) {
            let view = snapshot(a, &playing);
            if view["status"] == "finished" {
                break;
            }
            assert_eq!(command(a, &view, "leave", None)["left"], true);
        }
    }
    let list = accounts[0].request(&games_path(channel), None).unwrap();
    assert!(
        items(&list[collection])
            .iter()
            .all(|entry| entry["id"] != id),
        "finished {} session should leave the directory",
        game.key
    )
}

#[test]
#[ignore = "uses the isolated Go and LiveKit fixtures, no physical audio"]
fn loopback_native_activities() {
    if std::env::var("DORHAM_MEDIA_TEST").as_deref() != Ok("1") {
        return;
    }
    let mut accounts = (0..4).map(|_| new_account()).collect::<Vec<_>>();
    let created = accounts[0]
        .request("/servers", Some(&post(json!({"name":"Activities QA"}))))
        .unwrap();
    let server = text(&created, "id");
    let invite = accounts[0]
        .request(
            &format!("/servers/{server}/invites"),
            Some(&post(json!({"uses":5,"hours":1}))),
        )
        .unwrap();
    for a in accounts.iter_mut().skip(1) {
        a.request("/invites/join", Some(&post(json!({"code":invite["code"]}))))
            .unwrap();
    }
    let channel = accounts[0]
        .snapshot()
        .unwrap()
        .rooms()
        .into_iter()
        .find(|r| r.voice)
        .unwrap()
        .channel;
    let mut peers = accounts
        .iter()
        .enumerate()
        .map(|(i, a)| Probe::connect(a, 440 + i as u32 * 80))
        .collect::<Vec<_>>();
    for p in &mut peers {
        p.join(&channel)
    }
    check_soundboard(&mut accounts, &peers, &channel, server);
    check_music(&mut accounts[0], &channel, peers[0].music);
    for game in arcade::GAMES {
        table(&mut accounts, &peers, &channel, server, game, false);
        if game.key == "chess" {
            table(&mut accounts, &peers, &channel, server, game, true)
        }
    }
    for p in &peers {
        p.live.send(Action::Leave)
    }
}

#[path = "music_fixture.rs"]
mod music_fixture;
