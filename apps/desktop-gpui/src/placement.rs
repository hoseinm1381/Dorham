use gpui::{App, Bounds, Pixels, WindowBounds, px, size};
use std::{fs, path::PathBuf};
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
        let _ = fs::write(
            p.with_file_name("layout"),
            if legacy { "legacy" } else { "discord" },
        );
    }
}
fn path() -> Option<PathBuf> {
    if cfg!(feature = "loopback-test") {
        return None;
    }
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("DorhamGPUI-Preview")
            .join("window.json"),
    )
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
    if let Some((b, maximized)) = path()
        .and_then(|p| fs::read(p).ok())
        .and_then(|v| serde_json::from_slice::<(Bounds<Pixels>, bool)>(&v).ok())
        && suitable(&b, &screens)
    {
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
    WindowBounds::Windowed(Bounds::centered(None, desired, cx))
}
pub fn save(bounds: WindowBounds) {
    let Some(p) = path() else { return };
    let state = match bounds {
        WindowBounds::Windowed(b) => (b, false),
        WindowBounds::Maximized(b) => (b, true),
        _ => return,
    };
    if let Ok(bytes) = serde_json::to_vec(&state)
        && let Some(parent) = p.parent()
        && fs::create_dir_all(parent).is_ok()
    {
        let _ = fs::write(p, bytes);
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
