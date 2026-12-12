use gpui::{App, Bounds, Pixels, WindowBounds, px, size};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
/// No side effects on the installed client from a test or a parallel preview.
pub fn directory() -> Option<PathBuf> {
    if cfg!(any(test, feature = "loopback-test")) {
        return None;
    }
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(if cfg!(feature = "installed") {
        root.join("com.dorham.chat").join("native")
    } else {
        root.join("DorhamGPUI-Preview")
    })
}
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?
    }
    let part = path.with_extension(format!("{}.partial", uuid::Uuid::new_v4()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&part, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(part);
    }
    result
}
pub fn legacy() -> bool {
    if cfg!(feature = "loopback-test") {
        return std::env::var_os("DORHAM_TEST_LEGACY").is_some();
    }
    path()
        .and_then(|p| fs::read_to_string(p.with_file_name("layout")).ok())
        .as_deref()
        == Some("legacy")
}
pub fn save_mode(legacy: bool) {
    if let Some(p) = path()
        && fs::create_dir_all(p.parent().unwrap()).is_ok()
    {
        let _ = write(
            &p.with_file_name("layout"),
            if legacy { b"legacy" } else { b"discord" },
        );
    }
}
fn path() -> Option<PathBuf> {
    directory().map(|d| d.join("window.json"))
}
fn suitable(b: &Bounds<Pixels>, screens: &[Bounds<Pixels>]) -> bool {
    b.size.width >= px(650.)
        && b.size.height >= px(440.)
        && screens.iter().any(|s| {
            let title = b.origin + gpui::point(px(100.), px(10.));
            s.contains(&title) && b.size.width <= s.size.width && b.size.height <= s.size.height
        })
}
pub fn restore(cx: &App) -> WindowBounds {
    let screens: Vec<_> = cx.displays().iter().map(|d| d.bounds()).collect();
    let previous = path()
        .and_then(|p| fs::read(p).ok())
        .and_then(|v| serde_json::from_slice::<(Bounds<Pixels>, bool)>(&v).ok())
        .or_else(prior_window);
    if let Some((b, maximized)) = previous.filter(|(b, _)| suitable(b, &screens)) {
        return if maximized {
            WindowBounds::Maximized(b)
        } else {
            WindowBounds::Windowed(b)
        };
    }
    let mut desired = size(px(1000.), px(670.));
    if let Some(screen) = screens.first() {
        desired.width = desired.width.min(screen.size.width - px(32.)).max(px(650.));
        desired.height = desired
            .height
            .min(screen.size.height - px(90.))
            .max(px(440.));
    }
    let bounds = Bounds::centered(None, desired, cx);
    if previous.is_some_and(|(_, max)| max) {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}
pub fn save(bounds: WindowBounds) {
    let Some(p) = path() else { return };
    let state = match bounds {
        WindowBounds::Windowed(b) => (b, minimized_from_maximized()),
        WindowBounds::Maximized(b) => (b, true),
        _ => return,
    };
    if let Ok(bytes) = serde_json::to_vec(&state)
        && let Some(parent) = p.parent()
        && fs::create_dir_all(parent).is_ok()
    {
        if !fs::read(&p).is_ok_and(|prior| prior == bytes) {
            let _ = write(&p, &bytes);
        }
    }
}
#[test]
fn rejects_offscreen_or_oversized_windows() {
    let screen = Bounds::new(gpui::point(px(0.), px(0.)), size(px(1920.), px(1080.)));
    let mut b = Bounds::new(gpui::point(px(50.), px(40.)), size(px(980.), px(710.)));
    assert!(suitable(&b, &[screen]));
    b.origin.x = px(-2400.);
    assert!(!suitable(&b, &[screen]));
    b.origin.x = px(10.);
    b.size.height = px(1500.);
    assert!(!suitable(&b, &[screen]));
}

fn minimized_from_maximized() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    if cfg!(any(test, feature = "loopback-test")) {
        return false;
    }
    let title: Vec<u16> = crate::TITLE.encode_utf16().chain([0]).collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        let mut process = 0;
        if hwnd.is_null()
            || GetWindowThreadProcessId(hwnd, &mut process) == 0
            || process != std::process::id()
        {
            return false;
        }
        let mut p = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        GetWindowPlacement(hwnd, &mut p) != 0
            && IsIconic(hwnd) != 0
            && (p.flags & WPF_RESTORETOMAXIMIZED) != 0
    }
}
/// Import only the previous window placement on first launch after upgrading.
/// Win32 stores workspace coordinates in physical pixels. GPUI stores logical pixels.
fn prior_window() -> Option<(Bounds<Pixels>, bool)> {
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromRect},
        UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    };
    #[derive(serde::Deserialize)]
    struct Previous {
        #[serde(rename = "windowPlacement")]
        placement: Option<Normal>,
    }
    #[derive(serde::Deserialize)]
    struct Normal {
        normal_bounds: [i32; 4],
        maximized: bool,
    }
    if !cfg!(feature = "installed") {
        return None;
    }
    let file = directory()?.parent()?.join("settings.json");
    if fs::metadata(&file).ok()?.len() > 1024 * 1024 {
        return None;
    }
    let state: Previous = serde_json::from_reader(fs::File::open(file).ok()?).ok()?;
    let normal = state.placement?;
    let [left, top, right, bottom] = normal.normal_bounds;
    let rect = RECT {
        left,
        top,
        right,
        bottom,
    };
    let (mut dx, mut dy) = (96, 96);
    unsafe {
        let display = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
        if GetDpiForMonitor(display, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) < 0 {
            dx = 96
        }
    }
    let z = (dx as f32 / 96.).clamp(0.75, 5.);
    let point = gpui::point(px(left as f32 / z), px(top as f32 / z));
    let dimension = size(
        px(right.checked_sub(left)? as f32 / z),
        px(bottom.checked_sub(top)? as f32 / z),
    );
    Some((Bounds::new(point, dimension), normal.maximized))
}
