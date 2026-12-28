//! Windows audio I/O. Callbacks never block on a network or UI operation.
//! The SFU and WebRTC processor work in 10 ms, 48 kHz frames.
use anyhow::{Result, anyhow};
use cpal::{
    FromSample, Sample, SampleFormat, SizedSample, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use livekit::webrtc::{
    audio_frame::AudioFrame,
    audio_source::{AudioSourceOptions, native::NativeAudioSource},
};
pub mod check;
mod deep;
pub(crate) mod processing;
use processing::{Controls, Processor};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub input: String,
    pub output: String,
    pub gain: u16,
    pub volume: u16,
    pub mic_boost: bool,
    pub playback_boost: bool,
    pub clarity: bool,
    pub strong: bool,
    pub echo: bool,
    pub suppress: bool,
    pub automatic: bool,
    pub sensitivity: u16,
    pub gate: bool,
    pub levels: HashMap<String, u16>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            input: String::new(),
            output: String::new(),
            gain: 100,
            volume: 100,
            mic_boost: false,
            playback_boost: false,
            clarity: false,
            strong: false,
            echo: true,
            suppress: true,
            automatic: true,
            sensitivity: 2,
            gate: false,
            levels: Default::default(),
        }
    }
}
impl Settings {
    // Keep percentages compatible with earlier profiles. +45 dB = 100 * 10^(45/20).
    pub const MAX_GAIN: u16 = 17_783;
    pub fn gain_limit(&self) -> u16 {
        if self.mic_boost { Self::MAX_GAIN } else { 250 }
    }
    pub fn volume_limit(&self) -> u16 {
        if self.playback_boost { 400 } else { 200 }
    }
    pub fn normalize(&mut self) {
        self.gain = self.gain.min(self.gain_limit());
        let max = self.volume_limit();
        self.volume = self.volume.min(max);
        for (id, value) in &mut self.levels {
            *value = (*value).min(if id == "dorham-music" { 200 } else { max });
        }
        self.sensitivity = self.sensitivity.min(100);
        if !self.suppress {
            self.strong = false;
        }
    }
    pub fn requires_capture_restart(&self, next: &Self) -> bool {
        self.input != next.input
    }
}
#[derive(Default, Clone)]
pub struct Devices {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
}
pub fn devices() -> Devices {
    let host = cpal::default_host();
    Devices {
        inputs: host
            .input_devices()
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|d| d.name().ok())
            .collect(),
        outputs: host
            .output_devices()
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|d| d.name().ok())
            .collect(),
    }
}
fn device(input: bool, name: &str) -> Result<cpal::Device> {
    let h = cpal::default_host();
    if name.is_empty() {
        if input {
            h.default_input_device()
        } else {
            h.default_output_device()
        }
    } else if input {
        h.input_devices()?
            .find(|d| d.name().ok().as_deref() == Some(name))
    } else {
        h.output_devices()?
            .find(|d| d.name().ok().as_deref() == Some(name))
    }
    .ok_or_else(|| {
        anyhow!(if input {
            "Microphone not found. Connect a microphone or choose another input."
        } else {
            "Audio output not found. Choose another speaker."
        })
    })
}
pub fn device_error(message: &str) -> String {
    let lower = message.to_lowercase();
    if lower.contains("permission") || lower.contains("access") || lower.contains("80070005") {
        "Windows denied microphone access. Allow desktop apps under Microphone privacy.".into()
    } else if lower.contains("deviceinuse") || lower.contains("busy") || lower.contains("8889000a")
    {
        "Another app is using this microphone exclusively. Close it or disable exclusive mode."
            .into()
    } else {
        format!("Microphone unavailable. {message}")
    }
}

#[derive(Default)]
struct InputQueue {
    samples: VecDeque<[f32; 2]>,
    key: String,
    buffering: bool,
    target: usize,
    ramp: f32,
    last: [f32; 2],
}
struct Mix {
    heard: HashMap<String, std::time::Instant>,
    activity: crate::activities::Mix,
    speech: VecDeque<crate::speech::Clip>,
    inputs: HashMap<String, InputQueue>,
    settings: Settings,
    reverse: VecDeque<i16>,
    phase: u64,
    current: [f32; 2],
}
impl Mix {
    fn new(settings: Settings) -> Self {
        Self {
            heard: HashMap::new(),
            inputs: HashMap::new(),
            speech: VecDeque::new(),
            activity: Default::default(),
            settings,
            reverse: VecDeque::with_capacity(9600),
            phase: 0,
            current: [0.; 2],
        }
    }
    fn push(&mut self, track: &str, key: &str, pcm: &[i16], channels: usize) {
        if channels == 0 {
            return;
        }
        let queue = self
            .inputs
            .entry(track.to_string())
            .or_insert_with(|| InputQueue {
                samples: VecDeque::with_capacity(9600),
                key: key.into(),
                buffering: key.starts_with("stream:"),
                target: 960,
                ..Default::default()
            });
        for frame in pcm.chunks_exact(channels) {
            queue.samples.push_back([
                frame[0] as f32 / 32768.,
                frame[channels.min(2) - 1] as f32 / 32768.,
            ]);
        }
        // A sleeping laptop must not replay old conversation after resume.
        if queue.samples.len() > 9600 {
            queue.samples.drain(..queue.samples.len() - 4800);
        }
    }
    fn next(&mut self) -> [f32; 2] {
        let mut v = [0.; 2];
        for q in self.inputs.values_mut() {
            if q.buffering && q.samples.len() >= q.target {
                q.buffering = false
            }
            if !q.buffering
                && let Some(frame) = q.samples.pop_front()
            {
                let level = (self
                    .settings
                    .levels
                    .get(&q.key)
                    .copied()
                    .unwrap_or(if q.key == "dorham-music" { 30 } else { 100 }))
                .min(self.settings.volume_limit()) as f32
                    / 100.;
                q.last = [frame[0] * level, frame[1] * level];
                q.ramp = if q.key.starts_with("stream:") {
                    (q.ramp + 1. / 240.).min(1.)
                } else {
                    1.
                };
            } else if q.key.starts_with("stream:") {
                if !q.buffering {
                    q.target = (q.target + 480).min(2880);
                    q.buffering = true;
                }
                q.ramp = (q.ramp - 1. / 240.).max(0.);
            } else {
                continue;
            }
            for (dest, sample) in v.iter_mut().zip(q.last) {
                *dest += sample * q.ramp;
            }
        }
        while let Some(clip) = self.speech.front_mut() {
            if let Some(x) = clip.next() {
                let level = (*self.settings.levels.get(&clip.user).unwrap_or(&100))
                    .min(self.settings.volume_limit()) as f32
                    / 100.;
                v[0] += x * level;
                v[1] += x * level;
                break;
            }
            self.speech.pop_front();
        }
        let act = self.activity.next();
        v[0] += act;
        v[1] += act;
        for x in &mut v {
            *x = (*x * self.settings.volume.min(self.settings.volume_limit()) as f32 / 100.)
                .clamp(-1., 1.)
        }
        if self.reverse.len() >= 9600 {
            self.reverse.drain(..480);
        }
        self.reverse.push_back(((v[0] + v[1]) * 16383.) as i16);
        v
    }
}
#[derive(Clone)]
pub struct Mixer {
    mix: Arc<Mutex<Mix>>,
    private: bool,
    pub deaf: Arc<AtomicBool>,
    pub output_alive: Arc<AtomicBool>,
    #[cfg(any(test, feature = "loopback-test"))]
    pub received: Arc<AtomicU32>,
}
impl Mixer {
    pub fn new(settings: Settings) -> Self {
        Self {
            mix: Arc::new(Mutex::new(Mix::new(settings))),
            private: false,
            deaf: Arc::new(AtomicBool::new(false)),
            output_alive: Arc::new(AtomicBool::new(false)),
            #[cfg(any(test, feature = "loopback-test"))]
            received: Arc::new(AtomicU32::new(0)),
        }
    }
    pub fn configure(&self, s: &Settings) {
        if let Ok(mut mix) = self.mix.lock() {
            mix.settings = s.clone();
        }
    }
    fn observe(mix: &mut Mix, key: &str, data: &[i16]) {
        if key.starts_with("stream:") || data.is_empty() {
            return;
        }
        let energy: i64 = data.iter().map(|&x| i64::from(x).pow(2)).sum();
        if energy >= 80 * 80 * data.len() as i64 {
            let now = std::time::Instant::now();
            if let Some(t) = mix.heard.get_mut(key) {
                *t = now;
            } else {
                mix.heard.insert(key.to_owned(), now);
            }
        }
    }
    pub fn recent(&self, me: &str, muted: bool) -> Vec<String> {
        let Ok(mut mix) = self.mix.lock() else {
            return Vec::new();
        };
        mix.heard.retain(|key, time| {
            time.elapsed() < Duration::from_millis(350) && !(key.is_empty() && muted)
        });
        mix.heard
            .keys()
            .map(|key| {
                if key.is_empty() {
                    me.to_owned()
                } else {
                    key.clone()
                }
            })
            .collect()
    }
    pub fn push(&self, track: &str, key: &str, frame: &AudioFrame<'_>) {
        if let Ok(mut mix) = self.mix.lock() {
            Self::observe(&mut mix, key, frame.data.as_ref());
            if self.deaf.load(Ordering::Acquire) || (!self.private && check::active()) {
                return;
            }
            #[cfg(any(test, feature = "loopback-test"))]
            if frame.data.iter().any(|v| v.unsigned_abs() > 200) {
                self.received.fetch_add(1, Ordering::Relaxed);
            }
            mix.push(track, key, frame.data.as_ref(), frame.num_channels as usize);
        }
    }
    pub fn remove(&self, track: &str) {
        if let Ok(mut mix) = self.mix.lock() {
            mix.inputs.remove(track);
        }
    }
    pub fn activity(&self, audio: crate::activities::Audio) {
        if let Ok(mut mix) = self.mix.lock()
            && !self.deaf.load(Ordering::Acquire)
        {
            mix.activity.apply(audio)
        }
    }
    pub fn speech(&self, clip: Option<crate::speech::Clip>) {
        if let Ok(mut mix) = self.mix.lock() {
            if let Some(c) = clip {
                if mix.speech.len() < 12 && !self.deaf.load(Ordering::Acquire) {
                    mix.speech.push_back(c)
                }
            } else {
                mix.speech.clear()
            }
        }
    }
    pub fn deafen(&self, value: bool) {
        self.deaf.store(value, Ordering::Release);
        if value && let Ok(mut mix) = self.mix.lock() {
            mix.inputs.clear();
            mix.speech.clear();
            mix.activity = Default::default();
            mix.reverse.clear();
            mix.current = [0.; 2]
        }
    }
    fn play<T: Sample + FromSample<f32>>(&self, output: &mut [T], channels: usize, rate: u32) {
        self.output_alive.store(true, Ordering::Relaxed);
        output.fill(T::from_sample(0f32));
        if self.deaf.load(Ordering::Acquire) {
            return;
        }
        let Ok(mut m) = self.mix.try_lock() else {
            return;
        };
        if !self.private && check::active() {
            // Discard call audio during a local check rather than replaying stale conversation.
            m.inputs.clear();
            m.speech.clear();
            m.activity = Default::default();
            m.reverse.clear();
            m.current = [0.; 2];
            return;
        }
        for dest in output.chunks_exact_mut(channels) {
            m.phase += 48000;
            while m.phase >= rate as u64 {
                m.phase -= rate as u64;
                m.current = m.next();
            }
            if channels == 1 {
                dest[0] = T::from_sample((m.current[0] + m.current[1]) * 0.5)
            } else {
                dest[0] = T::from_sample(m.current[0]);
                dest[1] = T::from_sample(m.current[1])
            }
        }
    }
    fn reverse(&self) -> [i16; 480] {
        let mut frame = [0i16; 480];
        if let Ok(mut m) = self.mix.try_lock()
            && m.reverse.len() >= 480
        {
            for (dest, s) in frame.iter_mut().zip(m.reverse.drain(..480)) {
                *dest = s
            }
        }
        frame
    }
}
fn output<T: SizedSample + FromSample<f32>>(
    dev: &cpal::Device,
    config: &cpal::StreamConfig,
    mixer: Mixer,
    fail: mpsc::UnboundedSender<String>,
) -> Result<Stream> {
    let (channels, rate) = (config.channels as usize, config.sample_rate.0);
    Ok(dev.build_output_stream(
        config,
        move |d: &mut [T], _| mixer.play(d, channels, rate),
        move |_| {
            let _ = fail.send("Speaker disconnected. Check your output device.".into());
        },
        None,
    )?)
}
pub fn speaker(
    settings: &Settings,
    mixer: Mixer,
    fail: mpsc::UnboundedSender<String>,
) -> Result<Stream> {
    let dev = device(false, &settings.output)?;
    let config = dev.default_output_config()?;
    let stream = match config.sample_format() {
        SampleFormat::F32 => output::<f32>(&dev, &config.config(), mixer, fail)?,
        SampleFormat::I16 => output::<i16>(&dev, &config.config(), mixer, fail)?,
        SampleFormat::I32 => output::<i32>(&dev, &config.config(), mixer, fail)?,
        SampleFormat::U16 => output::<u16>(&dev, &config.config(), mixer, fail)?,
        _ => {
            return Err(anyhow!(
                "Unsupported speaker format. Select another output device."
            ));
        }
    };
    stream.play()?;
    Ok(stream)
}
pub type Pcm = [i16; 480];
struct Capture {
    frame: Pcm,
    at: usize,
    phase: u64,
    previous: f32,
    tx: mpsc::Sender<Pcm>,
    muted: Arc<AtomicBool>,
}
impl Capture {
    fn put<T: Sample>(&mut self, source: &[T], channels: usize, rate: u32)
    where
        f32: FromSample<T>,
    {
        if self.muted.load(Ordering::Acquire) {
            self.at = 0;
            self.previous = 0.;
            return;
        }
        for samples in source.chunks_exact(channels) {
            let next =
                samples.iter().map(|x| f32::from_sample(*x)).sum::<f32>() / (channels as f32);
            self.phase += 48000;
            while self.phase >= rate as u64 {
                self.phase -= rate as u64;
                let x = next + (self.previous - next) * (self.phase as f32 / 48000.);
                self.frame[self.at] = (x.clamp(-1., 1.) * 32767.) as i16;
                self.at += 1;
                if self.at == 480 {
                    let _ = self.tx.try_send(self.frame);
                    self.at = 0;
                }
            }
            self.previous = next;
        }
    }
}
fn input<T: SizedSample>(
    dev: &cpal::Device,
    config: &cpal::StreamConfig,
    mut capture: Capture,
    fail: mpsc::UnboundedSender<String>,
) -> Result<Stream>
where
    f32: FromSample<T>,
{
    let (channels, rate) = (config.channels as usize, config.sample_rate.0);
    let muted = capture.muted.clone();
    Ok(dev.build_input_stream(config,move|d:&[T],_|capture.put(d,channels,rate),move|_|{
        muted.store(true,Ordering::Release);
        let _=fail.send("Microphone disconnected. Reconnect your input device or select another microphone.".into());
    },None)?)
}
pub fn open_input(
    settings: &Settings,
    muted: Arc<AtomicBool>,
    fail: mpsc::UnboundedSender<String>,
) -> Result<(Stream, mpsc::Receiver<Pcm>)> {
    let dev = device(true, &settings.input)?;
    let config = dev.default_input_config()?;
    let (tx, rx) = mpsc::channel(8);
    let c = Capture {
        frame: [0; 480],
        at: 0,
        phase: 0,
        previous: 0.,
        tx,
        muted,
    };
    let stream = match config.sample_format() {
        SampleFormat::F32 => input::<f32>(&dev, &config.config(), c, fail)?,
        SampleFormat::I16 => input::<i16>(&dev, &config.config(), c, fail)?,
        SampleFormat::I32 => input::<i32>(&dev, &config.config(), c, fail)?,
        SampleFormat::U16 => input::<u16>(&dev, &config.config(), c, fail)?,
        _ => {
            return Err(anyhow!(
                "Unsupported microphone format. Choose another input."
            ));
        }
    };
    stream.play()?;
    Ok((stream, rx))
}
/// Safety interlock shared with the UI and global-shortcut workers. Microphone
/// samples stop immediately, even while the call actor is awaiting publication.
#[derive(Clone, Default)]
pub struct Cutoff(Arc<std::sync::atomic::AtomicUsize>);
impl Cutoff {
    pub fn hold(&self) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }
    pub fn release(&self) {
        let previous = self.0.fetch_sub(1, Ordering::AcqRel);
        debug_assert!(previous > 0)
    }
    pub fn active(&self) -> bool {
        self.0.load(Ordering::Acquire) > 0
    }
}
pub struct Mic {
    pub source: NativeAudioSource,
    pub mute: Arc<AtomicBool>,
    pub level: Arc<AtomicU32>,
    controls: watch::Sender<Controls>,
    _stream: Option<Stream>,
    pump: JoinHandle<()>,
}
fn scale_input(pcm: &mut [i16], gain: u16) -> u32 {
    // Sample the slider once per 10 ms frame, without republishing the track.
    let percent = gain.min(Settings::MAX_GAIN) as f32;
    let mut peak = 0u32;
    for sample in pcm {
        *sample = (*sample as f32 * percent / 100.) as i16;
        peak = peak.max(sample.unsigned_abs() as u32);
    }
    peak
}
impl Drop for Mic {
    fn drop(&mut self) {
        self.mute.store(true, Ordering::Release);
        self.pump.abort()
    }
}
impl Mic {
    pub fn configure(&self, settings: &Settings) {
        self.controls.send_replace(Controls::from(settings));
    }

    pub fn start(
        settings: Settings,
        mixer: Mixer,
        fail: mpsc::UnboundedSender<String>,
        test_tone: Option<u32>,
        cutoff: Cutoff,
    ) -> Result<Self> {
        let mute = Arc::new(AtomicBool::new(true));
        let level = Arc::new(AtomicU32::new(0));
        let (controls, parameters) = watch::channel(Controls::from(&settings));
        let source = NativeAudioSource::new(
            AudioSourceOptions {
                echo_cancellation: false,
                noise_suppression: false,
                auto_gain_control: false,
            },
            48000,
            1,
            0,
        );
        let src = source.clone();
        let meter = level.clone();
        let gate = mute.clone();
        let (stream, mut rx) = if let Some(hz) = test_tone {
            anyhow::ensure!(
                cfg!(any(test, feature = "loopback-test")),
                "Synthetic source disabled"
            );
            let (tx, rx) = mpsc::channel(8);
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_millis(10));
                let mut phase = 0f32;
                tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    tick.tick().await;
                    let data = std::array::from_fn(|_| {
                        phase = (phase + hz as f32 / 48000.).fract();
                        ((phase * std::f32::consts::TAU).sin() * 8800.) as i16
                    });
                    if tx.send(data).await.is_err() {
                        break;
                    }
                }
            });
            (None, rx)
        } else {
            let (s, r) = open_input(&settings, mute.clone(), fail.clone())?;
            (Some(s), r)
        };
        let pump = tokio::spawn(async move {
            let mut processor = None;
            loop {
                // Capture intentionally stops yielding PCM while muted. Silence still produces frames.
                let was_muted = gate.load(Ordering::Acquire);
                if was_muted {
                    processor = None;
                }
                let mut pcm = match tokio::time::timeout(Duration::from_secs(3), rx.recv()).await {
                    Ok(Some(frame)) => frame,
                    Err(_) if was_muted || gate.load(Ordering::Acquire) => {
                        processor = None;
                        continue;
                    }
                    _ => {
                        gate.store(true, Ordering::Release);
                        let _ = fail
                            .send("Microphone audio stopped. Reconnecting automatically…".into());
                        break;
                    }
                };
                if gate.load(Ordering::Acquire) || cutoff.active() || check::active() {
                    meter.store(0, Ordering::Relaxed);
                    processor = None;
                    continue;
                }
                let params = *parameters.borrow();
                let peak = processor
                    .get_or_insert_with(|| Processor::new(params))
                    .process(&mut pcm, params, test_tone.is_none(), Some(&mixer));
                if let Ok(mut mix) = mixer.mix.lock() {
                    Mixer::observe(&mut mix, "", &pcm);
                }
                meter.store(peak, Ordering::Relaxed);
                let frame = AudioFrame {
                    data: Cow::Borrowed(&pcm),
                    sample_rate: 48000,
                    num_channels: 1,
                    samples_per_channel: 480,
                };
                if gate.load(Ordering::Acquire) || cutoff.active() || check::active() {
                    processor = None;
                    continue;
                }
                if !matches!(
                    tokio::time::timeout(Duration::from_secs(3), src.capture_frame(&frame)).await,
                    Ok(Ok(_))
                ) {
                    gate.store(true, Ordering::Release);
                    let _ =
                        fail.send("Microphone audio stopped. Reconnecting automatically…".into());
                    break;
                }
            }
        });
        Ok(Self {
            source,
            mute,
            level,
            controls,
            _stream: stream,
            pump,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quiet_voice_activity_excludes_screen_and_silence() {
        let mixer = Mixer::new(Settings::default());
        {
            let mut mix = mixer.mix.lock().unwrap();
            Mixer::observe(&mut mix, "stream:other", &[800; 480]);
            Mixer::observe(&mut mix, "silent", &[0; 480]);
            Mixer::observe(&mut mix, "quiet", &[100; 480]);
            Mixer::observe(&mut mix, "", &[200; 480]);
        }
        assert_eq!(mixer.recent("self", true), vec!["quiet"]);
    }
    #[test]
    fn gain_is_live_and_does_not_replace_the_capture_device() {
        let before = Settings::default();
        let mut next = before.clone();
        next.gain = 50;
        next.volume = 0;
        next.levels.insert("guest".into(), 90);
        assert!(!before.requires_capture_restart(&next));
        next.input = "new device".into();
        assert!(before.requires_capture_restart(&next));
        next.input.clear();
        next.echo = false;
        assert!(!before.requires_capture_restart(&next));
        let mut frame = [1200, -1800];
        assert_eq!(scale_input(&mut frame, 50), 900);
        assert_eq!(frame, [600, -900]);
        let mut frame = [20_000, -20_000];
        assert_eq!(scale_input(&mut frame, 200), 32768);
        assert_eq!(frame, [i16::MAX, i16::MIN]);
        assert_eq!(scale_input(&mut frame, 0), 0);
        assert_eq!(frame, [0, 0]);
    }
    #[test]
    fn capture_is_exact_and_muting_discards_partial_input() {
        let (tx, mut rx) = mpsc::channel(8);
        let mut c = Capture {
            frame: [0; 480],
            at: 0,
            phase: 0,
            previous: 0.,
            tx,
            muted: Arc::new(AtomicBool::new(false)),
        };
        c.put(&[0.5_f32; 882], 2, 44100);
        assert!(rx.try_recv().unwrap()[10] > 15000);
        c.put(&[1_f32; 180], 1, 48000);
        c.muted.store(true, Ordering::Release);
        c.put(&[1_f32; 1440], 1, 48000);
        assert!(rx.try_recv().is_err());
        assert_eq!(c.at, 0);
    }
    #[test]
    fn shared_audio_rebuffers_and_fades_without_delaying_speech() {
        let mut mix = Mix::new(Settings::default());
        mix.push("s", "stream:1", &[8192; 960], 2);
        mix.push("mic", "1", &[4096; 1], 1);
        assert_eq!(mix.next(), [0.125; 2]);
        mix.push("s", "stream:1", &[8192; 960], 2);
        for _ in 0..960 {
            mix.next();
        }
        assert!(mix.next()[0] > 0.);
        for _ in 0..241 {
            mix.next();
        }
        assert_eq!(mix.next(), [0.; 2]);
        assert_eq!(mix.inputs["s"].target, 1440);
        mix.push("s", "stream:1", &[8192; 1920], 2);
        assert_eq!(mix.next(), [0.; 2]);
        mix.push("s", "stream:1", &[8192; 960], 2);
        assert!(mix.next()[0] > 0.);
    }
    #[test]
    fn mix_volume_and_deafen() {
        let m = Mixer::new(Settings::default());
        let push = || {
            m.push(
                "t",
                "u",
                &AudioFrame {
                    data: Cow::Borrowed(&[8192; 480]),
                    sample_rate: 48000,
                    num_channels: 1,
                    samples_per_channel: 480,
                },
            )
        };
        push();
        let mut dest = [0f32; 160];
        m.play(&mut dest, 2, 48000);
        assert_eq!(dest, [0.25; 160]);
        let mut s = Settings::default();
        s.levels.insert("u".into(), 200);
        m.configure(&s);
        m.play(&mut dest, 2, 48000);
        assert_eq!(dest, [0.5; 160]);
        m.deafen(true);
        push();
        m.play(&mut dest, 2, 48000);
        assert_eq!(dest, [0.; 160]);
        m.deafen(false);
        m.play(&mut dest, 2, 48000);
        assert_eq!(dest, [0.; 160]);
    }
}

#[test]
fn queued_mutes_hold_input_until_all_are_applied() {
    let cut = Cutoff::default();
    let mic = cut.clone();
    cut.hold();
    cut.hold();
    assert!(mic.active());
    cut.release();
    assert!(mic.active());
    cut.release();
    assert!(!mic.active());
}
