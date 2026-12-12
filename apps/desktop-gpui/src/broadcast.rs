//! Screen media runs independently from the voice command loop. A selected
//! window, a lease from Dorham and a matching LiveKit grant are all required.
use crate::{
    capture::{AudioScope, Selection, Settings, Video},
    wire::Wire,
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::StreamExt;
use livekit::{
    options::VideoEncoding,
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
    pub fn receive(&self, id: String, track: &RemoteVideoTrack) -> JoinHandle<()> {
        let mut stream = NativeVideoStream::new(track.rtc_track());
        let target = self.clone();
        tokio::spawn(async move {
            while let Some(frame) = stream.next().await {
                if let Ok(Some(image)) =
                    tokio::task::spawn_blocking(move || Frame::render(frame.buffer.as_ref())).await
                {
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
    control: mpsc::Sender<Command>,
    cancel: watch::Sender<bool>,
    task: JoinHandle<()>,
}
impl Broadcast {
    pub fn start(
        participant: LocalParticipant,
        wire: Wire,
        options: Options,
        frames: Frames,
        update: impl Fn(std::result::Result<Option<State>, String>) + 'static,
    ) -> Self {
        let (control, rx) = mpsc::channel(4);
        let (cancel, mut stopped) = watch::channel(false);
        let task = tokio::task::spawn_local(async move {
            let mut session = Publisher {
                wire,
                participant,
                video: None,
                sound: None,
                frames,
                state: State {
                    options,
                    lease: Value::Null,
                },
                pump: None,
                audio_task: None,
                preview: None,
            };
            let result = tokio::select! {
                result=session.run(rx,&update)=>result,
                _=stopped.changed()=>Ok(())
            };
            session.end().await;
            if let Err(e) = result {
                update(Err(e.to_string()))
            }
            update(Ok(None));
        });
        Self {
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
            self.control.try_send(command).is_ok()
        }
    }
    pub fn finished(&self) -> bool {
        self.task.is_finished()
    }
}
impl Drop for Broadcast {
    fn drop(&mut self) {
        self.cancel.send_replace(true);
    }
}

struct Publisher {
    wire: Wire,
    participant: LocalParticipant,
    video: Option<LocalVideoTrack>,
    sound: Option<LocalAudioTrack>,
    frames: Frames,
    state: State,
    pump: Option<JoinHandle<()>>,
    audio_task: Option<JoinHandle<()>>,
    preview: Option<JoinHandle<()>>,
}
impl Publisher {
    async fn acquire(&mut self) -> Result<()> {
        let opt = &self.state.options;
        let audio = opt.selection.audio_scope != AudioScope::None;
        let mut request = json!({"protocolVersion":2,"includeAudio":audio});
        if opt.quality.height == 1080 {
            request["height"] = json!(1080)
        }
        let lease = self
            .wire
            .call("share:start", request)
            .await
            .map_err(anyhow::Error::msg)?;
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
                if self.participant.permission().is_some_and(|p| {
                    p.can_publish
                        && (p.can_publish_sources.is_empty()
                            || p.can_publish_sources.contains(&3)
                                && (!audio || p.can_publish_sources.contains(&4)))
                }) {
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
            {
                if wire
                    .call("share:preview", json!({"leaseId":id,"image":image}))
                    .await
                    .is_err()
                {
                    sleep(Duration::from_millis(600)).await;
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
        let mut rx = video.frames.clone();
        let frames = self.frames.clone();
        if let Some(raw) = rx.borrow().clone() {
            self.post_still(raw)
        }
        self.pump = Some(tokio::spawn(async move {
            let mut last = Instant::now() - Duration::from_secs(1);
            loop {
                let Some(raw) = rx.borrow_and_update().clone() else {
                    break;
                };
                let frame = VideoFrame::new(VideoRotation::VideoRotation0, &*raw);
                capture.capture_frame(&frame);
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
    fn feed_sound(&mut self, source: &NativeAudioSource, audio: crate::capture::audio::Audio) {
        if let Some(h) = self.audio_task.take() {
            h.abort()
        }
        let audio_source = source.clone();
        self.audio_task = Some(tokio::spawn(async move {
            loop {
                let Ok(bytes) = audio.packet() else { break };
                if bytes.is_empty() {
                    sleep(Duration::from_millis(4)).await;
                    continue;
                }
                let samples: Vec<_> = bytes
                    .chunks_exact(2)
                    .map(|p| i16::from_le_bytes([p[0], p[1]]))
                    .collect();
                for slice in samples.chunks_exact(960) {
                    let frame = AudioFrame {
                        sample_rate: 48000,
                        num_channels: 2,
                        samples_per_channel: 480,
                        data: Cow::Borrowed(slice),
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
        let sound = opts.selection.sound().await?;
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
        let limit = self.state.lease["maxBitrate"].as_u64().unwrap_or(6_000_000);
        let publishing = TrackPublishOptions {
            source: TrackSource::Screenshare,
            simulcast: false,
            degradation_preference: Some(DegradationPreference::MaintainResolution),
            video_encoding: Some(VideoEncoding {
                max_bitrate: opts.bitrate.clamp(250000, 8_000_000).min(limit),
                max_framerate: 30.,
            }),
            ..Default::default()
        };
        self.video = Some(track.clone());
        self.feed(&source, &video);
        timeout(
            Duration::from_secs(12),
            self.participant
                .publish_track(LocalTrack::Video(track), publishing),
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
        if let Some(sound) = sound {
            let audio = LocalAudioTrack::create_audio_track(
                "screen-audio",
                RtcAudioSource::Native(audio_source.clone()),
            );
            self.sound = Some(audio.clone());
            let opts = TrackPublishOptions {
                source: TrackSource::ScreenshareAudio,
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
            self.feed_sound(&audio_source, sound);
        }
        update(Ok(Some(self.state.clone())));
        loop {
            tokio::select! {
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
                            self.state.options=next;
                            if let Some(v)=replacement{
                                video=v;self.feed(&source,&video);
                                if let Some(audio)=audio{self.feed_sound(&audio_source,audio)}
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
    async fn end(&mut self) {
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
        if self.state.lease["id"].is_string() {
            let _ = timeout(
                Duration::from_secs(3),
                self.wire.call("share:stop", json!({})),
            )
            .await;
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
