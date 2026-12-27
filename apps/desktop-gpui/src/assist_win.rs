//! Owner-side, foreground-only Windows assistance. Never replays global input,
//! sets focus, moves the physical pointer, or touches the clipboard. All events
//! are addressed to the checked client HWND. A separate UI thread owns both
//! the stop strip and delivery so a stalled main window cannot keep control.
use crate::capture::{self, Kind, Source};
use serde_json::Value;
use std::{
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::{LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

struct Lease {
    epoch: u64,
    opened: Instant,
    last_tick: AtomicU64,
    stopped: AtomicBool,
}

impl Lease {
    fn valid(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
            && crate::broadcast::capture_allowed(self.epoch)
            && (self.opened.elapsed().as_millis() as u64)
                .saturating_sub(self.last_tick.load(Ordering::Acquire))
                < 10_000
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
    }
}

pub struct Grant {
    lease: Arc<Lease>,
    events: mpsc::SyncSender<(Instant, Value)>,
}

impl Grant {
    pub fn alive(&self) -> bool {
        if !self.lease.valid() {
            self.lease.stop();
            return false;
        }
        self.lease.last_tick.store(
            self.lease.opened.elapsed().as_millis() as u64,
            Ordering::Release,
        );
        true
    }

    pub fn apply(&self, event: &Value) {
        if self.lease.valid() {
            let _ = self.events.try_send((Instant::now(), event.clone()));
        }
    }
}

impl Drop for Grant {
    fn drop(&mut self) {
        self.lease.stop();
    }
}

pub fn start(source: &str, name: &str, keyboard: bool, fa: bool) -> Result<Grant, String> {
    let fail = if fa {
        "منبع اشتراک، نوار توقف یا میانبر Ctrl+Alt+Q در دسترس نیست."
    } else {
        "Check the shared window and make sure Ctrl+Alt+Q is available."
    };
    let source = capture::sources::enumerate()
        .into_iter()
        .find(|s| s.id == source && !s.is_minimized())
        .ok_or(fail)?;
    let lease = Arc::new(Lease {
        epoch: crate::broadcast::capture_epoch(),
        opened: Instant::now(),
        last_tick: AtomicU64::new(0),
        stopped: AtomicBool::new(false),
    });
    let worker = lease.clone();
    let (events, rx) = mpsc::sync_channel(12);
    let (ready, result) = mpsc::sync_channel(1);
    let name = safe_name(name);
    if name.is_empty() || !lease.valid() {
        return Err(fail.into());
    }
    std::thread::Builder::new()
        .name("Dorham assistance".into())
        .spawn(move || {
            let _ = serve(&worker, &source, keyboard, fa, &name, ready, rx);
            worker.stop();
        })
        .map_err(|_| fail)?;
    let grant = Grant { lease, events };
    result
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| fail)?;
    Ok(grant)
}

fn safe_name(value: &str) -> String {
    value
        .chars()
        .filter(|c| printable(*c) && *c != '&')
        .take(30)
        .collect::<String>()
        .trim()
        .to_string()
}

fn printable(c: char) -> bool {
    !c.is_control()
        && !matches!(c as u32, 0x061c | 0x200e..=0x200f | 0x2028..=0x202e | 0x2066..=0x2069 | 0xfeff)
}

fn bounds(source: &Source) -> Option<RECT> {
    unsafe {
        if source.kind == Kind::Screen {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            return (GetMonitorInfoW(source.handle as _, &mut info) != 0).then_some(info.rcMonitor);
        }
        let hwnd = source.handle as HWND;
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || pid != source.pid
            || IsIconic(hwnd) != 0
            || IsWindowVisible(hwnd) == 0
        {
            return None;
        }
        let mut r = RECT::default();
        use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
        DwmGetWindowAttribute(
            windows::Win32::Foundation::HWND(hwnd),
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut r as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        )
        .ok()?;
        Some(r)
    }
}

fn inside(r: RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

fn position(r: RECT, x: f64, mut y: f64) -> Option<POINT> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 || !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return None;
    }
    // Match the extra letterboxing in capture::normalize for >4:1 sources.
    if w > 4 * h {
        let fraction = 4.0 * h as f64 / w as f64;
        y = (y - (1.0 - fraction) * 0.5) / fraction;
        if !(0.0..=1.0).contains(&y) {
            return None;
        }
    }
    Some(POINT {
        x: r.left + (x * (w - 1) as f64).round() as i32,
        y: r.top + (y * (h - 1) as f64).round() as i32,
    })
}

fn permitted_process(pid: u32) -> bool {
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let mut token = null_mut();
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len) != 0
            && OpenProcessToken(process, TOKEN_QUERY, &mut token) != 0;
        CloseHandle(process);
        if !ok {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut bytes = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut bytes,
        );
        CloseHandle(token);
        let path = String::from_utf16_lossy(&path[..len as usize]).to_ascii_lowercase();
        ok != 0
            && elevation.TokenIsElevated == 0
            && allowed_app(path.rsplit('\\').next().unwrap_or(""))
    }
}

fn allowed_app(exe: &str) -> bool {
    !matches!(
        exe,
        "" | "explorer.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "conhost.exe"
            | "windowsterminal.exe"
            | "wt.exe"
            | "openconsole.exe"
            | "mintty.exe"
            | "bash.exe"
            | "wsl.exe"
            | "regedit.exe"
            | "mmc.exe"
            | "taskmgr.exe"
            | "consent.exe"
            | "credentialuibroker.exe"
            | "logonui.exe"
            | "lockapp.exe"
            | "winlogon.exe"
            | "runas.exe"
            | "systemsettings.exe"
            | "searchhost.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "dorham.exe"
            | "dorham-native.exe"
    )
}

fn key(name: &str) -> Option<u16> {
    Some(match name {
        "Enter" => VK_RETURN,
        "Backspace" => VK_BACK,
        "Tab" => VK_TAB,
        "Escape" => VK_ESCAPE,
        "ArrowLeft" => VK_LEFT,
        "ArrowRight" => VK_RIGHT,
        "ArrowUp" => VK_UP,
        "ArrowDown" => VK_DOWN,
        "Delete" => VK_DELETE,
        "Space" => VK_SPACE,
        _ => return None,
    })
}

fn single_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let c = chars.next()?;
    (chars.next().is_none() && printable(c)).then_some(c)
}

fn packed(p: POINT) -> Option<isize> {
    let x = i16::try_from(p.x).ok()? as u16;
    let y = i16::try_from(p.y).ok()? as u16;
    Some(((y as u32) << 16 | x as u32) as isize)
}

fn deliver(lease: &Lease, source: &Source, keyboard: bool, event: &Value, dot: HWND) -> Option<()> {
    let area = bounds(source)?;
    let kind = event["kind"].as_str()?;
    let typing = matches!(kind, "key" | "text");
    if typing && !keyboard {
        return None;
    }
    unsafe {
        let root = GetForegroundWindow();
        if root.is_null()
            || root == GetShellWindow()
            || IsIconic(root) != 0
            || (source.kind == Kind::Window && source.handle != root as usize)
        {
            return None;
        }
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(root, &mut pid);
        let mut gui = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if thread == 0
            || GetGUIThreadInfo(thread, &mut gui) == 0
            || gui.hwndActive != root
            || gui.flags & !GUI_CARETBLINKING != 0
            || !gui.hwndCapture.is_null()
            || !permitted_process(pid)
        {
            return None;
        }
        let mut p = POINT::default();
        let target = if typing {
            let mut r = RECT::default();
            if GetWindowRect(gui.hwndFocus, &mut r) == 0 {
                return None;
            }
            let center = POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            };
            if !inside(area, center) || GetAncestor(WindowFromPoint(center), GA_ROOT) != root {
                return None;
            }
            gui.hwndFocus
        } else {
            p = position(area, event["x"].as_f64()?, event["y"].as_f64()?)?;
            WindowFromPoint(p)
        };
        let mut child_pid = 0;
        if target.is_null()
            || GetAncestor(target, GA_ROOT) != root
            || GetWindowThreadProcessId(target, &mut child_pid) == 0
            || child_pid != pid
            || IsWindowEnabled(target) == 0
            || IsWindowVisible(target) == 0
        {
            return None;
        }
        let mut class = [0u16; 96];
        let root_len = GetClassNameW(root, class.as_mut_ptr(), class.len() as i32);
        if root_len == 0
            || matches!(
                String::from_utf16_lossy(&class[..root_len as usize]).as_ref(),
                "#32770"
                    | "ConsoleWindowClass"
                    | "CASCADIA_HOSTING_WINDOW_CLASS"
                    | "Credential Dialog Xaml Host"
            )
        {
            return None;
        }
        let n = GetClassNameW(target, class.as_mut_ptr(), class.len() as i32);
        if n == 0 {
            return None;
        }
        let class = String::from_utf16_lossy(&class[..n as usize]).to_ascii_lowercase();
        if class == "#32770"
            || class.contains("password")
            || (class.contains("edit") && GetWindowLongW(target, GWL_STYLE) & ES_PASSWORD != 0)
        {
            return None;
        }
        if [
            VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON,
        ]
        .iter()
        .any(|k| GetAsyncKeyState(*k as i32) < 0)
            || root != GetForegroundWindow()
            || !lease.valid()
        {
            return None;
        }
        let post = |msg, wp, lp| PostMessageW(target, msg, wp, lp);
        if typing {
            if kind == "text" {
                let c = single_char(event["text"].as_str()?)?;
                for unit in c.encode_utf16(&mut [0; 2]) {
                    post(WM_CHAR, *unit as usize, 1);
                }
            } else {
                let vk = key(event["key"].as_str()?)? as usize;
                post(WM_KEYDOWN, vk, 1);
                post(WM_KEYUP, vk, 0xc0000001u32 as isize);
            }
            return Some(());
        }
        let mut client = p;
        let mut r = RECT::default();
        if ScreenToClient(target, &mut client) == 0
            || GetClientRect(target, &mut r) == 0
            || !inside(r, client)
            || WindowFromPoint(p) != target
        {
            return None;
        }
        let lp = packed(client)?;
        match kind {
            "move" => {
                SetWindowPos(
                    dot,
                    HWND_TOPMOST,
                    p.x + 4,
                    p.y + 4,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                post(WM_MOUSEMOVE, 0, lp);
            }
            "click" | "right" => {
                let (down, up, button) = if kind == "click" {
                    (WM_LBUTTONDOWN, WM_LBUTTONUP, 1)
                } else {
                    (WM_RBUTTONDOWN, WM_RBUTTONUP, 2)
                };
                post(down, button, lp);
                post(up, 0, lp);
            }
            "scroll" => {
                let delta = event["delta"].as_i64()?;
                if !(-5..=5).contains(&delta) {
                    return None;
                }
                post(
                    WM_MOUSEWHEEL,
                    ((delta * 120) as u16 as usize) << 16,
                    packed(p)?,
                );
            }
            _ => return None,
        }
    }
    Some(())
}

unsafe extern "system" fn strip_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_HOTKEY | WM_CLOSE | WM_LBUTTONDOWN | WM_DISPLAYCHANGE | WM_ENDSESSION => {
                PostQuitMessage(0);
                0
            }
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut rect = RECT::default();
                GetClientRect(hwnd, &mut rect);
                let brush = CreateSolidBrush(0x003038be);
                FillRect(dc, &rect, brush);
                DeleteObject(brush);
                let mut text = [0u16; 196];
                let len = GetWindowTextW(hwnd, text.as_mut_ptr(), 196);
                let font = CreateFontW(
                    -(rect.bottom * 2 / 5),
                    0,
                    0,
                    0,
                    FW_SEMIBOLD as i32,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    5,
                    0,
                    w!("Segoe UI"),
                );
                let prev = SelectObject(dc, font);
                SetBkMode(dc, TRANSPARENT as i32);
                // Reserve the action and shortcut regardless of the viewer's
                // name length or bidi direction. The entire strip stops control.
                let mut fields = text[..len.max(0) as usize].split(|u| *u == b'\t' as u16);
                if let (Some(stop), Some(hint), Some(who)) =
                    (fields.next(), fields.next(), fields.next())
                {
                    let h = rect.bottom;
                    let pad = (h / 7).max(2);
                    let mut button = RECT {
                        left: pad,
                        top: pad,
                        right: h * 3,
                        bottom: h - pad,
                    };
                    let mut shortcut = RECT {
                        left: button.right,
                        right: button.right + h * 5 / 2,
                        ..rect
                    };
                    let mut label = RECT {
                        left: shortcut.right,
                        right: rect.right - 2 * pad,
                        ..rect
                    };
                    let region = CreateRoundRectRgn(
                        button.left,
                        button.top,
                        button.right,
                        button.bottom,
                        h / 3,
                        h / 3,
                    );
                    let white = CreateSolidBrush(0xffffff);
                    FillRgn(dc, region, white);
                    DeleteObject(region);
                    DeleteObject(white);
                    let fmt =
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
                    SetTextColor(dc, 0x00262599);
                    DrawTextW(dc, stop.as_ptr(), stop.len() as i32, &mut button, fmt);
                    SetTextColor(dc, 0xffffff);
                    DrawTextW(dc, hint.as_ptr(), hint.len() as i32, &mut shortcut, fmt);
                    DrawTextW(dc, who.as_ptr(), who.len() as i32, &mut label, fmt);
                }
                SelectObject(dc, prev);
                DeleteObject(font);
                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

struct Strip {
    bar: HWND,
    dot: HWND,
}
impl Drop for Strip {
    fn drop(&mut self) {
        unsafe {
            UnregisterHotKey(self.bar, 1);
            if !self.dot.is_null() {
                DestroyWindow(self.dot);
            }
            DestroyWindow(self.bar);
            UnregisterClassW(w!("Dorham.ControlGrant"), GetModuleHandleW(null()));
        }
    }
}

fn strip(source: &Source, keyboard: bool, fa: bool, name: &str) -> Option<Strip> {
    unsafe {
        let handle = match source.kind {
            Kind::Window => MonitorFromWindow(source.handle as HWND, MONITOR_DEFAULTTONEAREST),
            Kind::Screen => source.handle as HMONITOR,
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(handle, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        let mut dx = 96;
        let mut dy = 96;
        GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let width = (530 * (dx as i32) / 96).min(r.right - r.left);
        let height = 40 * (dy as i32) / 96;
        if width < 9 * height || height < 24 {
            return None;
        }
        let access = match (keyboard, fa) {
            (true, true) => "موس و کیبورد",
            (true, false) => "Mouse + keys",
            (false, true) => "موس",
            (false, false) => "Mouse",
        };
        let stop = if fa {
            "توقف کنترل"
        } else {
            "Stop control"
        };
        let label = format!("{stop}\tCtrl+Alt+Q\t\u{2068}{name}\u{2069}  ·  {access}");
        let text = label.encode_utf16().chain([0]).collect::<Vec<_>>();
        let instance = GetModuleHandleW(null());
        let class = w!("Dorham.ControlGrant");
        let desc = WNDCLASSW {
            lpfnWndProc: Some(strip_proc),
            lpszClassName: class,
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            ..Default::default()
        };
        if RegisterClassW(&desc) == 0 {
            return None;
        }
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let bar = CreateWindowExW(
            style,
            class,
            text.as_ptr(),
            WS_POPUP,
            r.left + (r.right - r.left - width) / 2,
            r.top + 4,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if bar.is_null() {
            UnregisterClassW(class, instance);
            return None;
        }
        let mut ui = Strip {
            bar,
            dot: null_mut(),
        };
        if RegisterHotKey(
            bar,
            1,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            u32::from(b'Q'),
        ) == 0
        {
            return None;
        }
        let round = CreateRoundRectRgn(0, 0, width + 1, height + 1, height / 2, height / 2);
        if SetWindowRgn(bar, round, 1) == 0 {
            DeleteObject(round);
        }
        ShowWindow(bar, SW_SHOWNOACTIVATE);
        UpdateWindow(bar);
        if IsWindowVisible(bar) == 0 {
            return None;
        }
        ui.dot = CreateWindowExW(
            style | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            class,
            w!(""),
            WS_POPUP,
            0,
            0,
            13,
            13,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if ui.dot.is_null() {
            return None;
        }
        SetLayeredWindowAttributes(ui.dot, 0, 235, LWA_ALPHA);
        let circle = CreateEllipticRgn(0, 0, 13, 13);
        if SetWindowRgn(ui.dot, circle, 1) == 0 {
            DeleteObject(circle);
        }
        Some(ui)
    }
}

fn serve(
    lease: &Lease,
    source: &Source,
    keyboard: bool,
    fa: bool,
    name: &str,
    ready: mpsc::SyncSender<()>,
    events: mpsc::Receiver<(Instant, Value)>,
) -> Option<()> {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if source.kind == Kind::Window && !permitted_process(source.pid) {
            return None;
        }
        bounds(source)?;
        let ui = strip(source, keyboard, fa, name)?;
        ready.send(()).ok()?;
        let mut last_move = Instant::now();
        while lease.valid() {
            // Give Stop, session changes and the emergency shortcut priority,
            // even if they arrive while waiting for the next pointer packet.
            let next = events.recv_timeout(Duration::from_millis(30));
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return None;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let mut r = RECT::default();
            if IsWindowVisible(ui.bar) == 0
                || GetWindowRect(ui.bar, &mut r) == 0
                || WindowFromPoint(POINT {
                    x: (r.right + r.left) / 2,
                    y: (r.bottom + r.top) / 2,
                }) != ui.bar
            {
                return None;
            }
            bounds(source)?;
            if last_move.elapsed() > Duration::from_secs(2) && IsWindowVisible(ui.dot) != 0 {
                ShowWindow(ui.dot, SW_HIDE);
            }
            match next {
                Ok((sent, event)) if sent.elapsed() < Duration::from_millis(250) => {
                    if event["kind"] == "move" {
                        last_move = Instant::now();
                    }
                    let _ = deliver(lease, source, keyboard, &event, ui.dot);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expired_grant_is_not_reactivated_by_a_late_tick() {
        let lease = Arc::new(Lease {
            epoch: crate::broadcast::capture_epoch(),
            opened: Instant::now() - Duration::from_secs(11),
            last_tick: AtomicU64::new(0),
            stopped: AtomicBool::new(false),
        });
        let (events, rx) = mpsc::sync_channel(1);
        let grant = Grant {
            lease: lease.clone(),
            events,
        };
        assert!(!grant.alive());
        grant.apply(&serde_json::json!({"kind":"click","x":0.2,"y":0.3}));
        assert!(rx.try_recv().is_err());
        assert!(lease.stopped.load(Ordering::Acquire));
    }

    #[test]
    fn names_cannot_rearrange_the_stop_button_or_spoof_its_shortcut() {
        assert_eq!(safe_name("Alice\t\n\u{202e}&"), "Alice");
        assert_eq!(safe_name("دوست"), "دوست");
        assert_eq!(safe_name(&"a".repeat(300)).len(), 30);
    }
    #[test]
    fn coordinates_stay_on_the_selected_display() {
        let r = RECT {
            left: -1920,
            top: -10,
            right: 0,
            bottom: 1070,
        };
        let p = position(r, 1., 1.).unwrap();
        assert_eq!((p.x, p.y), (-1, 1069));
        assert!(position(r, -0.01, 0.).is_none());
        assert!(position(r, 0., f64::NAN).is_none());
        let wide = RECT {
            left: 0,
            top: 0,
            right: 5100,
            bottom: 900,
        };
        assert!(position(wide, 0.2, 0.).is_none());
        assert!(position(wide, 0.2, 0.5).is_some());
    }
    #[test]
    fn no_shortcuts_or_sequences() {
        for value in ["Control", "Meta", "F4", "Alt", "Win", "V"] {
            assert_eq!(key(value), None);
        }
        for value in ["", "ab", "\n", "\t", "\u{202e}"] {
            assert_eq!(single_char(value), None);
        }
        assert_eq!(single_char("س"), Some('س'));
        assert!(!allowed_app("explorer.exe"));
        assert!(!allowed_app("powershell.exe"));
        assert!(!allowed_app("dorham.exe"));
    }
}
