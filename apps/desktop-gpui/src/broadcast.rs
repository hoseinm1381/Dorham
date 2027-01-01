//! Screen media runs independently from the voice command loop. A selected
//! window, a lease from Dorham and a matching LiveKit grant are all required.
mod protect;
#[cfg(test)]
pub(crate) static WEAK_APPLIED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
use crate::{
    capture::{AudioScope, Selection, Settings, Video},
    wire::Wire,
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::StreamExt;
use livekit::{
    options::{AudioEncoding, VideoEncoding},
    prelude::*,
    webrtc::{
        audio_frame::AudioFrame,
        audio_source::{AudioSourceOptions, native::NativeAudioSource},
        rtp_parameters::DegradationPreference,
        video_frame::{I420Buffer, VideoBuffer, VideoFormatType, VideoFrame, VideoRotation},
        video_source::{RtcVideoSource, VideoResolution, native::NativeVideoSource},
        video_stream::native::NativeVideoStream,
    },
};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
    time::{sleep, timeout},
};

#[derive(Clone)]
pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub image: Arc<gpui::RenderImage>,
}
impl Frame {
    fn render(raw: &dyn VideoBuffer) -> Option<Self> {
        let (w, h) = (raw.width(), raw.height());
        if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 8_847_360 {
            return None;
        }
        let mut pixels = image::RgbaImage::new(w, h);
        let b = raw.to_i420();
        let i: &dyn VideoBuffer = &b;
        i.to_argb(
            VideoFormatType::ARGB,
            pixels.as_mut(),
            w * 4,
            w as i32,
            h as i32,
        );
        Some(Self {
            w,
            h,
            image: Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)])),
        })
    }
}
/// Coalesce frames per stream. The UI can pause without accumulating video.
#[derive(Clone, Default)]
pub struct Frames {
    queue: Arc<Mutex<HashMap<String, Frame>>>,
    preview: Arc<AtomicBool>,
}
impl Frames {
    pub fn preview(&self, b: bool) {
        self.preview.store(b, Ordering::Relaxed)
    }
    fn push(&self, key: &str, frame: Frame) {
        if let Ok(mut q) = self.queue.lock() {
            q.insert(key.to_owned(), frame);
        }
    }
    pub fn drain(&self) -> HashMap<String, Frame> {
        self.queue
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default()
    }
    pub fn clear(&self) {
        self.drain();
        self.preview(false)
    }
    pub fn receive(
        &self,
        id: String,
        track: &RemoteVideoTrack,
        last_frame: Arc<Mutex<Option<Instant>>>,
    ) -> JoinHandle<()> {
        let mut stream = NativeVideoStream::new(track.rtc_track());
        let target = self.clone();
        tokio::spawn(async move {
            while let Some(frame) = stream.next().await {
                if let Ok(Some(image)) =
                    tokio::task::spawn_blocking(move || Frame::render(frame.buffer.as_ref())).await
                {
                    *last_frame.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                    target.push(&id, image)
                }
            }
        })
    }
}
fn still(b: &I420Buffer) -> Option<String> {
    // Discard all fine detail BEFORE resizing for the room tile. Raw frames
    // are never attached to chat, pushed to Dorham's API or sent to disk.
    let mut image = (b as &dyn VideoBuffer).to_i420();
    let ratio = b.width() as f32 / b.height() as f32;
    let tiny = image.scale(
        (28.0 * ratio).round().clamp(2., 48.) as i32,
        (48.0 / ratio).round().clamp(2., 28.) as i32,
    );
    let mut rgb = image::RgbaImage::new(tiny.width(), tiny.height());
    let i: &dyn VideoBuffer = &tiny;
    i.to_argb(
        VideoFormatType::ABGR,
        rgb.as_mut(),
        tiny.width() * 4,
        tiny.width() as i32,
        tiny.height() as i32,
    );
    let w = (360.0 * ratio).round().clamp(1., 640.) as u32;
    let h = (640.0 / ratio).round().clamp(1., 360.) as u32;
    let small = image::DynamicImage::ImageRgba8(rgb).into_rgb8();
    let out = image::imageops::resize(&small, w, h, image::imageops::FilterType::Triangle);
    let mut jpeg = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 62)
        .encode_image(&out)
        .ok()?;
    let encoded = STANDARD.encode(jpeg);
    (encoded.len() <= 36 * 1024).then_some(encoded)
}
#[derive(Clone)]
pub struct Options {
    pub selection: Selection,
    pub quality: Settings,
    pub still: bool,
    pub bitrate: u64,
}

// Video and shared audio draw from the same user-selected media budget.
fn encoding_budget(request: u64, lease_limit: Option<u64>, audio: bool) -> (u64, u64) {
    let total = request.min(lease_limit.unwrap_or(request));
    let sound = if audio { (total / 4).min(48_000) } else { 0 };
    (total - sound, sound)
}

#[test]
fn shared_audio_respects_the_combined_budget_and_lease() {
    assert_eq!(encoding_budget(300_000, None, true), (252_000, 48_000));
    assert_eq!(
        encoding_budget(750_000, Some(64_000), true),
        (48_000, 16_000)
    );
    assert_eq!(encoding_budget(450_000, Some(300_000), false), (300_000, 0));
}
pub enum Command {
    Start(Options),
    Change(Options),
    StopSound,
    Still(bool),
    Stop,
}
#[derive(Clone)]
pub struct State {
    pub options: Options,
    pub lease: Value,
}
pub struct Broadcast {
    retry_stop: std::rc::Rc<std::cell::Cell<bool>>,
    epoch: u64,
    published: std::rc::Rc<std::cell::RefCell<Option<State>>>,
    interrupted: std::rc::Rc<std::cell::Cell<Option<Instant>>>,
    control: mpsc::Sender<Command>,
    cancel: watch::Sender<bool>,
    task: JoinHandle<()>,
}

// Even epochs allow fresh, explicitly requested captures. Odd epochs are
// locked or suspended. A quick unlock never revalidates an earlier request.
static SESSION: std::sync::LazyLock<watch::Sender<u64>> =
    std::sync::LazyLock::new(|| watch::channel(0).0);

fn transition(session: &watch::Sender<u64>, blocked: bool) {
    session.send_if_modified(|epoch| {
        if (*epoch % 2 == 1) == blocked {
            return false;
        }
        *epoch = epoch.wrapping_add(1);
        true
    });
}

pub(crate) fn set_session_blocked(blocked: bool) {
    transition(&SESSION, blocked);
}

pub(crate) fn capture_epoch() -> u64 {
    *SESSION.borrow()
}

pub(crate) fn capture_allowed(epoch: u64) -> bool {
    epoch % 2 == 0 && epoch == capture_epoch()
}

#[test]
fn session_lock_invalidates_existing_and_queued_shares_after_resume() {
    let (session, mut listener) = watch::channel(0_u64);
    let original = *listener.borrow_and_update();
    transition(&session, true);
    assert!(listener.has_changed().unwrap());
    assert_eq!(*listener.borrow_and_update(), 1);
    transition(&session, true);
    assert!(!listener.has_changed().unwrap());
    transition(&session, false);
    assert_eq!(*listener.borrow_and_update(), 2);
    assert_ne!(*session.borrow(), original);
    transition(&session, false);
    assert!(!listener.has_changed().unwrap());
}

impl Broadcast {
    // Keep only an acknowledged source and the original Windows lock generation.
    // Never extend a recovery window when multiple disconnect events arrive.
    pub fn interrupt(&self) {
        if self.interrupted.get().is_none()
            && !*self.cancel.borrow()
            && self.published.borrow().is_some()
        {
            self.interrupted.set(Some(Instant::now()));
        }
        self.cancel.send_replace(true);
    }

    pub fn interrupted(&self) -> bool {
        self.interrupted.get().is_some()
    }

    pub fn recoverable(&self) -> bool {
        self.interrupted
            .get()
            .is_some_and(|at| at.elapsed() < Duration::from_secs(25))
            && capture_allowed(self.epoch)
    }

    pub fn restart_options(&self) -> Option<(State, u64)> {
        self.published
            .borrow()
            .clone()
            .map(|options| (options, self.epoch))
    }

    pub fn start(
        participant: LocalParticipant,
        wire: Wire,
        options: Options,
        previous_lease: Value,
        frames: Frames,
        epoch: u64,
        update: impl Fn(std::result::Result<Option<State>, String>) + 'static,
    ) -> Self {
        let (control, rx) = mpsc::channel(4);
        let retry_stop = std::rc::Rc::new(std::cell::Cell::new(false));
        let retry = retry_stop.clone();
        let (cancel, mut stopped) = watch::channel(false);
        let published = std::rc::Rc::new(std::cell::RefCell::new(None));
        let interrupted = std::rc::Rc::new(std::cell::Cell::new(None));
        let last = published.clone();
        let pause = interrupted.clone();
        let mut session_changes = SESSION.subscribe();
        let task = tokio::task::spawn_local(async move {
            let update = |result: std::result::Result<Option<State>, String>| {
                if pause.get().is_none() {
                    if let Ok(state) = &result {
                        *last.borrow_mut() = state.clone();
                    }
                    update(result);
                }
            };
            let mut session = Publisher {
                cleanup: LeaseCleanup {
                    needed: previous_lease["id"].is_string(),
                },
                epoch,
                wire,
                participant,
                video: None,
                sound: None,
                frames,
                state: State {
                    options,
                    lease: previous_lease,
                },
                protection: Default::default(),
                pump: None,
                audio_task: None,
                preview: None,
            };
            let result = if !capture_allowed(epoch) {
                Ok(())
            } else {
                tokio::select! {
                    biased;
                    _=session_changes.changed()=>Ok(()),
                    _=stopped.changed()=>Ok(()),
                    result=session.run(rx,&update)=>result,
                }
            };
            if pause.get().is_none() {
                last.borrow_mut().take();
            }
            // A temporary media outage must not remove the viewers' subscription.
            session.end(pause.get().is_some()).await;
            retry.set(session.cleanup.needed && pause.get().is_none());
            if let Err(e) = result {
                update(Err(e.to_string()))
            }
            update(Ok(None));
        });
        Self {
            retry_stop,
            epoch,
            published,
            interrupted,
            control,
            cancel,
            task,
        }
    }
    pub fn change(&self, command: Command) -> bool {
        if matches!(command, Command::Stop) {
            self.cancel.send_replace(true);
            true
        } else {
            if self.control.try_send(command).is_err() {
                return false;
            }
            // Until the publisher confirms a source/audio change, the old
            // selection is no longer safe to restart automatically.
            self.published.borrow_mut().take();
            true
        }
    }
    pub fn finished(&self) -> bool {
        self.task.is_finished()
    }
    pub fn needs_stop(&self) -> bool {
        self.retry_stop.get()
    }
}
impl Drop for Broadcast {
    fn drop(&mut self) {
        self.cancel.send_replace(true);
    }
}

// A start can commit before its reply is received. Keep cleanup armed across
// cancellation of the waiting future, including reconnects without an ACK.
#[derive(Default)]
struct LeaseCleanup {
    needed: bool,
}

impl LeaseCleanup {
    async fn acquire(&mut self, wire: &Wire, request: Value) -> Result<Value> {
        let reply = wire
            .enqueue("share:start", request)
            .map_err(anyhow::Error::msg)?;
        self.needed = true;
        reply.await.map_err(anyhow::Error::msg)
    }

    async fn release(&mut self, wire: &Wire) {
        if self.needed && stop_share(wire).await {
            self.needed = false;
        }
    }
}

pub(super) async fn stop_share(wire: &Wire) -> bool {
    matches!(
        timeout(Duration::from_secs(3), wire.call("share:stop", json!({}))).await,
        Ok(Ok(_))
    )
}

struct Publisher {
    cleanup: LeaseCleanup,
    epoch: u64,
    wire: Wire,
    participant: LocalParticipant,
    video: Option<LocalVideoTrack>,
    sound: Option<LocalAudioTrack>,
    frames: Frames,
    state: State,
    protection: protect::Protection,
    pump: Option<JoinHandle<()>>,
    audio_task: Option<JoinHandle<()>>,
    preview: Option<JoinHandle<()>>,
}
// ShareAudio.cpp writes 48 kHz interleaved stereo IEEE floats, including
// zero-filled silent frames. A 7,680 byte packet contains two 10 ms frames.
fn shared_pcm(bytes: &[u8]) -> [i16; 960] {
    debug_assert_eq!(bytes.len(), 3840);
    std::array::from_fn(|i| {
        let v = f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        if v.is_finite() {
            (v.clamp(-1., 1.) * 32768.).round() as i16
        } else {
            0
        }
    })
}

#[test]
fn helper_float_stereo_retains_duration_channels_and_silence() {
    let mut packet = [0u8; 7680];
    for (i, v) in [0.25f32, -0.5, 1.2, -1.2, f32::NAN, f32::INFINITY]
        .into_iter()
        .enumerate()
    {
        packet[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    let frames: Vec<_> = packet.chunks_exact(3840).map(shared_pcm).collect();
    assert_eq!(frames.len(), 2);
    assert_eq!(&frames[0][..6], &[8192, -16384, 32767, -32768, 0, 0]);
    assert_eq!(frames[1], [0; 960]);
}

fn screen_grant(can_publish: bool, sources: &[i32], audio: bool) -> bool {
    can_publish && (sources.is_empty() || sources.contains(&3) && (!audio || sources.contains(&4)))
}

impl Publisher {
    async fn acquire(&mut self) -> Result<()> {
        let opt = &self.state.options;
        let audio = opt.selection.audio_scope != AudioScope::None;
        let mut request = json!({"protocolVersion":2,"includeAudio":audio});
        if opt.quality.height == 1080 {
            request["height"] = json!(1080)
        }
        let lease = self.cleanup.acquire(&self.wire, request).await?;
        self.state.lease = lease["lease"].clone();
        ensure!(
            self.state.lease["id"].is_string(),
            "Dorham did not grant the screen share."
        );
        if opt.quality.fps == 30 {
            if self.state.lease["maxFrameRate"].as_u64().unwrap_or(15) >= 30 {
                self.update(json!({"frameRate":30})).await?
            } else {
                self.state.options.quality.fps = 15;
            }
        }
        // The socket transaction and SFU permissions are independent.
        timeout(Duration::from_secs(12), async {
            loop {
                if self
                    .participant
                    .permission()
                    .is_some_and(|p| screen_grant(p.can_publish, &p.can_publish_sources, audio))
                {
                    break;
                }
                sleep(Duration::from_millis(90)).await
            }
        })
        .await
        .context(
            "The media server did not grant screen sharing. Check your channel permissions.",
        )?;
        Ok(())
    }
    async fn update(&mut self, mut data: Value) -> Result<()> {
        data["leaseId"] = self.state.lease["id"].clone();
        data["expectedRevision"] = self.state.lease["policyRevision"].clone();
        let reply = self
            .wire
            .call("share:update", data)
            .await
            .map_err(anyhow::Error::msg)?;
        ensure!(
            reply["lease"]["id"] == self.state.lease["id"],
            "This screen share has ended."
        );
        self.state.lease = reply["lease"].clone();
        Ok(())
    }
    fn post_still(&mut self, raw: Arc<I420Buffer>) {
        let epoch = self.epoch;
        if let Some(t) = self.preview.take() {
            t.abort()
        }
        let enabled = self.state.options.still;
        let wire = self.wire.clone();
        let id = self.state.lease["id"].clone();
        self.preview = Some(tokio::spawn(async move {
            let _ = wire
                .call("share:preview", json!({"leaseId":id,"image":""}))
                .await;
            if enabled
                && let Ok(Some(image)) = tokio::task::spawn_blocking(move || still(&raw)).await
                && capture_allowed(epoch)
            {
                if wire
                    .call("share:preview", json!({"leaseId":id,"image":image}))
                    .await
                    .is_err()
                {
                    sleep(Duration::from_millis(600)).await;
                    if !capture_allowed(epoch) {
                        return;
                    }
                    let _ = wire
                        .call("share:preview", json!({"leaseId":id,"image":image}))
                        .await;
                }
            }
        }));
    }
    fn feed(&mut self, source: &NativeVideoSource, video: &Video) {
        if let Some(h) = self.pump.take() {
            h.abort()
        }
        let capture = source.clone();
        let cap = self.protection.fps.clone();
        let epoch = self.epoch;
        let mut rx = video.frames.clone();
        let frames = self.frames.clone();
        if let Some(raw) = rx.borrow().clone() {
            self.post_still(raw)
        }
        self.pump = Some(tokio::spawn(async move {
            let mut last = Instant::now() - Duration::from_secs(1);
            let mut sent = last;
            loop {
                let Some(raw) = rx.borrow_and_update().clone() else {
                    break;
                };
                let frame = VideoFrame::new(VideoRotation::VideoRotation0, &*raw);
                if !capture_allowed(epoch) {
                    break;
                }
                let limit = cap.load(Ordering::Relaxed);
                if limit == 0 || limit >= 30 || sent.elapsed().as_micros() >= 950000 / limit as u128
                {
                    capture.capture_frame(&frame);
                    sent = Instant::now();
                }
                if frames.preview.load(Ordering::Relaxed)
                    && last.elapsed() >= Duration::from_millis(75)
                {
                    last = Instant::now();
                    if let Some(image) = Frame::render(&*raw) {
                        frames.push("local", image)
                    }
                }
                if rx.changed().await.is_err() {
                    break;
                }
            }
        }));
    }
    fn feed_sound(
        &mut self,
        source: &NativeAudioSource,
        audio: Option<crate::capture::audio::Audio>,
    ) {
        if let Some(h) = self.audio_task.take() {
            h.abort()
        }
        let audio_source = source.clone();
        let mono = self.protection.mono.clone();
        let mut width = protect::Width(1.);
        let mut pace = tokio::time::interval(Duration::from_millis(10));
        pace.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let epoch = self.epoch;
        self.audio_task = Some(tokio::spawn(async move {
            loop {
                let bytes = if let Some(device) = &audio {
                    let Ok(bytes) = device.packet() else { break };
                    bytes
                } else {
                    #[cfg(test)]
                    {
                        (0..1920)
                            .map(|i| ((i / 2) as f32 * std::f32::consts::TAU / 48.).sin() * 0.25)
                            .flat_map(f32::to_le_bytes)
                            .collect::<Vec<_>>()
                    }
                    #[cfg(not(test))]
                    break;
                };
                if crate::sound::check::active() && !bytes.is_empty() {
                    // Private speaker tests must never go out over system loopback.
                    continue;
                }
                if bytes.is_empty() {
                    sleep(Duration::from_millis(4)).await;
                    continue;
                }
                for raw in bytes.chunks_exact(3840) {
                    let mut slice = shared_pcm(raw);
                    pace.tick().await;
                    if crate::sound::check::active() {
                        break;
                    }
                    width.frame(&mut slice, mono.load(Ordering::Relaxed));
                    if !capture_allowed(epoch) {
                        return;
                    }
                    let frame = AudioFrame {
                        sample_rate: 48000,
                        num_channels: 2,
                        samples_per_channel: 480,
                        data: Cow::Borrowed(&slice),
                    };
                    if audio_source.capture_frame(&frame).await.is_err() {
                        return;
                    }
                }
            }
        }));
    }
    async fn silence(&mut self) -> Result<()> {
        if let Some(h) = self.audio_task.take() {
            h.abort()
        }
        if let Some(track) = self.sound.take() {
            track.mute();
            let _ = timeout(
                Duration::from_secs(3),
                self.participant.unpublish_track(&track.sid()),
            )
            .await;
        }
        self.state.options.selection.audio_scope = AudioScope::None;
        if self.state.lease["includeAudio"] == true {
            self.update(json!({"includeAudio":false})).await?
        }
        Ok(())
    }
    async fn run(
        &mut self,
        mut commands: mpsc::Receiver<Command>,
        update: &impl Fn(std::result::Result<Option<State>, String>),
    ) -> Result<()> {
        let opts = &self.state.options;
        let mut video = Video::start(&opts.selection, opts.quality)?;
        video.ready().await?;
        #[cfg(test)]
        let synthetic =
            opts.selection.source.id == "fixture" && opts.selection.audio_scope != AudioScope::None;
        #[cfg(not(test))]
        let synthetic = false;
        let sound = if synthetic {
            None
        } else {
            opts.selection.sound().await?
        };
        self.acquire().await?;
        let opts = &self.state.options;
        video.change(opts.quality)?;
        let resolution = VideoResolution {
            width: opts.quality.width,
            height: opts.quality.height,
        };
        let source = NativeVideoSource::new(resolution, true);
        let track =
            LocalVideoTrack::create_video_track("screen", RtcVideoSource::Native(source.clone()));
        let (video_rate, audio_rate) = encoding_budget(
            opts.bitrate,
            self.state.lease["maxBitrate"].as_u64(),
            sound.is_some() || synthetic,
        );
        let publishing = TrackPublishOptions {
            source: TrackSource::Screenshare,
            simulcast: false,
            degradation_preference: Some(DegradationPreference::MaintainResolution),
            video_encoding: Some(VideoEncoding {
                max_bitrate: video_rate,
                max_framerate: 30.,
            }),
            ..Default::default()
        };
        self.video = Some(track.clone());
        self.feed(&source, &video);
        timeout(
            Duration::from_secs(12),
            self.participant
                .publish_track(LocalTrack::Video(track.clone()), publishing),
        )
        .await
        .context("Timed out publishing your screen.")?
        .context("Could not publish your screen.")?;
        let audio_source = NativeAudioSource::new(
            AudioSourceOptions {
                echo_cancellation: false,
                noise_suppression: false,
                auto_gain_control: false,
            },
            48000,
            2,
            0,
        );
        if sound.is_some() || synthetic {
            let audio = LocalAudioTrack::create_audio_track(
                "screen-audio",
                RtcAudioSource::Native(audio_source.clone()),
            );
            self.sound = Some(audio.clone());
            let opts = TrackPublishOptions {
                source: TrackSource::ScreenshareAudio,
                audio_encoding: Some(AudioEncoding {
                    max_bitrate: audio_rate,
                }),
                dtx: false,
                ..Default::default()
            };
            timeout(
                Duration::from_secs(8),
                self.participant
                    .publish_track(LocalTrack::Audio(audio), opts),
            )
            .await
            .context("Application sound timed out.")?
            .context("Could not publish application sound.")?;
            self.protection
                .mono
                .store(audio_rate < 48000, Ordering::Relaxed);
            self.feed_sound(&audio_source, sound);
        }
        update(Ok(Some(self.state.clone())));
        #[cfg(test)]
        if synthetic {
            WEAK_APPLIED.store(false, Ordering::Release);
            self.protection.inject_loss = true;
        }
        let mut protection_tick = tokio::time::interval(Duration::from_secs(1));
        protection_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _=protection_tick.tick(),if self.sound.is_some() || self.protection.fps.load(Ordering::Relaxed) != 0 =>{
                    let cap = self.state.lease["maxBitrate"].as_u64().unwrap_or(u64::MAX);
                    let total = self.state.options.bitrate.min(cap);
                    if let Some(audio) = self.sound.as_ref() {
                        self.protection.update(&track, audio, total).await;
                    } else {
                        self.protection.restore_video(&track, total);
                    }
                }
                _=sleep(Duration::from_millis(250))=>{
                    if self.pump.as_ref().is_some_and(|h|h.is_finished()){bail!("The selected screen or window closed.")}
                    if self.audio_task.as_ref().is_some_and(|h|h.is_finished()){
                        self.silence().await?;update(Ok(Some(self.state.clone())));
                        update(Err("Application audio stopped. Video sharing is still active.".into()))
                    }
                }
                cmd=commands.recv()=>match cmd{
                    Some(Command::Change(next))=>{
                        let replacing=next.selection.source.id!=self.state.options.selection.source.id;
                        let change:Result<()>=async{
                            let mut replacement=None;let mut audio=None;
                            let old=self.state.options.selection.audio_scope;let new=next.selection.audio_scope;
                            ensure!(new==AudioScope::None || old==new,"Restart sharing to change the sound mode.");
                            if replacing{
                                let mut v=Video::start(&next.selection,next.quality)?;
                                v.ready().await?;
                                if new==AudioScope::Application{audio=next.selection.sound().await?;}
                                replacement=Some(v);
                            }
                            if next.quality!=self.state.options.quality{
                                // The lease is a ceiling. Capture 480p within the standard 720p tier.
                                self.update(json!({"height":next.quality.height.max(720),"frameRate":next.quality.fps})).await?;
                                if !replacing{video.change(next.quality)?}
                            }
                            if new==AudioScope::None && old!=new{self.silence().await?}
                            // Never generate a public preview of the old source when
                            // switching to a new one and enabling previews together.
                            let enable_still=next.still && !self.state.options.still;
                            self.state.options=next;
                            if let Some(v)=replacement{
                                video=v;self.feed(&source,&video);
                                if let Some(audio)=audio{self.feed_sound(&audio_source,Some(audio))}
                            } else if enable_still && let Some(raw)=video.frames.borrow().clone() {
                                self.post_still(raw);
                            }
                            Ok(())
                        }.await;
                        if let Err(e)=change{update(Err(e.to_string()))}
                        update(Ok(Some(self.state.clone())))
                    }
                    Some(Command::StopSound)=>{self.silence().await?;update(Ok(Some(self.state.clone())));}
                    Some(Command::Still(b))=>{
                        self.state.options.still=b;
                        if let Some(raw)=video.frames.borrow().clone(){self.post_still(raw)}
                        update(Ok(Some(self.state.clone())));
                    }
                    _=>break
                }
            }
        }
        Ok(())
    }
    async fn end(&mut self, keep_lease: bool) {
        for h in [&mut self.pump, &mut self.audio_task, &mut self.preview] {
            if let Some(h) = h.take() {
                h.abort()
            }
        }
        if let Some(t) = &self.sound {
            t.mute()
        }
        if let Some(t) = &self.video {
            t.mute()
        }
        if !keep_lease {
            self.cleanup.release(&self.wire).await;
        }
        for sid in [
            self.video.take().map(|t| t.sid()),
            self.sound.take().map(|t| t.sid()),
        ]
        .into_iter()
        .flatten()
        {
            let _ = timeout(
                Duration::from_secs(3),
                self.participant.unpublish_track(&sid),
            )
            .await;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cancellation_after_start_was_sent_still_releases_the_lease() {
        use futures_util::SinkExt;
        use tokio_tungstenite::tungstenite::Message;
        timeout(Duration::from_secs(5), async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let (_tx, rx) = watch::channel("fixture".to_owned());
            let (wire, mut events) = crate::wire::start(format!("http://{}", listener.local_addr().unwrap()), rx, false);
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            socket.send(Message::text("0{}")).await.unwrap();
            socket.next().await.unwrap().unwrap();
            socket.send(Message::text("40{}")).await.unwrap();
            assert!(matches!(events.recv().await, Some(crate::wire::Incoming::Up)));
            let mut cleanup = LeaseCleanup::default();
            {
                let mut acquire = Box::pin(cleanup.acquire(&wire, json!({"protocolVersion":2})));
                tokio::select! {
                    _ = &mut acquire => panic!("start must wait for ACK"),
                    msg = socket.next() => assert!(msg.unwrap().unwrap().to_text().unwrap().contains("share:start")),
                }
            }
            assert!(cleanup.needed);
            let server = async {
                socket.send(Message::text(r#"431[{"ok":true,"data":{"lease":{"id":"fixture"}}}]"#)).await.unwrap();
                assert!(socket.next().await.unwrap().unwrap().to_text().unwrap().contains("share:stop"));
                socket.send(Message::text(r#"432[{"ok":true,"data":{}}]"#)).await.unwrap();
            };
            tokio::join!(server, cleanup.release(&wire));
            assert!(!cleanup.needed);
        }).await.expect("cleanup did not finish");
    }

    #[test]
    fn sfu_screen_permissions_are_independent_of_microphone_access() {
        assert!(screen_grant(true, &[3], false));
        assert!(screen_grant(true, &[3, 4], true));
        assert!(!screen_grant(true, &[3], true));
        assert!(!screen_grant(true, &[2], false));
        assert!(!screen_grant(false, &[3, 4], true));
    }
    #[test]
    fn converts_real_bgra_and_blurs_before_export() {
        let mut raw = I420Buffer::new_black(1280, 720);
        let (y, u, v) = raw.data_mut();
        y.fill(81);
        u.fill(90);
        v.fill(240);
        let screen = Frame::render(&raw).unwrap();
        let bgra = screen.image.as_bytes(0).unwrap();
        assert!(bgra[0] < 10 && bgra[1] < 10 && bgra[2] > 240 && bgra[3] == 255);
        let jpg = STANDARD.decode(still(&raw).unwrap()).unwrap();
        let img = image::load_from_memory(&jpg).unwrap();
        assert_eq!((img.width(), img.height()), (640, 360));
        assert!(img.to_rgb8().get_pixel(10, 10)[0] > 240);
    }
}
