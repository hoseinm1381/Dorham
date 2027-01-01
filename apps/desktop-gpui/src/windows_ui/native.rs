//! The shell window and click-through overlay belong to this independent
//! message thread. It never owns a media session or a GPUI rendering context.
use super::{
    Event, Guard, Shared,
    notices::TrayNotice,
    paint::{self, Area, Frame, Portraits},
};
use crate::voice::Action;
use async_channel::Sender;
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, RemoteDesktop::*},
        UI::{
            HiDpi::*,
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIN_BALLOONHIDE,
                NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const TRAY: u32 = WM_APP + 47;
const PNG: &[u8] = include_bytes!("../../../web/public/icon-192.png");
#[derive(Copy, Clone)]
enum Notice {
    Show,
    MessageClick,
    MessageHidden,
    Menu,
    Lock(bool),
    Suspend(bool),
    Restart,
    Refresh,
}
thread_local! {
    static EXPLORER:Cell<u32>=const{Cell::new(0)};
    static QUEUE:RefCell<Vec<Notice>>=const{RefCell::new(Vec::new())};
}
unsafe extern "system" fn process(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let notice = match msg {
        TRAY if wp == 1 => match lp as u32 {
            WM_LBUTTONUP => Some(Notice::Show),
            NIN_BALLOONUSERCLICK => Some(Notice::MessageClick),
            NIN_BALLOONHIDE | NIN_BALLOONTIMEOUT => Some(Notice::MessageHidden),
            WM_RBUTTONUP | WM_CONTEXTMENU => Some(Notice::Menu),
            _ => None,
        },
        WM_WTSSESSION_CHANGE if wp == 7 || wp == 8 => Some(Notice::Lock(wp == 7)),
        WM_POWERBROADCAST if wp as u32 == PBT_APMSUSPEND => Some(Notice::Suspend(true)),
        WM_POWERBROADCAST
            if matches!(
                wp as u32,
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL
            ) =>
        {
            Some(Notice::Suspend(false))
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => Some(Notice::Refresh),
        WM_QUERYENDSESSION => return 1,
        WM_CLOSE => return 0,
        _ if msg != 0 && EXPLORER.get() == msg => Some(Notice::Restart),
        _ => None,
    };
    if let Some(notice) = notice {
        if matches!(notice, Notice::Lock(true) | Notice::Suspend(true)) {
            // Invalidate queued starts and wake the publisher before Windows
            // can suspend the shell thread, even inside a nested menu loop.
            crate::broadcast::set_session_blocked(true);
            // TrackPopupMenu owns a nested message loop. Don't let an open
            // tray menu delay the lock/sleep safety mute until the next click.
            unsafe {
                EndMenu();
            }
        }
        QUEUE.with_borrow_mut(|q| {
            if q.len() < 48 || matches!(notice, Notice::Lock(_) | Notice::Suspend(_)) {
                q.push(notice)
            }
        });
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn owned(hwnd: HWND) -> bool {
    let mut process = 0;
    !hwnd.is_null()
        && unsafe {
            GetWindowThreadProcessId(hwnd, &mut process) != 0 && process == std::process::id()
        }
}
pub(super) fn main_window() -> usize {
    let hwnd = unsafe { FindWindowW(null(), wide(crate::TITLE).as_ptr()) };
    if owned(hwnd) { hwnd as usize } else { 0 }
}
pub(super) fn main_in_foreground(guard: &Guard) -> bool {
    let hwnd = guard.main.load(Ordering::Acquire) as HWND;
    owned(hwnd)
        && unsafe {
            IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 && GetForegroundWindow() == hwnd
        }
}
pub(super) fn in_background(guard: &Guard) -> bool {
    if cfg!(any(test, feature = "loopback-test")) {
        return false;
    }
    let main = guard.main.load(Ordering::Acquire) as HWND;
    if !owned(main) {
        return false;
    }
    unsafe {
        let foreground = GetForegroundWindow();
        // A foreground Mini Player, picker or menu also belongs to Dorham.
        // Treat a missing foreground (desktop switch) as a privacy boundary.
        !foreground.is_null() && !owned(foreground)
    }
}
pub(super) fn show(guard: &Guard) {
    let hwnd = guard.main.load(Ordering::Acquire) as HWND;
    if owned(hwnd) {
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindowAsync(hwnd, SW_RESTORE);
            } else if IsWindowVisible(hwnd) == 0 {
                ShowWindowAsync(hwnd, SW_SHOW);
            }
            SetForegroundWindow(hwnd);
        }
    }
}
pub(super) fn hide(guard: &Guard) -> bool {
    let hwnd = guard.main.load(Ordering::Acquire) as HWND;
    if !guard.tray.load(Ordering::Acquire) || !owned(hwnd) {
        return false;
    }
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
        IsWindowVisible(hwnd) == 0
    }
}

#[derive(Clone, Debug)]
struct Display {
    handle: usize,
    area: Area,
    title: String,
}
unsafe extern "system" fn monitor(
    handle: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    ptr: LPARAM,
) -> i32 {
    let displays = unsafe { &mut *(ptr as *mut Vec<Display>) };
    if displays.len() >= 32 {
        return 0;
    }
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(handle, &mut info.monitorInfo) } == 0 {
        return 1;
    }
    let r = info.monitorInfo.rcWork;
    let (mut dx, mut dy) = (96, 96);
    if unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) } < 0 {
        dx = 96
    }
    let area = Area {
        x: r.left,
        y: r.top,
        w: r.right - r.left,
        h: r.bottom - r.top,
        dpi: (dx as f32 / 96.).clamp(0.75, 5.),
    };
    let size = info.monitorInfo.rcMonitor;
    let title = format!(
        "{} · {} × {}",
        displays.len() + 1,
        size.right - size.left,
        size.bottom - size.top
    );
    displays.push(Display {
        handle: handle as usize,
        area,
        title,
    });
    1
}
fn displays(events: &Sender<Event>) -> Vec<Display> {
    let mut results: Vec<Display> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(monitor),
            (&mut results as *mut Vec<Display>) as isize,
        );
    }
    let _ = events.try_send(Event::Displays(
        results.iter().map(|d| d.title.clone()).collect(),
    ));
    results
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Tray {
    pub fa: bool,
    pub in_call: bool,
    pub muted: bool,
    pub deaf: bool,
    pub status: String,
    pub update: String,
}
struct Shell {
    hwnd: HWND,
    view: HWND,
    icon: HICON,
    large: HICON,
    tracker: bool,
    guard: Guard,
    registered: bool,
    overlay_error: bool,
}
impl Shell {
    fn new(guard: Guard) -> Option<Self> {
        unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let cls = w!("DorhamGPUI.WindowsShell");
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(process),
                lpszClassName: cls,
                hInstance: instance,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return None;
            }
            EXPLORER.set(RegisterWindowMessageW(w!("TaskbarCreated")));
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                cls,
                w!("Dorham notifications"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let tracker = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) != 0;
            let load = |sz| {
                CreateIconFromResourceEx(
                    PNG.as_ptr(),
                    PNG.len() as u32,
                    1,
                    0x00030000,
                    sz,
                    sz,
                    LR_DEFAULTCOLOR,
                )
            };
            let icon = load(32);
            let large = load(64);
            Some(Self {
                hwnd,
                view: null_mut(),
                icon,
                large,
                tracker,
                guard,
                registered: false,
                overlay_error: false,
            })
        }
    }
    fn main_icon(&self, window: HWND) {
        if !owned(window) {
            return;
        }
        for (kind, icon) in [(ICON_SMALL, self.icon), (ICON_BIG, self.large)] {
            if !icon.is_null() {
                unsafe {
                    SendMessageTimeoutW(
                        window,
                        WM_SETICON,
                        kind as usize,
                        icon as isize,
                        SMTO_ABORTIFHUNG,
                        500,
                        null_mut(),
                    );
                }
            }
        }
    }
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uCallbackMessage: TRAY,
            hIcon: self.icon,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            ..Default::default()
        }
    }
    fn publish(&mut self, model: &Tray) {
        let mut data = self.data();
        let tooltip = if model.status.is_empty() {
            "Dorham".to_owned()
        } else {
            format!("Dorham · {}", model.status)
        };
        for (slot, unit) in data.szTip.iter_mut().take(127).zip(tooltip.encode_utf16()) {
            *slot = unit
        }
        self.registered = !self.icon.is_null()
            && unsafe {
                (self.registered && Shell_NotifyIconW(NIM_MODIFY, &data) != 0)
                    || Shell_NotifyIconW(NIM_ADD, &data) != 0
            };
        self.guard.tray.store(self.registered, Ordering::Release);
        if !self.registered {
            let hwnd = self.guard.main.load(Ordering::Acquire) as HWND;
            if owned(hwnd) && unsafe { IsWindowVisible(hwnd) == 0 } {
                show(&self.guard)
            }
        }
    }
    fn menu(&self, status: &Tray) -> Option<Event> {
        let local = |a: &str, b: &str| {
            if status.fa {
                b.to_owned()
            } else {
                a.to_owned()
            }
        };
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            let append = |id: usize, item: String| {
                AppendMenuW(menu, MF_STRING, id, wide(&item).as_ptr());
            };
            append(1, local("Open Dorham", "باز کردن دورهم"));
            if status.in_call {
                append(
                    4,
                    if status.muted {
                        local("Unmute microphone", "وصل میکروفون")
                    } else {
                        local("Mute microphone", "قطع میکروفون")
                    },
                );
                append(
                    5,
                    if status.deaf {
                        local("Undeafen", "وصل صدا")
                    } else {
                        local("Deafen", "قطع صدا")
                    },
                );
                append(6, local("Disconnect voice", "قطع تماس"));
            }
            append(
                2,
                if status.update.is_empty() {
                    local("Check for updates", "بررسی به‌روزرسانی")
                } else {
                    status.update.clone()
                },
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            append(
                3,
                if status.in_call {
                    local("Quit and disconnect", "خروج و قطع تماس")
                } else {
                    local("Quit Dorham", "خروج از دورهم")
                },
            );
            let mut cursor = POINT::default();
            self.guard.menu.store(true, Ordering::Release);
            GetCursorPos(&mut cursor);
            SetForegroundWindow(self.hwnd);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                cursor.x,
                cursor.y,
                0,
                self.hwnd,
                null(),
            );
            self.guard.menu.store(false, Ordering::Release);
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            match id {
                1 => Some(Event::Open),
                2 => Some(Event::Update),
                3 => Some(Event::Quit),
                4 => Some(Event::TrayMic),
                5 => Some(Event::TrayDeaf),
                6 => Some(Event::Disconnect),
                _ => None,
            }
        }
    }
    fn hide_overlay(&mut self) {
        if !self.view.is_null() {
            unsafe {
                ShowWindow(self.view, SW_HIDE);
            }
        }
    }
    fn overlay(&mut self, layer: &paint::Layer) -> bool {
        unsafe {
            if self.view.is_null() {
                self.view = CreateWindowExW(
                    WS_EX_TOPMOST
                        | WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    w!("Dorham voice overlay"),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                );
                if self.view.is_null() {
                    return false;
                }
                // The overlay is an external, click-through window. It never
                // injects into a game or requests input focus.
                let _ = SetWindowDisplayAffinity(self.view, WDA_EXCLUDEFROMCAPTURE);
            }
            layer.show(self.view)
        }
    }
}
impl Drop for Shell {
    fn drop(&mut self) {
        self.guard.tray.store(false, Ordering::Release);
        unsafe {
            if self.registered {
                Shell_NotifyIconW(NIM_DELETE, &self.data());
            }
            if self.tracker {
                WTSUnRegisterSessionNotification(self.hwnd);
            }
            if !self.view.is_null() {
                DestroyWindow(self.view);
            }
            DestroyWindow(self.hwnd);
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
            if !self.large.is_null() {
                DestroyIcon(self.large);
            }
            UnregisterClassW(w!("DorhamGPUI.WindowsShell"), GetModuleHandleW(null()));
        }
    }
}
pub(super) fn run(shared: Shared, guard: Guard, events: Sender<Event>) {
    if cfg!(any(test, feature = "loopback-test")) {
        return;
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    let apartment = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .is_ok()
        .then(|| Apartment);
    let Some(mut shell) = Shell::new(guard.clone()) else {
        let _=events.try_send(Event::Failure("Windows could not create the notification area icon. Closing Dorham will quit the app.".into()));
        return;
    };
    let mut monitors = displays(&events);
    let mut last_monitor = 0usize;
    let mut last_scene = None;
    let mut portraits = Portraits::default();
    let mut last_tray = None;
    let mut messages = TrayNotice::default();
    let mut next_retry = Instant::now();
    loop {
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_QUIT {
                    return;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if guard.exit.load(Ordering::Acquire) {
            break;
        }
        if guard.main.load(Ordering::Acquire) == 0 {
            let hwnd = main_window();
            if hwnd != 0 {
                guard.main.store(hwnd, Ordering::Release);
                shell.main_icon(hwnd as HWND)
            }
        }
        let (status, scene, identity, pending) = match shared.lock() {
            Ok(mut s) => {
                let recent = s
                    .keys
                    .as_ref()
                    .is_some_and(|k| k.refreshed.elapsed() < Duration::from_secs(2));
                (
                    s.tray.clone(),
                    if recent { s.scene.clone() } else { None },
                    s.identity.clone(),
                    s.pending.take(),
                )
            }
            Err(_) => return,
        };
        for msg in QUEUE.with_borrow_mut(std::mem::take) {
            match msg {
                Notice::MessageClick => {
                    if let Some(target) = messages.click()
                        && !guard.blocked()
                    {
                        let _ = events.try_send(Event::Conversation(target));
                    }
                }
                Notice::MessageHidden => messages.dismiss(),
                Notice::Show => {
                    let _ = events.try_send(Event::Open);
                }
                Notice::Menu => {
                    if !guard.blocked()
                        && let Some(action) = shell.menu(&status)
                    {
                        let _ = events.try_send(action);
                    }
                }
                Notice::Restart => {
                    messages = TrayNotice::default();
                    shell.registered = false;
                    last_tray = None;
                }
                Notice::Refresh => {
                    monitors = displays(&events);
                    last_scene = None;
                    shell.hide_overlay()
                }
                Notice::Lock(_) | Notice::Suspend(_) => {
                    let was_blocked = guard.session_blocked();
                    match msg {
                        Notice::Lock(b) => guard.locked.store(b, Ordering::Release),
                        Notice::Suspend(b) => guard.suspended.store(b, Ordering::Release),
                        _ => {}
                    }
                    let blocked = guard.session_blocked();
                    if blocked == was_blocked {
                        continue;
                    }
                    crate::broadcast::set_session_blocked(blocked);
                    if blocked {
                        if let Ok(state) = shared.lock()
                            && let Some(keys) = state.keys.as_ref()
                        {
                            keys.tx.send(Action::SafetyMute)
                        }
                        shell.hide_overlay();
                        last_scene = None;
                        let _ = events.try_send(Event::SessionBlocked);
                    } else {
                        let _ = events.try_send(Event::Wake);
                    }
                }
            }
        }
        if last_tray.as_ref() != Some(&status) || !shell.registered && Instant::now() >= next_retry
        {
            shell.publish(&status);
            last_tray = Some(status);
            next_retry = Instant::now() + Duration::from_secs(8);
        }
        messages.sync(
            shell.data(),
            &guard,
            apartment.is_some() && shell.tracker && shell.registered,
            identity.as_ref(),
            pending,
        );
        if let Some(scene) = scene.filter(|s| s.visible() && !guard.blocked()) {
            let main = guard.main.load(Ordering::Acquire) as HWND;
            let nearest = unsafe { MonitorFromWindow(main, MONITOR_DEFAULTTONEAREST) } as usize;
            if let Some(display) = scene
                .pref
                .monitor
                .and_then(|n| monitors.get(n))
                .or_else(|| monitors.iter().find(|m| m.handle == nearest))
                .or_else(|| monitors.first())
                && (last_monitor != display.handle || last_scene.as_ref() != Some(&scene))
            {
                last_monitor = display.handle;
                let visible = Frame::layout(&scene, display.area)
                    .and_then(|frame| paint::render(&scene, frame, &mut portraits))
                    .is_some_and(|layer| shell.overlay(&layer));
                if !visible {
                    shell.hide_overlay();
                    if !shell.overlay_error {
                        let _ = events.try_send(Event::Failure(
                            "Windows couldn’t show the voice overlay. Try another display.".into(),
                        ));
                    }
                }
                shell.overlay_error = !visible;
                last_scene = Some(scene);
            }
        } else if last_scene.take().is_some() {
            shell.hide_overlay();
            portraits = Portraits::default()
        }
        unsafe {
            MsgWaitForMultipleObjectsEx(
                0,
                null(),
                if last_scene.is_some() { 55 } else { 180 },
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
    }
}

/// A deliberately opt-in per-user startup value. Only a packaged GPUI build
/// may register its own executable; never import or overwrite another path.
#[cfg(all(feature = "installed", not(any(test, feature = "loopback-test"))))]
pub(super) mod startup {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::{
        Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
            System::Registry::*,
        },
        core::w,
    };
    const KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const NAME: *const u16 = w!("Dorham");
    fn command() -> Result<Vec<u16>, String> {
        let exe = std::env::current_exe().map_err(|_| "Windows app path is unavailable.")?;
        let mut target = vec![34];
        target.extend(exe.as_os_str().encode_wide());
        target.extend([34, 0]);
        Ok(target)
    }
    pub fn enabled() -> Result<bool, String> {
        let target = command()?;
        let mut buf = vec![0u16; 32768];
        let mut bytes = (buf.len() * 2) as u32;
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                KEY,
                NAME,
                RRF_RT_REG_SZ,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match result {
            ERROR_FILE_NOT_FOUND => Ok(false),
            ERROR_SUCCESS if buf.get(..bytes as usize / 2) == Some(target.as_slice()) => Ok(true),
            ERROR_SUCCESS => Err(
                "Another Dorham installation owns startup. Manage it in Windows Settings first."
                    .into(),
            ),
            _ => Err("Windows blocked access to startup settings.".into()),
        }
    }
    pub fn change(enable: bool) -> Result<(), String> {
        if enabled()? == enable {
            return Ok(());
        }
        let target = command()?;
        let result = unsafe {
            if enable {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    KEY,
                    NAME,
                    REG_SZ,
                    target.as_ptr().cast(),
                    (target.len() * 2) as u32,
                )
            } else {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME)
            }
        };
        if result != ERROR_SUCCESS || enabled()? != enable {
            return Err("Windows could not save the startup preference.".into());
        }
        Ok(())
    }
}
