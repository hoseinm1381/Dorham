//! Native LiveKit driver. One SFU room per voice call, and one audio mixer.
//! Do not subscribe to a screen or its sound until requested by the viewer.
use crate::sound::{self, Mic, Mixer, Settings};
use anyhow::{Result, anyhow, ensure};
use futures_util::StreamExt;
use livekit::{prelude::*, webrtc::audio_stream::native::NativeAudioStream};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::Ordering,
    time::Duration,
};
use tokio::{sync::mpsc, task::JoinHandle, time::timeout};

#[derive(Default)]
struct StreamJoin {
    last_frame: std::sync::Arc<std::sync::Mutex<Option<std::time::Instant>>>,
    retry_at: Option<std::time::Instant>,
    attempts: u8,
}

impl StreamJoin {
    fn retry(&mut self, now: std::time::Instant) -> bool {
        let last = *self.last_frame.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|frame| now.saturating_duration_since(frame) < Duration::from_secs(8)) {
            self.retry_at = None;
            self.attempts = 0;
            return false;
        }
        let deadline = *self.retry_at.get_or_insert(if last.is_some() {
            now
        } else {
            now + Duration::from_secs(5)
        });
        if now < deadline {
            return false;
        }
        self.attempts = (self.attempts + 1).min(3);
        self.retry_at = Some(now + Duration::from_secs(4 << self.attempts));
        true
    }
}

#[test]
fn missing_video_retries_with_backoff_until_first_frame() {
    let mut join = StreamJoin::default();
    let now = std::time::Instant::now();
    for (sec, retry) in [(0, false), (4, false), (5, true), (6, false), (13, true)] {
        assert_eq!(join.retry(now + Duration::from_secs(sec)), retry);
    }
    *join.last_frame.lock().unwrap() = Some(now + Duration::from_secs(14));
    assert!(!join.retry(now + Duration::from_secs(15)));
    assert!(join.retry(now + Duration::from_secs(22)));
    assert!(!join.retry(now + Duration::from_secs(23)));
    *join.last_frame.lock().unwrap() = Some(now + Duration::from_secs(24));
    assert!(!join.retry(now + Duration::from_secs(25)));
    assert!(join.retry(now + Duration::from_secs(32)));
}

pub struct Media {
    cutoff: sound::Cutoff,
    pub frames: crate::broadcast::Frames,
    pub room: std::sync::Arc<Room>,
    pub events: mpsc::UnboundedReceiver<RoomEvent>,
    mic_errors: Option<mpsc::UnboundedReceiver<String>>,
    output_errors: Option<mpsc::UnboundedReceiver<String>>,
    last_output: std::time::Instant,
    output_retry: Option<std::time::Instant>,
    pub mixer: Mixer,
    output: Option<cpal::Stream>,
    pub mic: Option<Mic>,
    published: Option<LocalAudioTrack>,
    pumps: HashMap<String, JoinHandle<()>>,
    pub settings: Settings,
    pub watching: HashSet<String>,
    selected: HashSet<String>,
    joins: HashMap<String, StreamJoin>,
    test: Option<u32>,
}
pub fn uid(identity: &str) -> &str {
    identity.split(':').next().unwrap_or(identity)
}
impl Media {
    pub async fn connect(
        credentials: &Value,
        settings: Settings,
        test: Option<u32>,
        cutoff: sound::Cutoff,
    ) -> Result<Self> {
        crate::relay::install();
        let url = credentials["url"]
            .as_str()
            .ok_or_else(|| anyhow!("Missing voice address"))?;
        let parsed = url::Url::parse(url)?;
        ensure!(
            parsed.scheme() == "wss"
                || parsed.scheme() == "ws"
                    && matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "::1")),
            "The voice server requires a secure connection"
        );
        let token = credentials["token"]
            .as_str()
            .ok_or_else(|| anyhow!("Missing voice token"))?;
        let mut options = RoomOptions::default();
        options.auto_subscribe = false;
        #[cfg(any(test, feature = "loopback-test"))]
        if test.is_some() {
            use livekit::webrtc::peer_connection_factory::{IceServer, IceTransportsType};
            ensure!(
                parsed.host_str() == Some("127.0.0.1") && parsed.port() == Some(38474),
                "Expected local media server"
            );
            options.rtc_config.ice_servers = vec![IceServer {
                urls: vec!["turn:127.0.0.1:38477?transport=tcp".into()],
                username: "dorham-fixture".into(),
                password: std::env::var("DORHAM_FIXTURE_TURN")?,
            }];
            options.rtc_config.ice_transport_type = IceTransportsType::Relay;
        }
        options.single_peer_connection = false;
        options.join_retries = 1;
        options.connect_timeout = Duration::from_secs(10);
        let (room, events) = timeout(Duration::from_secs(24), Room::connect(url, token, options))
            .await
            .map_err(|_| {
                anyhow!("The voice server timed out. Check your network or switch routes.")
            })?
            .map_err(|_| {
                anyhow!("Unable to connect to the voice server. Check your connection and rejoin.")
            })?;
        let mixer = Mixer::new(settings.clone());
        let (fail, errors) = mpsc::unbounded_channel();
        let output = if test.is_none() {
            match sound::speaker(&settings, mixer.clone(), fail.clone()) {
                Ok(s) => Some(s),
                Err(e) => {
                    let _ = fail.send(format!("Speaker unavailable. {e}"));
                    None
                }
            }
        } else {
            None
        };
        let mut m = Self {
            cutoff,
            room: std::sync::Arc::new(room),
            events,
            mic_errors: None,
            output_errors: Some(errors),
            last_output: std::time::Instant::now(),
            output_retry: None,
            mixer,
            output,
            mic: None,
            published: None,
            frames: Default::default(),
            pumps: Default::default(),
            settings,
            watching: Default::default(),
            selected: Default::default(),
            joins: Default::default(),
            test,
        };
        m.update_subscriptions();
        Ok(m)
    }
    pub fn disable(&mut self) {
        if let Some(m) = &self.mic {
            m.mute.store(true, Ordering::Release);
            m.source.clear_buffer();
        }
        if let Some(track) = &self.published {
            track.mute();
        }
    }
    pub async fn set_muted(&mut self, muted: bool) -> Result<()> {
        if muted {
            self.disable();
            return Ok(());
        }
        // LiveKit can withdraw a publication independently of the Dorham socket
        // (for example during a moderator mute). Never reuse that detached track.
        let local = self.room.local_participant();
        if self
            .published
            .as_ref()
            .is_some_and(|track| !local.track_publications().contains_key(&track.sid()))
        {
            self.disable();
            self.published = None;
            self.mic = None;
        }
        if self.published.is_none() {
            // The grant may arrive shortly after voice:room allows speaking again.
            timeout(Duration::from_secs(5), async{
                while !local.permission().is_some_and(|p|p.can_publish&&(p.can_publish_sources.is_empty()||p.can_publish_sources.contains(&2))){
                    tokio::time::sleep(Duration::from_millis(60)).await;
                }
            }).await.map_err(|_|anyhow!("The voice server has not granted microphone access yet. Check speaking permissions and try again."))?;
            let (fail, errors) = mpsc::unbounded_channel();
            let mic = Mic::start(
                self.settings.clone(),
                self.mixer.clone(),
                fail,
                self.test,
                self.cutoff.clone(),
            )
            .map_err(|e| anyhow!("{}", sound::device_error(&e.to_string())))?;
            let track = LocalAudioTrack::create_audio_track(
                "microphone",
                RtcAudioSource::Native(mic.source.clone()),
            );
            let options = TrackPublishOptions {
                source: TrackSource::Microphone,
                ..Default::default()
            };
            timeout(
                Duration::from_secs(10),
                self.room
                    .local_participant()
                    .publish_track(LocalTrack::Audio(track.clone()), options),
            )
            .await
            .map_err(|_| anyhow!("Microphone publish timed out. Rejoin to retry."))?
            .map_err(|_| {
                anyhow!("The voice server rejected your microphone. Check speaking permissions.")
            })?;
            self.mic_errors = Some(errors);
            self.mic = Some(mic);
            self.published = Some(track);
        }
        if let Some(track) = &self.published {
            track.unmute();
        }
        if let Some(mic) = &self.mic {
            mic.mute.store(false, Ordering::Release)
        }
        Ok(())
    }
    pub async fn discard_mic(&mut self) {
        self.disable();
        self.mic = None;
        self.mic_errors = None;
        if let Some(track) = self.published.take() {
            let _ = timeout(
                Duration::from_secs(3),
                self.room.local_participant().unpublish_track(&track.sid()),
            )
            .await;
        }
    }
    #[cfg(test)]
    pub fn fixture_mic_loss(&mut self) {
        let (tx, rx) = mpsc::unbounded_channel();
        tx.send("fixture mic lost".to_owned()).unwrap();
        self.mic_errors = Some(rx);
    }
    pub fn mic_failure(&mut self) -> Option<String> {
        self.mic_errors.as_mut()?.try_recv().ok()
    }

    fn reopen_output(&mut self) -> Result<()> {
        // Replace the error queue too, so a late callback cannot retire a new device.
        self.output = None;
        self.output_errors = None;
        self.output_retry = Some(std::time::Instant::now() + Duration::from_secs(3));
        let (fail, errors) = mpsc::unbounded_channel();
        self.output = Some(sound::speaker(&self.settings, self.mixer.clone(), fail)?);
        self.output_errors = Some(errors);
        self.last_output = std::time::Instant::now();
        self.output_retry = None;
        Ok(())
    }

    pub fn check_output(&mut self) -> Option<String> {
        if self.test.is_some() {
            return None;
        }
        let now = std::time::Instant::now();
        if self.mixer.output_alive.swap(false, Ordering::Relaxed) {
            self.last_output = now;
        }
        let failed = self
            .output_errors
            .as_mut()
            .and_then(|rx| rx.try_recv().ok());
        if failed.is_some()
            || self.output.is_some() && self.last_output.elapsed() >= Duration::from_secs(4)
        {
            self.output = None;
            self.output_errors = None;
            self.output_retry = Some(now + Duration::from_secs(1));
        }
        if self.output_retry.is_some_and(|at| now >= at) {
            let _ = self.reopen_output();
        }
        failed
    }

    pub async fn configure(&mut self, s: Settings) -> Result<()> {
        let output_changed = s.output != self.settings.output && self.test.is_none();
        self.mixer.configure(&s);
        let restart = self.settings.requires_capture_restart(&s);
        if !restart && let Some(mic) = &self.mic {
            mic.configure(&s);
        }
        self.settings = s;
        if restart {
            self.discard_mic().await;
        }
        if output_changed {
            self.reopen_output()?;
        }
        Ok(())
    }
    #[cfg(test)]
    pub fn fixture_freeze_video(&mut self) {
        let sid = self
            .joins
            .keys()
            .find(|sid| self.pumps.contains_key(*sid))
            .unwrap()
            .clone();
        let old = self
            .pumps
            .insert(sid, tokio::spawn(std::future::pending::<()>()))
            .unwrap();
        old.abort();
        self.frames.clear();
    }

    pub fn update_subscriptions(&mut self) {
        let mut current = HashSet::new();
        for p in self.room.remote_participants().into_values() {
            let identity = p.identity().to_string();
            for track in p.track_publications().into_values() {
                let should = match track.source() {
                    TrackSource::Microphone => true,
                    _ if uid(&identity) == "dorham-music" && track.kind() == TrackKind::Audio => {
                        true
                    }
                    TrackSource::Screenshare | TrackSource::ScreenshareAudio => {
                        self.watching.contains(uid(&identity))
                    }
                    _ => false,
                };
                let sid = track.sid().to_string();
                if track.source() == TrackSource::Screenshare && track.is_subscribed() {
                    // Keep the negotiated receiver for this publication. A full detach
                    // can race SFU transceiver reuse on an immediate reopen.
                    track.set_enabled(should);
                    if !should {
                        if let Some(pump) = self.pumps.remove(&sid) {
                            pump.abort()
                        }
                        continue;
                    }
                }
                if should && track.source() == TrackSource::Screenshare {
                    let join = self.joins.entry(sid.clone()).or_default();
                    if self.pumps.get(&sid).is_some_and(|p| p.is_finished()) {
                        self.pumps.remove(&sid);
                    }
                    if !self.pumps.contains_key(&sid)
                        && let Some(RemoteTrack::Video(video)) = track.track()
                    {
                        self.pumps.insert(
                            sid.clone(),
                            self.frames.receive(
                                uid(&identity).to_owned(),
                                &video,
                                join.last_frame.clone(),
                            ),
                        );
                    }
                    if join.retry(std::time::Instant::now()) {
                        // Only reset a stuck video subscription, leaving voice and other viewers alone.
                        if let Some(pump) = self.pumps.remove(&sid) {
                            pump.abort();
                        }
                        if track.is_subscribed() && join.attempts == 1 {
                            track.set_enabled(false);
                        } else {
                            // If re-enabling did not help, request a fresh receiver.
                            // Leave a tick between detach and re-subscribe.
                            track.set_subscribed(false);
                            self.selected.remove(&sid);
                            continue;
                        }
                    }
                }
                if should != self.selected.contains(&sid)
                    && !(track.source() == TrackSource::Screenshare && track.is_subscribed())
                {
                    track.set_subscribed(should)
                }
                if should {
                    current.insert(sid);
                }
            }
        }
        self.joins.retain(|sid, _| current.contains(sid));
        self.selected = current;
    }
    pub fn handle(&mut self, e: &RoomEvent) {
        match e {
            RoomEvent::Connected { .. }
            | RoomEvent::TrackPublished { .. }
            | RoomEvent::TrackUnpublished { .. }
            | RoomEvent::ParticipantConnected(_) => self.update_subscriptions(),
            RoomEvent::Reconnected => {
                self.selected.clear();
                self.update_subscriptions();
            }
            RoomEvent::TrackSubscribed {
                track: RemoteTrack::Video(track),
                participant,
                publication,
            } => {
                let id = uid(&participant.identity().to_string()).to_owned();
                if publication.source() == TrackSource::Screenshare && !self.watching.contains(&id)
                {
                    publication.set_enabled(false);
                    return;
                }
                if publication.source() == TrackSource::Screenshare && self.watching.contains(&id) {
                    let sid = publication.sid().to_string();
                    if let Some(pump) = self.pumps.insert(
                        sid,
                        self.frames.receive(
                            id,
                            track,
                            self.joins
                                .entry(publication.sid().to_string())
                                .or_default()
                                .last_frame
                                .clone(),
                        ),
                    ) {
                        pump.abort();
                    }
                }
            }
            RoomEvent::TrackSubscribed {
                track: RemoteTrack::Audio(track),
                participant,
                publication,
            } => {
                let identity = participant.identity().to_string();
                let key = if publication.source() == TrackSource::ScreenshareAudio {
                    if !self.watching.contains(uid(&identity)) {
                        return;
                    }
                    format!("stream:{}", uid(&identity))
                } else {
                    uid(&identity).to_string()
                };
                let sid = publication.sid().to_string();
                if let Some(pump) = self.pumps.remove(&sid) {
                    pump.abort()
                }
                let mut stream = NativeAudioStream::new(
                    track.rtc_track(),
                    48000,
                    if key.starts_with("stream:") || key == "dorham-music" {
                        2
                    } else {
                        1
                    },
                );
                let mixer = self.mixer.clone();
                self.pumps.insert(
                    sid.clone(),
                    tokio::spawn(async move {
                        while let Some(frame) = stream.next().await {
                            mixer.push(&sid, &key, &frame)
                        }
                        mixer.remove(&sid);
                    }),
                );
            }
            RoomEvent::TrackUnsubscribed { publication, .. } => {
                let sid = publication.sid().to_string();
                if let Some(j) = self.joins.get_mut(&sid) {
                    *j = StreamJoin::default();
                }
                if let Some(handle) = self.pumps.remove(&sid) {
                    handle.abort()
                }
                self.mixer.remove(&sid);
            }
            _ => {}
        }
    }
    pub async fn close(mut self) {
        self.disable();
        self.mixer.deafen(true);
        self.mic = None;
        self.output = None;
        let _ = timeout(Duration::from_secs(4), self.room.close()).await;
    }
}
impl Drop for Media {
    fn drop(&mut self) {
        self.disable();
        for (_, job) in self.pumps.drain() {
            job.abort()
        }
    }
}
