//! Opt-in test with the real local Go music worker. No URL, physical microphone
//! or output device participates. The only possible audio source in this
//! private room is the worker playing the server's synthesized starter files.
use super::{
    Api, Duration, FIXTURE, Instant, Probe, Signal, Value, check_music, items, json, music_path,
    new_account, post, text,
};
use crate::voice::Action;
use crate::worker::Event;
use std::thread::sleep;

fn send(api: &mut Api, path: &str, payload: Value) -> Value {
    assert_eq!(api.origin, FIXTURE);
    assert!(!payload["url"].is_string());
    let action = payload["action"].clone();
    assert_ne!(action, "addLink");
    api.request(path, Some(&post(payload)))
        .unwrap_or_else(|e| panic!("Fixture music action {action}: {e}"))
}
fn state(api: &mut Api, path: &str) -> Value {
    let v = api.request(path, None).expect("music state");
    assert_ne!(
        v["state"]["status"], "error",
        "Worker reported {}",
        v["state"]["message"]
    );
    v["state"].clone()
}
fn until_playing(api: &mut Api, path: &str) -> Value {
    let start = Instant::now();
    loop {
        let now = state(api, path);
        if now["status"] == "playing" {
            return now;
        }
        assert_eq!(now["status"], "buffering");
        assert!(
            start.elapsed() < Duration::from_secs(22),
            "Music worker never entered playing state"
        );
        sleep(Duration::from_millis(220));
    }
}

fn collect(peer: &Probe, frames: &mut u32) {
    while let Ok(Event::Realtime(_, event)) = peer.events.try_recv() {
        match event {
            Signal::Audio(n) => *frames = n,
            Signal::Call(call) => {
                assert!(
                    call.muted() && !call.deaf(),
                    "Fixture listeners must stay muted and listening"
                );
                assert!(
                    call.connected && call.epoch == peer.epoch,
                    "Music must not interrupt voice"
                );
            }
            Signal::Error(error) => panic!("Fixture voice error: {error}"),
            Signal::Refresh | Signal::Online(false) => panic!("Local listener disconnected"),
            _ => {}
        }
    }
}
fn listen(peers: &[Probe; 2], total: &mut [u32; 2], expected: bool) {
    let start = Instant::now();
    let mut before = *total;
    loop {
        for (i, p) in peers.iter().enumerate() {
            collect(p, &mut total[i]);
        }
        if expected && (0..2).all(|i| total[i] >= before[i] + 18) {
            return;
        }
        if !expected {
            if start.elapsed() < Duration::from_millis(820) {
                before = *total;
            }
            if start.elapsed() > Duration::from_millis(1580) {
                assert!(
                    (0..2).all(|i| total[i] <= before[i] + 2),
                    "Audio kept arriving while paused or stopped: {before:?} -> {total:?}"
                );
                return;
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(9),
            "Missing decoded music on at least one peer: {before:?} -> {total:?}"
        );
        sleep(Duration::from_millis(45))
    }
}
#[test]
#[ignore = "uses the isolated music worker, FFmpeg and loopback SFU"]
fn loopback_native_music() {
    if std::env::var("DORHAM_MUSIC_TEST").as_deref() != Ok("1") {
        return;
    }
    assert_eq!(std::env::var("DORHAM_MEDIA_TEST").as_deref(), Ok("1"));
    let mut host = new_account();
    let mut guest = new_account();
    assert_eq!(host.origin, FIXTURE);
    assert_eq!(guest.origin, FIXTURE);
    let server = host
        .request("/servers", Some(&post(json!({"name":"Local music QA"}))))
        .unwrap();
    let id = text(&server, "id");
    let invite = host
        .request(
            &format!("/servers/{id}/invites"),
            Some(&post(json!({"uses":1,"hours":1}))),
        )
        .unwrap();
    guest
        .request("/invites/join", Some(&post(json!({"code":invite["code"]}))))
        .unwrap();
    let channel = host
        .snapshot()
        .unwrap()
        .rooms()
        .into_iter()
        .find(|r| r.voice)
        .unwrap()
        .channel;
    let mut peers = [Probe::connect(&host, 440), Probe::connect(&guest, 560)];
    for p in &mut peers {
        p.join(&channel);
        assert!(
            p.music,
            "Fixture did not enable the real server music service"
        );
    }
    let path = music_path(&channel);
    check_music(&mut host, &channel, true);
    let catalog = host.request(&path, None).unwrap();
    let library = items(&catalog["library"]);
    assert_eq!(library.len(), 3);
    assert!(library.iter().all(|t| t["source"] == "library"
        && text(t, "id").starts_with("starter-")
        && t["live"] != true));
    let mut frames = [0; 2];
    for (i, p) in peers.iter().enumerate() {
        collect(p, &mut frames[i]);
    }
    assert_eq!(frames, [0, 0], "Unexpected audio before playback");
    let added = send(
        &mut host,
        &path,
        json!({"action":"add","track":"starter-rain"}),
    );
    assert_eq!(added["added"], 1);
    let first = until_playing(&mut guest, &path);
    assert_eq!(first["current"]["track"]["id"], "starter-rain");
    listen(&peers, &mut frames, true);
    send(&mut guest, &path, json!({"action":"pause"}));
    assert_eq!(state(&mut host, &path)["status"], "paused");
    listen(&peers, &mut frames, false);
    let added = send(
        &mut host,
        &path,
        json!({"action":"import","tracks":["starter-caravan","starter-sunrise"]}),
    );
    assert_eq!(added["added"], 2);
    let queued = state(&mut guest, &path);
    let to_top = json!({"action":"move","entry":queued["queue"][1]["id"],"index":0,"revision":queued["revision"]});
    send(&mut guest, &path, to_top);
    let moved = state(&mut host, &path);
    assert_eq!(moved["queue"][0]["track"]["id"], "starter-sunrise");
    send(
        &mut host,
        &path,
        json!({"action":"savePlaylist","name":"Local queue","shared":true,"collaborative":false,"queue":true,"tracks":[]}),
    );
    let shared = state(&mut guest, &path);
    let list = items(&shared["playlists"])
        .iter()
        .find(|p| p["name"] == "Local queue")
        .expect("Shared list visible to second user");
    assert_eq!(
        list["tracks"],
        json!(["starter-rain", "starter-sunrise", "starter-caravan"])
    );
    send(
        &mut host,
        &path,
        json!({"action":"deletePlaylist","playlist":list["id"]}),
    );
    send(&mut host, &path, json!({"action":"clear"}));
    assert!(items(&state(&mut guest, &path)["queue"]).is_empty());
    send(&mut host, &path, json!({"action":"undo"}));
    assert_eq!(items(&state(&mut guest, &path)["queue"]).len(), 2);
    send(&mut host, &path, json!({"action":"seek","position":1100}));
    send(
        &mut guest,
        &path,
        json!({"action":"quality","lowBandwidth":true}),
    );
    let paused = state(&mut host, &path);
    assert_eq!(paused["position"], 1100);
    assert_eq!(paused["lowBandwidth"], true);
    send(&mut guest, &path, json!({"action":"resume"}));
    let resumed = until_playing(&mut host, &path);
    listen(&peers, &mut frames, true);
    send(
        &mut host,
        &path,
        json!({"action":"skip","entry":resumed["current"]["id"]}),
    );
    let next = until_playing(&mut guest, &path);
    assert_eq!(next["current"]["track"]["id"], "starter-sunrise");
    listen(&peers, &mut frames, true);
    send(&mut guest, &path, json!({"action":"stop"}));
    let done = state(&mut host, &path);
    assert_eq!(done["status"], "idle");
    assert_eq!(done["disconnected"], true);
    assert!(done["current"].is_null());
    listen(&peers, &mut frames, false);
    for p in &peers {
        p.live.send(Action::Leave);
    }
    println!(
        "Two muted GPUI listeners decoded {frames:?} active music frames. Confirmed pause, seek, low bandwidth, skip and stop."
    );
}
