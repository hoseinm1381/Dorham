//! Windows-specific preferences and the GPUI bridge to the notification area,
//! voice overlay, shortcut listener and installer. Only the GPUI thread mutates
//! Desktop. The media queue also receives fail-closed PTT releases directly.
use super::*;
use async_channel::Sender;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use update::Job;
use voice::Action;
mod keys;
mod native;
mod notices;
mod paint;
mod settings;
mod update;
mod update_bar;

#[derive(Default)]
struct Flags {
    exit: AtomicBool,
    locked: AtomicBool,
    suspended: AtomicBool,
    menu: AtomicBool,
    tray: AtomicBool,
    held: AtomicBool,
    main: AtomicUsize,
}
impl Flags {
    fn session_blocked(&self) -> bool {
        self.locked.load(Ordering::Acquire) || self.suspended.load(Ordering::Acquire)
    }
    fn blocked(&self) -> bool {
        self.session_blocked() || self.menu.load(Ordering::Acquire)
    }
}
type Guard = Arc<Flags>;
#[derive(Default)]
struct State {
    identity: Option<notices::Identity>,
    pending: Option<notices::Message>,
    keys: Option<keys::Context>,
    tray: native::Tray,
    scene: Option<Arc<paint::Scene>>,
}
type Shared = Arc<Mutex<State>>;
#[derive(PartialEq, Eq, Clone, Copy)]
enum KeyAction {
    Hold,
    Mic,
    Deaf,
}
enum Event {
    Key(u64, KeyAction, Instant),
    Failure(String),
    Displays(Vec<String>),
    SessionBlocked,
    Wake,
    Open,
    Conversation(notices::Target),
    Quit,
    Update,
    TrayMic,
    TrayDeaf,
    Disconnect,
    UpdateResult(u64, update::Report),
    InstallFailed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Close {
    // Profiles up to 2.6.1 stored "call" even when users never chose a mode.
    // Give explicit calls-only selections a distinct value going forward.
    #[default]
    #[serde(alias = "call")]
    Always,
    #[serde(rename = "duringcalls")]
    Call,
    Never,
}
impl Close {
    fn hide(self, in_call: bool) -> bool {
        self == Self::Always || self == Self::Call && in_call
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    keys: keys::Preferences,
    overlay: paint::Preferences,
    close: Close,
    auto: bool,
    auto_install: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            keys: Default::default(),
            overlay: Default::default(),
            close: Default::default(),
            auto: true,
            auto_install: true,
        }
    }
}
fn read_settings<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Option<T> {
    if fs::metadata(path).ok()?.len() > 1024 * 1024 {
        return None;
    }
    serde_json::from_reader(fs::File::open(path).ok()?).ok()
}
impl Preferences {
    fn load() -> Self {
        let Some(dir) = placement::directory() else {
            return Self::default();
        };
        Self::from_profile(&dir, cfg!(feature = "installed"))
    }
    fn from_profile(dir: &std::path::Path, installed: bool) -> Self {
        #[derive(Deserialize)]
        struct Previous {
            #[serde(rename = "voiceOverlay")]
            overlay: paint::Preferences,
        }
        let path = dir.join("windows.json");
        let mut prefs = read_settings::<Self>(&path).unwrap_or_else(|| {
            let mut initial = Self::default();
            let old = dir.parent().map(|root| root.join("settings.json"));
            let migrating =
                installed && old.as_ref().is_some_and(|p| p.try_exists().unwrap_or(true));
            if migrating && let Some(old) = old.and_then(|path| read_settings::<Previous>(&path)) {
                initial.overlay = old.overlay;
            }
            // Tauri kept microphone mode in WebView2 storage, outside the
            // transferable settings. Prioritize a muted join until a person
            // chooses the native defaults or records their own shortcut.
            if migrating || path.try_exists().unwrap_or(true) {
                initial.keys.mode = keys::Mode::Toggle;
            }
            initial
        });
        prefs.overlay.clean();
        prefs.keys.migrate_scope();
        if !prefs.keys.valid() {
            prefs.keys = keys::Preferences {
                mode: prefs.keys.mode,
                background: prefs.keys.background,
                ..Default::default()
            }
        }
        prefs
    }
    fn save(&self) -> Result<(), String> {
        if cfg!(any(test, feature = "loopback-test")) {
            return Ok(());
        }
        let dir = placement::directory().ok_or("Windows app storage is unavailable.")?;
        let bytes = serde_json::to_vec(self).map_err(|_| "Could not prepare your settings.")?;
        placement::write(&dir.join("windows.json"), &bytes)
            .map_err(|_| "Could not save Windows settings. Check the available disk space.".into())
    }
}
type Preview = (paint::Scene, Arc<gpui::Image>, f32, f32);
pub struct Integration {
    shared: Shared,
    shortcut_focus: gpui::FocusHandle,
    guard: Guard,
    tx: Sender<Event>,
    prefs: Preferences,
    displays: Vec<String>,
    updater: update::Updater,
    install_panel: Option<String>,
    restart: update_bar::Restart,
    preview: RefCell<Option<Preview>>,
    shell: Option<std::thread::JoinHandle<()>>,
    warning: String,
}
impl Integration {
    pub fn window_hidden(&self) -> bool {
        if self.guard.tray.load(Ordering::Acquire) {
            return true;
        }
        let hwnd = self.guard.main.load(Ordering::Acquire) as windows_sys::Win32::Foundation::HWND;
        if hwnd.is_null() {
            return false;
        }
        // SAFETY: `hwnd` was stored from the process's own main GPUI window;
        // Win32 `IsIconic` and `IsWindowVisible` return 0 safely if the handle is no longer valid.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::IsIconic(hwnd) != 0
                || windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd) == 0
        }
    }
    pub fn start(w: &mut Window, cx: &mut Context<Desktop>) -> Self {
        // The candidate packager requires this exact versioned marker as
        // well as the PE version resource and the embedded public feed key.
        // Preview, debug and loopback binaries must remain unpackageable.
        #[cfg(all(
            feature = "installed",
            not(any(debug_assertions, test, feature = "loopback-test"))
        ))]
        std::hint::black_box(concat!(
            "DORHAM_GPUI_INSTALLED_V1|com.dorham.chat|x64|",
            env!("CARGO_PKG_VERSION"),
            "|"
        ));
        let (tx, events) = async_channel::bounded(128);
        let mut value = Self {
            tx,
            shared: Shared::default(),
            shortcut_focus: cx.focus_handle(),
            guard: Guard::default(),
            prefs: Preferences::load(),
            displays: vec![],
            preview: RefCell::default(),
            updater: Default::default(),
            install_panel: None,
            restart: Default::default(),
            shell: None,
            warning: String::new(),
        };
        if cfg!(any(test, feature = "loopback-test")) {
            return value;
        }
        let worker = |name: &str, handler: fn(Shared, Guard, Sender<Event>)| {
            let shared = value.shared.clone();
            let guard = value.guard.clone();
            let tx = value.tx.clone();
            std::thread::Builder::new()
                .name(name.to_owned())
                .spawn(move || handler(shared, guard, tx))
        };
        let shell = worker("Dorham notification area", native::run);
        let keys = worker("Dorham voice shortcuts", keys::run);
        if shell.is_err() || keys.is_err() {
            value.warning =
                "Windows could not start all desktop controls. Try restarting Dorham.".into()
        }
        value.shell = shell.ok();
        cx.spawn_in(w, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update_in(cx, |v, w, cx| v.windows_event(event, w, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn_in(w, async move |this, cx| {
            let mut delay = 120;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
                let Ok(in_call) = this.update_in(cx, |v, w, cx| {
                    v.windows_tick(w, cx);
                    v.rt.call.active()
                }) else {
                    break;
                };
                delay = if in_call { 100 } else { 350 };
            }
        })
        .detach();
        value
    }
    fn stop(&mut self) {
        self.guard.exit.store(true, Ordering::Release);
        self.updater.pause(false);
        // Let Shell_NotifyIcon(NIM_DELETE) run before the last window exits.
        // Explorer can be unavailable or displaying the tray menu, so don't
        // ever wait indefinitely for Windows.
        if let Some(thread) = self.shell.take() {
            let until = Instant::now() + Duration::from_millis(220);
            while !thread.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5))
            }
            if thread.is_finished() {
                let _ = thread.join();
            }
        }
    }
}
impl Drop for Integration {
    fn drop(&mut self) {
        self.stop()
    }
}

impl Desktop {
    pub(crate) fn windows_mic_mode(&self) -> &'static str {
        match self.windows.prefs.keys.mode {
            keys::Mode::Open => "open",
            keys::Mode::Push => "push",
            keys::Mode::Toggle => "toggle",
        }
    }
    pub(crate) fn windows_call(&self) -> u64 {
        let c = &self.rt.call;
        let mut hash = DefaultHasher::new();
        (
            self.rt.id,
            &c.channel,
            &c.epoch,
            c.dm["id"].as_str(),
            c.dm["conversationId"].as_str(),
        )
            .hash(&mut hash);
        hash.finish()
    }
    fn windows_busy(&self) -> bool {
        self.rt.call.active()
            || matches!(
                self.rt.call.dm["phase"].as_str(),
                Some("incoming" | "outgoing" | "ringing")
            )
            || self.rt.call.connecting
            || self.rt.sending.is_some()
            || self.files.running()
            || self.files.video.as_ref().is_some_and(|v| v.is_playing())
            || self.files.preparing_update_blocker()
            || !self.access.codes.is_empty()
            || self.rt.audio_check.mode().is_some()
            || !self.chat.queue.is_empty()
            || self.busy
    }
    fn updates_online(&self) -> bool {
        update::allowed() && self.origin == api::ORIGIN && !self.access.offline
    }
    pub(crate) fn windows_voice_mode(&self) -> crate::voice::MicMode {
        self.windows.prefs.keys.mode
    }
    pub(crate) fn windows_session_blocked(&self) -> bool {
        self.windows.guard.session_blocked() || crate::broadcast::capture_epoch() % 2 == 1
    }
    pub fn windows_blocks_unmute(&self, muted: bool) -> bool {
        !muted
            && (self.windows.guard.blocked()
                || self.windows.prefs.keys.mode == keys::Mode::Push
                    && !self.windows.guard.held.load(Ordering::Acquire))
    }
    fn windows_exit(&mut self, cx: &mut Context<Self>) {
        self.close_mini(cx);
        if self.rt.call.active() || self.rt.call.connecting {
            self.leave_voice();
        }
        self.windows.stop();
    }
    pub fn windows_close(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> bool {
        if !cfg!(any(test, feature = "loopback-test"))
            && self
                .windows
                .prefs
                .close
                .hide(self.rt.call.active() || self.rt.call.connecting)
            && native::hide(&self.windows.guard)
        {
            if self.windows.restart.requested && self.windows.updater.job == Some(Job::Install) {
                self.windows.updater.pause(false);
            }
            self.windows.restart.cancel();
            return false;
        }
        self.windows_exit(cx);
        true
    }
    fn windows_scene(&self, fa: bool) -> Option<paint::Scene> {
        let c = &self.rt.call;
        let pref = self.windows.prefs.overlay;
        if !c.connected || !pref.enabled || self.picker_open() {
            return None;
        }
        let me = &self.snapshot.me;
        let lease = self
            .rt
            .sending
            .as_ref()
            .and_then(|s| s.lease["id"].as_str())
            .or_else(|| {
                panels::items(&c.room["shares"])
                    .iter()
                    .find(|s| s["userId"] == me.id)
                    .and_then(|s| s["id"].as_str())
            });
        let audience = lease
            .map(|id| panels::items(&self.screens.viewers[id]))
            .unwrap_or_default();
        let mut people = self.voice_members(&c.room);
        if c.dm["phase"] == "active" && people.is_empty() {
            people.push((me.clone(), Value::Null));
            if let Some(peer) = self
                .snapshot
                .dms
                .iter()
                .find(|d| c.dm["conversationId"] == d.id)
            {
                people.push((peer.user.clone(), Value::Null))
            }
        }
        let mut members = vec![];
        for (person, m) in people {
            if person.id.is_empty() {
                continue;
            }
            let music = person.id == "dorham-music";
            let mine = person.id == me.id;
            let muted = if music {
                self.rt.settings.levels.get(&person.id) == Some(&0)
            } else if mine {
                c.muted()
            } else {
                m["muted"] == true || m["serverMuted"] == true
            };
            let deaf = if mine {
                c.deaf()
            } else {
                m["deafened"] == true || m["serverDeafened"] == true
            };
            let speaking = !muted && c.speakers.contains(&person.id);
            if pref.speakers_only && !speaking {
                continue;
            }
            let name = if music {
                format!("{} · {}", self.tr("Dorham Music"), self.tr("BOT"))
            } else if person.display_name.is_empty() {
                person.username
            } else {
                person.display_name
            };
            members.push(paint::Member {
                name,
                image: self.art.get(person.avatar.as_deref()),
                speaking,
                muted,
                deaf,
                watching: audience.iter().any(|key| key == &person.id),
            });
        }
        Some(paint::Scene {
            pref,
            members,
            sharing: lease.is_some(),
            viewers: audience.len(),
            fa,
        })
    }
    fn windows_input_blocked(&self) -> bool {
        self.panel.active()
            || self.picker_open()
            || self.files.open
            || self.files.viewer.is_some()
            || self.chat.browse.page.is_some()
            || !matches!(self.rt.prompt, None | Some(account::Prompt::Deaf))
    }
    fn windows_tick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.windows.guard.exit.load(Ordering::Acquire) {
            return;
        }
        self.tick_restart(cx);
        let still_confirmed = self.windows_install_confirmed();
        let available = self.updates_online() && !self.windows_busy();
        let updater = &mut self.windows.updater;
        if updater.job == Some(Job::Install) && !still_confirmed {
            updater.pause(false);
            self.windows.install_panel = None;
            self.windows.restart.cancel();
            cx.notify();
        } else if !available && updater.job.is_some() {
            updater.pause(false);
            cx.notify();
        } else if available
            && self.windows.prefs.auto
            && !updater.ready
            && updater.job.is_none()
            && !updater.paused
            && !updater.install_pending
            && Instant::now() >= updater.next
        {
            let job = if updater.candidate.is_some() && !updater.ready && !updater.failed {
                Job::Download
            } else {
                Job::Check
            };
            updater.begin(job, self.windows.tx.clone());
            cx.notify();
        }
        let c = &self.rt.call;
        let fa = self.snapshot.me.language.as_deref() == Some("fa-IR");
        let label = match (c.connected, c.active(), c.muted(), c.deaf()) {
            (true, _, _, true) => {
                if fa {
                    "صدای ورودی قطع است"
                } else {
                    "Voice · Deafened"
                }
            }
            (true, _, true, _) => {
                if fa {
                    "میکروفون خاموش"
                } else {
                    "Voice · Muted"
                }
            }
            (true, _, _, _) => {
                if fa {
                    "در تماس"
                } else {
                    "Voice · Connected"
                }
            }
            (_, true, _, _) => {
                if fa {
                    "در حال اتصال"
                } else {
                    "Voice · Connecting…"
                }
            }
            _ => self.route,
        };
        let update = updater.tray_caption(fa);
        let tray = native::Tray {
            fa,
            in_call: c.active(),
            muted: c.muted(),
            deaf: c.deaf(),
            status: label.into(),
            update,
        };
        let scene = self.windows_scene(fa);
        let keys = self
            .rt
            .live
            .as_ref()
            .filter(|_| c.active() && c.connected)
            .map(|tx| keys::Context {
                call: self.windows_call(),
                tx: tx.clone(),
                typing: self.composer.read(cx).focus_handle(cx).is_focused(w),
                blocked: self.windows_input_blocked(),
                prefs: self.windows.prefs.keys.clone(),
                refreshed: Instant::now(),
            });
        if let Some(k) = &keys
            && self.windows_blocks_unmute(c.muted())
            && !self.windows.guard.menu.load(Ordering::Acquire)
        {
            k.tx.send(Action::SafetyMute);
        }
        let identity = self.windows_identity();
        if let Ok(mut state) = self.windows.shared.lock() {
            if identity != state.identity {
                state.pending = None;
                state.identity = identity;
            }
            state.keys = keys;
            state.tray = tray;
            if state.scene.as_deref() != scene.as_ref() {
                state.scene = scene.map(Arc::new)
            }
        }
    }
    pub(crate) fn windows_open(&self, w: &Window) {
        native::show(&self.windows.guard);
        w.activate_window()
    }
    fn windows_action(&mut self, action: KeyAction, w: &Window) {
        if !self.rt.call.connected || !self.rt.call.active() || self.windows.guard.blocked() {
            return;
        }
        let c = &self.rt.call;
        let (muted, deaf) = match action {
            KeyAction::Hold if self.windows.guard.held.load(Ordering::Acquire) => (false, c.deaf()),
            KeyAction::Hold => return,
            KeyAction::Mic => (!c.muted(), c.deaf()),
            KeyAction::Deaf => (!c.deaf() || c.muted(), !c.deaf()),
        };
        self.listen(muted, deaf, false);
        if matches!(self.rt.prompt, Some(account::Prompt::Deaf)) {
            self.windows_open(w)
        }
        // A release between the UI's held check and the unmute command must
        // still win even if GPUI then stalls.
        if action == KeyAction::Hold && !self.windows.guard.held.load(Ordering::Acquire) {
            self.action(Action::SafetyMute)
        }
    }
    fn windows_install_confirmed(&self) -> bool {
        if self.windows.restart.requested {
            return self.bar_restart_safe();
        }
        self.panel.kind == "windows"
            && self.panel.choices["tab"] == "updates"
            && self.windows.install_panel.as_deref() == Some(self.panel.id.as_str())
            && !settings::changed(&self.panel, &self.windows.prefs)
            && !self.windows.guard.blocked()
    }
    fn windows_install(
        &mut self,
        release: update::Release,
        lock: fs::File,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let confirmed = self.windows_install_confirmed();
        self.windows.restart.cancel();
        self.windows.install_panel = None;
        if !confirmed || self.windows_busy() || !self.updates_online() {
            return Err("Installation paused. Finish calls and transfers, then try again.".into());
        }
        if self.me.is_some() && !self.persist_local(cx) {
            return Err("Your drafts couldn’t be saved. Check the disk before installing.".into());
        }
        placement::save(w.window_bounds());
        let mut child = self.windows.updater.launch(&release, lock)?;
        let tx = self.windows.tx.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(750));
            let event = match child.try_wait() {
                Ok(Some(status)) if !status.success() => Event::InstallFailed,
                Err(_) => Event::InstallFailed,
                _ => Event::Quit,
            };
            let _ = tx.try_send(event);
        });
        Ok(())
    }
    fn windows_event(&mut self, event: Event, w: &mut Window, cx: &mut Context<Self>) {
        if self.windows.guard.exit.load(Ordering::Acquire) {
            return;
        }
        match event {
            Event::Key(call, action, sent) => {
                if call != self.windows_call()
                    || sent.elapsed() > Duration::from_millis(450)
                    || self.windows_input_blocked()
                {
                    return;
                }
                self.windows_action(action, w);
            }
            Event::Failure(message) => {
                self.windows.warning = message.clone();
                if self.panel.kind == "windows" {
                    self.panel.error = message
                } else {
                    self.error = message
                }
            }
            Event::Displays(names) => {
                self.windows.displays = names;
                if self.panel.kind != "windows" {
                    return;
                }
            }
            Event::SessionBlocked => {
                self.close_picker(w, cx);
                self.close_mini(cx);
                self.screens.preview = false;
                self.screen_sync(w, cx);
            }
            Event::Wake => {
                if self.access.offline && !self.busy {
                    let _ = self.tx.send(Command::Connect);
                } else if self.me.is_some() {
                    let _ = self.tx.send(Command::Poll);
                }
            }
            Event::Open => self.windows_open(w),
            Event::Conversation(target) => {
                if self.accepts_notice(&target) {
                    self.windows_open(w);
                    self.open(target.room, w, cx)
                }
            }
            Event::Quit => {
                self.save_local(cx);
                placement::save(w.window_bounds());
                self.windows_exit(cx);
                cx.quit();
                return;
            }
            Event::Update => {
                self.windows_open(w);
                if self.me.is_some() {
                    self.open_panel(
                        "windows",
                        json!({"tab":if update::allowed(){"updates"}else{"desktop"}}),
                        w,
                        cx,
                    );
                }
                if self.updates_online()
                    && !self.windows_busy()
                    && !self.windows.updater.ready
                    && self.windows.updater.candidate.is_none()
                {
                    self.windows
                        .updater
                        .begin(Job::Check, self.windows.tx.clone());
                }
            }
            Event::TrayMic => self.windows_action(KeyAction::Mic, w),
            Event::TrayDeaf => self.windows_action(KeyAction::Deaf, w),
            Event::Disconnect => {
                if self.rt.call.active() {
                    self.leave_voice()
                }
            }
            Event::UpdateResult(id, report) => {
                let available = matches!(&report, update::Report::Available(_));
                let fresh = self.windows.updater.is_current(id);
                if let Some((release, lock)) = self.windows.updater.receive(id, report) {
                    if let Err(e) = self.windows_install(release, lock, w, cx) {
                        self.windows.updater.message = e;
                        self.windows.updater.failed = true;
                    }
                } else if fresh
                    && available
                    && self.windows.prefs.auto
                    && !self.windows.updater.ready
                {
                    self.windows.updater.next = Instant::now();
                }
                if self.windows.updater.job != Some(Job::Install) {
                    self.windows.install_panel = None;
                    self.windows.restart.requested = false;
                }
            }
            Event::InstallFailed => {
                self.windows.updater.install_pending = false;
                self.windows.updater.failed = true;
                self.windows.updater.message =
                    "The installer closed unexpectedly. You can try it again.".into();
                self.windows_open(w)
            }
        }
        cx.notify()
    }
}

#[cfg(test)]
mod tests {
    use super::{Close, Preferences, keys, paint};
    use crate::placement;
    use std::fs;

    #[test]
    fn privacy_cutoff_ignores_tray_and_waits_for_unlock_and_resume() {
        use std::sync::atomic::Ordering::Release;
        let flags = super::Flags::default();
        flags.menu.store(true, Release);
        assert!(flags.blocked());
        assert!(!flags.session_blocked());
        flags.menu.store(false, Release);
        flags.locked.store(true, Release);
        flags.suspended.store(true, Release);
        flags.suspended.store(false, Release);
        assert!(flags.session_blocked());
        flags.locked.store(false, Release);
        assert!(!flags.session_blocked());
    }

    #[test]
    fn upgrade_imports_appearance_and_never_guesses_an_open_microphone() {
        let root = std::env::temp_dir().join(format!("dorham-overlay-{}", uuid::Uuid::new_v4()));
        let dir = root.join("native");
        fs::create_dir_all(&dir).unwrap();
        let old = root.join("settings.json");
        let sample = br#"{"voiceOverlay":{"layout":"pills","monitor":2,"scale":120,"opacity":85}}"#;
        fs::write(&old, sample).unwrap();
        assert_eq!(
            Preferences::from_profile(&dir, false),
            Preferences::default()
        );
        let initial = Preferences::from_profile(&dir, true);
        assert_eq!(initial.overlay.layout, paint::Layout::Pills);
        assert_eq!(initial.overlay.scale, 120);
        assert_eq!(initial.overlay.monitor, Some(2));
        assert_eq!(initial.keys.mode, keys::Mode::Toggle);
        assert!(initial.keys.background);
        let current = dir.join("windows.json");
        fs::write(
            &current,
            serde_json::to_vec(&Preferences::default()).unwrap(),
        )
        .unwrap();
        assert_eq!(
            Preferences::from_profile(&dir, true),
            Preferences::default()
        );
        fs::write(&current, b"{").unwrap();
        assert_eq!(
            Preferences::from_profile(&dir, true).keys.mode,
            keys::Mode::Toggle
        );
        assert_eq!(fs::read(&old).unwrap(), sample);
        fs::remove_file(current).unwrap();
        fs::remove_file(old).unwrap();
        fs::remove_dir(dir).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn no_side_effects_for_tests_and_no_personal_info_in_preferences() {
        let settings = Preferences::load();
        assert_eq!(settings, Preferences::default());
        assert_eq!(placement::directory(), None);
        assert!(settings.save().is_ok());
        let snapshot = serde_json::to_value(&settings).unwrap();
        assert_eq!(snapshot["overlay"]["opacity"], 60);
        assert_eq!(snapshot["keys"]["mode"], "open");
        assert_eq!(snapshot["close"], "always");
        assert_eq!(snapshot.as_object().unwrap().len(), 5);
        assert_eq!(snapshot["auto_install"], true);
        let old: Preferences = serde_json::from_str(r#"{"auto":false}"#).unwrap();
        assert!(!old.auto && old.auto_install);
        assert_eq!(
            serde_json::from_value::<Preferences>(snapshot).unwrap(),
            settings
        );
    }
    #[test]
    fn tray_defaults_and_migration_preserve_opt_out() {
        for raw in [r#"{}"#, r#"{"close":"call"}"#, r#"{"close":"always"}"#] {
            let prefs: Preferences = serde_json::from_str(raw).unwrap();
            assert_eq!(prefs.close, Close::Always);
        }
        for (stored, expected) in [("never", Close::Never), ("duringcalls", Close::Call)] {
            let prefs: Preferences =
                serde_json::from_value(serde_json::json!({"close":stored,"auto":false})).unwrap();
            assert_eq!(prefs.close, expected);
            assert!(!prefs.auto);
            assert_eq!(serde_json::to_value(prefs).unwrap()["close"], stored);
        }
    }
    #[test]
    fn close_hides_only_when_requested() {
        assert!(!Close::Call.hide(false));
        assert!(Close::Call.hide(true));
        for active in [true, false] {
            assert!(!Close::Never.hide(active));
            assert!(Close::Always.hide(active));
        }
    }
}
