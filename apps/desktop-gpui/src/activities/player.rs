//! This is local playback only. Activity audio is summed into the same
//! 48 kHz receive mix as voice, before master gain and echo cancellation.
//! The real-time callback never downloads, decodes or opens a device.
use super::*;
use std::sync::{Arc, OnceLock};

const TRACK: &[u8] = include_bytes!("../../../web/src/games/assets/quick-games-loop.wav");

#[derive(Clone)]
struct Source {
    pcm: Arc<[f32]>,
    hz: u32,
    pos: u64,
}
impl Source {
    fn sample(&mut self, looped: bool) -> f32 {
        let mut i = (self.pos / 48000) as usize;
        if i >= self.pcm.len() {
            if !looped {
                return 0.;
            }
            self.pos %= self.pcm.len() as u64 * 48000;
            i = (self.pos / 48000) as usize
        }
        let fraction = (self.pos % 48000) as f32 / 48000.;
        self.pos += u64::from(self.hz);
        let x = self.pcm[i];
        let y = self.pcm.get(i + 1).copied().unwrap_or(x);
        x + (y - x) * fraction
    }
    fn ended(&self) -> bool {
        self.pos >= self.pcm.len() as u64 * 48000
    }
}
fn wave(bytes: &[u8], builtin: bool) -> Option<Source> {
    // Match Go validateCatalogSound. Only the bundled loop is longer.
    let max = if builtin { TRACK.len() } else { 65536 };
    if !(46..=max).contains(&bytes.len()) {
        return None;
    }
    let word = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let wide = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let hz = wide(24);
    if &bytes[..4] != b"RIFF"
        || wide(4) as usize != bytes.len() - 8
        || &bytes[8..16] != b"WAVEfmt "
        || wide(16) != 16
        || word(20) != 1
        || word(22) != 1
        || !(8000..=24000).contains(&hz)
        || wide(28) != hz * 2
        || word(32) != 2
        || word(34) != 16
        || &bytes[36..40] != b"data"
        || wide(40) as usize != bytes.len() - 44
        || !wide(40).is_multiple_of(2)
        || !builtin && wide(40) > hz * 6
    {
        return None;
    }
    let pcm = bytes[44..]
        .chunks_exact(2)
        .map(|p| i16::from_le_bytes([p[0], p[1]]) as f32 / 32768.)
        .collect();
    Some(Source { pcm, hz, pos: 0 })
}
pub(super) fn valid_clip(bytes: &[u8]) -> bool {
    wave(bytes, false).is_some()
}
fn theme() -> Option<Source> {
    static LOOP: OnceLock<Option<Source>> = OnceLock::new();
    LOOP.get_or_init(|| wave(TRACK, true)).clone()
}
fn beep(cue: &str) -> Source {
    // Match the web oscillator fallback, including each note's attack and decay.
    let tones: &[u16] = match cue {
        "roll" => &[175, 275, 365],
        "card" => &[330, 270],
        "turn" => &[370, 494],
        "success" => &[440, 554, 659],
        "finish" => &[392, 494, 587, 784],
        "tick" => &[349, 349],
        "miss" => &[294, 247],
        "capture" => &[330, 230],
        "deploy" => &[349, 466, 523],
        "check" => &[415, 349],
        "promote" => &[392, 523, 659],
        _ => &[295],
    };
    let mut pcm = vec![0.; (tones.len() - 1) * 1120 + 1760];
    for (i, &hz) in tones.iter().enumerate() {
        for n in 0..1760 {
            let t = n as f32 / 16000.;
            let phase = (t * hz as f32 * std::f32::consts::TAU).sin();
            let gain = if t < 0.008 {
                0.001 * 55f32.powf(t / 0.008)
            } else {
                0.055 * 55f32.powf(-(t - 0.008) / 0.092)
            };
            pcm[i * 1120 + n] += phase * gain;
        }
    }
    Source {
        pcm: pcm.into(),
        hz: 16000,
        pos: 0,
    }
}
enum Command {
    Cue(Source),
    Clip(Option<Source>),
    Levels {
        volume: u16,
        game: u16,
        theme: Option<Source>,
    },
}
pub struct Audio(Command);
#[derive(Default)]
pub struct Mix {
    clip: Option<Source>,
    cue: Option<Source>,
    theme: Option<Source>,
    volume: f32,
    game: f32,
}
impl Mix {
    pub fn apply(&mut self, audio: Audio) {
        match audio.0 {
            Command::Levels {
                volume,
                game,
                theme,
            } => {
                self.volume = volume.min(100) as f32 / 100.;
                self.game = game.min(100) as f32 / 100.;
                if volume == 0 {
                    self.clip = None
                }
                if game == 0 {
                    self.cue = None
                }
                if theme.is_none() || self.theme.is_none() {
                    self.theme = theme
                }
            }
            Command::Cue(src) => self.cue = Some(src),
            Command::Clip(src) => self.clip = src,
        }
    }
    pub fn next(&mut self) -> f32 {
        let mut out = 0.;
        if let Some(src) = self.clip.as_mut() {
            out += src.sample(false) * self.volume;
            if src.ended() {
                self.clip = None
            }
        }
        if let Some(src) = self.cue.as_mut() {
            out += src.sample(false) * self.game;
            if src.ended() {
                self.cue = None
            }
        }
        if let Some(src) = self.theme.as_mut() {
            out += src.sample(true) * self.game * 0.24
        }
        out
    }
}
#[derive(Default)]
pub(super) struct Player {
    epoch: String,
    last: Option<(u16, u16, bool)>,
    pub(super) nonce: String,
}
impl Desktop {
    fn activity_audio(&self, command: Command) {
        if cfg!(any(test, feature = "loopback-test"))
            || !self.rt.call.connected
            || self.rt.call.deaf()
            || self.rt.call.epoch.is_empty()
        {
            return;
        }
        self.action(crate::voice::Action::Activity(
            self.rt.call.epoch.clone(),
            Audio(command),
        ))
    }
    pub(super) fn sound_tick(&mut self) {
        let e = &self.rt.call.epoch;
        if self.activity.player.epoch != *e {
            self.activity.player = Player {
                epoch: e.clone(),
                ..Default::default()
            };
            self.activity.active_clip = None
        }
        let r = self.activity_ready() && !self.rt.call.deaf() && !e.is_empty();
        let prefs = &self.activity.preferences;
        let volume = if r { prefs.sounds } else { 0 };
        let blocked = self
            .activity
            .active_clip
            .as_ref()
            .is_some_and(|(uid, epoch)| {
                e != epoch || prefs.muted_clips.contains(uid) || volume == 0
            });
        let gameplay = r
            && self.panel.kind == "activity-game"
            && self.activity_in_room()
            && prefs.game_enabled;
        let game = if gameplay { prefs.game_volume } else { 0 };
        let looping = game > 0
            && self.panel.data["status"] == "playing"
            && number(&self.panel.data, "pausedUntil") == 0
            && self.panel.choices["music"] == true;
        if blocked {
            self.stop_clip()
        }
        if self.activity.player.last != Some((volume, game, looping)) {
            self.activity.player.last = Some((volume, game, looping));
            self.activity_audio(Command::Levels {
                volume,
                game,
                theme: if looping { theme() } else { None },
            })
        }
    }
    pub(super) fn stop_clip(&mut self) {
        self.activity.player.nonce.clear();
        self.activity.active_clip = None;
        self.activity_audio(Command::Clip(None))
    }
    pub(super) fn play_clip(&mut self, bytes: &[u8]) {
        self.sound_tick();
        if self.activity.active_clip.is_some()
            && let Some(src) = wave(bytes, false)
        {
            self.activity_audio(Command::Clip(Some(src)))
        }
    }
    pub(super) fn game_cue(&mut self, cue: &str) {
        if !self.activity.preferences.game_enabled
            || self.activity.preferences.game_volume == 0
            || !self.activity_in_room()
            || self.rt.call.deaf()
        {
            return;
        }
        self.sound_tick();
        self.activity_audio(Command::Cue(beep(cue)))
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn bundled_music_is_valid_and_cannot_be_remote_audio() {
        assert!(!super::valid_clip(super::TRACK));
        let mut source = super::theme().unwrap();
        let samples = source.pcm.len();
        assert_eq!(source.hz, 16000);
        assert_eq!(samples, 122880);
        let start = source.sample(true);
        source.pos = samples as u64 * 48000;
        assert_eq!(source.sample(true), start);
    }
    #[test]
    fn bounded_wave_and_volume() {
        let mut data = super::TRACK[..48].to_vec();
        data[4..8].copy_from_slice(&40u32.to_le_bytes());
        data[40..44].copy_from_slice(&4u32.to_le_bytes());
        data[44..46].copy_from_slice(&16384i16.to_le_bytes());
        let src = super::wave(&data, false).unwrap();
        let mut mix = super::Mix::default();
        mix.apply(super::Audio(super::Command::Levels {
            volume: 50,
            game: 0,
            theme: None,
        }));
        mix.apply(super::Audio(super::Command::Clip(Some(src))));
        assert_eq!(mix.next(), 0.25);
        mix.apply(super::Audio(super::Command::Levels {
            volume: 0,
            game: 0,
            theme: None,
        }));
        assert_eq!(mix.next(), 0.);
        for bad in [0, 4, 8, 16, 20, 22, 28, 32, 34, 36, 40] {
            let mut invalid = data.clone();
            invalid[bad] ^= 1;
            assert!(!super::valid_clip(&invalid))
        }
        assert!(!super::valid_clip(&[0; 44]));
    }
    #[test]
    fn game_cues_are_finite_and_local() {
        for cue in [
            "move", "roll", "card", "turn", "success", "finish", "tick", "miss", "capture",
            "deploy", "check", "promote",
        ] {
            let b = super::beep(cue);
            assert!(b.pcm.iter().all(|v| v.is_finite() && v.abs() < 0.2));
            assert!(b.pcm.iter().any(|v| v.abs() > 0.01));
        }
    }
}
