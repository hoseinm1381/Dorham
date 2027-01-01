use super::*;
use livekit::webrtc::{rtp_sender::RtpSender, stats::RtcStats};

#[derive(Default)]
pub(super) struct Protection {
    level: usize,
    healthy: u8,
    applied: Option<(u64, u64, u32)>,
    #[cfg(test)]
    pub inject_loss: bool,
    pub mono: Arc<AtomicBool>,
    pub fps: Arc<std::sync::atomic::AtomicU32>,
}

fn pressure(loss: f64, rtt: f64, capacity: f64) -> usize {
    let mut level = 0;
    for (i, (l, r, b)) in [
        (0.01, 0.22, 1200000.),
        (0.025, 0.32, 800000.),
        (0.05, 0.45, 500000.),
        (0.09, 0.65, 300000.),
        (0.16, 1., 170000.),
    ]
    .into_iter()
    .enumerate()
    {
        if loss >= l || rtt >= r || (capacity > 0. && capacity < b) {
            level = i + 1
        }
    }
    level
}

fn apply(sender: RtpSender, bps: u64, fps: Option<u32>) -> bool {
    let mut p = sender.parameters();
    if p.encodings.len() != 1 {
        return false;
    }
    let e = &mut p.encodings[0];
    e.max_bitrate = Some(bps);
    if let Some(fps) = fps {
        e.max_framerate = Some(fps as f64)
    }
    sender.set_parameters(p).is_ok()
}

impl Protection {
    // Stopping the audio track also stops the adaptive controller. Restore the
    // sender, not just the capture loop, and retry transient WebRTC failures.
    pub fn video_only(&mut self, total: u64, restore: impl FnOnce(u64, u32) -> bool) {
        if self.fps.load(Ordering::Relaxed) == 0 {
            return;
        }
        if restore(total, 30) {
            self.fps.store(0, Ordering::Relaxed);
            self.applied = None;
        }
    }

    pub fn restore_video(&mut self, video: &LocalVideoTrack, total: u64) {
        self.video_only(total, |bps, fps| {
            video
                .transceiver()
                .is_some_and(|v| apply(v.sender(), bps, Some(fps)))
        });
    }

    fn observe(&mut self, level: usize) {
        if level >= self.level {
            self.level = level;
            self.healthy = 0
        } else {
            self.healthy += 1;
            if self.healthy >= 5 {
                self.healthy = 0;
                self.level -= 1
            }
        }
    }

    fn budget(&self, total: u64) -> (u64, u64, u32) {
        let i = self.level;
        let budget = total.min([1500000, 1000000, 620000, 360000, 190000, 90000][i]);
        let audio = (budget / 4).min([48000, 48000, 48000, 40000, 32000, 24000][i]);
        (budget - audio, audio, [30, 24, 15, 8, 4, 1][i])
    }

    pub async fn update(&mut self, video: &LocalVideoTrack, audio: &LocalAudioTrack, total: u64) {
        let Ok((Ok(a), Ok(v))) = timeout(Duration::from_millis(250), async {
            tokio::join!(audio.get_stats(), video.get_stats())
        })
        .await
        else {
            return;
        };
        let mut sample = None;
        for stat in a.into_iter().chain(v) {
            let level = match stat {
                RtcStats::RemoteInboundRtp(s) => pressure(
                    s.remote_inbound.fraction_lost,
                    s.remote_inbound.round_trip_time,
                    0.,
                ),
                RtcStats::CandidatePair(s) if s.candidate_pair.nominated => pressure(
                    0.,
                    s.candidate_pair.current_round_trip_time,
                    if s.candidate_pair.available_outgoing_bitrate < total as f64 {
                        s.candidate_pair.available_outgoing_bitrate
                    } else {
                        0.
                    },
                ),
                _ => continue,
            };
            sample = Some(level.max(sample.unwrap_or(0)));
        }
        #[cfg(test)]
        if self.inject_loss && sample.is_some() {
            sample = Some(pressure(0.18, 0.7, 150000.));
        }
        if let Some(level) = sample {
            self.observe(level)
        }
        let target @ (vb, ab, fps) = self.budget(total);
        self.mono.store(ab < 48000, Ordering::Relaxed);
        self.fps.store(fps, Ordering::Relaxed);
        if self.applied == Some(target) {
            return;
        }
        let (Some(v), Some(a)) = (video.transceiver(), audio.transceiver()) else {
            return;
        };
        // Lower the larger allocation first. Never renegotiate or republish.
        let old = self.applied.unwrap_or_else(|| {
            let (v, a) = encoding_budget(total, None, true);
            (v, a, 30)
        });
        let set_video = || apply(v.sender(), vb, Some(fps));
        let set_audio = || apply(a.sender(), ab, None);
        let ok = if vb <= old.0 {
            set_video() && set_audio()
        } else {
            set_audio() && set_video()
        };
        if ok {
            self.applied = Some(target);
            #[cfg(test)]
            if self.inject_loss && fps == 1 && ab <= 24000 {
                super::WEAK_APPLIED.store(true, Ordering::Release)
            }
        }
        #[cfg(test)]
        eprintln!("screen sender limits {target:?} applied={ok}");
    }
}

// Smooth the stereo width over 10 ms and limit peaks without a hard clip.
#[derive(Default)]
pub(super) struct Width(pub f32);
impl Width {
    pub fn frame(&mut self, samples: &mut [i16], mono: bool) {
        let end = if mono { 0. } else { 1. };
        if !mono && self.0 == 1. {
            return;
        }
        let step = (end - self.0) / (samples.len() / 2) as f32;
        for pair in samples.chunks_exact_mut(2) {
            self.0 += step;
            let (l, r) = (pair[0] as f32, pair[1] as f32);
            let mid = (l + r) * 0.5;
            let side = (l - r) * 0.5 * self.0;
            for (s, x) in pair.iter_mut().zip([mid + side, mid - side]) {
                let peak = (x.abs() - 28000.).max(0.);
                *s = if peak > 0. {
                    x.signum() * (28000. + peak / (1. + peak / 4200.))
                } else {
                    x
                } as i16;
            }
        }
        self.0 = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stopping_audio_releases_the_video_sender_limits_even_after_a_failed_attempt() {
        let mut p = Protection::default();
        p.observe(pressure(0.18, 0.02, 0.));
        let low = p.budget(750_000);
        p.applied = Some(low);
        p.fps.store(low.2, Ordering::Relaxed);
        p.video_only(750_000, |_, _| false);
        assert_eq!(p.fps.load(Ordering::Relaxed), 1);
        p.video_only(750_000, |bps, fps| {
            assert_eq!((bps, fps), (750_000, 30));
            true
        });
        assert_eq!(p.fps.load(Ordering::Relaxed), 0);
        assert!(p.applied.is_none());
        p.video_only(750_000, |_, _| panic!("already restored"));
    }
    #[test]
    fn fast_attack_slow_recovery() {
        let mut p = Protection::default();
        p.observe(pressure(0.18, 0.02, 0.));
        assert_eq!(p.budget(750000), (67500, 22500, 1));
        for _ in 0..4 {
            p.observe(0)
        }
        assert_eq!(p.level, 5);
        for _ in 0..21 {
            p.observe(0)
        }
        assert_eq!(p.budget(1500000), (1452000, 48000, 30));
        for level in 0..6 {
            p.level = level;
            for cap in [64000, 300000, 750000, 1500000] {
                let (v, a, _) = p.budget(cap);
                assert!(v + a <= cap && a <= 48000 && a > 0);
            }
        }
    }
    #[test]
    fn stereo_recovers_and_peaks_are_limited() {
        let mut width = Width(1.);
        let mut original = [32000, -32000];
        width.frame(&mut original, false);
        assert_eq!(original, [32000, -32000]);
        let mut pcm = [10000, 4000].repeat(480);
        width.frame(&mut pcm, true);
        assert!(pcm[958].abs_diff(pcm[959]) <= 1);
        let mut pcm = [32767, -32768].repeat(480);
        width.frame(&mut pcm, false);
        assert!(pcm[958] > 28000 && pcm[958] < 32767 && pcm[959] < -28000);
    }
}
