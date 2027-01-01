//! The live microphone and the local playback check share this 48 kHz mono chain.
//! Only a device change needs a different input stream or LiveKit publication.
use super::{Mixer, Pcm, Settings, scale_input};
use livekit::webrtc::native::apm::AudioProcessingModule;
use nnnoiseless::DenoiseState;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Controls {
    gain: u16,
    echo: bool,
    automatic: bool,
    suppress: bool,
    strong: bool,
    clarity: bool,
    sensitivity: Option<u16>,
}
impl From<&Settings> for Controls {
    fn from(s: &Settings) -> Self {
        Self {
            gain: s.gain.min(s.gain_limit()),
            echo: s.echo,
            automatic: s.automatic,
            suppress: s.suppress,
            strong: s.suppress && s.strong,
            clarity: s.clarity,
            sensitivity: s.gate.then_some(s.sensitivity.min(100)),
        }
    }
}

struct Filter {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}
impl Filter {
    fn new(b: [f32; 3], a: [f32; 3]) -> Self {
        Self {
            b: b.map(|x| x / a[0]),
            a: [a[1] / a[0], a[2] / a[0]],
            z: [0.; 2],
        }
    }
    fn step(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}
// Same 80 Hz roll-off and 2 dB speech presence at 2.5 kHz as voice-clarity.ts.
fn clarity() -> [Filter; 2] {
    let (sin, cos) = (std::f32::consts::TAU * 80. / 48000.).sin_cos();
    let alpha = sin * std::f32::consts::FRAC_1_SQRT_2;
    let h = (1. + cos) / 2.;
    let high = Filter::new([h, -2. * h, h], [1. + alpha, -2. * cos, 1. - alpha]);
    let (sin, cos) = (std::f32::consts::TAU * 2500. / 48000.).sin_cos();
    let alpha = sin / (2. * 0.8);
    let g = 10f32.powf(2. / 40.);
    let presence = Filter::new(
        [1. + alpha * g, -2. * cos, 1. - alpha * g],
        [1. + alpha / g, -2. * cos, 1. - alpha / g],
    );
    [high, presence]
}
pub(crate) fn sensitivity_db(n: u16) -> f32 {
    -50.0 + (n.min(100) as f32) * 0.44
}
pub(crate) fn sensitivity_threshold(n: u16) -> u32 {
    (32767.0 * 10f32.powf(sensitivity_db(n) / 20.0)).round() as u32
}

// Use the quietest 10 ms frame in each second to avoid learning speech peaks.
// Drop promptly when the room quiets down. Bound the floor so sustained
// speech cannot raise the opening threshold beyond about -40 dBFS.
#[derive(Default)]
struct AutoGate {
    frames: u8,
    minimum: u32,
    floor: u32,
}
impl AutoGate {
    fn threshold(&mut self, peak: u32) -> u32 {
        self.floor = self.floor.min(peak);
        self.minimum = if self.frames == 0 {
            peak
        } else {
            self.minimum.min(peak)
        };
        self.frames += 1;
        if self.frames == 100 {
            self.floor = self.minimum.min(164);
            self.frames = 0;
        }
        (self.floor * 2).max(64)
    }
}
pub(super) struct Processor {
    params: Controls,
    apm: AudioProcessingModule,
    denoiser: Option<Box<DenoiseState<'static>>>,
    eq: [Filter; 2],
    deep: Option<super::deep::Worker>,
    tail: u8,
    gate_gain: f32,
    auto_gate: AutoGate,
}

impl Processor {
    pub fn new(params: Controls) -> Self {
        let mut apm = AudioProcessingModule::new(params.echo, params.automatic, true, false);
        let _ = apm.set_stream_delay_ms(40);
        Self {
            params,
            apm,
            denoiser: params.suppress.then(DenoiseState::new),
            eq: clarity(),
            deep: params.strong.then(super::deep::Worker::start).flatten(),
            tail: 0,
            gate_gain: if params.sensitivity.is_none() {
                1.0
            } else {
                0.0
            },
            auto_gate: AutoGate::default(),
        }
    }
    pub fn process(
        &mut self,
        pcm: &mut Pcm,
        next: Controls,
        real: bool,
        mixer: Option<&Mixer>,
    ) -> u32 {
        let old = self.params;
        if old.echo != next.echo || old.automatic != next.automatic || old.suppress != next.suppress
        {
            *self = Self::new(next);
        } else {
            if old.clarity != next.clarity {
                self.eq = clarity();
            }
            if old.strong != next.strong {
                self.deep = next.strong.then(super::deep::Worker::start).flatten();
            }
            if old.sensitivity != next.sensitivity {
                self.tail = 0;
                self.gate_gain = if next.sensitivity.is_none() { 1.0 } else { 0.0 };
                self.auto_gate = AutoGate::default();
            }
            self.params = next;
        }
        if real {
            if next.echo
                && let Some(mixer) = mixer
            {
                let _ = self
                    .apm
                    .process_reverse_stream(&mut mixer.reverse(), 48000, 1);
            }
            let _ = self.apm.process_stream(pcm, 48000, 1);
            if next.clarity {
                let [low, presence] = &mut self.eq;
                for sample in pcm.iter_mut() {
                    *sample = presence.step(low.step(*sample as f32)).round() as i16;
                }
            }
            let filtered = match &mut self.deep {
                Some(worker) => match worker.step(pcm) {
                    Some(ok) => ok,
                    None => {
                        self.deep = None;
                        false
                    }
                },
                None => false,
            };
            if !filtered && let Some(model) = &mut self.denoiser {
                // Help the model detect faint voices before boosting. Keep its input
                // inside the PCM range and compensate before applying final gain.
                let peak = pcm
                    .iter()
                    .map(|x| x.unsigned_abs())
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let gain = (next.gain as f32 / 100.).max(1.).min(32767. / peak as f32);
                let input = pcm.map(|x| (x as f32 * gain).clamp(-32768., 32767.));
                let mut out = [0f32; 480];
                model.process_frame(&mut out, &input);
                for (s, x) in pcm.iter_mut().zip(out) {
                    *s = (x / gain).round() as i16;
                }
            }
        }
        let peak = scale_input(pcm, next.gain);
        let threshold = match next.sensitivity {
            Some(n) => sensitivity_threshold(n),
            None => self.auto_gate.threshold(peak),
        };
        if peak >= threshold {
            self.tail = 24;
        }
        if self.tail > 0 {
            self.tail -= 1;
            if self.gate_gain < 1.0 {
                let start = self.gate_gain;
                let step = (1.0 - start) / pcm.len() as f32;
                for (i, s) in pcm.iter_mut().enumerate() {
                    *s = (*s as f32 * (start + step * (i + 1) as f32)).round() as i16;
                }
                self.gate_gain = 1.0;
            }
        } else if self.gate_gain > 0.0 {
            // Smooth 10ms fade-out ramp to avoid clicks/pops at word endings.
            let start = self.gate_gain;
            let step = start / pcm.len() as f32;
            for (i, s) in pcm.iter_mut().enumerate() {
                *s = (*s as f32 * (start - step * (i + 1) as f32).max(0.0)).round() as i16;
            }
            self.gate_gain = 0.0;
        } else {
            pcm.fill(0);
        }
        peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn meter_and_gate_use_the_same_raw_peak_at_every_slider_position() {
        let mut s = Settings {
            gate: true,
            ..Default::default()
        };
        let mut p = Processor::new(Controls::from(&s));
        for n in 0..=100 {
            s.sensitivity = n;
            let threshold = sensitivity_threshold(n) as i16;
            let mut quiet = [threshold - 1; 480];
            let mut loud = [threshold; 480];
            p.process(&mut quiet, Controls::from(&s), false, None);
            p.process(&mut loud, Controls::from(&s), false, None);
            assert_eq!(quiet, [0; 480]);
            assert_eq!(loud[479], threshold);
        }
        assert!(3277 >= sensitivity_threshold(50));
    }
    #[test]
    fn auto_gate_learns_steady_noise_and_reopens_for_quiet_speech() {
        let controls = Controls::from(&Settings::default());
        let mut p = Processor::new(controls);
        for _ in 0..130 {
            p.process(&mut [120; 480], controls, false, None);
        }
        let mut noise = [120; 480];
        p.process(&mut noise, controls, false, None);
        assert_eq!(noise, [0; 480]);
        let mut voice = [400; 480];
        p.process(&mut voice, controls, false, None);
        assert_eq!(voice[479], 400);
        for _ in 0..30 {
            p.process(&mut [0; 480], controls, false, None);
        }
        let mut quiet = [100; 480];
        p.process(&mut quiet, controls, false, None);
        assert_eq!(quiet[479], 100);
    }
    #[test]
    fn old_profiles_never_opt_into_boost_and_disabling_it_discards_excess() {
        let mut settings: Settings = serde_json::from_str(
            r#"{"gain":175,"volume":180,"levels":{"user":0,"stream:user":200}}"#,
        )
        .unwrap();
        assert!(!settings.mic_boost && !settings.playback_boost);
        settings.normalize();
        assert_eq!((settings.gain, settings.volume), (175, 180));
        assert_eq!(settings.levels["user"], 0);
        settings.gain = 65535;
        settings.volume = 999;
        settings.levels.insert("stream:user".into(), 390);
        assert_eq!(Controls::from(&settings).gain, 250);
        settings.mic_boost = true;
        settings.playback_boost = true;
        settings.normalize();
        let blob = serde_json::to_string(&settings).unwrap();
        let mut settings: Settings = serde_json::from_str(&blob).unwrap();
        assert_eq!((settings.gain, settings.volume), (17783, 400));
        assert_eq!(settings.levels["stream:user"], 390);
        settings.mic_boost = false;
        settings.playback_boost = false;
        settings.normalize();
        assert_eq!((settings.gain, settings.volume), (250, 200));
        assert_eq!(settings.levels["stream:user"], 200);
        assert_eq!(settings.levels["user"], 0);
    }
    #[test]
    fn live_boost_gate_and_reset_control_actual_pcm() {
        let mut s = Settings::default();
        let mut p = Processor::new(Controls::from(&s));
        for (boost, value, expected) in [
            (false, 700, 250),
            (true, 700, 700),
            (true, 17783, 17783),
            (true, 0, 0),
        ] {
            s.gain = value;
            s.mic_boost = boost;
            let mut pcm = [100; 480];
            assert_eq!(
                p.process(&mut pcm, Controls::from(&s), false, None),
                expected
            );
            assert_eq!(pcm[70], expected as i16);
        }
        s.gain = 100;
        s.gate = true;
        let mut pcm = [100; 480];
        p.process(&mut pcm, Controls::from(&s), false, None);
        assert_eq!(pcm, [0; 480]);
        s.gate = false;
        let mut pcm = [100; 480];
        p.process(&mut pcm, Controls::from(&s), false, None);
        assert_eq!(pcm, [100; 480]);
    }
    #[test]
    fn clarity_removes_rumble_and_preserves_speech_band() {
        let energy = |hz: f32| {
            let [mut low, mut pres] = clarity();
            (0..4800)
                .map(|i| {
                    pres.step(low.step((i as f32 * std::f32::consts::TAU * hz / 48000.).sin()))
                        .powi(2)
                })
                .skip(2400)
                .sum::<f32>()
        };
        assert!(energy(20.) < 10.);
        assert!((1700.0..2000.).contains(&energy(2500.)));
    }
    #[test]
    fn standard_is_rnnoise_and_off_drops_both_models() {
        let mut settings = Settings::default();
        let mut p = Processor::new(Controls::from(&settings));
        assert!(p.denoiser.is_some() && p.deep.is_none());
        let start = std::time::Instant::now();
        for n in 0..500 {
            let mut pcm =
                std::array::from_fn(|i| (((n * 480 + i) as f32 * 0.042).sin() * 5200.) as i16);
            p.process(&mut pcm, Controls::from(&settings), true, None);
            std::hint::black_box(pcm);
        }
        eprintln!("Standard 500 frames {:?}", start.elapsed());
        settings.suppress = false;
        p.process(&mut [0; 480], Controls::from(&settings), true, None);
        assert!(p.denoiser.is_none() && p.deep.is_none());
    }
    #[test]
    fn strong_noise_processing_handles_real_frames_and_remains_mutable() {
        let mut settings = Settings {
            strong: true,
            clarity: true,
            ..Default::default()
        };
        let mut p = Processor::new(Controls::from(&settings));
        for n in 0..50 {
            let mut pcm =
                std::array::from_fn(|i| (((n * 480 + i) as f32 * 0.034).sin() * 4400.) as i16);
            p.process(&mut pcm, Controls::from(&settings), true, None);
            assert!(p.denoiser.is_some());
        }
        settings.suppress = false;
        settings.gain = 0;
        let mut pcm = [32000; 480];
        p.process(&mut pcm, Controls::from(&settings), true, None);
        assert!(p.denoiser.is_none());
        assert_eq!(pcm, [0; 480]);
    }
    #[test]
    fn playback_boost_reaches_the_mixer_with_a_hard_clip_limit() {
        let mut s = Settings {
            playback_boost: true,
            ..Default::default()
        };
        s.levels.insert("p".into(), 350);
        let mut mix = super::super::Mix::new(s);
        mix.push("t", "p", &[4096, 32767, 4096], 1);
        assert_eq!(mix.next(), [0.4375; 2]);
        assert_eq!(mix.next(), [1.; 2]);
        mix.settings.playback_boost = false;
        assert_eq!(mix.next(), [0.25; 2]);
    }
}
