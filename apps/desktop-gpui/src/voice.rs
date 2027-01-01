//! The signaling socket, media engine and UI have independent queues. Only
//! a completed media connection counts as a connected voice session.
mod mic_mode;
use crate::{
    broadcast::{self, Broadcast, Frames},
    media::{Media, uid},
    sound::Settings,
    wire::{self, Incoming, Reply, Wire},
    worker::Event,
};
use livekit::{DisconnectReason, prelude::RoomEvent};
pub use mic_mode::MicMode;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::OnceLock,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
    time::{interval, timeout},
};

#[derive(Clone, Default)]
pub struct Call {
    pub channel: String,
    pub epoch: String,
    pub room: Value,
    pub connecting: bool,
    pub connected: bool,
    pub muted: bool,
    pub deaf: bool,
    pub restricted: bool,
    pub silenced: bool,
    pub dm: Value,
    pub speakers: HashSet<String>,
    pub(crate) reported: HashSet<String>,
    pub mic_error: String,
    pub watching: HashSet<String>,
}
/// Keep the last audible session through transport retries and channel switches.
#[derive(Default)]
pub(crate) struct SessionCue(Option<String>);
impl SessionCue {
    pub(crate) fn update(&mut self, call: &Call) -> Option<&'static str> {
        if call.connected {
            let id = if call.channel.is_empty() {
                call.dm["id"].as_str()?
            } else {
                &call.channel
            };
            if self.0.as_deref() != Some(id) {
                self.0 = Some(id.to_owned());
                return Some("join");
            }
        } else if !call.connecting && self.0.take().is_some() {
            return Some("leave");
        }
        None
    }
}
#[test]
fn session_sounds_ignore_retries_and_only_confirm_completed_switches() {
    let mut cues = SessionCue::default();
    let mut c = Call::default();
    for (channel, connected, connecting, expected) in [
        ("a", false, true, None),
        ("", false, false, None),
        ("a", true, false, Some("join")),
        ("a", true, false, None),
        ("a", false, true, None),
        ("a", true, false, None),
        ("b", false, true, None),
        ("b", true, false, Some("join")),
        ("b", false, true, None),
        ("", false, false, Some("leave")),
        ("", false, false, None),
        ("b", true, false, Some("join")),
        ("", false, false, Some("leave")),
    ] {
        c.channel = channel.into();
        c.connected = connected;
        c.connecting = connecting;
        assert_eq!(cues.update(&c), expected);
    }
}
fn participant_change(old: &Value, new: &Value, me: &str) -> &'static [&'static str] {
    fn ids(room: &Value) -> Option<HashSet<&str>> {
        room["members"]
            .as_array()?
            .iter()
            .map(|m| m["user"]["id"].as_str().filter(|id| !id.is_empty()))
            .collect()
    }
    let (Some(before), Some(after)) = (ids(old), ids(new)) else {
        return &[];
    };
    if me.is_empty() || !before.contains(me) || !after.contains(me) {
        return &[];
    }
    match (before.is_subset(&after), after.is_subset(&before)) {
        (true, true) => &[],
        (true, false) => &["join"],
        (false, true) => &["leave"],
        (false, false) => &["leave", "join"],
    }
}
#[cfg(test)]
#[test]
fn member_sounds_follow_identity_changes_only() {
    let a = json!({"members":[{"user":{"id":"a"}}]});
    let ab = json!({"members":[{"user":{"id":"a"}},{"user":{"id":"b"}}]});
    let ba = json!({"members":[{"user":{"id":"b"},"muted":true},{"user":{"id":"a"}}]});
    let ac = json!({"members":[{"user":{"id":"a"}},{"user":{"id":"c"}}]});
    assert_eq!(participant_change(&a, &ab, "a"), &["join"]);
    assert_eq!(participant_change(&ab, &a, "a"), &["leave"]);
    assert_eq!(participant_change(&ab, &ac, "a"), &["leave", "join"]);
    assert!(participant_change(&ab, &ba, "a").is_empty());
    assert!(participant_change(&ab, &ab, "a").is_empty());
    assert!(participant_change(&a, &a, "a").is_empty());
    assert!(participant_change(&ab, &a, "b").is_empty());
    assert!(participant_change(&Value::Null, &ab, "a").is_empty());
}
impl Call {
    /// Local microphone and speaker controls do not govern screen tracks.
    pub(crate) fn screen_channel_connected(&self) -> bool {
        self.connected && !self.channel.is_empty()
    }
    fn can_retry_voice(&self, epoch: &str) -> bool {
        !self.connected && !self.channel.is_empty() && !epoch.is_empty() && self.epoch == epoch
    }
    pub fn active(&self) -> bool {
        !self.channel.is_empty() || self.dm["phase"] == "active"
    }
    pub fn muted(&self) -> bool {
        self.muted || self.restricted
    }
    pub fn deaf(&self) -> bool {
        self.deaf || self.silenced
    }
    fn update(&mut self, room: Value, me: &str) {
        if room["channelId"] != self.channel {
            return;
        }
        if let Some(person) = room["members"]
            .as_array()
            .and_then(|v| v.iter().find(|m| m["user"]["id"] == me))
        {
            self.restricted = person["serverMuted"] == true;
            self.silenced = person["serverDeafened"] == true;
            if self.restricted {
                self.muted = true
            }
            if self.silenced {
                self.deaf = true;
                self.muted = true
            }
        }
        self.watching.retain(|id| {
            room["shares"]
                .as_array()
                .is_some_and(|shares| shares.iter().any(|a| a["userId"] == *id))
        });
        self.room = room;
    }
}
pub enum Action {
    #[cfg(test)]
    FixtureMicLoss,
    #[cfg(test)]
    FixtureMediaLoss,
    #[cfg(test)]
    FixtureFreezeVideo,
    Activity(String, crate::activities::Audio),
    GetAudioStats(String),
    MicMode(MicMode),
    SafetyMute,
    Speech(String, Option<crate::speech::Clip>),
    Join(String, Option<Value>),
    RetryVoice(String),
    Leave,
    Controls {
        muted: bool,
        deaf: bool,
        confirmed: bool,
    },
    Configure(Settings),
    Rpc(String, String, Value),
    Share(broadcast::Command),
    Watch(String, bool),
    Stop,
}
impl Action {
    fn cuts_microphone(&self) -> bool {
        matches!(
            self,
            Self::SafetyMute
                | Self::Stop
                | Self::Leave
                | Self::Controls { muted: true, .. }
                | Self::MicMode(MicMode::Push)
        )
    }
}
pub enum Signal {
    Meter(u32),
    MemberCue(String, &'static str),
    Online(bool),
    Refresh,
    Call(Call),
    Push(String, Value),
    Reply(String, Reply),
    Publishing(String, Option<broadcast::State>),
    Error(String),
    #[cfg(any(test, feature = "loopback-test"))]
    Audio(u32),
}
const NORMAL_CMD_CAP: usize = 256;
const OUT_PENDING_CAP: usize = 256;

struct CommandState {
    closed: bool,
    stop: bool,
    safety_mute: Option<u64>,
    leave: Option<u64>,
    stop_share: Option<u64>,
    controls: Option<(bool, bool, bool, u64)>,
    mic_mode: Option<(MicMode, u64)>,
    join: Option<(String, Option<Value>, u64)>,
    configure: Option<(Settings, u64)>,
    audio_stats: Option<(String, u64)>,
    normal: std::collections::VecDeque<(Action, u64)>,
}

impl Default for CommandState {
    fn default() -> Self {
        Self {
            closed: false,
            stop: false,
            safety_mute: None,
            leave: None,
            stop_share: None,
            controls: None,
            mic_mode: None,
            join: None,
            configure: None,
            audio_stats: None,
            normal: std::collections::VecDeque::new(),
        }
    }
}

struct CommandQueue {
    state: std::sync::Mutex<CommandState>,
    notify: tokio::sync::Notify,
    cutoff: crate::sound::Cutoff,
}

impl CommandQueue {
    fn new(cutoff: crate::sound::Cutoff) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            state: std::sync::Mutex::new(CommandState::default()),
            notify: tokio::sync::Notify::new(),
            cutoff,
        })
    }

    fn push(&self, c: Action, epoch: u64) -> Result<(), Action> {
        {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if s.closed {
                return Err(c);
            }
            match c {
                Action::Stop => {
                    if !s.stop {
                        s.stop = true;
                        self.cutoff.hold();
                    }
                }
                Action::SafetyMute => {
                    // A release supersedes an unprocessed press. Preserve an
                    // already muted control (and its separate cutoff hold).
                    if s.controls.is_some_and(|(muted, _, _, _)| !muted) {
                        s.controls = None;
                    }
                    if s.safety_mute.replace(epoch).is_none() {
                        self.cutoff.hold();
                    }
                }
                Action::Share(broadcast::Command::Stop) => {
                    s.normal.retain(|(cmd, _)| !matches!(cmd, Action::Share(_)));
                    s.stop_share = Some(epoch);
                }
                Action::Leave => {
                    s.join = None;
                    s.normal.retain(|(cmd, _)| !matches!(cmd, Action::Share(_)));
                    if s.leave.replace(epoch).is_none() {
                        self.cutoff.hold();
                    }
                }
                Action::Controls {
                    muted,
                    deaf,
                    confirmed,
                } => {
                    let prev_cut = s.controls.is_some_and(|(m, _, _, _)| m);
                    s.controls = Some((muted, deaf, confirmed, epoch));
                    if muted && !prev_cut {
                        self.cutoff.hold();
                    } else if !muted && prev_cut {
                        self.cutoff.release();
                    }
                }
                Action::MicMode(mode) => {
                    let prev_cut = s.mic_mode.is_some_and(|(m, _)| m == MicMode::Push);
                    let next_cut = mode == MicMode::Push;
                    s.mic_mode = Some((mode, epoch));
                    if next_cut && !prev_cut {
                        self.cutoff.hold();
                    } else if !next_cut && prev_cut {
                        self.cutoff.release();
                    }
                }
                Action::Join(channel, room) => {
                    s.normal.retain(|(cmd, _)| !matches!(cmd, Action::Share(_)));
                    s.join = Some((channel, room, epoch));
                }
                Action::Configure(settings) => {
                    s.configure = Some((settings, epoch));
                }
                Action::GetAudioStats(tag) => {
                    s.audio_stats = Some((tag, epoch));
                }
                other => {
                    if s.normal.len() >= NORMAL_CMD_CAP {
                        return Err(other);
                    }
                    s.normal.push_back((other, epoch));
                }
            }
        }
        self.notify.notify_one();
        Ok(())
    }

    fn is_closed(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).closed
    }

    fn try_pop(&self) -> Option<Option<(Action, u64)>> {
        self.try_pop_filtered(true)
    }

    fn try_pop_filtered(&self, allow_normal: bool) -> Option<Option<(Action, u64)>> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.stop {
            return Some(None);
        }
        if let Some(epoch) = s.safety_mute.take() {
            return Some(Some((Action::SafetyMute, epoch)));
        }
        if let Some(epoch) = s.leave.take() {
            return Some(Some((Action::Leave, epoch)));
        }
        if let Some(epoch) = s.stop_share.take() {
            return Some(Some((Action::Share(broadcast::Command::Stop), epoch)));
        }
        if let Some((muted, deaf, confirmed, epoch)) = s.controls.take() {
            return Some(Some((
                Action::Controls {
                    muted,
                    deaf,
                    confirmed,
                },
                epoch,
            )));
        }
        if let Some((mode, epoch)) = s.mic_mode.take() {
            return Some(Some((Action::MicMode(mode), epoch)));
        }
        if let Some((channel, room, epoch)) = s.join.take() {
            return Some(Some((Action::Join(channel, room), epoch)));
        }
        if let Some((settings, epoch)) = s.configure.take() {
            return Some(Some((Action::Configure(settings), epoch)));
        }
        if allow_normal && let Some(item) = s.normal.pop_front() {
            return Some(Some(item));
        }
        if let Some((tag, epoch)) = s.audio_stats.take() {
            return Some(Some((Action::GetAudioStats(tag), epoch)));
        }
        if s.closed {
            return Some(None);
        }
        None
    }

    async fn recv_filtered(&self, allow_normal: bool) -> Option<(Action, u64)> {
        loop {
            let notified = self.notify.notified();
            if let Some(item) = self.try_pop_filtered(allow_normal) {
                return item;
            }
            notified.await;
        }
    }

    fn close(&self) -> Vec<Action> {
        let dropped = {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.closed = true;
            if s.safety_mute.take().is_some() {
                self.cutoff.release();
            }
            if s.leave.take().is_some() {
                self.cutoff.release();
            }
            if s.controls.take().is_some_and(|(m, _, _, _)| m) {
                self.cutoff.release();
            }
            if s.mic_mode.take().is_some_and(|(m, _)| m == MicMode::Push) {
                self.cutoff.release();
            }
            s.join = None;
            s.configure = None;
            s.audio_stats = None;
            s.normal.drain(..).map(|(c, _)| c).collect()
        };
        self.notify.notify_waiters();
        dropped
    }
}

#[derive(Clone)]
pub struct Live {
    in_call: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub auth: watch::Sender<String>,
    stop: watch::Sender<bool>,
    pub frames: Frames,
    queue: std::sync::Arc<CommandQueue>,
}
impl Live {
    pub fn in_call(&self) -> bool {
        self.in_call.load(Ordering::Acquire)
    }
    pub fn try_send(&self, c: Action) -> Result<(), Action> {
        self.queue.push(c, broadcast::capture_epoch())
    }
    pub fn send(&self, c: Action) {
        let _ = self.try_send(c);
    }
    pub fn stop(&self) {
        self.auth.send_replace(String::new());
        self.stop.send_replace(true);
        let _ = self.queue.push(Action::Stop, broadcast::capture_epoch());
    }
    pub fn rpc(&self, tag: &str, name: &str, body: Value) -> Result<(), &'static str> {
        match self.try_send(Action::Rpc(tag.into(), name.into(), body)) {
            Ok(()) => Ok(()),
            Err(_) => Err(if self.queue.is_closed() {
                "Dorham disconnected. Try again."
            } else {
                "Connection busy. Try again."
            }),
        }
    }
}

struct OutState {
    closed: bool,
    finishing: bool,
    in_flight: bool,
    pending: std::collections::VecDeque<Signal>,
    latest_online: Option<bool>,
    latest_call: Option<Call>,
    latest_share: Option<(String, Option<broadcast::State>)>,
    latest_meter: Option<u32>,
    #[cfg(any(test, feature = "loopback-test"))]
    latest_audio: Option<u32>,
}

impl Default for OutState {
    fn default() -> Self {
        Self {
            closed: false,
            finishing: false,
            in_flight: false,
            pending: std::collections::VecDeque::new(),
            latest_online: None,
            latest_call: None,
            latest_share: None,
            latest_meter: None,
            #[cfg(any(test, feature = "loopback-test"))]
            latest_audio: None,
        }
    }
}

struct Outbox {
    state: std::sync::Mutex<OutState>,
    notify: tokio::sync::Notify,
    space: tokio::sync::Notify,
    pipe: async_channel::Sender<Event>,
    generation: u64,
}

impl Outbox {
    fn begin_next(&self) -> Option<Signal> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let next = if let Some(sig) = s.pending.pop_front() {
            Some(sig)
        } else if s.finishing {
            None
        } else if let Some(b) = s.latest_online.take() {
            Some(Signal::Online(b))
        } else if let Some(c) = s.latest_call.take() {
            Some(Signal::Call(c))
        } else if let Some((epoch, state)) = s.latest_share.take() {
            Some(Signal::Publishing(epoch, state))
        } else if let Some(m) = s.latest_meter.take() {
            Some(Signal::Meter(m))
        } else {
            #[cfg(any(test, feature = "loopback-test"))]
            {
                s.latest_audio.take().map(Signal::Audio)
            }
            #[cfg(not(any(test, feature = "loopback-test")))]
            {
                None
            }
        };
        s.in_flight = next.is_some();
        let has_space = s.pending.len() < OUT_PENDING_CAP;
        drop(s);
        if has_space {
            self.space.notify_waiters();
        }
        next
    }

    fn is_done(&self) -> bool {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.closed || (s.finishing && s.pending.is_empty())
    }

    fn close(&self) {
        {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.closed = true;
            s.finishing = true;
            s.in_flight = false;
            s.pending.clear();
            s.latest_online = None;
            s.latest_call = None;
            s.latest_share = None;
            s.latest_meter = None;
            #[cfg(any(test, feature = "loopback-test"))]
            {
                s.latest_audio = None;
            }
        }
        self.notify.notify_one();
        self.notify.notify_waiters();
        self.space.notify_waiters();
    }
}

#[derive(Clone)]
struct Out {
    in_call: std::sync::Arc<std::sync::atomic::AtomicBool>,
    box_: std::sync::Arc<Outbox>,
}

impl Out {
    fn spawn(
        pipe: async_channel::Sender<Event>,
        generation: u64,
        in_call: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> (Self, JoinHandle<()>) {
        let box_ = std::sync::Arc::new(Outbox {
            state: std::sync::Mutex::new(OutState::default()),
            notify: tokio::sync::Notify::new(),
            space: tokio::sync::Notify::new(),
            pipe,
            generation,
        });
        let drainer_box = box_.clone();
        let drainer = tokio::spawn(async move {
            loop {
                let notified = drainer_box.notify.notified();
                while let Some(sig) = drainer_box.begin_next() {
                    if drainer_box
                        .pipe
                        .send(Event::Realtime(drainer_box.generation, sig))
                        .await
                        .is_err()
                    {
                        drainer_box.close();
                        return;
                    }
                }
                if drainer_box.is_done() || drainer_box.pipe.is_closed() {
                    drainer_box.close();
                    return;
                }
                notified.await;
            }
        });
        (Self { in_call, box_ }, drainer)
    }

    fn is_saturated(&self) -> bool {
        let st = self.box_.state.lock().unwrap_or_else(|e| e.into_inner());
        !st.closed && st.pending.len() >= OUT_PENDING_CAP
    }

    async fn wait_for_space(&self) {
        loop {
            let notified = self.box_.space.notified();
            {
                let st = self.box_.state.lock().unwrap_or_else(|e| e.into_inner());
                if st.closed || self.box_.pipe.is_closed() || st.pending.len() < OUT_PENDING_CAP {
                    return;
                }
            }
            notified.await;
        }
    }

    /// Async backpressure-aware delivery for order-sensitive FIFO signals.
    /// Awaits queue space instead of dropping events when the consumer stalls.
    async fn emit(&self, mut s: Signal) {
        loop {
            let notified = self.box_.space.notified();
            match self.try_enqueue(s) {
                Ok(()) => return,
                Err(back) => {
                    s = back;
                    notified.await;
                }
            }
        }
    }

    /// Non-blocking send for O(1) coalescable signals and rare synchronous errors.
    /// Never bypasses an in-flight or pending FIFO signal.
    fn send(&self, s: Signal) {
        let _ = self.try_enqueue(s);
    }

    fn try_enqueue(&self, s: Signal) -> Result<(), Signal> {
        if let Signal::Call(call) = &s {
            self.in_call.store(
                call.active() || call.connecting || call.dm.is_object(),
                Ordering::Release,
            );
        }
        let mut wake = false;
        {
            let mut st = self.box_.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.closed || st.finishing || self.box_.pipe.is_closed() {
                return Ok(());
            }
            // Only touch `pipe.try_send` directly when NO item is in flight in the
            // drainer and `pending` is empty. This guarantees strict FIFO order.
            let can_direct = !st.in_flight && st.pending.is_empty();
            match s {
                Signal::Publishing(epoch, state) => {
                    st.latest_share = Some((epoch, state));
                    wake = true;
                }
                Signal::Meter(v) => {
                    if !can_direct
                        || st.latest_meter.is_some()
                        || self
                            .box_
                            .pipe
                            .try_send(Event::Realtime(self.box_.generation, Signal::Meter(v)))
                            .is_err()
                    {
                        st.latest_meter = Some(v);
                        wake = true;
                    }
                }
                Signal::Call(c) => {
                    if !can_direct || st.latest_call.is_some() {
                        st.latest_call = Some(c);
                        wake = true;
                    } else if let Err(async_channel::TrySendError::Full(Event::Realtime(
                        _,
                        Signal::Call(c),
                    ))) = self
                        .box_
                        .pipe
                        .try_send(Event::Realtime(self.box_.generation, Signal::Call(c)))
                    {
                        st.latest_call = Some(c);
                        wake = true;
                    }
                }
                Signal::Online(b) => {
                    if !can_direct
                        || st.latest_online.is_some()
                        || self
                            .box_
                            .pipe
                            .try_send(Event::Realtime(self.box_.generation, Signal::Online(b)))
                            .is_err()
                    {
                        st.latest_online = Some(b);
                        wake = true;
                    }
                }
                #[cfg(any(test, feature = "loopback-test"))]
                Signal::Audio(a) => {
                    if !can_direct
                        || st.latest_audio.is_some()
                        || self
                            .box_
                            .pipe
                            .try_send(Event::Realtime(self.box_.generation, Signal::Audio(a)))
                            .is_err()
                    {
                        st.latest_audio = Some(a);
                        wake = true;
                    }
                }
                fifo => {
                    if can_direct {
                        match self
                            .box_
                            .pipe
                            .try_send(Event::Realtime(self.box_.generation, fifo))
                        {
                            Ok(()) => {}
                            Err(async_channel::TrySendError::Full(Event::Realtime(_, back))) => {
                                st.pending.push_back(back);
                                wake = true;
                            }
                            Err(_) => {
                                st.closed = true;
                            }
                        }
                    } else if st.pending.len() >= OUT_PENDING_CAP {
                        return Err(fifo);
                    } else {
                        st.pending.push_back(fifo);
                        wake = true;
                    }
                }
            }
        }
        if wake {
            self.box_.notify.notify_one();
        }
        Ok(())
    }

    async fn fail_queued_rpcs(&self, dropped: Vec<Action>) {
        for cmd in dropped {
            if let Action::Rpc(tag, _, _) = cmd
                && !tag.is_empty()
            {
                self.emit(Signal::Reply(
                    tag,
                    Err("Dorham disconnected. Try again.".into()),
                ))
                .await;
            }
        }
    }

    /// Gracefully flushes all queued FIFO signals (including shutdown RPC errors)
    /// into `pipe` before stopping the single drainer task. Exits immediately if
    /// `pipe` is closed.
    async fn finish(&self, drainer: JoinHandle<()>) {
        {
            let mut s = self.box_.state.lock().unwrap_or_else(|e| e.into_inner());
            s.finishing = true;
        }
        self.box_.notify.notify_one();
        let _ = drainer.await;
    }

    fn close(&self) {
        self.box_.close();
    }

    fn pipe_closed(&self) -> bool {
        self.box_.pipe.is_closed()
    }
}
pub fn start(
    server: String,
    me: String,
    access: String,
    relay: bool,
    pipe: async_channel::Sender<Event>,
    generation: u64,
    tone: Option<u32>,
) -> Live {
    let (auth, rx) = watch::channel(access);
    let (stop, stop_rx) = watch::channel(false);
    let in_call = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let cutoff = crate::sound::Cutoff::default();
    let queue = CommandQueue::new(cutoff.clone());
    let actor_queue = queue.clone();
    let interlock = cutoff.clone();
    let feed = Frames::default();
    let frames = feed.clone();
    let actor_in_call = in_call.clone();
    std::thread::spawn(move || {
        static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
        let rt = RUNTIME.get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(3)
                .thread_name("dorham-rtc")
                .enable_all()
                .build()
                .expect("native voice runtime")
        });
        tokio::task::LocalSet::new().block_on(rt, async move {
            let (out, drainer) = Out::spawn(pipe, generation, actor_in_call);
            let (wire, events) = wire::start(server, rx, relay);
            let mut s = Actor::new(interlock, wire, me, out, tone, frames);
            s.render();
            s.run(actor_queue.clone(), events, stop_rx).await;
            let dropped = actor_queue.close();
            s.out.fail_queued_rpcs(dropped).await;
            s.out.finish(drainer).await;
        });
    });
    Live {
        in_call,
        auth,
        stop,
        frames: feed,
        queue,
    }
}
struct Actor {
    cutoff: crate::sound::Cutoff,
    mic_mode: MicMode,
    frames: Frames,
    sharing: Option<Broadcast>,
    wire: Wire,
    me: String,
    out: Out,
    tone: Option<u32>,
    settings: Settings,
    media: Option<Media>,
    connecting: Option<JoinHandle<Result<Media, String>>>,
    call: Call,
    resume: Value,
    online: bool,
    heartbeat: Option<JoinHandle<()>>,
    pulse_state: Option<watch::Sender<Value>>,
    pending: Option<PendingSignal>,
    deferred_end: Option<(Instant, Value)>,
    recovery: Recovery,
}

// Only one membership change can be current. Dropping the future on
// leave, replacement or disconnect detaches a late reply from the actor.
enum Intent {
    Join(String, Option<Value>),
    Resume,
}
struct PendingSignal {
    intent: Intent,
    reply: futures_util::future::BoxFuture<'static, wire::CheckedReply>,
}
impl PendingSignal {
    fn new(wire: &Wire, intent: Intent, event: &str, body: Value) -> Self {
        let result = wire.enqueue_checked(event, body);
        Self {
            intent,
            reply: Box::pin(async move { result?.await }),
        }
    }
}
const RECONNECT_WINDOW: Duration = Duration::from_secs(30);
#[derive(Default)]
struct Recovery {
    deadline: Option<Instant>,
    release_share: Option<Instant>,
    mic: Option<Instant>,
    media: Option<Instant>,
    resume: Option<Instant>,
    resume_failures: u8,
    reconnecting: Option<Instant>,
    failures: u32,
}
impl Recovery {
    fn start(&mut self, now: Instant) {
        self.deadline.get_or_insert(now + RECONNECT_WINDOW);
        self.resume = Some(now);
    }
    fn expired(&self, now: Instant) -> bool {
        self.deadline.is_some_and(|end| now >= end)
    }
    fn retry_resume(&mut self, now: Instant) -> bool {
        if self.resume_failures >= 3 {
            return false;
        }
        self.resume_failures += 1;
        self.resume = Some(now + Duration::from_secs(1));
        true
    }
}

fn heartbeat_valid(reply: &Reply) -> bool {
    matches!(reply, Ok(data) if data["removed"] != true)
}

fn transient_disconnect(reason: DisconnectReason) -> bool {
    use DisconnectReason::*;
    matches!(
        reason,
        UnknownReason
            | ServerShutdown
            | StateMismatch
            | JoinFailure
            | Migration
            | SignalClose
            | ConnectionTimeout
            | MediaFailure
    )
}
fn direct_ticket(data: &Value) -> Value {
    match (data["id"].as_str(), data["resumeToken"].as_str()) {
        (Some(id), Some(token))
            if !id.is_empty() && !token.is_empty() && data["phase"] == "active" =>
        {
            json!({"action":"resume","id":id,"resumeToken":token})
        }
        _ => Value::Null,
    }
}
fn voice_state(call: &Call, mic_failed: bool) -> Value {
    json!({"epoch":call.epoch,"muted":call.muted() || mic_failed,"deafened":call.deaf()})
}
fn value(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().into()
}
impl Actor {
    fn new(
        cutoff: crate::sound::Cutoff,
        wire: Wire,
        me: String,
        out: Out,
        tone: Option<u32>,
        frames: Frames,
    ) -> Self {
        Self {
            cutoff,
            wire,
            me,
            out,
            tone,
            frames,
            sharing: None,
            mic_mode: MicMode::Open,
            settings: Settings::default(),
            media: None,
            connecting: None,
            call: Call {
                muted: true,
                ..Default::default()
            },
            resume: Value::Null,
            online: false,
            heartbeat: None,
            pulse_state: None,
            pending: None,
            deferred_end: None,
            recovery: Recovery::default(),
        }
    }
    fn render(&self) {
        self.out.send(Signal::Call(self.call.clone()))
    }
    fn error(&self, e: impl Into<String>) {
        self.out.send(Signal::Error(e.into()))
    }
    fn rpc(&self, tag: String, name: String, mut data: Value) {
        if name == "dm:call" && matches!(data["action"].as_str(), Some("start" | "accept")) {
            data["recoverable"] = json!(true);
        }
        let pending = self.wire.enqueue(&name, data);
        let out = self.out.clone();
        tokio::spawn(async move {
            let r = match pending {
                Ok(reply) => reply.await,
                Err(e) => Err(e),
            };
            if !tag.is_empty() {
                out.emit(Signal::Reply(tag, r)).await;
            } else if let Err(e) = r {
                out.emit(Signal::Error(e)).await;
            }
        });
    }
    fn sync_state(&self) {
        if !self.call.channel.is_empty()
            && !self.call.epoch.is_empty()
            && self.online
            && self.recovery.resume.is_none()
        {
            let state = voice_state(&self.call, self.recovery.mic.is_some());
            if let Some(latest) = &self.pulse_state {
                latest.send_replace(state.clone());
            }
            self.rpc("voice-state".into(), "voice:state".into(), state);
        }
    }
    fn pulse(&mut self) {
        if let Some(h) = self.heartbeat.take() {
            h.abort()
        }
        if self.call.epoch.is_empty() {
            return;
        }
        let w = self.wire.clone();
        let (tx, latest) = watch::channel(voice_state(&self.call, self.recovery.mic.is_some()));
        self.pulse_state = Some(tx);
        // Queue heartbeats on the actor's thread so captured controls cannot
        // overtake a newer voice:state. A lost state write heals on the next pulse.
        self.heartbeat = Some(tokio::task::spawn_local(async move {
            let mut tick = interval(Duration::from_secs(5));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            tick.tick().await;
            loop {
                tick.tick().await;
                // The actor owns this task only for the current lease. Completing
                // it requests validation, even if the signaling socket stayed up.
                let mut state = latest.borrow().clone();
                state["eligible"] = json!(true);
                if !heartbeat_valid(&w.call("voice:heartbeat", state).await) {
                    break;
                }
            }
        }));
    }
    fn forget(&mut self) {
        self.pending = None;
        self.pulse_state = None;
        self.recovery = Recovery::default();
        self.sharing.take();
        self.frames.clear();
        if let Some(h) = self.heartbeat.take() {
            h.abort()
        }
        if let Some(h) = self.connecting.take() {
            h.abort()
        }
        if let Some(mut media) = self.media.take() {
            media.disable();
            media.mixer.deafen(true);
            tokio::task::spawn_local(media.close());
        }
        self.resume = Value::Null;
        self.call = Call {
            muted: self.call.muted,
            deaf: self.call.deaf,
            ..Default::default()
        };
    }
    async fn leave(&mut self, stop: bool) {
        let joining = matches!(
            self.pending.as_ref().map(|p| &p.intent),
            Some(Intent::Join(..))
        );
        let epoch = self.call.epoch.clone();
        let id = self.call.dm.get("id").cloned();
        let data = if self.resume.is_object() {
            self.resume.clone()
        } else {
            json!({})
        };
        let end = id.map(|id| {
            let mut end = json!({"action":"end","id":id});
            if let Some(token) = data.get("resumeToken") {
                end["resumeToken"] = token.clone();
            }
            end
        });
        if !self.online
            && let Some(body) = &end
            && body["resumeToken"].is_string()
        {
            self.deferred_end = Some((Instant::now() + RECONNECT_WINDOW, body.clone()));
        }
        self.forget();
        self.render();
        if self.online {
            let leave = async {
                if let Some(body) = end {
                    let _ = self.wire.call("dm:call", body).await;
                } else if joining || !epoch.is_empty() {
                    let _ = self
                        .wire
                        .call("voice:leave", if joining { json!({}) } else { data })
                        .await;
                }
            };
            let _ = timeout(Duration::from_millis(if stop { 1500 } else { 3000 }), leave).await;
        }
    }
    fn connect_media(&mut self) {
        let w = self.wire.clone();
        let settings = self.settings.clone();
        let channel = self.call.channel.clone();
        let direct = value(&self.call.dm, "id");
        let tone = self.tone;
        let cutoff = self.cutoff.clone();
        self.call.connecting = true;
        self.call.connected = false;
        self.connecting = Some(tokio::task::spawn_local(async move {
            let credentials = if !direct.is_empty() {
                w.call("dm:call", json!({"action":"credentials","id":direct}))
                    .await?
            } else {
                w.call("voice:sfu", json!({"channelId":channel})).await?
            };
            Media::connect(&credentials, settings, tone, cutoff)
                .await
                .map_err(|e| e.to_string())
        }));
        self.render();
    }
    fn join(&mut self, id: String, target: Option<Value>) {
        if id.is_empty() || self.call.channel == id {
            return;
        }
        if self.call.dm.is_object() {
            self.error("End your direct call before joining voice.");
            return;
        }
        let mut data = json!({"channelId":id,"eligible":true,"recoverable":true});
        if let Some(t) = &target {
            data["transferEpoch"] = t["epoch"].clone();
        }
        self.call.connecting = true;
        self.render();
        self.pending = Some(PendingSignal::new(
            &self.wire,
            Intent::Join(id, target),
            "voice:join",
            data,
        ));
    }
    fn joined(&mut self, id: String, target: Option<Value>, result: wire::CheckedReply) {
        match result {
            Ok(data) => {
                self.forget();
                self.call.channel = id;
                self.call.epoch = value(&data, "epoch");
                let transfer = target.map(|t| {
                    self.call.deaf = t["deafened"] == true;
                    t["muted"] == true || self.call.deaf
                });
                self.call.muted = self.mic_mode.channel_muted(self.call.muted, transfer);
                self.call.update(data["room"].clone(), &self.me);
                if let Some(token) = data.get("resumeToken") {
                    self.resume = json!({"channelId":self.call.channel,"epoch":self.call.epoch,"resumeToken":token});
                }
                self.sync_state();
                self.pulse();
                self.connect_media();
            }
            Err(e) => {
                self.call.connecting = false;
                if target.is_some() {
                    self.rpc("transfer".into(), "voice:transfer-target".into(), json!({}));
                }
                self.render();
                self.error(e.message)
            }
        }
    }
    fn retry_media(&mut self) {
        if let Some(task) = self.connecting.take() {
            task.abort();
        }
        if let Some(mut media) = self.media.take() {
            media.disable();
            media.mixer.deafen(true);
            tokio::task::spawn_local(media.close());
        }
        if let Some(share) = &self.sharing {
            share.interrupt();
        }
        self.frames.clear();
        self.call.connecting = true;
        self.call.connected = false;
        self.call.speakers.clear();
        self.call.reported.clear();
        self.recovery.reconnecting = None;
        self.recovery.mic = None;
        self.recovery.media =
            Some(Instant::now() + Duration::from_secs(1 << self.recovery.failures.min(3)));
        self.recovery.failures = self.recovery.failures.saturating_add(1);
        self.render();
    }

    fn expire_recovery(&mut self) -> bool {
        if !self.recovery.expired(Instant::now()) {
            return false;
        }
        self.forget();
        self.render();
        self.error("The call expired while disconnected. Rejoin or switch connection routes.");
        true
    }
    fn resume_voice(&mut self) {
        if self.expire_recovery()
            || self.pending.is_some()
            || !self.online
            || !self.resume.is_object()
        {
            return;
        }
        if let Some(task) = self.heartbeat.take() {
            task.abort();
        }
        self.recovery.start(Instant::now());
        self.call.connecting = true;
        self.call.connected = false;
        if let Some(media) = self.media.as_mut() {
            media.disable();
        }
        self.render();
        let name = if self.call.dm.is_object() {
            "dm:call"
        } else {
            "voice:resume"
        };
        self.pending = Some(PendingSignal::new(
            &self.wire,
            Intent::Resume,
            name,
            self.resume.clone(),
        ));
    }
    async fn resumed(&mut self, result: wire::CheckedReply) {
        if self.expire_recovery() {
            return;
        }
        match result {
            Ok(mut data) => {
                self.recovery.resume = None;
                self.recovery.deadline = None;
                self.recovery.resume_failures = 0;
                if self.call.dm.is_object() {
                    if data["id"] != self.call.dm["id"] || data["phase"] != "active" {
                        self.forget();
                        self.render();
                        self.error("Direct call ended during reconnection.");
                        return;
                    }
                    let ticket = direct_ticket(&data);
                    if ticket.is_object() {
                        self.resume = ticket;
                    }
                    data.as_object_mut().unwrap().remove("resumeToken");
                    self.call.dm = data;
                } else {
                    self.call.update(data["room"].clone(), &self.me);
                }
                if self.media.is_some() && self.recovery.reconnecting.is_none() {
                    self.call.connected = true;
                    self.call.connecting = false;
                }
                if let Some(media) = self.media.as_mut() {
                    media.watching.clone_from(&self.call.watching);
                    media.update_subscriptions();
                }
                self.pulse();
                if self.media.is_none() && self.connecting.is_none() {
                    self.recovery.media = None;
                    self.connect_media();
                } else {
                    self.apply().await;
                }
            }
            Err(e) if e.retryable() && self.recovery.retry_resume(Instant::now()) => {
                self.call.connected = false;
                self.call.connecting = true;
                if let Some(media) = self.media.as_mut() {
                    media.disable();
                }
                self.render();
            }
            Err(e) => {
                // Refused leases may have been kicked or transferred. Never force a fresh join.
                self.forget();
                self.rpc("transfer".into(), "voice:transfer-target".into(), json!({}));
                self.render();
                self.error(e.message)
            }
        }
    }

    fn cancel_recovery(&mut self) {
        if self
            .sharing
            .take()
            .is_some_and(|s| s.interrupted() || s.needs_stop())
        {
            self.recovery.release_share = Some(Instant::now());
        }
        self.out
            .send(Signal::Publishing(self.call.epoch.clone(), None));
    }

    async fn recover_share(&mut self) {
        if self
            .sharing
            .as_ref()
            .is_some_and(|s| s.finished() && s.needs_stop())
        {
            self.cancel_recovery();
        }
        if self
            .recovery
            .release_share
            .is_some_and(|at| Instant::now() >= at)
            && self.online
            && self.recovery.resume.is_none()
        {
            self.recovery.release_share = if broadcast::stop_share(&self.wire).await {
                None
            } else {
                Some(Instant::now() + Duration::from_secs(5))
            };
        }
        let Some(share) = self.sharing.as_ref().filter(|s| s.interrupted()) else {
            return;
        };
        if !share.recoverable() || !self.resume.is_object() {
            self.cancel_recovery();
            return;
        }
        if !share.finished()
            || !self.online
            || self.recovery.resume.is_some()
            || !self.call.screen_channel_connected()
            || self.media.is_none()
        {
            return;
        }
        if let Some((state, epoch)) = share.restart_options()
            && !state.options.selection.source.is_minimized()
            && state.options.selection.validate().is_ok()
        {
            self.start_share(state.options, epoch, state.lease);
        } else {
            self.cancel_recovery();
            self.error("Screen sharing stopped. Choose a source again.");
        }
    }

    fn start_share(&mut self, opt: broadcast::Options, capture_epoch: u64, previous_lease: Value) {
        let Some(media) = self.media.as_ref().filter(|_| {
            self.call.screen_channel_connected() && self.online && self.recovery.resume.is_none()
        }) else {
            self.out
                .send(Signal::Publishing(self.call.epoch.clone(), None));
            self.error("Connect to a voice channel before sharing.");
            return;
        };
        let out = self.out.clone();
        let epoch = self.call.epoch.clone();
        self.sharing = Some(Broadcast::start(
            media.room.local_participant(),
            self.wire.clone(),
            opt,
            previous_lease,
            self.frames.clone(),
            capture_epoch,
            move |result| match result {
                Ok(data) => out.send(Signal::Publishing(epoch.clone(), data)),
                Err(e) => out.send(Signal::Error(e)),
            },
        ));
    }

    async fn check_audio(&mut self) {
        let now = Instant::now();
        if self.expire_recovery() {
            return;
        }
        if self.online
            && self.pending.is_none()
            && self.heartbeat.as_ref().is_some_and(JoinHandle::is_finished)
        {
            self.heartbeat.take();
            if self.resume.is_object() {
                self.resume_voice();
            } else {
                self.forget();
                self.render();
                self.error("Voice connection ended. Select the channel to rejoin.");
            }
            return;
        }
        if self.online && self.pending.is_none() && self.recovery.resume.is_some_and(|at| now >= at)
        {
            self.resume_voice();
            return;
        }
        if self.online && self.recovery.resume.is_none() {
            if self.recovery.reconnecting.is_some_and(|at| now >= at) {
                self.retry_media();
                return;
            }
            if self.recovery.media.is_some_and(|at| now >= at)
                && self.call.active()
                && self.connecting.is_none()
            {
                self.recovery.media = None;
                self.connect_media();
                return;
            }
        }
        if let Some(error) = self.media.as_mut().and_then(Media::check_output) {
            self.error(error);
        }
        if let Some(error) = self.media.as_mut().and_then(Media::mic_failure) {
            if let Some(m) = &mut self.media {
                m.discard_mic().await;
            }
            if !self.call.muted() {
                self.call.mic_error = error;
                self.recovery.mic = Some(Instant::now() + Duration::from_secs(1));
                self.sync_state();
                self.render();
            }
        }
        if self.online
            && self.call.connected
            && self.recovery.resume.is_none()
            && self.recovery.mic.is_some_and(|at| now >= at)
            && !self.cutoff.active()
        {
            self.apply().await;
        }
    }

    async fn apply(&mut self) {
        if let Some(media) = self.media.as_mut() {
            media.mixer.deafen(self.call.deaf());
            if !self.online || self.recovery.resume.is_some() {
                media.disable();
                self.render();
                return;
            }
            if self.call.restricted || self.call.silenced {
                media.discard_mic().await;
            }
            if let Err(e) = media.set_muted(self.call.muted()).await {
                self.recovery.mic = Some(Instant::now() + Duration::from_secs(3));
                self.call.mic_error = e.to_string();
                media.discard_mic().await;
            } else {
                self.recovery.mic = None;
                self.call.mic_error.clear();
            }
        }
        self.sync_state();
        self.render();
    }
    async fn command(&mut self, c: Action, capture_epoch: u64) {
        match c {
            #[cfg(test)]
            Action::FixtureMicLoss => {
                assert!(self.tone.is_some());
                self.media.as_mut().unwrap().fixture_mic_loss();
            }
            #[cfg(test)]
            Action::FixtureMediaLoss => {
                assert!(self.tone.is_some());
                self.event(RoomEvent::Disconnected {
                    reason: DisconnectReason::MediaFailure,
                })
                .await;
            }
            #[cfg(test)]
            Action::FixtureFreezeVideo => {
                assert!(self.tone.is_some());
                self.media.as_mut().unwrap().fixture_freeze_video();
            }
            Action::GetAudioStats(id) => {
                if let Some(media) = &self.media {
                    let room = media.room.clone();
                    let out = self.out.clone();
                    tokio::task::spawn_local(async move {
                        let loss = crate::connection::voice_loss(room).await;
                        out.emit(Signal::Reply(format!("loss/{id}"), Ok(loss)))
                            .await;
                    });
                }
            }
            Action::Join(id, target) => self.join(id, target),
            Action::RetryVoice(epoch) => {
                if self.online
                    && self.call.can_retry_voice(&epoch)
                    && self.connecting.is_none()
                    && self.resume.is_object()
                {
                    if self.media.is_some() {
                        self.retry_media();
                    }
                    self.recovery.media = None;
                    self.resume_voice();
                }
            }
            Action::Leave => self.leave(false).await,
            Action::Controls {
                muted,
                deaf,
                confirmed,
            } => {
                if !muted && !broadcast::capture_allowed(capture_epoch) {
                    return;
                }
                if !muted && self.call.restricted {
                    self.error("A moderator has muted your microphone.");
                    return;
                }
                if !muted && (deaf || self.call.silenced) && !confirmed {
                    self.error("Confirm before speaking while deafened.");
                    return;
                }
                self.call.deaf = deaf;
                self.call.muted = muted;
                self.apply().await;
            }
            Action::Activity(epoch, audio) => {
                if let Some(media) = &self.media
                    && self.call.connected
                    && !self.call.deaf()
                    && epoch == self.call.epoch
                    && !epoch.is_empty()
                {
                    media.mixer.activity(audio)
                }
            }
            Action::Speech(epoch, clip) => {
                if let Some(media) = &self.media
                    && (clip.is_none()
                        || self.call.connected && !self.call.deaf() && epoch == self.call.epoch)
                {
                    media.mixer.speech(clip)
                }
            }
            Action::MicMode(mode) => {
                self.mic_mode = mode;
                if mode.requires_hold() && !self.call.muted {
                    self.call.muted = true;
                    self.apply().await;
                }
            }
            Action::SafetyMute => {
                if !self.call.muted {
                    self.call.muted = true;
                    self.apply().await;
                }
            }
            Action::Configure(settings) => {
                let reapply = self.settings.requires_capture_restart(&settings)
                    || self.settings.output != settings.output;
                self.settings = settings.clone();
                if let Some(media) = &mut self.media
                    && let Err(e) = media.configure(settings).await
                {
                    self.error(e.to_string())
                }
                if reapply {
                    self.apply().await;
                }
            }
            Action::Rpc(tag, name, body) => self.rpc(tag, name, body),
            Action::Share(c) => match c {
                broadcast::Command::Start(opt) => {
                    if self
                        .sharing
                        .as_ref()
                        .is_some_and(|s| !s.finished() || s.interrupted())
                    {
                        self.error("The previous share is still active.");
                        return;
                    }
                    if self.recovery.release_share.is_some()
                        || self.sharing.as_ref().is_some_and(Broadcast::needs_stop)
                    {
                        self.recover_share().await;
                        if self.recovery.release_share.is_some() {
                            self.error("Wait for the current share change to finish.");
                            return;
                        }
                    }
                    self.start_share(opt, capture_epoch, Value::Null);
                }
                broadcast::Command::Stop
                    if self
                        .sharing
                        .as_ref()
                        .is_none_or(|s| s.interrupted() || s.finished()) =>
                {
                    self.cancel_recovery();
                }
                _ if self.sharing.as_ref().is_some_and(|s| s.interrupted()) => {
                    self.cancel_recovery();
                    self.error("Sharing was interrupted. Select the source again.");
                }
                command => {
                    if !self.sharing.as_ref().is_some_and(|s| s.change(command)) {
                        self.error("Wait for the current share change to finish.")
                    }
                }
            },
            Action::Watch(id, on) => {
                if on {
                    if self.call.watching.len() >= 3 && !self.call.watching.contains(&id) {
                        self.error("You can watch up to three streams.");
                        return;
                    }
                    if id == self.me
                        || !self.call.room["shares"]
                            .as_array()
                            .is_some_and(|s| s.iter().any(|a| a["userId"] == id))
                    {
                        self.error("This share has ended.");
                        return;
                    }
                    self.call.watching.insert(id);
                } else {
                    self.call.watching.remove(&id);
                }
                if let Some(m) = &mut self.media {
                    m.watching = self.call.watching.clone();
                    m.update_subscriptions();
                }
                self.render();
            }
            Action::Stop => {}
        }
    }
    async fn incoming(&mut self, c: Incoming) {
        match c {
            Incoming::Up => {
                self.online = true;
                self.out.send(Signal::Online(true));
                if let Some((until, body)) = self.deferred_end.take()
                    && Instant::now() < until
                {
                    self.rpc(String::new(), "dm:call".into(), body);
                }
                if self.resume.is_object() {
                    self.resume_voice();
                } else {
                    self.rpc("transfer".into(), "voice:transfer-target".into(), json!({}));
                }
            }
            Incoming::Down => {
                self.online = false;
                let joining = matches!(
                    self.pending.take().map(|p| p.intent),
                    Some(Intent::Join(..))
                );
                if joining && !self.resume.is_object() {
                    self.call.connecting = false;
                    self.render();
                    self.error("Connection lost while joining voice. Select the channel again.");
                }
                if self.resume.is_object() {
                    self.call.connected = false;
                    self.call.connecting = true;
                    self.render();
                    self.recovery.start(Instant::now());
                    if let Some(m) = self.media.as_mut() {
                        m.disable();
                    }
                }
                if self.resume.is_object() && self.connecting.is_some() {
                    self.retry_media();
                }
                if let Some(share) = &self.sharing {
                    share.interrupt();
                }
                self.out.send(Signal::Online(false));
                if let Some(h) = self.heartbeat.take() {
                    h.abort()
                }
                if self.call.dm.is_object() && !self.resume.is_object() {
                    self.forget();
                    self.render()
                }
            }
            Incoming::Reauth => self.out.send(Signal::Refresh),
            Incoming::Push(name, data) => match name.as_str() {
                "voice:removed" if data["epoch"] == self.call.epoch => {
                    self.forget();
                    self.render();
                    self.error("Your voice session ended or moved to another device.")
                }
                "voice:room" if data["channelId"] == self.call.channel => {
                    let old = (self.call.muted(), self.call.deaf());
                    // Only live room events can signal peers. Initial join and resume
                    // snapshots establish a baseline without replaying everyone.
                    if self.online
                        && self.call.connected
                        && !self.call.channel.is_empty()
                        && !self.call.deaf()
                    {
                        for &cue in participant_change(&self.call.room, &data, &self.me) {
                            self.out
                                .emit(Signal::MemberCue(self.call.epoch.clone(), cue))
                                .await;
                        }
                    }
                    self.call.update(data, &self.me);
                    if let Some(m) = self.media.as_mut()
                        && m.watching != self.call.watching
                    {
                        m.watching = self.call.watching.clone();
                        m.update_subscriptions();
                    }
                    if old != (self.call.muted(), self.call.deaf()) {
                        self.apply().await
                    } else {
                        self.render()
                    }
                }
                "voice:move" => self.join(value(&data, "channelId"), None),
                "dm:call-state" => match data["phase"].as_str() {
                    Some("ended") if data["id"] == self.call.dm["id"] => {
                        self.forget();
                        self.render()
                    }
                    Some("active") => {
                        self.forget();
                        self.resume = direct_ticket(&data);
                        let mut data = data;
                        data.as_object_mut().unwrap().remove("resumeToken");
                        self.call.dm = data;
                        self.call.muted |= self.mic_mode != MicMode::Open;
                        self.connect_media();
                    }
                    Some("incoming" | "outgoing") => {
                        self.call.dm = data;
                        self.render()
                    }
                    _ => {}
                },
                _ => self.out.emit(Signal::Push(name, data)).await,
            },
        }
    }
    async fn event(&mut self, event: RoomEvent) {
        if let Some(m) = &mut self.media {
            m.handle(&event);
        }
        match event {
            RoomEvent::ActiveSpeakersChanged { speakers } => {
                self.call.reported = speakers
                    .iter()
                    .map(|p| uid(&p.identity().to_string()).to_owned())
                    .collect();
                self.render();
            }
            RoomEvent::Disconnected { reason }
                if self.resume.is_object() && transient_disconnect(reason) =>
            {
                self.retry_media();
            }
            RoomEvent::Disconnected { .. } => {
                self.leave(false).await;
                self.error("Voice connection ended. Select the channel to rejoin.");
            }
            RoomEvent::Reconnecting => {
                if self.resume.is_object() {
                    self.recovery
                        .reconnecting
                        .get_or_insert_with(|| Instant::now() + Duration::from_secs(15));
                }
                self.call.connecting = true;
                self.call.connected = false;
                self.render()
            }
            RoomEvent::Reconnected => {
                self.recovery.reconnecting = None;
                self.call.connected = self.online && self.recovery.resume.is_none();
                self.call.connecting = !self.call.connected;
                self.apply().await;
            }
            _ => {}
        }
    }
    async fn run(
        &mut self,
        cmds: std::sync::Arc<CommandQueue>,
        mut events: mpsc::Receiver<Incoming>,
        mut stop: watch::Receiver<bool>,
    ) {
        let mut tick = interval(Duration::from_millis(250));
        let mut screen_check = interval(Duration::from_secs(2));
        let mut activity = interval(Duration::from_millis(80));
        let mut last_level = 0;
        let mut last_renew = Instant::now() - Duration::from_secs(60);
        loop {
            if *stop.borrow() {
                break;
            }
            tokio::select! {
                changed = stop.changed() => {
                    if changed.is_err() || *stop.borrow() {
                        break;
                    }
                }
                c = cmds.recv_filtered(!self.out.is_saturated()) => match c {
                    None | Some((Action::Stop, _)) => break,
                    Some((c, epoch)) => {
                        let cut = c.cuts_microphone();
                        self.command(c, epoch).await;
                        if cut { self.cutoff.release() }
                    }
                },
                c = events.recv(), if !self.out.is_saturated() => if let Some(c)=c{
                    if matches!(c,Incoming::Reauth){
                        if last_renew.elapsed()<Duration::from_secs(30){continue}
                        last_renew=Instant::now()
                    }
                    self.incoming(c).await
                }else{break},
                _ = self.out.wait_for_space(), if self.out.is_saturated() => {},
                reply=async{self.pending.as_mut().unwrap().reply.as_mut().await},if self.pending.is_some()=>{
                    match self.pending.take().unwrap().intent {
                        Intent::Join(id,target) => self.joined(id, target, reply),
                        Intent::Resume => self.resumed(reply).await,
                    }
                }
                data=async{self.connecting.as_mut().unwrap().await},if self.connecting.is_some()=>{
                    self.connecting=None;
                    match data{
                        Ok(Ok(mut media))=>{
                            media.frames=self.frames.clone();media.watching=self.call.watching.clone();media.update_subscriptions();
                            if media.settings!=self.settings && let Err(e)=media.configure(self.settings.clone()).await{self.error(e.to_string())}
                            self.recovery.failures=0;
                            self.media=Some(media);
                            self.call.connected=self.online && self.recovery.resume.is_none();
                            self.call.connecting=!self.call.connected;
                            self.apply().await;
                        }
                        other=>{
                            let msg=match other{Ok(Err(e))=>e,_=>"Voice engine closed unexpectedly".into()};
                            if self.resume.is_object() && self.recovery.failures < 6 {
                                self.retry_media();
                            } else {self.leave(false).await;self.error(msg);}
                        }
                    }
                }
                ev=async{self.media.as_mut().unwrap().events.recv().await}, if self.media.is_some()=>match ev{
                    Some(e)=>self.event(e).await,
                    None if self.resume.is_object()=> self.retry_media(),
                    None=>{self.leave(false).await;self.error("Voice engine disconnected.")}
                },
                _=activity.tick()=>{
                    if let Some(m) = &self.media {
                        let mut active = self.call.reported.clone();
                        let muted = self.call.muted() || self.cutoff.active();
                        active.extend(m.mixer.recent(&self.me, muted));
                        if muted { active.remove(&self.me); }
                        if active != self.call.speakers {
                            self.call.speakers = active;
                            self.render();
                        }
                    }
                }
                _=screen_check.tick()=>{
                    if let Some(m)=&mut self.media && !m.watching.is_empty(){m.update_subscriptions()}
                }
                _=tick.tick()=>{
                    if self.out.pipe_closed(){break}
                    let level=self.media.as_ref().and_then(|m|m.mic.as_ref())
                        .filter(|_|!self.call.muted()&&!self.cutoff.active())
                        .map(|mic|mic.level.load(Ordering::Relaxed)).unwrap_or_default();
                    if last_level!=level{last_level=level;self.out.send(Signal::Meter(level))}
                    self.check_audio().await;
                    self.recover_share().await;
                    #[cfg(any(test,feature="loopback-test"))]
                    if let Some(m)=&self.media && self.tone.is_some(){
                        self.out.send(Signal::Audio(m.mixer.received.load(Ordering::Relaxed)));
                    }
                }
            }
        }
        if let Some(job) = self.connecting.take() {
            job.abort();
        }
        if let Some(job) = self.heartbeat.take() {
            job.abort();
        }
        let media = self.media.take();
        if let Some(mut m) = media {
            m.disable();
            m.mixer.deafen(true);
            let _ = timeout(Duration::from_secs(2), m.close()).await;
        }
        self.leave(true).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_click_cannot_rejoin_after_leave_kick_or_transfer() {
        let mut call = Call {
            channel: "room".into(),
            epoch: "old".into(),
            ..Default::default()
        };
        assert!(call.can_retry_voice("old"));
        call.connected = true;
        assert!(!call.can_retry_voice("old"));
        call.connected = false;
        call.epoch = "new".into();
        assert!(!call.can_retry_voice("old"));
        assert!(!Call::default().can_retry_voice("old"));
    }
    #[test]
    fn heartbeat_loss_requires_lease_validation() {
        assert!(heartbeat_valid(&Ok(json!({"room":{}}))));
        assert!(!heartbeat_valid(&Ok(json!({"removed":true}))));
        assert!(!heartbeat_valid(&Err(
            "Voice session is no longer active.".into()
        )));
        assert!(!heartbeat_valid(&Err("The room did not respond.".into())));
    }
    #[test]
    fn temporary_resume_failures_are_bounded() {
        let now = Instant::now();
        let mut recovery = Recovery::default();
        for _ in 0..3 {
            assert!(recovery.retry_resume(now));
            assert_eq!(recovery.resume.take(), Some(now + Duration::from_secs(1)));
        }
        assert!(!recovery.retry_resume(now));
        assert!(recovery.resume.is_none());
    }
    #[tokio::test]
    async fn actor_processes_safety_commands_without_a_membership_reply() {
        let (pipe, _rx) = async_channel::bounded(32);
        let (out, drainer) = Out::spawn(pipe, 1, Default::default());
        let (_tx, auth) = watch::channel(String::new());
        let (wire, _events) = wire::start(String::new(), auth, false);
        let mut actor = Actor::new(
            Default::default(),
            wire,
            "me".into(),
            out,
            None,
            Default::default(),
        );
        actor.online = true;
        actor.call.muted = false;
        actor.join("a".into(), None);
        assert!(actor.pending.is_some());
        actor.command(Action::SafetyMute, 0).await;
        assert!(actor.call.muted);
        actor.incoming(Incoming::Down).await;
        assert!(actor.pending.is_none());
        assert!(!actor.out.in_call.load(Ordering::Acquire));
        actor.call.dm = json!({"id":"dm","phase":"active"});
        actor.resume = json!({"action":"resume","id":"dm","resumeToken":"token"});
        actor.incoming(Incoming::Down).await;
        assert!(actor.call.connecting);
        assert!(actor.out.in_call.load(Ordering::Acquire));
        actor.incoming(Incoming::Up).await;
        assert!(matches!(
            actor.pending.as_ref().map(|p| &p.intent),
            Some(Intent::Resume)
        ));
        actor.recovery.deadline = Some(Instant::now());
        actor.check_audio().await;
        assert!(actor.pending.is_none());
        assert!(!actor.call.active());
        assert!(!actor.out.in_call.load(Ordering::Acquire));
        actor.out.finish(drainer).await;
    }
    #[test]
    fn repeated_disconnects_never_extend_the_call_deadline() {
        let now = Instant::now();
        let mut recovery = Recovery::default();
        recovery.start(now);
        recovery.start(now + Duration::from_secs(29));
        assert!(!recovery.expired(now + Duration::from_secs(29)));
        assert!(recovery.expired(now + Duration::from_secs(30)));
    }
    #[test]
    fn dm_resume_only_for_active_calls_with_per_user_proof() {
        let mut dm = json!({"id":"private","phase":"incoming","resumeToken":"token"});
        assert!(direct_ticket(&dm).is_null());
        dm["phase"] = json!("active");
        assert_eq!(
            direct_ticket(&dm),
            json!({"action":"resume","id":"private","resumeToken":"token"})
        );
        dm["resumeToken"] = Value::Null;
        assert!(direct_ticket(&dm).is_null());
    }
    #[test]
    fn heartbeat_reconciles_effective_controls_only_for_the_current_epoch() {
        let mut call = Call {
            epoch: "one".into(),
            ..Default::default()
        };
        assert_eq!(
            voice_state(&call, true),
            json!({"epoch":"one","muted":true,"deafened":false})
        );
        call.epoch = "two".into();
        call.restricted = true;
        call.silenced = true;
        assert_eq!(
            voice_state(&call, false),
            json!({"epoch":"two","muted":true,"deafened":true})
        );
    }
    #[test]
    fn only_recover_transient_disconnects() {
        use DisconnectReason::*;
        assert!(transient_disconnect(MediaFailure));
        assert!(transient_disconnect(SignalClose));
        assert!(!transient_disconnect(ParticipantRemoved));
        assert!(!transient_disconnect(DuplicateIdentity));
        assert!(!transient_disconnect(ClientInitiated));
    }
    #[test]
    fn self_mute_and_deafen_never_disable_screen_sharing() {
        let mut call = Call {
            connected: true,
            channel: "voice".into(),
            ..Default::default()
        };
        for (muted, deaf) in [(false, false), (true, false), (true, true), (false, true)] {
            call.muted = muted;
            call.deaf = deaf;
            assert!(call.screen_channel_connected());
        }
        call.connected = false;
        assert!(!call.screen_channel_connected());
        call.connected = true;
        call.channel.clear();
        assert!(!call.screen_channel_connected());
    }
    #[test]
    fn moderation_always_wins() {
        let mut c = Call {
            channel: "c".into(),
            ..Default::default()
        };
        let room = json!({"channelId":"c","members":[{"user":{"id":"a"},"serverMuted":true,"serverDeafened":true}]});
        c.update(room, "a");
        assert!(c.deaf() && c.muted() && c.restricted && c.silenced);
        c.update(
            json!({"channelId":"c","members":[{"user":{"id":"a"}}]}),
            "a",
        );
        assert!(c.deaf() && c.muted() && !c.restricted && !c.silenced);
    }

    #[test]
    fn stop_share_bypasses_congestion_and_cancels_pending_changes() {
        let queue = CommandQueue::new(crate::sound::Cutoff::default());
        assert!(
            queue
                .push(Action::Share(broadcast::Command::Still(true)), 0)
                .is_ok()
        );
        for i in 1..NORMAL_CMD_CAP {
            assert!(
                queue
                    .push(Action::Rpc(i.to_string(), "ping".into(), json!({})), 0)
                    .is_ok()
            );
        }
        assert!(
            queue
                .push(Action::Share(broadcast::Command::Stop), 1)
                .is_ok()
        );
        assert!(matches!(
            queue.try_pop_filtered(false),
            Some(Some((Action::Share(broadcast::Command::Stop), 1)))
        ));
        assert!(matches!(queue.try_pop(), Some(Some((Action::Rpc(..), _)))));
    }

    #[test]
    fn push_release_supersedes_a_queued_press_but_allows_a_fresh_press() {
        let cutoff = crate::sound::Cutoff::default();
        let q = CommandQueue::new(cutoff.clone());
        let press = || Action::Controls {
            muted: false,
            deaf: false,
            confirmed: false,
        };
        assert!(q.push(press(), 0).is_ok());
        assert!(q.push(Action::SafetyMute, 0).is_ok());
        assert!(cutoff.active());
        assert!(matches!(q.try_pop(), Some(Some((Action::SafetyMute, _)))));
        cutoff.release();
        assert!(!cutoff.active());
        assert!(q.try_pop().is_none());
        assert!(q.push(press(), 0).is_ok());
        assert!(matches!(
            q.try_pop(),
            Some(Some((Action::Controls { muted: false, .. }, _)))
        ));
    }

    #[test]
    fn leave_cancels_only_earlier_joins() {
        let q = CommandQueue::new(Default::default());
        assert!(q.push(Action::Join("old".into(), None), 0).is_ok());
        assert!(q.push(Action::Leave, 0).is_ok());
        assert!(matches!(q.try_pop(), Some(Some((Action::Leave, _)))));
        assert!(q.try_pop().is_none());
        assert!(q.push(Action::Leave, 0).is_ok());
        assert!(q.push(Action::Join("new".into(), None), 0).is_ok());
        assert!(matches!(q.try_pop(), Some(Some((Action::Leave, _)))));
        assert!(matches!(q.try_pop(), Some(Some((Action::Join(id, _), _))) if id == "new"));
    }

    #[tokio::test]
    async fn newer_snapshot_cannot_overtake_a_buffered_snapshot() {
        // Current-thread runtime: don't yield to the drainer until both updates arrive.
        let (pipe, rx) = async_channel::bounded(1);
        let (out, drainer) = Out::spawn(pipe, 1, Default::default());
        out.send(Signal::Meter(1));
        out.send(Signal::Online(false));
        out.send(Signal::Call(Call::default()));
        out.send(Signal::Meter(2));
        rx.try_recv().unwrap();
        out.send(Signal::Online(true));
        out.send(Signal::Call(Call {
            connected: true,
            ..Default::default()
        }));
        out.send(Signal::Meter(3));
        assert!(rx.try_recv().is_err());
        assert!(matches!(out.box_.begin_next(), Some(Signal::Online(true))));
        assert!(matches!(out.box_.begin_next(), Some(Signal::Call(c)) if c.connected));
        assert!(matches!(out.box_.begin_next(), Some(Signal::Meter(3))));
        assert!(out.box_.begin_next().is_none());
        out.close();
        drainer.await.unwrap();
    }

    #[test]
    fn critical_commands_never_drop_and_normal_queue_never_evicts_older_items() {
        for _ in 0..10 {
            let cutoff = crate::sound::Cutoff::default();
            let queue = CommandQueue::new(cutoff.clone());
            // Fill normal FIFO queue to capacity; older commands must never be evicted.
            for i in 0..NORMAL_CMD_CAP {
                assert!(
                    queue
                        .push(Action::Rpc(format!("t{i}"), "ping".into(), json!({})), 0)
                        .is_ok()
                );
            }
            // Excess normal command is explicitly rejected instead of evicting t0.
            assert!(
                queue
                    .push(Action::Rpc("overflow".into(), "ping".into(), json!({})), 0)
                    .is_err()
            );
            // Coalescable Configure/GetAudioStats/Join and critical SafetyMute/Leave still succeed.
            assert!(
                queue
                    .push(Action::GetAudioStats("latest".into()), 0)
                    .is_ok()
            );
            assert!(queue.push(Action::SafetyMute, 0).is_ok());
            assert!(queue.push(Action::Leave, 0).is_ok());
            assert!(
                cutoff.active(),
                "cutoff must remain held for pending critical commands"
            );
            assert!(matches!(
                queue.try_pop(),
                Some(Some((Action::SafetyMute, _)))
            ));
            cutoff.release();
            assert!(matches!(queue.try_pop(), Some(Some((Action::Leave, _)))));
            cutoff.release();
            assert!(
                !cutoff.active(),
                "cutoff must be balanced after draining critical commands"
            );
            // Verify first queued normal command is still t0 (zero silent eviction).
            let mut normal_count = 0;
            let mut first_tag = None;
            while let Some(Some((cmd, _))) = queue.try_pop() {
                if let Action::Rpc(tag, _, _) = cmd {
                    if first_tag.is_none() {
                        first_tag = Some(tag);
                    }
                    normal_count += 1;
                }
            }
            assert_eq!(first_tag.as_deref(), Some("t0"));
            assert_eq!(normal_count, NORMAL_CMD_CAP);
            queue.close();
            assert!(queue.push(Action::SafetyMute, 0).is_err());
            assert!(!cutoff.active());
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 3)]
    async fn outbox_preserves_fifo_order_1000x_even_with_in_flight_drainer() {
        for pause in [false, true] {
            for iter in 0..1000u32 {
                let (pipe, rx) = async_channel::bounded(1024);
                let (out, drainer) = Out::spawn(
                    pipe,
                    1,
                    std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                );
                for i in 0..1025u32 {
                    out.send(Signal::Push("m".into(), json!(i)));
                }
                if pause {
                    // Wait until drainer has popped 1024 and is blocked in pipe.send(1024).await.
                    while !out.box_.state.lock().unwrap().pending.is_empty() {
                        tokio::task::yield_now().await;
                    }
                    tokio::time::sleep(Duration::from_micros(100)).await;
                }
                rx.try_recv().unwrap();
                out.send(Signal::Push("m".into(), json!(1025u32)));
                let mut last = Vec::new();
                for _ in 0..1025 {
                    let Event::Realtime(_, Signal::Push(_, v)) =
                        timeout(Duration::from_secs(2), rx.recv())
                            .await
                            .expect("drainer must deliver pending FIFO signal")
                            .unwrap()
                    else {
                        continue;
                    };
                    let n = v.as_u64().unwrap() as u32;
                    if n >= 1024 {
                        last.push(n);
                    }
                }
                assert_eq!(
                    last,
                    vec![1024, 1025],
                    "FIFO race at pause={pause} iter={iter}: {last:?}"
                );
                out.close();
                let _ = timeout(Duration::from_secs(1), drainer).await;
            }
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 3)]
    async fn outbox_async_backpressure_delivers_all_5024_events_with_zero_loss_and_one_drainer() {
        for _ in 0..10 {
            let (pipe, rx) = async_channel::bounded(1024);
            let (out, drainer) = Out::spawn(
                pipe,
                1,
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            );
            let tasks_before = tokio::runtime::Handle::current()
                .metrics()
                .num_alive_tasks();
            let producer_out = out.clone();
            let producer = tokio::spawn(async move {
                for i in 0..5024u32 {
                    producer_out.emit(Signal::Push("m".into(), json!(i))).await;
                }
            });
            // Let producer hit backpressure against stalled receiver.
            tokio::time::sleep(Duration::from_millis(5)).await;
            let tasks_mid = tokio::runtime::Handle::current()
                .metrics()
                .num_alive_tasks();
            assert!(
                tasks_mid <= tasks_before + 1,
                "no per-event task spawning (before={tasks_before}, mid={tasks_mid})"
            );
            assert!(
                out.box_.state.lock().unwrap().pending.len() <= OUT_PENDING_CAP,
                "pending buffer must stay strictly bounded"
            );
            // Now drain all 5,024 events and verify zero loss and zero inversions.
            let mut received = 0u32;
            for expected in 0..5024u32 {
                let Event::Realtime(_, Signal::Push(_, v)) =
                    timeout(Duration::from_secs(2), rx.recv())
                        .await
                        .expect("must receive every backpressured event")
                        .unwrap()
                else {
                    panic!("unexpected signal");
                };
                assert_eq!(v.as_u64().unwrap() as u32, expected);
                received += 1;
            }
            producer.await.unwrap();
            assert_eq!(received, 5024);
            out.close();
            let _ = timeout(Duration::from_secs(1), drainer).await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 3)]
    async fn outbox_async_reply_backpressure_delivers_all_5024_replies_with_zero_loss_and_no_refresh()
     {
        for _ in 0..10 {
            let (pipe, rx) = async_channel::bounded(1024);
            let (out, drainer) = Out::spawn(
                pipe,
                1,
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            );
            let tasks_before = tokio::runtime::Handle::current()
                .metrics()
                .num_alive_tasks();
            let producer_out = out.clone();
            let producer = tokio::spawn(async move {
                for i in 0..5024u32 {
                    producer_out
                        .emit(Signal::Reply(format!("r{i}"), Ok(json!(i))))
                        .await;
                }
            });
            tokio::time::sleep(Duration::from_millis(5)).await;
            let tasks_mid = tokio::runtime::Handle::current()
                .metrics()
                .num_alive_tasks();
            assert!(
                tasks_mid <= tasks_before + 1,
                "no per-reply task spawning (before={tasks_before}, mid={tasks_mid})"
            );
            assert!(
                out.box_.state.lock().unwrap().pending.len() <= OUT_PENDING_CAP,
                "pending buffer must stay strictly bounded"
            );
            let mut received = 0u32;
            let mut refresh = 0u32;
            for expected in 0..5024u32 {
                let Event::Realtime(_, sig) = timeout(Duration::from_secs(2), rx.recv())
                    .await
                    .expect("must receive every backpressured reply")
                    .unwrap()
                else {
                    panic!("unexpected event");
                };
                match sig {
                    Signal::Reply(tag, Ok(v)) => {
                        assert_eq!(tag, format!("r{expected}"));
                        assert_eq!(v.as_u64().unwrap() as u32, expected);
                        received += 1;
                    }
                    Signal::Refresh => refresh += 1,
                    _ => panic!("unexpected signal"),
                }
            }
            producer.await.unwrap();
            assert_eq!(received, 5024);
            assert_eq!(refresh, 0);
            out.close();
            let _ = timeout(Duration::from_secs(1), drainer).await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 3)]
    async fn live_rpc_reports_saturation_and_shutdown_explicitly_without_losing_safety_controls() {
        for _ in 0..10 {
            let cutoff = crate::sound::Cutoff::default();
            let queue = CommandQueue::new(cutoff.clone());
            let (auth, _) = watch::channel(String::new());
            let (stop, _) = watch::channel(false);
            let live = Live {
                in_call: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                auth,
                stop,
                frames: Frames::default(),
                queue: queue.clone(),
            };
            for i in 0..NORMAL_CMD_CAP {
                assert_eq!(live.rpc(&format!("r{i}"), "ping", json!(i)), Ok(()));
            }
            // 257th RPC must fail explicitly instead of being silently dropped.
            assert_eq!(
                live.rpc("overflow", "ping", json!(NORMAL_CMD_CAP)),
                Err("Connection busy. Try again.")
            );
            // Critical safety controls must still succeed and preempt normal RPCs even
            // while normal dequeue is paused for output saturation (`allow_normal = false`).
            assert!(live.try_send(Action::SafetyMute).is_ok());
            assert!(live.try_send(Action::Leave).is_ok());
            assert!(cutoff.active());
            assert!(matches!(
                queue.try_pop_filtered(false),
                Some(Some((Action::SafetyMute, _)))
            ));
            cutoff.release();
            assert!(matches!(
                queue.try_pop_filtered(false),
                Some(Some((Action::Leave, _)))
            ));
            cutoff.release();
            assert!(!cutoff.active());
            // While `allow_normal` is false, queued RPCs wait intact.
            assert!(queue.try_pop_filtered(false).is_none());

            // Closing the queue returns queued RPCs so shutdown can fail them explicitly.
            let (pipe, rx) = async_channel::bounded(1024);
            let (out, drainer) = Out::spawn(
                pipe,
                7,
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            );
            let dropped = queue.close();
            assert_eq!(dropped.len(), NORMAL_CMD_CAP);
            out.fail_queued_rpcs(dropped).await;
            timeout(Duration::from_secs(2), out.finish(drainer))
                .await
                .expect("finish must drain and exit cleanly");

            for i in 0..NORMAL_CMD_CAP {
                let Event::Realtime(generation, Signal::Reply(tag, res)) = rx
                    .try_recv()
                    .expect("queued RPC must receive shutdown error")
                else {
                    panic!("expected Signal::Reply");
                };
                assert_eq!(generation, 7);
                assert_eq!(tag, format!("r{i}"));
                assert_eq!(res, Err("Dorham disconnected. Try again.".into()));
            }
            assert_eq!(
                live.rpc("after-close", "ping", json!({})),
                Err("Dorham disconnected. Try again.")
            );
            assert!(!cutoff.active());
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 3)]
    async fn full_ui_queue_delivers_all_rejection_and_shutdown_errors_without_loss_or_hang() {
        for _ in 0..10 {
            for fill in [0usize, 1023, 1024] {
                let (pipe, rx) = async_channel::bounded(1024);
                let (rpc_errors, rpc_error_rx) = async_channel::bounded(256);
                let (out, drainer) = Out::spawn(
                    pipe.clone(),
                    9,
                    std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                );
                for _ in 0..fill {
                    pipe.try_send(Event::Realtime(9, Signal::Meter(1))).unwrap();
                }
                let cutoff = crate::sound::Cutoff::default();
                let queue = CommandQueue::new(cutoff.clone());
                let (auth, _) = watch::channel(String::new());
                let (stop, _) = watch::channel(false);
                let live = Live {
                    in_call: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    auth,
                    stop,
                    frames: Frames::default(),
                    queue: queue.clone(),
                };
                // Submit 257 RPCs: 256 queued, 257th rejected and routed to `rpc_errors`.
                for i in 0..=NORMAL_CMD_CAP {
                    let tag = format!("r{i}");
                    if let Err(e) = live.rpc(&tag, "ping", json!(i)) {
                        let ev = Event::Realtime(9, Signal::Reply(tag, Err(e.into())));
                        assert!(
                            rpc_errors.try_send(ev).is_ok(),
                            "rejection error must never be dropped at fill={fill}"
                        );
                    }
                }
                // Rejection error is immediately available on `rpc_error_rx` even at fill=1024.
                let Event::Realtime(9, Signal::Reply(tag, Err(msg))) = rpc_error_rx
                    .try_recv()
                    .expect("1/1 rejection error must be delivered")
                else {
                    panic!("expected rejection reply");
                };
                assert_eq!(tag, format!("r{NORMAL_CMD_CAP}"));
                assert_eq!(msg, "Connection busy. Try again.");

                // Shutdown: fail all 256 queued RPCs and flush through `out.finish(drainer)`
                // while the UI drains `rx`.
                let dropped = queue.close();
                assert_eq!(dropped.len(), NORMAL_CMD_CAP);
                let shutdown = tokio::spawn(async move {
                    out.fail_queued_rpcs(dropped).await;
                    out.finish(drainer).await;
                });
                let mut shutdown_errors = Vec::with_capacity(NORMAL_CMD_CAP);
                while shutdown_errors.len() < NORMAL_CMD_CAP {
                    let ev = timeout(Duration::from_secs(2), rx.recv())
                        .await
                        .expect("UI must receive all 256 shutdown errors without hang")
                        .unwrap();
                    if let Event::Realtime(9, Signal::Reply(tag, Err(msg))) = ev {
                        assert_eq!(msg, "Dorham disconnected. Try again.");
                        shutdown_errors.push(tag);
                    }
                }
                timeout(Duration::from_secs(2), shutdown)
                    .await
                    .expect("shutdown flush must exit cleanly")
                    .unwrap();
                assert_eq!(shutdown_errors.len(), NORMAL_CMD_CAP);
                assert_eq!(shutdown_errors[0], "r0");
                assert_eq!(shutdown_errors[NORMAL_CMD_CAP - 1], "r255");
                assert!(!cutoff.active());
            }
        }

        // Verify immediate non-hanging shutdown if the UI receiver is dropped while full.
        let (pipe, rx) = async_channel::bounded(1024);
        let (out, drainer) = Out::spawn(
            pipe.clone(),
            11,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );
        for _ in 0..1024 {
            pipe.try_send(Event::Realtime(11, Signal::Meter(1)))
                .unwrap();
        }
        let queue = CommandQueue::new(crate::sound::Cutoff::default());
        for i in 0..NORMAL_CMD_CAP {
            assert!(
                queue
                    .push(Action::Rpc(format!("c{i}"), "ping".into(), json!(i)), 0)
                    .is_ok()
            );
        }
        let dropped = queue.close();
        drop(rx);
        timeout(Duration::from_secs(1), async {
            out.fail_queued_rpcs(dropped).await;
            out.finish(drainer).await;
        })
        .await
        .expect("shutdown with closed UI receiver must exit immediately");
    }
}
