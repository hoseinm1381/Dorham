//! Local-only device checks. Raw input stays in memory so the same five seconds
//! can be replayed through different filters. No test frame enters a call.
use super::{
    Mixer, Pcm, Settings, open_input,
    processing::{Controls, Processor},
    speaker,
};
use anyhow::{Result, bail, ensure};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;
static PRIVATE: AtomicUsize = AtomicUsize::new(0);
pub fn active() -> bool {
    PRIVATE.load(Ordering::Acquire) != 0
}
struct Privacy;
impl Privacy {
    fn enter() -> Self {
        PRIVATE.fetch_add(1, Ordering::AcqRel);
        Self
    }
}
impl Drop for Privacy {
    fn drop(&mut self) {
        // Drain the device and system loopback before resuming the live microphone.
        thread::sleep(Duration::from_millis(220));
        PRIVATE.fetch_sub(1, Ordering::AcqRel);
    }
}
type Clip = Arc<Zeroizing<Vec<Pcm>>>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Record,
    Monitor,
    Play,
    Tone,
}
const MAX_FRAMES: usize = 500;
#[derive(Default)]
struct Progress {
    epoch: u64,
    stop: AtomicBool,
    frames: AtomicUsize,
    peak: AtomicU32,
    clipped: AtomicBool,
}
impl Progress {
    fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Acquire) || !crate::broadcast::capture_allowed(self.epoch)
    }
    fn advance(&self, n: usize, peak: u32) {
        self.frames.store(n, Ordering::Relaxed);
        self.peak.store(peak, Ordering::Relaxed);
        if peak >= 32767 {
            self.clipped.store(true, Ordering::Relaxed);
        }
    }
}
struct Running {
    mode: Mode,
    progress: Arc<Progress>,
    reply: mpsc::Receiver<Result<Option<Clip>>>,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.progress.stop.store(true, Ordering::Release);
    }
}
#[derive(Default)]
pub struct Check {
    worker: Option<Running>,
    clip: Option<Clip>,
    pub error: String,
    pub clipped: bool,
    pub finished: Option<Mode>,
}
impl Check {
    pub fn mode(&self) -> Option<Mode> {
        self.worker.as_ref().map(|w| w.mode)
    }
    pub fn seconds(&self) -> f32 {
        self.worker
            .as_ref()
            .map(|w| w.progress.frames.load(Ordering::Relaxed))
            .unwrap_or_else(|| self.clip.as_ref().map_or(0, |v| v.len())) as f32
            / 100.
    }
    pub fn has_clip(&self) -> bool {
        self.clip.is_some()
    }
    pub fn level(&self) -> u32 {
        self.peak().min(32768) * 100 / 32768
    }
    pub fn peak(&self) -> u32 {
        self.worker
            .as_ref()
            .map(|w| w.progress.peak.load(Ordering::Relaxed))
            .unwrap_or_default()
    }
    pub fn start(&mut self, mode: Mode, settings: Settings) {
        if self.worker.is_some() || (mode == Mode::Play && self.clip.is_none()) {
            return;
        }
        self.error.clear();
        self.clipped = false;
        self.finished = None;
        if mode == Mode::Record {
            self.clip = None;
        }
        let clip = self.clip.clone();
        let progress = Arc::new(Progress {
            epoch: crate::broadcast::capture_epoch(),
            ..Default::default()
        });
        let local = progress.clone();
        let (tx, reply) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("dorham-device-check".into())
            .spawn(move || {
                let result = {
                    let _privacy = Privacy::enter();
                    match mode {
                        Mode::Record | Mode::Monitor => {
                            record(&settings, &local, mode == Mode::Record)
                        }
                        Mode::Play | Mode::Tone => playback(
                            &settings,
                            &local,
                            if mode == Mode::Play { clip } else { None },
                        )
                        .map(|_| None),
                    }
                };
                let _ = tx.send(result);
            });
        if let Err(e) = worker {
            self.error = e.to_string();
            return;
        }
        self.worker = Some(Running {
            mode,
            progress,
            reply,
        });
    }
    pub fn stop(&self) {
        if let Some(w) = &self.worker {
            w.progress.stop.store(true, Ordering::Release);
        }
    }
    pub fn poll(&mut self) -> bool {
        let Some(w) = self.worker.as_ref() else {
            return false;
        };
        self.clipped = w.progress.clipped.load(Ordering::Relaxed);
        match w.reply.try_recv() {
            Ok(Ok(clip)) => {
                if let Some(clip) = clip {
                    self.clip = Some(clip);
                }
                self.finished = Some(w.mode);
            }
            Ok(Err(e)) => {
                self.error = if matches!(w.mode, Mode::Monitor | Mode::Record) {
                    super::device_error(&e.to_string())
                } else {
                    e.to_string()
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = "The audio check stopped unexpectedly.".into()
            }
            Err(mpsc::TryRecvError::Empty) => return true,
        }
        self.worker = None;
        false
    }
}

fn record(s: &Settings, progress: &Progress, save: bool) -> Result<Option<Clip>> {
    let (fail, mut errors) = tokio::sync::mpsc::unbounded_channel();
    let (_device, mut rx) = open_input(s, Arc::new(AtomicBool::new(false)), fail)?;
    let mut frames = Zeroizing::new(Vec::with_capacity(if save { MAX_FRAMES } else { 0 }));
    let params = Controls::from(s);
    let mut processor = Processor::new(params);
    let mut last = Instant::now();
    let mut n = 0;
    let limit = if save { MAX_FRAMES } else { 3000 };
    while !progress.cancelled() && n < limit {
        if let Ok(e) = errors.try_recv() {
            bail!("{e}");
        }
        if let Ok(mut pcm) = rx.try_recv() {
            last = Instant::now();
            if save {
                frames.push(pcm);
            }
            n += 1;
            let peak = processor.process(&mut pcm, params, true, None);
            progress.advance(n, peak);
        } else {
            ensure!(
                last.elapsed() < Duration::from_secs(2),
                "No sound data from this device."
            );
            thread::sleep(Duration::from_millis(3));
        }
    }
    Ok((!frames.is_empty()).then(|| Arc::new(frames)))
}
fn tone(index: usize) -> Pcm {
    std::array::from_fn(|i| {
        let n = (index * 480 + i) as f32;
        let edge = n.min(14400. - n).clamp(0., 480.) / 480.;
        ((n * std::f32::consts::TAU * 520. / 48000.).sin() * 1310. * edge) as i16
    })
}
fn playback(s: &Settings, progress: &Progress, clip: Option<Clip>) -> Result<()> {
    let (fail, mut errors) = tokio::sync::mpsc::unbounded_channel();
    let mut mix = Mixer::new(Settings {
        volume: s.volume,
        playback_boost: s.playback_boost,
        ..Default::default()
    });
    mix.private = true;
    let params = Controls::from(s);
    let mut processor = Processor::new(params);
    let count = clip.as_ref().map_or(30, |c| c.len());
    let mut n = 0;
    let mut last = Instant::now();
    let mut device = None;
    loop {
        if progress.cancelled() {
            return Ok(());
        }
        if let Ok(e) = errors.try_recv() {
            bail!("{e}");
        }
        let queued = mix
            .mix
            .lock()
            .map_err(|_| anyhow::anyhow!("Audio device closed."))?
            .inputs
            .get("check")
            .map_or(0, |q| q.samples.len());
        if n == count && queued == 0 {
            break;
        }
        if n < count && queued < 2880 {
            let mut pcm = clip.as_ref().map_or_else(|| tone(n), |c| c[n]);
            let peak = if clip.is_some() {
                processor.process(&mut pcm, params, true, None)
            } else {
                1310
            };
            n += 1;
            progress.advance(n, peak);
            if let Ok(mut m) = mix.mix.lock() {
                m.push("check", "check", &pcm, 1);
            }
            last = Instant::now();
            if device.is_none() && (n >= 5 || n == count) {
                device = Some(speaker(s, mix.clone(), fail.clone())?);
                last = Instant::now();
            }
        } else {
            ensure!(
                last.elapsed() < Duration::from_secs(2),
                "The audio output did not respond."
            );
            thread::sleep(Duration::from_millis(4));
        }
    }
    thread::sleep(Duration::from_millis(65));
    drop(device);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_check_retains_only_the_local_clip_until_closed() {
        let mut check = Check::default();
        let progress = Arc::new(Progress::default());
        let (tx, reply) = mpsc::channel();
        check.worker = Some(Running {
            mode: Mode::Record,
            progress: progress.clone(),
            reply,
        });
        let data = Arc::new(Zeroizing::new(vec![[41; 480]; MAX_FRAMES]));
        let weak = Arc::downgrade(&data);
        progress.advance(499, 103);
        assert_eq!(check.peak(), 103);
        assert_eq!(check.level(), 0);
        progress.advance(500, 32768);
        assert!(check.poll());
        assert_eq!(check.level(), 100);
        check.stop();
        assert!(progress.stop.load(Ordering::Acquire));
        tx.send(Ok(Some(data))).unwrap();
        assert!(!check.poll() && check.has_clip() && check.clipped);
        assert_eq!(check.seconds(), 5.);
        let _dropped = std::mem::take(&mut check);
        drop(_dropped);
        assert!(weak.upgrade().is_none());
        assert!(!check.has_clip());
    }
    #[test]
    fn test_tone_is_quiet_and_fades_at_both_ends() {
        assert_eq!(tone(0)[0], 0);
        assert!(tone(29)[479].abs() < 4);
        assert!((0..30).flat_map(tone).all(|x| x.abs() <= 1310));
    }
}
