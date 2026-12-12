//! Only the configured shortcuts and their modifiers are polled during a call.
//! No keyboard hook, text stream, or key history.
use super::{Event, Guard, KeyAction, Shared};
use crate::voice::{Action, Live};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{OnceLock, atomic::Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState},
    WindowsAndMessaging::GetForegroundWindow,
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
        let mut keys: HashMap<String, i32> = serde_json::from_str(include_str!(
            "../../../../packages/contracts/src/voice-keys.json"
        ))
        .expect("voice keys");
        // The shared Tauri contract lists keypad operators but omits their
        // main keyboard counterparts. These are Windows virtual keys.
        for (name, code) in [
            ("Semicolon", 0xba),
            ("Equal", 0xbb),
            ("Comma", 0xbc),
            ("Minus", 0xbd),
            ("Period", 0xbe),
            ("Slash", 0xbf),
            ("BracketLeft", 0xdb),
            ("Backslash", 0xdc),
            ("BracketRight", 0xdd),
            ("Quote", 0xde),
        ] {
            keys.insert(name.to_owned(), code);
        }
        keys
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
        if let Some(num) = code.strip_prefix("Numpad") {
            title.push_str("Num ");
            title.push_str(match num {
                "Multiply" => "*",
                "Subtract" => "-",
                "Divide" => "/",
                "Add" => "+",
                "Decimal" => ".",
                _ => num,
            });
        } else {
            title.push_str(match code {
                "CapsLock" => "Caps Lock",
                "Digit8" if self.modifiers & 4 != 0 => "8 (*)",
                "Semicolon" => ";",
                "Equal" => "=",
                "Comma" => ",",
                "Minus" => "-",
                "Period" => ".",
                "Slash" => "/",
                "BracketLeft" => "[",
                "Backslash" => "\\",
                "BracketRight" => "]",
                "Quote" => "'",
                _ => code
                    .strip_prefix("Key")
                    .or_else(|| code.strip_prefix("Digit"))
                    .unwrap_or(code),
            });
        }
        title
    }
    fn valid(self) -> bool {
        self.modifiers < 8
            && self.code().is_some()
            && !(self.modifiers & 2 != 0 && self.key == 115)
            && !(self.modifiers & 3 == 3 && self.key == 46)
    }
    pub fn record(keystroke: &gpui::Keystroke) -> Option<Self> {
        // GetKeyState is synchronized with the current UI key message.
        // GPUI translates VK_DIVIDE and VK_OEM_2 to the same "/" string.
        Self::from_key(&keystroke.key, keystroke.modifiers, |key| {
            !cfg!(any(test, feature = "loopback-test")) && unsafe { GetKeyState(key) < 0 }
        })
    }
    pub fn caps_lock(m: gpui::Modifiers) -> Option<Self> {
        Self::from_key("CapsLock", m, |_| false)
    }
    fn from_key(key: &str, m: gpui::Modifiers, down: impl Fn(i32) -> bool) -> Option<Self> {
        if m.platform || m.function {
            return None;
        }
        let mut modifiers = (m.control as u8) | ((m.alt as u8) << 1) | ((m.shift as u8) << 2);
        let keypad = match key {
            "*" => Some(106),
            "+" => Some(107),
            "-" => Some(109),
            "." | "," => Some(110),
            "/" => Some(111),
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_digit() => {
                Some(96 + i32::from(s.as_bytes()[0] - b'0'))
            }
            _ => None,
        };
        if let Some(key) = keypad.filter(|&vk| down(vk)) {
            return Some(Self { key, modifiers });
        }
        // Shift is folded into the character by the GPUI Windows backend.
        // The actual global binding must still test the physical modifier.
        let shifted = "!@#$%^&*()_+{}|:\"<>?~";
        let plain = "1234567890-=[]\\;',./\x60";
        let key = if key.len() == 1
            && let Some(i) = shifted.find(key)
        {
            modifiers |= 4;
            &plain[i..i + 1]
        } else {
            key
        };
        let code = match key {
            "space" | " " => "Space".to_owned(),
            "caps-lock" | "caps_lock" | "caps lock" => "CapsLock".to_owned(),
            "-" => "Minus".to_owned(),
            "/" => "Slash".to_owned(),
            "=" => "Equal".to_owned(),
            ";" => "Semicolon".to_owned(),
            "," => "Comma".to_owned(),
            "." => "Period".to_owned(),
            "[" => "BracketLeft".to_owned(),
            "]" => "BracketRight".to_owned(),
            "\\" => "Backslash".to_owned(),
            "'" => "Quote".to_owned(),
            "up" | "down" | "left" | "right" => format!("Arrow{key}"),
            "\x60" | "~" => "Backquote".to_owned(),
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphabetic() => format!("Key{s}"),
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_digit() => format!("Digit{s}"),
            _ => key.to_owned(),
        };
        let key = *map().iter().find(|(k, _)| k.eq_ignore_ascii_case(&code))?.1;
        let result = Self { key, modifiers };
        result.valid().then_some(result)
    }
    fn during_text(self) -> bool {
        self.modifiers & 3 != 0 || matches!(self.key, 20 | 106 | 107 | 109..=123)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Preferences {
    pub mode: Mode,
    pub background: bool,
    #[serde(default)]
    pub scope_saved: bool,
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
            scope_saved: true,
            voice: Binding::chord(b'V'),
            mute: Binding::chord(b'M'),
            deaf: Binding::chord(b'D'),
            enabled: true,
        }
    }
}
impl Preferences {
    pub fn migrate_scope(&mut self) {
        if self.scope_saved {
            return;
        }
        self.scope_saved = true;
        // 2.5 imported Tauri with a muted join and background disabled. Saving
        // an unrelated overlay preference could freeze that implicit default.
        // Leave customized bindings and future explicit opt-outs alone.
        if *self
            == (Self {
                mode: Mode::Toggle,
                background: false,
                ..Default::default()
            })
        {
            self.background = true;
        }
    }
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
    use gpui::Modifiers;
    #[test]
    fn caps_lock_uses_the_physical_press_and_keeps_modifiers() {
        let caps = Binding::caps_lock(Modifiers::default()).unwrap();
        assert_eq!(caps.key, 20);
        assert_eq!(caps.format(), "Caps Lock");
        assert!(caps.during_text());
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        assert_eq!(
            Binding::caps_lock(ctrl).unwrap().format(),
            "Ctrl + Caps Lock"
        );
        assert!(
            Binding::caps_lock(Modifiers {
                platform: true,
                ..Default::default()
            })
            .is_none()
        );
    }
    #[test]
    fn keyboard_symbols_and_keypad_operators_have_distinct_bindings() {
        for (symbol, keyboard, shift, keypad, label) in [
            ("-", 189, 0, 109, "Num -"),
            ("/", 191, 0, 111, "Num /"),
            ("*", 56, 4, 106, "Num *"),
            ("+", 187, 4, 107, "Num +"),
            (".", 190, 0, 110, "Num ."),
            ("8", 56, 0, 104, "Num 8"),
        ] {
            let ordinary = Binding::from_key(symbol, Modifiers::default(), |_| false).unwrap();
            let numeric = Binding::from_key(symbol, Modifiers::default(), |k| k == keypad).unwrap();
            assert_eq!(
                ordinary,
                Binding {
                    key: keyboard,
                    modifiers: shift
                }
            );
            assert_eq!(
                numeric,
                Binding {
                    key: keypad,
                    modifiers: 0
                }
            );
            assert!(ordinary.valid() && numeric.valid());
            assert_eq!(numeric.format(), label);
        }
        let combo = Binding::from_key(
            "*",
            Modifiers {
                control: true,
                ..Default::default()
            },
            |_| false,
        )
        .unwrap();
        assert_eq!(combo, Binding::chord(b'8'));
        assert_eq!(combo.format(), "Ctrl + Shift + 8 (*)");
        assert_eq!(
            Binding::from_key("?", Modifiers::default(), |_| false)
                .unwrap()
                .key,
            191
        );
    }
    #[test]
    fn automatic_background_off_default_migrates_once_but_user_choices_survive() {
        let mut old: Preferences =
            serde_json::from_str(r#"{"mode":"toggle","background":false}"#).unwrap();
        old.migrate_scope();
        assert!(old.background && old.scope_saved);
        assert_eq!(old.mode, Mode::Toggle);
        old.background = false;
        let mut explicit: Preferences =
            serde_json::from_value(serde_json::to_value(old).unwrap()).unwrap();
        explicit.migrate_scope();
        assert!(!explicit.background);
        let mut custom: Preferences = serde_json::from_str(
            r#"{"mode":"toggle","background":false,"voice":{"key":20,"modifiers":0}}"#,
        )
        .unwrap();
        custom.migrate_scope();
        assert!(!custom.background);
        assert_eq!(custom.voice.key, 20);
        assert!(Preferences::default().background);
    }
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
