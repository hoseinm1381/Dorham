use crate::{Host, assets, settings::{OverlayLayout, OverlayPosition, OverlayPreferences}};
use serde_json::{Value, json};
use std::sync::atomic::Ordering;
use tauri::webview::NewWindowResponse;
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, SWP_HIDEWINDOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, WS_EX_NOACTIVATE,
    SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
};
use windows_core::{HSTRING, w};

const WINDOW: &str = "voice-overlay";
const DOCUMENT: &str = "https://localhost/overlay.html";
const BRIDGE: &str = r#"
if (location.href === "https://localhost/overlay.html" && window.top === window) {
  Object.defineProperty(window, "voiceOverlay", { value: Object.freeze({
    onState(listener) {
      const handler = event => listener(event.data);
      chrome.webview.addEventListener("message", handler);
      return () => chrome.webview.removeEventListener("message", handler);
    }
  }) });
}
"#;

fn text(value: &Value, size: usize) -> String {
    value
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(size)
        .collect()
}

fn avatar(value: &Value) -> Option<&str> {
    let value = value.as_str()?;
    let encoded = value.strip_prefix("data:image/png;base64,")?;
    (value.len() <= 32768
        && encoded
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=')))
    .then_some(value)
}

pub fn sanitize(value: Value, previous: Option<&Value>) -> Option<Value> {
    value["channel"].as_str()?;
    let old = previous.and_then(|value| value["members"].as_array());
    let input = value["members"].as_array()?;
    let viewers = if value["sharing"] == true { input.iter().filter(|member| member["watching"] == true).count() } else { 0 };
    let members: Vec<_> = input.iter().take(64).filter(|member| member["name"].is_string())
        .enumerate().map(|(index, member)| {
            let id = text(&member["id"], 80);
            let image = if let Some(explicit) = member.get("avatar") {
                avatar(explicit)
            } else {
                old.and_then(|list| {
                    if id.is_empty() { list.get(index) } else { list.iter().find(|old| old["id"] == id) }
                }).and_then(|old| avatar(&old["avatar"]))
            };
            json!({
                "id": id, "name": text(&member["name"], 48), "avatar": image,
                "muted": member["muted"] == true, "deafened": member["deafened"] == true,
                "serverMuted": member["serverMuted"] == true, "speaking": member["speaking"] == true,
                "watching": value["sharing"] == true && member["watching"] == true,
            })
        }).collect();
    Some(json!({
        "channel": text(&value["channel"], 80),
        "language": if value["language"] == "fa-IR" { "fa-IR" } else { "en-US" },
        "members": members,
        "sharing": value["sharing"] == true,
        "viewerCount": viewers,
    }))
}

pub fn monitor_names(window: &WebviewWindow) -> Vec<String> {
    window.available_monitors().unwrap_or_default().iter().take(32).enumerate().map(|(i, monitor)| {
        let name = monitor.name().map(String::as_str).unwrap_or("Display");
        format!("{} · {} × {} · {}", i + 1, monitor.size().width, monitor.size().height, name)
    }).collect()
}

fn render(window: &WebviewWindow, mut packet: Value, preferences: OverlayPreferences) -> Result<(), Box<dyn std::error::Error>> {
    packet["opacity"] = json!(preferences.opacity);
    packet["layout"] = json!(preferences.layout);
    packet["avatarShape"] = json!(preferences.avatar_shape);
    let mut zoom = f64::from(preferences.scale) / 100.0;
    let monitor = preferences.monitor.and_then(|index| window.available_monitors().ok()?.into_iter().nth(index))
        .or_else(|| window.app_handle().get_webview_window(crate::MAIN)?.current_monitor().ok().flatten())
        .or(window.primary_monitor()?);
    if let Some(monitor) = monitor {
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let header = 20 + if packet["sharing"] == true { 24 } else { 0 };
        // Match the logical dimensions in overlay.css before applying display DPI.
        let (width, row_height, columns) = match preferences.layout {
            OverlayLayout::Classic => (270, 38, 1),
            OverlayLayout::Pills => (224, 38, 1),
            OverlayLayout::Tiles => (270, 64, 2),
        };
        let margin = (16.0 * scale).round() as i32;
        let available_width = area.size.width.saturating_sub(2 * margin as u32);
        let available_height = area.size.height.saturating_sub(2 * margin as u32);
        zoom = zoom.min(available_width as f64 / (width as f64 * scale))
            .min(available_height as f64 / ((header + row_height + 22) as f64 * scale));
        if zoom <= 0.0 {
            return set_visible(window, false);
        }
        let pixel_scale = zoom * scale;
        let count = packet["members"].as_array().map_or(0, Vec::len);
        let logical_height = (available_height as f64 / pixel_scale).floor() as usize;
        let needed = count.div_ceil(columns).min(16);
        let footer = usize::from(count > needed * columns || header + needed * row_height > logical_height) * 22;
        let rows = needed.min((logical_height.saturating_sub(header + footer) / row_height).max(1));
        let overflow = count.saturating_sub(rows * columns);
        if let Some(members) = packet["members"].as_array_mut() {
            members.truncate(rows * columns);
        }
        packet["overflow"] = json!(overflow);
        let height = header + rows * row_height + if overflow > 0 { 22 } else { 0 };
        let width = ((width as f64 * pixel_scale).ceil() as u32).min(available_width);
        let height = ((height as f64 * pixel_scale).ceil() as u32).min(available_height);
        let right = matches!(
            preferences.position,
            OverlayPosition::TopRight | OverlayPosition::BottomRight
        );
        let bottom = matches!(
            preferences.position,
            OverlayPosition::BottomLeft | OverlayPosition::BottomRight
        );
        let x = area.position.x
            + if right {
                area.size.width as i32 - width as i32 - margin
            } else {
                margin
            };
        let y = area.position.y
            + if bottom {
                area.size.height as i32 - height as i32 - margin
            } else {
                margin
            };
        let size = PhysicalSize::new(width, height);
        let origin = PhysicalPosition::new(x, y);
        if window.inner_size()? != size { window.set_size(size)?; }
        if window.outer_position()? != origin { window.set_position(origin)?; }
    }
    packet["zoom"] = json!(zoom);
    let payload = HSTRING::from(packet.to_string());
    window.with_webview(move |view| unsafe {
        if let Ok(core) = view.controller().CoreWebView2() {
            let _ = core.PostWebMessageAsJson(&payload);
        }
    })?;
    set_visible(window, true)?;
    Ok(())
}

fn set_visible(window: &WebviewWindow, visible: bool) -> Result<(), Box<dyn std::error::Error>> {
    let action = if visible { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
    unsafe {
        SetWindowPos(window.hwnd()?, None, 0, 0, 0, 0,
            action | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER)?;
    }
    Ok(())
}

pub fn request_sync(app: &AppHandle) -> tauri::Result<()> {
    let handle = app.clone();
    app.run_on_main_thread(move || {
        if let Err(error) = reconcile(&handle) {
            eprintln!("Could not update voice overlay: {error}");
        }
    })
}

fn reconcile(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let host = app.state::<Host>();
    if host.overlay_creating.load(Ordering::Acquire) {
        return Ok(());
    }
    let preferences = host
        .settings
        .lock()
        .map_err(|_| "Overlay settings unavailable")?
        .value
        .voice_overlay;
    let packet = host
        .overlay
        .lock()
        .map_err(|_| "Overlay state unavailable")?
        .clone();
    let packet = packet.filter(|value| {
        preferences.enabled
            && host.in_call.load(Ordering::Acquire)
            && !host.locked.load(Ordering::Acquire)
            && !host.suspended.load(Ordering::Acquire)
            && value["members"]
                .as_array()
                .is_some_and(|list| !list.is_empty())
    });
    let Some(mut packet) = packet else {
        if let Some(overlay) = app.get_webview_window(WINDOW) {
            host.overlay_ready.store(false, Ordering::Release);
            overlay.hide()?;
            overlay.destroy()?;
        }
        return Ok(());
    };
    if preferences.speakers_only {
        if let Some(members) = packet["members"].as_array_mut() {
            members.retain(|member| member["id"] != "dorham-music" && member["speaking"] == true
                && member["muted"] != true && member["deafened"] != true && member["serverMuted"] != true);
        }
        if packet["sharing"] != true && packet["members"].as_array().is_some_and(Vec::is_empty) {
            if let Some(window) = app.get_webview_window(WINDOW) {
                set_visible(&window, false)?;
            }
            return Ok(());
        }
    }
    let picker_open = host.capture.lock().map_err(|_| "Capture state unavailable")?.picker_open();
    if picker_open {
        if let Some(window) = app.get_webview_window(WINDOW) {
            set_visible(&window, false)?;
        }
        return Ok(());
    }
    if let Some(window) = app.get_webview_window(WINDOW) {
        if host.overlay_ready.load(Ordering::Acquire) {
            render(&window, packet, preferences)?;
        }
        return Ok(());
    }
    // WebView2 must be able to dispatch messages on the UI thread during build.
    // Keep the new window hidden until creation finishes and reconcile current state.
    host.overlay_creating.store(true, Ordering::Release);
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let created = create(&handle).map_err(|error| error.to_string());
        let completion = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let host = completion.state::<Host>();
            host.overlay_creating.store(false, Ordering::Release);
            if let Err(error) = created {
                host.overlay_ready.store(false, Ordering::Release);
                if let Some(window) = completion.get_webview_window(WINDOW) {
                    let _ = window.destroy();
                }
                eprintln!("Could not create voice overlay: {error}");
            } else if let Err(error) = reconcile(&completion) {
                eprintln!("Could not update voice overlay: {error}");
            }
        });
    });
    Ok(())
}

fn create(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let host = app.state::<Host>();
    let app_handle = app.clone();
    let window = WebviewWindowBuilder::new(
        app,
        WINDOW,
        WebviewUrl::External(url::Url::parse("about:blank")?),
    )
    .title("Dorham voice")
    .data_directory(host.profile.join("WebView2"))
    .transparent(true)
    .decorations(false)
    .shadow(false)
    .focusable(false)
    .focused(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .visible(false)
    .use_https_scheme(true)
    .initialization_script(BRIDGE)
    .on_navigation(|url| matches!(url.as_str(), "about:blank" | DOCUMENT))
    .on_new_window(|_, _| NewWindowResponse::Deny)
    .on_page_load(move |_, page| {
        if page.url().as_str() == DOCUMENT
            && page.event() == tauri::webview::PageLoadEvent::Finished
        {
            app_handle.state::<Host>().overlay_ready.store(true, Ordering::Release);
            let _ = request_sync(&app_handle);
        }
    })
    .build()?;
    window.set_ignore_cursor_events(true)?;
    let hwnd = window.hwnd()?;
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize);
    }
    let app = app.clone();
    window.with_webview(move |view| unsafe {
        if let Ok(core) = view.controller().CoreWebView2() {
            if assets::serve(&core, app, false).is_ok() {
                let _ = core.Navigate(w!("https://localhost/overlay.html"));
            }
        }
    })?;
    Ok(())
}
