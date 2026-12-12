//! Only the configured shortcuts and their modifiers are polled during a call.
//! No keyboard hook, text stream, or key history.
use super::{Event, Guard, KeyAction, Shared};
use crate::voice::{Action, Live};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{OnceLock, atomic::Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::GetForegroundWindow,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    #[default]
    Open,
    Push,
    Toggle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Binding {
    key: i32,
    modifiers: u8,
}
fn map() -> &'static HashMap<String, i32> {
    static MAP: OnceLock<HashMap<String, i32>> = OnceLock::new();
    MAP.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../../packages/contracts/src/voice-keys.json"
        ))
        .expect("voice keys")
    })
}
impl Binding {
    pub const fn chord(letter: u8) -> Self {
        Self {
            key: letter as i32,
            modifiers: 5,
        }
    }
    fn code(self) -> Option<&'static str> {
        map()
            .iter()
            .find_map(|(name, val)| (*val == self.key).then_some(name.as_str()))
    }
    pub fn format(self) -> String {
        let mut title = String::new();
        if self.modifiers & 1 > 0 {
            title.push_str("Ctrl + ")
        }
        if self.modifiers & 2 > 0 {
            title.push_str("Alt + ")
        }
        if self.modifiers & 4 > 0 {
            title.push_str("Shift + ")
        }
        let code = self.code().unwrap_or("Unassigned");
        title.push_str(
            code.strip_prefix("Key")
                .or_else(|| code.strip_prefix("Digit"))
                .unwrap_or(code),
        );
        title
    }
    fn valid(self) -> bool {
        self.modifiers < 8
            && self.code().is_some()
            && !(self.modifiers & 2 != 0 && self.key == 115)
            && !(self.modifiers & 3 == 3 && self.key == 46)
    }
    pub fn record(keystroke: &gpui::Keystroke) -> Option<Self> {
        let m = keystroke.modifiers;
        if m.platform || m.function {
            return None;
        }
        let key = keystroke.key.as_str();
        let code = match key {
            "space" | " " => "Space".to_owned(),
            "up" | "down" | "left" | "right" => format!("Arrow{key}"),
            "\x60" | "~" => "Backquote".to_owned(),
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphabetic() => format!("Key{s}"),
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_digit() => format!("Digit{s}"),
            _ => key.to_owned(),
        };
        let key = *map().iter().find(|(k, _)| k.eq_ignore_ascii_case(&code))?.1;
        let result = Self {
            key,
            modifiers: (m.control as u8) | ((m.alt as u8) << 1) | ((m.shift as u8) << 2),
        };
        result.valid().then_some(result)
    }
    fn during_text(self) -> bool {
        self.modifiers & 3 != 0 || (112..=123).contains(&self.key)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Preferences {
    pub mode: Mode,
    pub background: bool,
    pub voice: Binding,
    pub mute: Binding,
    pub deaf: Binding,
    pub enabled: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            mode: Mode::Open,
            background: true,
            voice: Binding::chord(b'V'),
            mute: Binding::chord(b'M'),
            deaf: Binding::chord(b'D'),
            enabled: true,
        }
    }
}
impl Preferences {
    // The global worker performs the action. Suppress the matching in-app
    // command, e.g. Ctrl+Shift+V must not also paste into the composer.
    pub fn consumes(&self, binding: Binding) -> bool {
        binding.during_text()
            && (self.enabled && (binding == self.mute || binding == self.deaf)
                || self.mode != Mode::Open && binding == self.voice)
    }
    pub fn valid(&self) -> bool {
        self.voice.valid()
            && self.mute.valid()
            && self.deaf.valid()
            && (!self.enabled
                || self.mute != self.deaf
                    && (self.mode == Mode::Open
                        || self.voice != self.mute && self.voice != self.deaf))
    }
}
#[derive(Default, Debug)]
struct Edge {
    armed: bool,
    down: bool,
}
impl Edge {
    /// Joining or unlocking while a key is held must never open the microphone.
    /// Changing modifiers requires a fresh press.
    fn update(&mut self, ready: bool, pressed: bool, chord: bool) -> Option<bool> {
        let down = ready && pressed && chord && (self.armed || self.down);
        self.armed = ready && !pressed;
        if self.down == down {
            return None;
        }
        self.down = down;
        Some(down)
    }
}

#[derive(Clone)]
pub(super) struct Context {
    pub call: u64,
    pub tx: Live,
    pub typing: bool,
    pub blocked: bool,
    pub prefs: Preferences,
    pub refreshed: Instant,
}
fn pressed(vk: i32) -> bool {
    unsafe { GetAsyncKeyState(vk) < 0 }
}
fn mods() -> u8 {
    (pressed(17) as u8)
        | ((pressed(18) as u8) << 1)
        | ((pressed(16) as u8) << 2)
        | (((pressed(91) || pressed(92)) as u8) << 3)
}
/// Release through the media queue even when the main window is busy.
struct Held {
    tx: Live,
    active: Guard,
}
impl Drop for Held {
    fn drop(&mut self) {
        self.active.held.store(false, Ordering::Release);
        self.tx.send(Action::SafetyMute);
    }
}
pub(super) fn run(shared: Shared, guard: Guard, events: async_channel::Sender<Event>) {
    let mut previous: Option<Context> = None;
    let mut latch: Option<Held> = None;
    let mut edges: [Edge; 3] = Default::default();
    while !guard.exit.load(Ordering::Acquire) {
        let now = Instant::now();
        let current = shared.lock().ok().and_then(|s| s.keys.clone());
        let Some(state) = current else {
            latch.take();
            previous = None;
            edges = Default::default();
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        if previous
            .as_ref()
            .is_none_or(|old| old.call != state.call || old.prefs != state.prefs)
        {
            latch.take();
            edges = Default::default();
            if state.prefs.mode != Mode::Open {
                state.tx.send(Action::SafetyMute)
            }
        }
        let app = guard.main.load(Ordering::Acquire);
        let foreground = app != 0 && unsafe { GetForegroundWindow() as usize == app };
        let blocked = state.blocked
            || guard.blocked()
            || now.saturating_duration_since(state.refreshed) > Duration::from_secs(2);
        let ready = !blocked
            && (state.prefs.background || foreground)
            && (state.prefs.enabled || state.prefs.mode != Mode::Open);
        let prefs = &state.prefs;
        let modifiers = if ready { mods() } else { 0 };
        for (ix, (binding, enabled, action)) in [
            (
                prefs.voice,
                prefs.mode != Mode::Open,
                if prefs.mode == Mode::Push {
                    KeyAction::Hold
                } else {
                    KeyAction::Mic
                },
            ),
            (prefs.mute, prefs.enabled, KeyAction::Mic),
            (prefs.deaf, prefs.enabled, KeyAction::Deaf),
        ]
        .into_iter()
        .enumerate()
        {
            let allowed =
                enabled && ready && (!foreground || !state.typing || binding.during_text());
            let hit = edges[ix].update(
                allowed,
                allowed && pressed(binding.key),
                modifiers == binding.modifiers,
            );
            match hit {
                Some(true) => {
                    if action == KeyAction::Hold {
                        guard.held.store(true, Ordering::Release);
                        latch = Some(Held {
                            tx: state.tx.clone(),
                            active: guard.clone(),
                        });
                    }
                    if events
                        .try_send(Event::Key(state.call, action, Instant::now()))
                        .is_err()
                    {
                        latch.take();
                        return;
                    }
                }
                Some(false) if ix == 0 => {
                    latch.take();
                }
                _ => {}
            }
        }
        previous = Some(state);
        std::thread::sleep(Duration::from_millis(if ready { 16 } else { 70 }));
    }
}

#[cfg(test)]
mod tests {
    use super::{Binding, Edge, Mode, Preferences};
    #[test]
    fn safe_press_and_release() {
        let mut e = Edge::default();
        for sample in [
            (false, true, true),
            (true, true, true),
            (true, false, true),
            (true, true, false),
            (true, true, true),
            (true, false, true),
        ] {
            assert_eq!(e.update(sample.0, sample.1, sample.2), None)
        }
        assert_eq!(e.update(true, true, true), Some(true));
        assert_eq!(e.update(true, true, true), None);
        assert_eq!(e.update(false, true, true), Some(false));
        assert_eq!(e.update(true, true, true), None);
        assert_eq!(e.update(true, false, true), None);
        assert_eq!(e.update(true, true, true), Some(true));
        assert_eq!(e.update(true, true, false), Some(false));
        assert_eq!(e.update(true, true, true), None);
    }
    #[test]
    fn disallow_hazards_and_duplicates() {
        let mut prefs = Preferences::default();
        assert!(prefs.valid());
        assert!(prefs.consumes(prefs.mute));
        assert!(!prefs.consumes(prefs.voice));
        assert_eq!(prefs.voice.format(), "Ctrl + Shift + V");
        prefs.mode = Mode::Push;
        assert!(prefs.consumes(prefs.voice));
        prefs.voice = prefs.deaf;
        assert!(!prefs.valid());
        assert!(
            !Binding {
                key: 115,
                modifiers: 2
            }
            .valid()
        );
        assert!(
            !Binding {
                key: 46,
                modifiers: 3
            }
            .valid()
        );
        assert!(
            !Binding {
                key: 0,
                modifiers: 0
            }
            .valid()
        );
        assert!(
            !Binding {
                key: 86,
                modifiers: 0
            }
            .during_text()
        );
        assert!(Binding::chord(b'M').during_text());
    }
}
