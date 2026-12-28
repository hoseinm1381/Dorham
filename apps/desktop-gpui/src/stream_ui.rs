//! Native screen surfaces, stream controls, audience and the Windows source chooser.
use super::*;
mod assist;
mod mini;
mod quality;
use crate::{
    broadcast::{self, Command as Share, Frame},
    call_ui::control,
    capture::{self, AudioScope, Kind, Selection, Settings, Source, preview::Batch},
    visual::{icon, label},
    voice::Action,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui_component::tooltip::Tooltip;
use mini::Mini;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    collections::HashSet,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Screens {
    assist: assist::Assist,
    pick: Option<Picker>,
    pub preview: bool,
    pub busy: bool,
    pub hide_still: bool,
    pub quality: Option<Settings>,
    pub bandwidth: Option<u64>,
    surface: HashMap<String, Entity<Surface>>,
    thumbs: HashMap<String, Arc<Image>>,
    requests: HashSet<String>,
    pub(crate) viewers: Value,
    enabled: HashSet<String>,
    last: Option<Instant>,
    stamp: u64,
    pub expanded: bool,
    pub full: bool,
    pub hidden_strip: bool,
    pub cinema: Option<String>,
    pub controls_since: Option<Instant>,
    pub last_pointer: Option<Point<Pixels>>,
    restore_expanded: bool,
    pub menu: Option<String>,
    level_drag: Option<String>,
    unmuted_levels: HashMap<String, u16>,
    #[cfg(feature = "loopback-test")]
    fixture: u8,
    mini: Option<(String, WindowHandle<Mini>)>,
}
impl Screens {
    pub fn pointer_moved(&mut self, position: Point<Pixels>, now: Instant) -> bool {
        if self.last_pointer == Some(position) {
            return false;
        }
        self.last_pointer = Some(position);
        self.controls_since.replace(now).is_none()
    }

    fn hide_idle_controls(&mut self, now: Instant) -> bool {
        if self.cinema.is_some()
            && self.menu.is_none()
            && self
                .controls_since
                .is_some_and(|at| now.saturating_duration_since(at) >= Duration::from_millis(2400))
        {
            self.controls_since = None;
            return true;
        }
        false
    }
}

fn choose_stream<T>(streams: &HashMap<String, T>, focus: &str, me: &str) -> Option<String> {
    // Preserve an explicit selection. From the grid prefer a remote stream.
    if streams.contains_key(focus) {
        return Some(focus.to_owned());
    }
    streams
        .keys()
        .filter(|id| id.as_str() != me)
        .min()
        .or_else(|| streams.keys().next())
        .cloned()
}

// Reserve most of the boosted mic track for ordinary adjustments. A linear
// 0–17,783% track would squeeze the useful 0–250% range into two pixels.
fn level_limit(settings: &sound::Settings, key: &str) -> u16 {
    if key == GAIN {
        settings.gain_limit()
    } else {
        settings.volume_limit()
    }
}
fn slider_fraction(level: u16, limit: u16) -> f32 {
    if limit == sound::Settings::MAX_GAIN {
        if level <= 250 {
            level as f32 * 0.6 / 250.
        } else {
            0.6 + 0.4 * (level as f32 / 250.).ln() / (limit as f32 / 250.).ln()
        }
    } else {
        level.min(limit) as f32 / limit as f32
    }
}
fn volume_from_x(area: Bounds<Pixels>, x: Pixels, limit: u16) -> u16 {
    let position = f32::from(x - area.origin.x) / f32::from(area.size.width).max(1.);
    let f = position.clamp(0., 1.);
    if limit == sound::Settings::MAX_GAIN {
        if f <= 0.6 {
            (250. * f / 0.6).round() as u16
        } else {
            ((250. * (limit as f32 / 250.).powf((f - 0.6) / 0.4)).round() as u16).min(limit)
        }
    } else {
        (f * limit as f32).round() as u16
    }
}
fn level_step(key: &str, level: u16, limit: u16, increase: bool) -> u16 {
    if key == GAIN && (level > 250 || level == 250 && increase) {
        let multiplier = 10f32.powf(if increase { 0.5 / 20. } else { -0.5 / 20. });
        return ((level as f32 * multiplier).round() as u16).clamp(250, limit);
    }
    let amount = if matches!(key, GAIN | OUTPUT) { 5 } else { 10 };
    if increase {
        (level + amount).min(if key == GAIN { 250 } else { limit })
    } else {
        level.saturating_sub(amount)
    }
}
const GAIN: &str = ":local:gain";
const OUTPUT: &str = ":local:volume";

fn read_level(settings: &sound::Settings, key: &str) -> u16 {
    match key {
        GAIN => settings.gain,
        OUTPUT => settings.volume,
        _ => settings.levels.get(key).copied().unwrap_or(100),
    }
    .min(level_limit(settings, key))
}

fn write_level(settings: &mut sound::Settings, key: &str, level: u16) {
    let level = level.min(level_limit(settings, key));
    match key {
        GAIN => settings.gain = level,
        OUTPUT => settings.volume = level,
        _ => {
            settings.levels.insert(key.to_owned(), level);
        }
    }
}
fn initial_sound(kind: Kind, available: bool) -> AudioScope {
    if kind == Kind::Window && available {
        AudioScope::Application
    } else {
        AudioScope::None
    }
}

struct Picker {
    advanced: bool,
    window_sound: AudioScope,
    items: Vec<Source>,
    tab: Kind,
    page: usize,
    chosen: Option<Source>,
    quality: Settings,
    bandwidth: u64,
    sound: AudioScope,
    batch: Option<Batch>,
    images: HashMap<String, Arc<RenderImage>>,
    error: String,
    still: bool,
}
impl Picker {
    fn page_items(&self) -> Vec<&Source> {
        self.items
            .iter()
            .filter(|s| s.kind == self.tab)
            .skip(self.page * capture::preview::MAX_SOURCES)
            .take(capture::preview::MAX_SOURCES)
            .collect()
    }
    fn reset(&mut self, cx: &mut App, w: &mut Window) {
        self.batch.take();
        for (_, frame) in self.images.drain() {
            cx.drop_image(frame, Some(w))
        }
        self.error.clear();
        let sources = self.page_items();
        if sources.is_empty() {
            return;
        }
        let result = capture::helper("CaptureVideo.exe")
            .and_then(|exe| Ok(Batch::start(&exe, &sources, 0)?));
        match result {
            Ok(b) => self.batch = Some(b),
            Err(e) => self.error = e.to_string(),
        }
    }
    fn tick(&mut self, w: &mut Window, cx: &mut App) -> bool {
        let Some(batch) = &self.batch else {
            return false;
        };
        if !batch.matches(&self.page_items(), 0) {
            return false;
        }
        let mut changed = false;
        for (id, url) in batch.frames() {
            let Some(url) = url else { continue };
            let Some((_, body)) = url.split_once(',') else {
                continue;
            };
            let Ok(bytes) = STANDARD.decode(body) else {
                continue;
            };
            if bytes.len() < 54 || &bytes[..2] != b"BM" {
                continue;
            }
            let width = u32::from_le_bytes(bytes[18..22].try_into().unwrap());
            let height = i32::from_le_bytes(bytes[22..26].try_into().unwrap()).unsigned_abs();
            if width > 192 || height > 108 {
                continue;
            }
            if let Some(mut buf) = image::RgbaImage::from_raw(width, height, bytes[54..].to_vec()) {
                for p in buf.pixels_mut() {
                    p[3] = 255
                }
                let image = Arc::new(RenderImage::new(vec![image::Frame::new(buf)]));
                if let Some(old) = self.images.insert(id, image) {
                    cx.drop_image(old, Some(w))
                }
                changed = true
            }
        }
        changed
    }
}
/// Image bounds in device-independent units. Letterbox bars do not take clicks.
fn fitted(b: Bounds<Pixels>, w: u32, h: u32, fill: bool) -> Bounds<Pixels> {
    let sx = f32::from(b.size.width) / w.max(1) as f32;
    let sy = f32::from(b.size.height) / h.max(1) as f32;
    let k = if fill { sx.max(sy) } else { sx.min(sy) };
    let size = size(px(w as f32 * k), px(h as f32 * k));
    Bounds {
        origin: b.origin
            + point(
                (b.size.width - size.width) * 0.5,
                (b.size.height - size.height) * 0.5,
            ),
        size,
    }
}
fn normalized(area: Bounds<Pixels>, p: Point<Pixels>) -> Option<(u32, u32)> {
    if !area.contains(&p) || area.size.width <= px(0.) || area.size.height <= px(0.) {
        return None;
    }
    let offset = p - area.origin;
    Some((
        (offset.x / area.size.width * 10000.).round() as u32,
        (offset.y / area.size.height * 10000.).round() as u32,
    ))
}
mod interaction;

#[derive(Clone)]
struct Surface {
    interaction: interaction::VideoInput,
    owner: WeakEntity<Desktop>,
    connecting: &'static str,
    delayed: &'static str,
    interrupted: &'static str,
    last_frame: Instant,
    stalled: bool,
    pointer: &'static str,
    frame: Option<Frame>,
    lease: String,
    marker: Option<(Value, Instant)>,
    point: bool,
    fill: bool,
    allow: bool,
    area: Rc<Cell<Bounds<Pixels>>>,
}
impl Render for Surface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut layer = div()
            .id("live-video")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(0x08090b))
            .flex()
            .items_center()
            .justify_center();
        let Some(frame) = &self.frame else {
            return layer.child(label(if self.stalled {
                self.delayed
            } else {
                self.connecting
            }));
        };
        let area = self.area.clone();
        let fill = self.fill;
        let (w, h) = (frame.w, frame.h);
        let remote = self.has_control(cx);
        if !remote || self.stalled || !window.is_window_active() {
            self.interaction.disarm();
        }
        layer = layer
            .child(img(frame.image.clone()).size_full().object_fit(if fill {
                ObjectFit::Cover
            } else {
                ObjectFit::Contain
            }))
            .child(
                canvas(
                    move |b, _, _| area.set(fitted(b, w, h, fill)),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .when_some(self.keyboard_indicator(window, cx), |d, badge| {
                d.child(badge)
            })
            .when(self.point && self.allow && !remote, |d| {
                d.cursor_crosshair()
            })
            .when(remote, |d| {
                d.track_focus(&self.interaction.focus)
                    .cursor_crosshair()
                    .on_mouse_down_out(cx.listener(|v, _: &MouseDownEvent, _, cx| {
                        v.interaction.disarm();
                        cx.notify();
                    }))
                    .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, w, cx| {
                        v.send_position("move", e.position, None, w, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|v, e: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            v.send_position("right", e.position, None, w, cx);
                        }),
                    )
                    .on_scroll(cx.listener(|v, e: &ScrollEvent, w, cx| {
                        if !e.modifiers.modified() && normalized(v.area.get(), e.position).is_some()
                        {
                            cx.stop_propagation();
                            v.send_position("scroll", e.position, Some(e.delta), w, cx);
                        }
                    }))
            })
            .on_click(cx.listener(move |v, e: &ClickEvent, w, cx| {
                if remote {
                    cx.stop_propagation();
                    if !matches!(e, ClickEvent::Keyboard(_)) && !e.is_right_click() {
                        v.send_position("click", e.position(), None, w, cx);
                    }
                    return;
                }
                if !v.allow || !v.point {
                    return;
                }
                cx.stop_propagation();
                if let Some((x, y)) = normalized(v.area.get(), e.position()) {
                    let _ = v.owner.update(cx, |d, _| {
                        d.rpc(
                            "share:point",
                            "share:pointer",
                            json!({"leaseId":v.lease,"x":x,"y":y}),
                        )
                    });
                }
            }));
        if self.stalled {
            layer = layer.child(
                div()
                    .absolute()
                    .bottom(px(42.))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgba(0x10121be0))
                    .text_color(rgb(0xffcc88))
                    .text_size(px(12.))
                    .child(self.interrupted),
            );
        }
        if let Some((event, at)) = &self.marker
            && at.elapsed() < Duration::from_millis(2100)
        {
            let bounds = self.area.get();
            let x = (event["x"].as_u64().unwrap_or_default() as f32) / 10000.;
            let y = (event["y"].as_u64().unwrap_or_default() as f32) / 10000.;
            // Use the fitted rectangle so a viewer with a different aspect
            // ratio sees the marker over exactly the same part of the frame.
            layer = layer.child(
                div()
                    .absolute()
                    .left(relative(0.5))
                    .top(relative(0.5))
                    .child(
                        div()
                            .absolute()
                            .left(bounds.size.width * (x - 0.5) - px(8.))
                            .top(bounds.size.height * (y - 0.5) - px(8.))
                            .child(
                                div()
                                    .size(px(16.))
                                    .rounded_full()
                                    .border_2()
                                    .border_color(rgb(0xffffff))
                                    .bg(rgb(0xfd5b64)),
                            )
                            .child(
                                div()
                                    .mt_1()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .whitespace_nowrap()
                                    .text_size(px(11.))
                                    .bg(rgb(0xab3246))
                                    .text_color(rgb(0xffffff))
                                    .child(
                                        event["name"].as_str().unwrap_or(self.pointer).to_string(),
                                    ),
                            ),
                    ),
            )
        }
        layer
    }
}
fn chip(id: impl Into<ElementId>, text: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .rounded_md()
        .px_3()
        .h(px(30.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .flex()
        .gap_1()
        .justify_center()
        .items_center()
        .text_color(rgb(if on { 0xffffff } else { 0xc3c8d8 }))
        .bg(rgb(if on { 0x494e9e } else { 0x282b35 }))
        .hover(move |d| d.bg(rgb(if on { 0x575ec0 } else { 0x373b48 })))
        .child(text.into())
}
impl Desktop {
    pub fn screen_timer(w: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(w, async move |this, cx| {
            let mut duration = 250;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(duration))
                    .await;
                let Ok(rate) = this.update_in(cx, |v, w, cx| v.screen_tick(w, cx)) else {
                    break;
                };
                duration = rate;
            }
        })
        .detach()
    }
    fn screen_tick(&mut self, w: &mut Window, cx: &mut Context<Self>) -> u64 {
        self.assist_tick(cx);
        if self.screens.hide_idle_controls(Instant::now()) {
            cx.notify();
        }
        if let Some(pick) = &mut self.screens.pick
            && pick.tick(w, cx)
        {
            cx.notify()
        }
        #[cfg(feature = "loopback-test")]
        if self.rt.call.connected && std::env::var_os("DORHAM_CAPTURE_PID").is_some() {
            self.exercise_capture(w, cx)
        }
        if !self.rt.call.active() {
            return if self.screens.pick.is_some() || self.screens.cinema.is_some() {
                250
            } else {
                500
            };
        }
        let watching =
            !self.rt.call.watching.is_empty() || self.screens.preview && self.rt.sending.is_some();
        if self.rt.socket
            && self.rt.call.room["shares"]
                .as_array()
                .is_some_and(|s| !s.is_empty())
            && self.screens.last.is_none_or(|t| {
                t.elapsed() > Duration::from_secs(if self.rt.sending.is_some() { 3 } else { 5 })
            })
        {
            self.sync_audience()
        }
        if let Some(live) = &self.rt.live {
            for (id, frame) in live.frames.drain() {
                let key = if id == "local" {
                    &self.snapshot.me.id
                } else {
                    &id
                };
                if let Some(surface) = self.screens.surface.get(key) {
                    surface.update(cx, |s, cx| {
                        if let Some(old) = s.frame.replace(frame) {
                            cx.drop_image(old.image, Some(w))
                        }
                        s.last_frame = Instant::now();
                        s.stalled = false;
                        cx.notify()
                    });
                }
            }
        }
        for surface in self.screens.surface.values() {
            let s = surface.read(cx);
            let expired = s
                .marker
                .as_ref()
                .is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(2100));
            let stalled = s.last_frame.elapsed()
                >= Duration::from_secs(if s.frame.is_some() { 3 } else { 6 });
            if expired || stalled != s.stalled {
                surface.update(cx, |s, cx| {
                    if expired {
                        s.marker = None;
                    }
                    s.stalled = stalled;
                    cx.notify()
                });
            }
        }
        if let Some((_, h)) = self.screens.mini
            && h.read(cx).is_err()
        {
            self.screens.mini = None;
            cx.notify()
        }
        if watching {
            24
        } else if self.screens.pick.is_some() {
            220
        } else {
            250
        }
    }
    fn sync_audience(&mut self) {
        if !self.rt.socket || self.rt.call.channel.is_empty() {
            return;
        }
        let watching: Vec<_> = self.rt.call.room["shares"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| {
                s["userId"]
                    .as_str()
                    .is_some_and(|id| self.rt.call.watching.contains(id))
            })
            .map(|s| s["id"].clone())
            .collect();
        self.screens.last = Some(Instant::now());
        self.rpc(
            &format!("share:audience/{}", self.screens.stamp),
            "share:audience",
            json!({"watching":watching}),
        )
    }
    fn screen_preview(&self, lease: &str) {
        self.rpc(
            &format!("share:preview/{lease}"),
            "share:preview:get",
            json!({"leaseId":lease}),
        )
    }
    pub fn screen_sync(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let shares = self.rt.call.room["shares"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let allowed: HashMap<String, String> = shares
            .iter()
            .filter_map(|s| {
                Some((
                    s["userId"].as_str()?.to_owned(),
                    s["id"].as_str()?.to_owned(),
                ))
            })
            .collect();
        let should_watch = |who: &String| {
            allowed.contains_key(who)
                && (self.rt.call.watching.contains(who)
                    || self.screens.preview && who == &self.snapshot.me.id)
        };
        let mut changed = false;
        self.screens.surface.retain(|who, view| {
            let keep = should_watch(who) && allowed.get(who) == Some(&view.read(cx).lease);
            if !keep {
                view.update(cx, |s, cx| {
                    if let Some(old) = s.frame.take() {
                        cx.drop_image(old.image, Some(w))
                    }
                    cx.notify()
                });
                changed = true
            }
            keep
        });
        if self
            .screens
            .cinema
            .as_ref()
            .is_some_and(|id| !self.screens.surface.contains_key(id))
        {
            self.expand_screen(w, true);
            cx.notify();
        }
        if let Some((key, _)) = &self.screens.mini
            && !self.screens.surface.contains_key(key)
        {
            self.close_mini(cx)
        }
        self.screens
            .requests
            .retain(|k| allowed.values().any(|id| k == id));
        self.screens
            .thumbs
            .retain(|k, _| self.screens.requests.contains(k));
        self.screens
            .enabled
            .retain(|k| allowed.values().any(|id| k == id));
        if self.rt.call.channel.is_empty() {
            self.close_picker(w, cx);
            if self.screens.full && w.is_fullscreen() {
                w.toggle_fullscreen()
            }
            self.screens = Screens {
                hide_still: self.screens.hide_still,
                quality: self.screens.quality,
                bandwidth: self.screens.bandwidth,
                ..Default::default()
            };
            return;
        }
        let me = &self.snapshot.me.id;
        if !allowed.contains_key(me) && self.rt.sending.is_none() {
            self.screens.preview = false;
        }
        if let Some(h) = &self.rt.live {
            h.frames.preview(self.screens.preview)
        }
        let owner = cx.weak_entity();
        for (who, lease) in &allowed {
            if self.screens.requests.insert(lease.clone()) {
                changed = true;
                if self.rt.call.room["sharePreviews"] == true && who != me {
                    self.screen_preview(lease)
                }
            }
            if (self.rt.call.watching.contains(who) || self.screens.preview && who == me)
                && !self.screens.surface.contains_key(who)
            {
                let allow = self.screens.enabled.contains(lease);
                let view = cx.new(|cx| Surface {
                    interaction: interaction::VideoInput::new(w, cx),
                    owner: owner.clone(),
                    connecting: self.tr("Connecting to stream…"),
                    delayed: self.tr("No video yet. Check your connection or reopen the stream."),
                    interrupted: self.tr("Video interrupted. Showing the last frame."),
                    last_frame: Instant::now(),
                    stalled: false,
                    pointer: self.tr("Pointer"),
                    lease: lease.clone(),
                    point: false,
                    fill: false,
                    marker: None,
                    frame: None,
                    allow,
                    area: Default::default(),
                });
                self.screens.surface.insert(who.clone(), view);
                changed = true;
            }
        }
        if changed {
            self.screens.stamp += 1;
            self.sync_audience()
        }
    }
    pub fn screen_event(&mut self, tag: &str, data: Value, cx: &mut Context<Self>) {
        if tag == "share:control" || tag == "share:input" {
            self.assist_event(tag, data, cx);
            return;
        }
        let id = data["leaseId"].as_str().unwrap_or_default().to_owned();
        if let Some(key) = tag.strip_prefix("share:preview/") {
            if self.screens.requests.contains(key) {
                self.screens.thumbs.remove(key);
                if let Some(s) = data["image"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 36 * 1024)
                    && let Ok(raw) = STANDARD.decode(s)
                    && let Some(im) = art::decode(&raw, 640)
                {
                    self.screens.thumbs.insert(key.into(), im);
                }
            }
            return;
        }
        if let Some(stamp) = tag.strip_prefix("share:audience/") {
            if stamp.parse::<u64>() != Ok(self.screens.stamp) {
                return;
            }
            self.screens.viewers = data["roomViewers"].clone();
            self.screens.enabled = data["pointers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
        } else if tag == "share:preview:changed" && self.screens.requests.contains(&id) {
            self.screen_preview(&id);
            return;
        } else if tag == "share:pointer-policy" {
            self.screens.stamp += 1;
            if data["enabled"] == true {
                self.screens.enabled.insert(id.clone());
            } else {
                self.screens.enabled.remove(&id);
            }
        } else if matches!(tag, "share:pointer" | "share:point") {
            if self
                .rt
                .sending
                .as_ref()
                .is_some_and(|s| s.lease["id"] == id)
                && !self.screens.preview
            {
                self.error = self
                    .tr("{name} pointed at your share. Enable Preview to see where.")
                    .replace(
                        "{name}",
                        data["name"].as_str().unwrap_or(self.tr("A viewer")),
                    )
            }
            for view in self.screens.surface.values() {
                if view.read(cx).lease == id {
                    view.update(cx, |s, cx| {
                        s.marker = Some((data.clone(), Instant::now()));
                        cx.notify()
                    });
                }
            }
            return;
        } else {
            return;
        }
        for surface in self.screens.surface.values() {
            surface.update(cx, |s, cx| {
                s.allow = self.screens.enabled.contains(&s.lease);
                if !s.allow {
                    s.point = false;
                    s.marker = None
                }
                cx.notify()
            });
        }
    }
    pub(crate) fn close_mini(&mut self, cx: &mut Context<Self>) {
        if let Some((_, handle)) = self.screens.mini.take() {
            let _ = handle.update(cx, |_, w, _| w.remove_window());
        }
    }
    fn toggle_mini(&mut self, key: String, w: &Window, cx: &mut Context<Self>) {
        let already = self.screens.mini.as_ref().is_some_and(|p| p.0 == key);
        self.close_mini(cx);
        if already {
            return;
        }
        let Some(surface) = self.screens.surface.get(&key).cloned() else {
            return;
        };
        let title = self.tr("Dorham · Mini Player");
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(480.), px(270.)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                ..Default::default()
            }),
            kind: WindowKind::Floating,
            window_min_size: Some(size(px(230.), px(120.))),
            ..Default::default()
        };
        let main = w.window_handle();
        let who = key.clone();
        let lease = surface.read(cx).lease.clone();
        let opened = cx.open_window(options, move |w, cx| {
            w.set_window_title(title);
            cx.new(|cx| Mini::new(surface, main, who, cx))
        });
        cx.spawn(async move |this, cx| {
            let result = opened.await;
            let _ = this.update(cx, move |v, cx| {
                match result {
                    Ok(h) => {
                        if v.screens
                            .surface
                            .get(&key)
                            .is_some_and(|s| s.read(cx).lease == lease)
                        {
                            v.close_mini(cx);
                            v.screens.mini = Some((key, h));
                        } else {
                            let _ = h.update(cx, |_, w, _| w.remove_window());
                        }
                    }
                    Err(_) => v.error = v.tr("Windows could not open the Mini Player.").into(),
                };
                cx.notify()
            });
        })
        .detach();
    }

    pub fn close_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.screens.pick.take() {
            for (_, image) in p.images {
                cx.drop_image(image, Some(w))
            }
        }
    }
    pub fn open_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.screens.busy
            || !self.rt.call.screen_channel_connected()
            || self.windows_session_blocked()
        {
            return;
        }
        self.close_picker(w, cx);
        let current = self.rt.sending.as_ref().map(|s| s.options.clone());
        let chosen = current.as_ref().map(|s| s.selection.source.clone());
        let tab = chosen.as_ref().map(|s| s.kind).unwrap_or(Kind::Window);
        let items = capture::sources::enumerate();
        #[cfg(feature = "loopback-test")]
        let items = Self::test_sources(items);
        let page = chosen
            .as_ref()
            .and_then(|s| {
                items
                    .iter()
                    .filter(|v| v.kind == tab)
                    .position(|v| s.id == v.id)
            })
            .unwrap_or_default()
            / capture::preview::MAX_SOURCES;
        let sound = current.as_ref().map_or_else(
            || initial_sound(tab, capture::app_sound_available()),
            |o| o.selection.audio_scope,
        );
        let mut pick = Picker {
            advanced: false,
            window_sound: sound,
            items,
            tab,
            page,
            chosen,
            quality: self.bounded_quality(
                current
                    .as_ref()
                    .map(|o| o.quality)
                    .or(self.screens.quality)
                    .unwrap_or_else(|| Settings::quality(720, 15)),
            ),
            bandwidth: current.as_ref().map(|o| o.bitrate).unwrap_or_else(|| {
                quality::initial_rate(self.screens.bandwidth, self.bandwidth_cap())
            }),
            sound,
            batch: None,
            images: Default::default(),
            error: String::new(),
            still: !self.screens.hide_still,
        };
        pick.reset(cx, w);
        self.screens.pick = Some(pick);
        self.screens.menu = None;
        cx.notify()
    }
    pub fn share_button(&self, id: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        let active = self.rt.sending.is_some();
        let busy = self.screens.busy;
        control(
            id,
            if busy {
                "loader-circle"
            } else if active {
                "monitor-cog"
            } else {
                "monitor-up"
            },
            self.tr(if busy {
                "Preparing screen share"
            } else if active {
                "Change source or quality"
            } else {
                "Share your screen"
            }),
            false,
        )
        .bg(rgb(if active { 0x215643 } else { 0x27282f }))
        .when(busy, |d| d.opacity(0.7))
        .on_click(cx.listener(|v, _, w, cx| v.open_picker(w, cx)))
    }
    pub fn sharing_controls(&self, cx: &Context<Self>) -> Div {
        let mut d = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .px_2()
            .pb_2()
            .child(
                self.share_button("share-button", cx)
                    .min_w(px(26.))
                    .flex_1()
                    .gap_1()
                    .when(self.rt.sending.is_none(), |d| {
                        d.child(
                            label(self.tr(if self.screens.busy {
                                "Preparing…"
                            } else if self.rt.sending.is_some() {
                                "Change"
                            } else {
                                "Share screen"
                            }))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(rgb(0xdadef1)),
                        )
                    }),
            )
            .when(self.catalog["soundboard"] != false, |d| {
                d.child(
                    control(
                        "dock-soundboard",
                        "audio-lines",
                        self.tr("Soundboard"),
                        self.panel.kind == "activity-soundboard",
                    )
                    .bg(rgb(if self.panel.kind == "activity-soundboard" {
                        0x3b4475
                    } else {
                        0x27282f
                    }))
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.open_panel("activity-soundboard", json!({}), w, cx)
                    })),
                )
            });
        if let Some(state) = &self.rt.sending {
            d = d
                .child(self.assist_host_button(state.lease["id"].as_str().unwrap_or_default(), cx));
            let enabled = self
                .screens
                .enabled
                .contains(state.lease["id"].as_str().unwrap_or_default());
            d = d
                .child(
                    control(
                        "own-preview",
                        "eye",
                        self.tr(if self.screens.preview {
                            "Hide preview"
                        } else {
                            "Preview your screen"
                        }),
                        false,
                    )
                    .when(self.screens.preview, |d| d.bg(rgb(0x385262)))
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.screens.preview = !v.screens.preview;
                        if v.screens.preview {
                            if let Some(r) = v
                                .rooms
                                .iter()
                                .find(|r| r.channel == v.rt.call.channel)
                                .cloned()
                            {
                                v.enter_voice(&r, w, cx);
                            }
                            v.rt.focus = v.snapshot.me.id.clone()
                        }
                        v.screen_sync(w, cx);
                        cx.notify()
                    })),
                )
                .child(
                    control(
                        "pointer-enable",
                        "mouse-pointer-2",
                        self.tr(if enabled {
                            "Disable viewer pointers"
                        } else {
                            "Allow viewer pointers"
                        }),
                        false,
                    )
                    .when(enabled, |d| d.bg(rgb(0x385262)))
                    .on_click(cx.listener(move |v, _, _, _| {
                        if let Some(s) = &v.rt.sending {
                            v.rpc(
                                "share:pointer-policy",
                                "share:pointer-policy",
                                json!({"leaseId":s.lease["id"],"enabled":!enabled}),
                            )
                        }
                    })),
                )
                .when(
                    state.options.selection.audio_scope != AudioScope::None,
                    |d| {
                        d.child(
                            control(
                                "end-sound",
                                "volume-x",
                                self.tr("Stop sharing sound"),
                                false,
                            )
                            .on_click(
                                cx.listener(|v, _, _, _| v.action(Action::Share(Share::StopSound))),
                            ),
                        )
                    },
                )
                .child(
                    control("stop-share", "monitor-stop", self.tr("Stop sharing"), true).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.assist_end_host();
                            v.screens.busy = true;
                            v.action(Action::Share(Share::Stop));
                            cx.notify()
                        }),
                    ),
                );
        } else {
            if self.screens.busy {
                d = d.child(
                    control("cancel-share", "x", self.tr("Cancel share"), true)
                        .on_click(cx.listener(|v, _, _, _| v.action(Action::Share(Share::Stop)))),
                )
            }
        }
        d
    }
    fn apply_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.windows_session_blocked() {
            self.close_picker(w, cx);
            cx.notify();
            return;
        }
        let cap = self.bandwidth_cap();
        let Some(p) = &mut self.screens.pick else {
            return;
        };
        let Some(source) = p.chosen.clone() else {
            p.error = "Choose a window or screen to share.".into();
            cx.notify();
            return;
        };
        let selection = Selection {
            source,
            audio_scope: p.sound,
        };
        if let Err(e) = selection.validate() {
            p.error = e.to_string();
            cx.notify();
            return;
        }
        let settings = p.quality;
        let bitrate = p.bandwidth.min(cap);
        let options = broadcast::Options {
            selection,
            quality: settings,
            still: p.still,
            bitrate,
        };
        self.assist_end_host();
        let running = self.rt.sending.as_ref();
        if running.is_some_and(|s| s.options.still && !options.still) {
            self.action(Action::Share(Share::Still(false)))
        }
        if running.is_none() {
            self.screens.bandwidth = Some(bitrate);
        }
        self.screens.hide_still = !options.still;
        self.screens.quality = Some(settings);
        self.action(Action::Share(if running.is_some() {
            Share::Change(options)
        } else {
            Share::Start(options)
        }));
        self.close_picker(w, cx);
        self.save_local(cx);
        self.screens.busy = true;
        self.error.clear();
        cx.notify();
    }
    pub fn picker_open(&self) -> bool {
        self.screens.pick.is_some()
    }
    pub fn picker(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.screens.pick.as_ref().unwrap();
        let running = self.rt.sending.is_some();
        let short = self.viewport.height < px(580.);
        let mut tabs = div().flex().items_center().gap_2();
        for (i, (kind, title)) in [(Kind::Window, "Applications"), (Kind::Screen, "Screens")]
            .into_iter()
            .enumerate()
        {
            tabs = tabs.child(chip(("kind", i), self.tr(title), p.tab == kind).on_click(
                cx.listener(move |v, _, w, cx| {
                    if let Some(p) = &mut v.screens.pick
                        && p.tab != kind
                    {
                        p.tab = kind;
                        p.chosen = None;
                        p.page = 0;
                        if kind == Kind::Window {
                            p.sound = p.window_sound;
                        } else {
                            p.window_sound = p.sound;
                            if p.sound == AudioScope::Application {
                                p.sound = AudioScope::None;
                            }
                        }
                        p.reset(cx, w);
                        cx.notify()
                    }
                }),
            ));
        }
        let pages = self
            .screens
            .pick
            .as_ref()
            .map(|p| {
                p.items
                    .iter()
                    .filter(|s| s.kind == p.tab)
                    .count()
                    .div_ceil(capture::preview::MAX_SOURCES)
            })
            .unwrap_or(0);
        tabs = tabs.child(div().flex_1()).child(
            control(
                "refresh-sources",
                "refresh-cw",
                self.tr("Refresh sources"),
                false,
            )
            .on_click(cx.listener(|v, _, w, cx| {
                if let Some(p) = &mut v.screens.pick {
                    p.items = capture::sources::enumerate();
                    #[cfg(feature = "loopback-test")]
                    {
                        p.items = Self::test_sources(std::mem::take(&mut p.items));
                    }
                    p.page = 0;
                    p.chosen = None;
                    p.reset(cx, w);
                    cx.notify()
                }
            })),
        );
        if pages > 1 {
            for forward in [false, true] {
                if forward {
                    tabs = tabs.child(label(format!("{} / {}", p.page + 1, pages)))
                }
                tabs = tabs.child(
                    control(
                        if forward {
                            "next-source"
                        } else {
                            "prev-source"
                        },
                        if forward {
                            "chevron-right"
                        } else {
                            "chevron-left"
                        },
                        self.tr(if forward {
                            "Next page"
                        } else {
                            "Previous page"
                        }),
                        false,
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if let Some(p) = &mut v.screens.pick {
                            p.page = (p.page + if forward { 1 } else { pages - 1 }) % pages;
                            p.reset(cx, w);
                            cx.notify()
                        }
                    })),
                );
            }
        }
        let mut grid = div().flex().flex_col().flex_none().gap_2();
        let page = p.page_items();
        if page.is_empty() {
            grid = grid.child(muted(self.tr(
                "No capture sources here. Open an application and refresh, or choose Screens.",
            )))
        }
        let columns = page.len().clamp(2, 3);
        for chunk in page.chunks(columns) {
            let mut row = div().flex().gap_2();
            for item in chunk {
                let source = (*item).clone();
                let selected = p.chosen.as_ref().is_some_and(|c| c.id == source.id);
                let mut preview = div()
                    .flex()
                    .justify_center()
                    .items_center()
                    .rounded_md()
                    .h(px(if columns == 2 {
                        128.
                    } else if short && p.advanced {
                        44.
                    } else if short {
                        64.
                    } else {
                        90.
                    }))
                    .overflow_hidden()
                    .bg(rgb(0x101115));
                if let Some(image) = p.images.get(&source.id) {
                    preview = preview.child(
                        img(image.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    )
                } else {
                    preview = preview
                        .child(icon(
                            if source.kind == Kind::Screen {
                                "monitor"
                            } else {
                                "app-window"
                            },
                            22.,
                            0x888ea1,
                        ))
                        .when(source.minimized, |d| d.child(label(self.tr(" Minimized"))))
                }
                let title = source.name.clone();
                row = row.child(
                    div()
                        .id(SharedString::from(source.id.clone()))
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .rounded_lg()
                        .p_1()
                        .border_1()
                        .cursor_pointer()
                        .bg(rgb(if selected { 0x2d3357 } else { 0x22242d }))
                        .border_color(rgb(if selected { 0x99a3ff } else { 0x30333e }))
                        .hover(|d| d.border_color(rgb(0x9ca5fc)))
                        .child(preview)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_1()
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .text_size(px(12.))
                                        .truncate()
                                        .child(title.clone()),
                                )
                                .when(selected, |d| d.child(icon("check", 15., 0xaeb8ff))),
                        )
                        .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(p) = &mut v.screens.pick {
                                p.chosen = Some(source.clone());
                                p.error.clear();
                                cx.notify()
                            }
                        })),
                );
            }
            for _ in chunk.len()..columns {
                row = row.child(div().flex_1())
            }
            grid = grid.child(row);
        }
        let mut quality = div()
            .flex()
            .items_center()
            .gap_2()
            .child(label(self.tr("Video")).w(px(76.)).flex_none());
        for (i, (h, r)) in [
            (480, 15),
            (480, 30),
            (720, 15),
            (720, 30),
            (1080, 15),
            (1080, 30),
        ]
        .into_iter()
        .enumerate()
        {
            let q = Settings::quality(h, r);
            let available = self.bounded_quality(q) == q;
            let unavailable_tip = self.tr("30 fps is unavailable on this sharing slot.");
            quality = quality.child(
                chip(("quality", i), format!("{h}p · {r}"), p.quality == q)
                    .px_1()
                    .justify_center()
                    .flex()
                    .flex_1()
                    .when(!available, |d| {
                        d.opacity(0.4)
                            .cursor_default()
                            .tooltip(move |w, cx| Tooltip::new(unavailable_tip).build(w, cx))
                    })
                    .when(available, |d| {
                        d.on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(p) = &mut v.screens.pick {
                                p.quality = q;
                                cx.notify()
                            }
                        }))
                    }),
            )
        }
        let mut sound = div()
            .flex()
            .gap_2()
            .items_center()
            .child(label(self.tr("Sound")).w(px(76.)).flex_none());
        let mode = self
            .rt
            .sending
            .as_ref()
            .map(|s| s.options.selection.audio_scope);
        for (i, (k, title)) in [
            (AudioScope::None, "No sound"),
            (AudioScope::Application, "Application"),
            (AudioScope::System, "System audio"),
        ]
        .into_iter()
        .enumerate()
        {
            let supported = k == AudioScope::None
                || mode.is_none_or(|m| m == k)
                    && (k != AudioScope::Application
                        || p.tab == Kind::Window && capture::app_sound_available());
            let unavailable_tip = self.tr(if running {
                "Restart sharing to change sound mode"
            } else {
                "Select a window on Windows 11"
            });
            sound = sound.child(
                chip(("sound", i), self.tr(title), k == p.sound)
                    .px_1()
                    .flex_1()
                    .when(!supported, |d| {
                        d.opacity(0.4)
                            .cursor_default()
                            .tooltip(move |w, cx| Tooltip::new(unavailable_tip).build(w, cx))
                    })
                    .when(supported, |d| {
                        d.on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(p) = &mut v.screens.pick {
                                p.sound = k;
                                cx.notify()
                            }
                        }))
                    }),
            )
        }
        let rate = self
            .rt
            .sending
            .as_ref()
            .and_then(|s| s.lease["maxBitrate"].as_u64())
            .unwrap_or(self.bandwidth_cap())
            .min(p.bandwidth);
        let preview_tip = self.tr("Blurred preview for this voice room");
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .pt_2()
            .border_t_1()
            .border_color(rgb(0x343744))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(p.chosen.as_ref().map(|s| s.name.clone()).unwrap_or_else(
                                || self.tr("Choose a window or screen to share.").into(),
                            )),
                    )
                    .child(label(format!(
                        "{}p · {} fps · {} kbps",
                        p.quality.height,
                        p.quality.fps,
                        rate / 1000
                    ))),
            )
            .child(
                div()
                    .id("share-still")
                    .cursor_pointer()
                    .flex()
                    .gap_2()
                    .items_center()
                    .flex_none()
                    .child(icon(
                        if p.still { "square-check" } else { "square" },
                        16.,
                        0xa3adff,
                    ))
                    .child(
                        label(self.tr("Blurred preview"))
                            .text_size(px(12.))
                            .text_color(rgb(0xc3c8d8)),
                    )
                    .tooltip(move |w, cx| Tooltip::new(preview_tip).build(w, cx))
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(p) = &mut v.screens.pick {
                            p.still = !p.still;
                            cx.notify()
                        }
                    })),
            )
            .child(
                button(
                    "apply-share",
                    self.tr(if running { "Apply changes" } else { "Go live" }),
                    true,
                )
                .flex_none()
                .when(p.chosen.is_none(), |d| d.opacity(0.5).cursor_default())
                .when(p.chosen.is_some(), |d| {
                    d.on_click(cx.listener(|v, _, w, cx| v.apply_picker(w, cx)))
                }),
            );
        let title = self.tr(if running {
            "Change your screen"
        } else {
            "Share your screen"
        });
        let content = div()
            .id("share-content")
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .overflow_y_scroll()
            .child(grid)
            .when(!running, |d| d.child(self.share_presets(p, cx)))
            .when(running || p.advanced, |d| {
                d.child(quality.flex_none())
                    .child(self.share_bandwidth(p, cx))
            })
            .when(
                !running && p.advanced && self.bandwidth_cap() < 1_500_000,
                |d| {
                    d.child(muted(
                        self.tr("Server limit for video and shared sound: {rate} kbps")
                            .replace("{rate}", &(self.bandwidth_cap() / 1000).to_string()),
                    ))
                },
            )
            .child(sound.flex_none());
        let body = div()
            .id("source-panel")
            .rounded_xl()
            .p_4()
            .when(short, |d| d.p_2())
            .flex()
            .flex_col()
            .gap_2()
            .w(px(694.))
            .max_w_full()
            .max_h_full()
            .overflow_hidden()
            .bg(rgb(0x191b22))
            .text_color(rgb(0xf1f2fa))
            .border_1()
            .border_color(rgb(0x373a47))
            .shadow_xl()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon("monitor-up",19.,0x98a4ff))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(19.))
                            .flex_1()
                            .child(title),
                    )
                    .child(
                        control("close-picker","x",self.tr("Cancel"),false)
                            .on_click(cx.listener(|v,_,w,cx| {
                                v.close_picker(w,cx);
                                cx.notify()
                            })),
                    ),
            )
            .child(tabs.flex_none())
            .child(content)
            .when(p.sound == AudioScope::System, |d| {
                let warning = if capture::app_sound_available() {
                    "Everyone watching will hear other apps, including notifications."
                } else {
                    "All device output will be shared, including Dorham. Use headphones to prevent echo."
                };
                d.child(label(self.tr(warning)).text_color(rgb(0xffc073)))
            })
            .when(!p.error.is_empty(), |d| {
                d.child(muted(self.tr_diagnostic(&p.error)).text_color(rgb(0xff9999)))
            })
            .child(footer);
        div()
            .id("share-dialog")
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x07080dc9))
            .p_4()
            .when(short, |d| d.p_2())
            .flex()
            .justify_center()
            .items_center()
            .child(body)
    }

    pub fn stream_tile(
        &self,
        user: &User,
        share: &Value,
        compact: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = user.id.clone();
        let lease = share["id"].as_str().unwrap_or_default();
        let own = self.snapshot.me.id == id;
        let surface = self.screens.surface.get(&id);
        let audience = self.screens.viewers[lease]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut names = vec![];
        for (person, _) in self.voice_members(&self.rt.call.room) {
            if audience.iter().any(|key| key == &person.id) {
                names.push(person.display_name)
            }
        }
        let count = audience.len();
        let who = if count == 0 {
            self.tr("No viewers yet").to_owned()
        } else {
            names.join(", ")
        };
        let badge = div()
            .absolute()
            .top_2()
            .left_2()
            .flex()
            .gap_1()
            .items_center()
            .child(
                label(self.tr("LIVE"))
                    .text_color(rgb(0xffffff))
                    .text_size(px(10.))
                    .px_2()
                    .py_1()
                    .rounded_full()
                    .bg(rgb(0xc32e3f)),
            )
            .when(count > 0, |d| {
                d.child(
                    div()
                        .id("audience")
                        .flex()
                        .gap_1()
                        .items_center()
                        .text_size(px(11.))
                        .px_2()
                        .py_1()
                        .rounded_full()
                        .bg(rgba(0x0d0e16ce))
                        .child(icon("eye", 12., 0xf1f1fc))
                        .child(count.to_string())
                        .tooltip(move |w, cx| Tooltip::new(who.clone()).build(w, cx)),
                )
            });
        let bg = if id.encode_utf16().map(|b| b as u32).sum::<u32>() % 2 == 0 {
            0x265554
        } else {
            0x4c427d
        };
        let mut tile = div()
            .id(SharedString::from(format!("stream-{id}")))
            .group("stream")
            .on_mouse_down(MouseButton::Right, Self::member_listener(user.clone(), cx))
            .relative()
            .text_color(rgb(0xf1f2fa))
            .min_w_0()
            .min_h_0()
            .flex_1()
            .h_full()
            .rounded_lg()
            .overflow_hidden()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgb(bg))
            .cursor_pointer();
        if let Some(view) = surface {
            tile = tile.child(view.clone());
        } else {
            if let Some(thumb) = self.screens.thumbs.get(lease) {
                tile = tile
                    .child(
                        img(thumb.clone())
                            .absolute()
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                    .child(div().absolute().inset_0().bg(rgba(0x06081260)));
            }
            tile = tile.child(
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .px_3()
                    .py_2()
                    .bg(rgba(0x151625c8))
                    .rounded_full()
                    .child(icon("play", 14., 0xffffff))
                    .when(!compact, |d| {
                        d.child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(13.))
                                .child(self.tr(if own { "Preview" } else { "Watch stream" })),
                        )
                    }),
            );
        }
        if !own && !compact && surface.is_some() {
            tile = tile.child(self.assist_viewer_button(lease, cx));
        }
        let cinema = self.screens.cinema.as_ref() == Some(&id);
        let clean = cinema && self.screens.controls_since.is_none() && self.screens.menu.is_none();
        if cinema {
            tile = tile.rounded_none().bg(rgb(0x000000));
        }
        tile = tile.when(!cinema, |tile| {
            tile.child(badge.when(surface.is_some() && !compact, |d| {
                d.invisible().group_hover("stream", |d| d.visible())
            }))
        });
        if !compact && !cinema {
            tile = tile.child(
                div()
                    .absolute()
                    .bottom_2()
                    .left_2()
                    .max_w_full()
                    .when(surface.is_some(), |d| {
                        d.invisible().group_hover("stream", |d| d.visible())
                    })
                    .flex()
                    .gap_1()
                    .items_center()
                    .rounded_md()
                    .py_1()
                    .px_2()
                    .bg(rgba(0x0e101acc))
                    .child(self.portrait(user, 19., false))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(user.display_name.clone()),
                    ),
            );
        }
        let focus = id.clone();
        let watching = surface.is_some();
        tile = tile.on_click(cx.listener(move |v, e: &ClickEvent, w, cx| {
            if v.screens.menu.take().is_some() {
                cx.notify();
                return;
            }
            if !watching {
                if own {
                    v.screens.preview = true;
                    v.screen_sync(w, cx)
                } else {
                    v.action(Action::Watch(focus.clone(), true));
                }
                v.rt.focus = focus.clone();
            } else if e.click_count() == 2 {
                if !v.screens.full {
                    v.screens.cinema = Some(focus.clone());
                }
                v.expand_screen(w, true);
            } else if !v.screens.full {
                v.rt.focus = focus.clone();
            }
            cx.notify()
        }));
        if let Some(surface) = surface
            && !clean
            && !compact
        {
            let target = surface.clone();
            let who = id.clone();
            let opt = id.clone();
            let off = id.clone();
            let allowed =
                self.screens.enabled.contains(lease) && !self.screens.assist.controlling(lease);
            let point = surface.read(cx).point;
            let volume_open = self.screens.menu.as_ref() == Some(&id);
            let muted = self.rt.settings.levels.get(&format!("stream:{id}")) == Some(&0);
            let controls = div()
                .absolute()
                .top_2()
                .right_2()
                .flex()
                .rounded_md()
                .gap_1()
                .items_center()
                .bg(rgba(0x0e101acf))
                .when(!volume_open, |d| {
                    d.invisible().group_hover("stream", |d| d.visible())
                })
                .when(allowed, |d| {
                    let view = surface.clone();
                    d.child(
                        control(
                            "point",
                            "mouse-pointer-2",
                            self.tr("Point on the stream"),
                            false,
                        )
                        .when(point, |d| d.bg(rgb(0x4955bd)))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            view.update(cx, |v, cx| {
                                v.point = !v.point;
                                cx.notify()
                            });
                            cx.notify()
                        })),
                    )
                })
                .child(
                    control(
                        "stream-fit",
                        if surface.read(cx).fill {
                            "shrink"
                        } else {
                            "expand"
                        },
                        self.tr(if surface.read(cx).fill {
                            "Fit entire screen"
                        } else {
                            "Fill and crop"
                        }),
                        false,
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        target.update(cx, |v, cx| {
                            v.fill = !v.fill;
                            cx.notify()
                        });
                        cx.notify()
                    })),
                )
                .child(
                    control(
                        "stream-mini",
                        "picture-in-picture-2",
                        self.tr("Mini Player"),
                        false,
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        cx.stop_propagation();
                        v.toggle_mini(who.clone(), w, cx);
                        cx.notify()
                    })),
                )
                .when(!own && share["includeAudio"] == true, |d| {
                    d.child(
                        control(
                            "stream-volume",
                            if muted { "volume-x" } else { "volume-2" },
                            self.tr("Stream volume"),
                            muted,
                        )
                        .when(volume_open, |d| d.bg(rgb(0x385262)))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            cx.stop_propagation();
                            v.screens.menu = if v.screens.menu.as_ref() == Some(&opt) {
                                None
                            } else {
                                Some(opt.clone())
                            };
                            cx.notify()
                        })),
                    )
                })
                .child(
                    control(
                        "stop-watching",
                        "x",
                        self.tr(if own { "Hide preview" } else { "Stop watching" }),
                        false,
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        cx.stop_propagation();
                        v.screens.menu = None;
                        if own {
                            v.screens.preview = false;
                            v.screen_sync(w, cx)
                        } else {
                            v.action(Action::Watch(off.clone(), false))
                        }
                        if v.rt.focus == off {
                            v.rt.focus.clear()
                        }
                        cx.notify()
                    })),
                );
            tile = tile.child(controls);
            if self.screens.menu.as_ref() == Some(&id) {
                let key = format!("stream:{id}");
                tile = tile.child(
                    self.level_controls(key, cx)
                        .absolute()
                        .w(px(238.))
                        .max_w_full()
                        .top(px(43.))
                        .right_2(),
                );
            }
        }
        tile
    }
    pub fn clamp_remembered_levels(&mut self) {
        for (key, value) in &mut self.screens.unmuted_levels {
            *value = (*value).min(level_limit(&self.rt.settings, key));
        }
    }
    fn adjust_level(&mut self, key: &str, level: u16, cx: &mut Context<Self>) {
        let old = read_level(&self.rt.settings, key);
        if old != level {
            if level == 0 {
                self.screens.unmuted_levels.insert(key.to_owned(), old);
            }
            write_level(&mut self.rt.settings, key, level);
            self.configure_audio();
            cx.notify();
        }
    }

    fn finish_level(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.screens.level_drag.as_deref() == Some(key) {
            self.screens.level_drag = None;
            self.save_local(cx);
        }
    }

    pub fn level_controls(&self, key: String, cx: &Context<Self>) -> Div {
        let level = read_level(&self.rt.settings, &key);
        let limit = level_limit(&self.rt.settings, &key);
        let fraction = slider_fraction(level, limit);
        let normal = slider_fraction(100, limit);
        let boosted = level > if key == GAIN { 250 } else { 200 };
        let readout = if boosted && key == GAIN {
            format!("+{:.1} dB", 20. * (level as f32 / 100.).log10())
        } else {
            format!("{level}%")
        };
        let area = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let measure = area.clone();
        let press = area.clone();
        let down = key.clone();
        let drag = key.clone();
        let up = key.clone();
        let out = key.clone();
        let mute = key.clone();
        let mute_tip = self.tr(if level == 0 {
            "Unmute for me"
        } else {
            "Mute for me"
        });
        let reset_tip = self.tr(if key == GAIN {
            "Reset input gain to 100%"
        } else {
            "Reset volume to 100%"
        });
        let meter = div()
            .id(SharedString::from(format!("level-meter-{key}")))
            .relative()
            .h(px(28.))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                canvas(move |bounds, _, _| measure.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .inset_0()
                    .size_full(),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(5.))
                    .rounded_full()
                    .bg(rgb(0x484c5a))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(rgb(if boosted { 0xf3b263 } else { 0x878cff }))
                            .w(relative(fraction)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(relative(normal))
                            .top(px(-2.))
                            .w(px(1.))
                            .h(px(9.))
                            .bg(rgb(0xb9bdd1)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(relative(fraction))
                            .top(px(-4.))
                            .child(
                                div()
                                    .absolute()
                                    .left(px(-6.))
                                    .size(px(13.))
                                    .rounded_full()
                                    .bg(rgb(0xf1f2fa)),
                            ),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    v.screens.level_drag = Some(down.clone());
                    v.adjust_level(&down, volume_from_x(press.get(), e.position.x, limit), cx);
                }),
            )
            .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    if v.screens.level_drag.as_ref() == Some(&drag) {
                        v.adjust_level(&drag, volume_from_x(area.get(), e.position.x, limit), cx);
                        cx.stop_propagation();
                    }
                } else {
                    v.finish_level(&drag, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |v, _, _, cx| v.finish_level(&up, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |v, _, _, cx| v.finish_level(&out, cx)),
            )
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()));
        let step = |increase: bool| {
            let key = key.clone();
            let next = level_step(&key, level, limit, increase);
            div()
                .id(SharedString::from(format!("level-step-{key}-{increase}")))
                .size(px(23.))
                .flex_none()
                .rounded_md()
                .flex()
                .items_center()
                .justify_center()
                .when(next == level, |d| d.opacity(0.35))
                .when(next != level, |d| {
                    d.cursor_pointer().hover(|d| d.bg(rgb(0x393e4f)))
                })
                .child(icon(if increase { "plus" } else { "minus" }, 14., 0xe9ebfc))
                .on_click(cx.listener(move |v, _, _, cx| {
                    cx.stop_propagation();
                    if next != level {
                        v.adjust_level(&key, next, cx);
                        v.save_local(cx);
                    }
                }))
        };
        div()
            .rounded_md()
            .p_1()
            .gap_1()
            .flex()
            .items_center()
            .bg(rgb(0x1b1d24))
            .when(key == GAIN, |d| {
                d.child(
                    div()
                        .size(px(26.))
                        .flex_none()
                        .flex()
                        .justify_center()
                        .items_center()
                        .child(icon("mic", 16., 0xe9ebfc)),
                )
            })
            .when(key != GAIN, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("level-toggle-{key}")))
                        .size(px(26.))
                        .rounded_md()
                        .flex_none()
                        .cursor_pointer()
                        .flex()
                        .justify_center()
                        .items_center()
                        .hover(|d| d.bg(rgb(0x393e4f)))
                        .child(if level == 0 {
                            icon("volume-x", 16., 0xff8383)
                        } else {
                            icon("volume-2", 16., 0xe9ebfc)
                        })
                        .tooltip(move |w, cx| Tooltip::new(mute_tip).build(w, cx))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            cx.stop_propagation();
                            let next = if level > 0 {
                                0
                            } else {
                                v.screens
                                    .unmuted_levels
                                    .get(&mute)
                                    .copied()
                                    .unwrap_or(100)
                                    .clamp(1, limit)
                            };
                            v.adjust_level(&mute, next, cx);
                            v.save_local(cx);
                        })),
                )
            })
            .child(step(false))
            .child(meter.mx_1())
            .child(step(true))
            .child(
                div()
                    .id(SharedString::from(format!("level-reset-{key}")))
                    .w(px(if limit == sound::Settings::MAX_GAIN {
                        62.
                    } else {
                        43.
                    }))
                    .h(px(26.))
                    .rounded_md()
                    .flex_none()
                    .cursor_pointer()
                    .flex()
                    .justify_center()
                    .items_center()
                    .hover(|d| d.bg(rgb(0x393e4f)))
                    .child(label(readout).text_color(rgb(if boosted {
                        0xffc583
                    } else {
                        0xf1f2fa
                    })))
                    .tooltip(move |w, cx| Tooltip::new(reset_tip).build(w, cx))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        cx.stop_propagation();
                        v.adjust_level(&key, 100, cx);
                        v.save_local(cx);
                    })),
            )
    }
    pub fn expand_screen(&mut self, w: &mut Window, fullscreen: bool) {
        if fullscreen && !self.screens.full {
            self.screens.restore_expanded = self.screens.expanded;
            if self.screens.cinema.is_none() {
                self.screens.cinema =
                    choose_stream(&self.screens.surface, &self.rt.focus, &self.snapshot.me.id);
            }
            self.screens.last_pointer = Some(w.mouse_position());
            self.screens.controls_since = None;
            self.screens.menu = None;
        } else {
            self.screens.cinema = None;
            self.screens.controls_since = None;
            self.screens.last_pointer = None;
        }
        if fullscreen {
            if self.screens.full || !w.is_fullscreen() {
                w.toggle_fullscreen()
            }
            self.screens.full = !self.screens.full;
            self.screens.expanded = self.screens.full || self.screens.restore_expanded;
        } else {
            if self.screens.full && w.is_fullscreen() {
                w.toggle_fullscreen()
            }
            self.screens.full = false;
            self.screens.expanded = !self.screens.expanded;
        }
    }
    pub fn stream_status(&self, cx: &Context<Self>) -> Div {
        let Some(s) = &self.rt.sending else {
            return div();
        };
        let lease = s.lease["id"].as_str().unwrap_or_default();
        let people = self.screens.viewers[lease].as_array().map_or(0, Vec::len);
        let what = self.tr(if s.options.selection.audio_scope == AudioScope::None {
            "Video"
        } else if s.options.selection.audio_scope == AudioScope::Application {
            "Application sound"
        } else {
            "System sound"
        });
        let title = format!(
            "{} · {}p · {} {} · {} kbps · {what}",
            s.options.selection.source.name,
            s.options.quality.height,
            s.options.quality.fps,
            self.tr("fps"),
            s.options
                .bitrate
                .min(s.lease["maxBitrate"].as_u64().unwrap_or(u64::MAX))
                / 1000
        );
        div()
            .flex()
            .gap_2()
            .items_center()
            .px_2()
            .pb_1()
            .child(
                label(self.tr("LIVE"))
                    .bg(rgb(0xc32e3f))
                    .text_color(rgb(0xffffff))
                    .text_size(px(9.))
                    .rounded_sm()
                    .px_1(),
            )
            .child(
                div()
                    .id("share-details")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .cursor_pointer()
                    .text_size(px(11.))
                    .child(title.clone())
                    .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                    .on_click(cx.listener(|v, _, w, cx| v.open_picker(w, cx))),
            )
            .child(icon("eye", 13., 0xa7e3da))
            .child(label(people.to_string()))
    }
}
#[cfg(test)]
mod tests {
    use super::{Bounds, fitted, normalized, point, px, size};
    #[test]
    fn fullscreen_selects_one_watched_stream_before_self_preview() {
        let mut streams = super::HashMap::new();
        assert_eq!(super::choose_stream(&streams, "", "me"), None);
        streams.insert(String::from("me"), ());
        assert_eq!(
            super::choose_stream(&streams, "", "me").as_deref(),
            Some("me")
        );
        streams.insert(String::from("peer"), ());
        assert_eq!(
            super::choose_stream(&streams, "listener", "me").as_deref(),
            Some("peer")
        );
        assert_eq!(
            super::choose_stream(&streams, "me", "me").as_deref(),
            Some("me")
        );
        streams.insert(String::from("another"), ());
        assert_eq!(
            super::choose_stream(&streams, "peer", "me").as_deref(),
            Some("peer")
        );
    }

    #[test]
    fn fullscreen_controls_wake_only_on_motion_and_hide_after_idle() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let mut s = super::Screens {
            cinema: Some("peer".into()),
            ..Default::default()
        };
        let pos = point(px(100.), px(10.));
        assert!(s.controls_since.is_none());
        assert!(s.pointer_moved(pos, now));
        assert!(!s.hide_idle_controls(now + Duration::from_millis(2399)));
        assert!(!s.pointer_moved(pos, now + Duration::from_secs(2)));
        assert!(s.hide_idle_controls(now + Duration::from_millis(2400)));
        assert!(!s.pointer_moved(pos, now + Duration::from_secs(4)));
        assert!(s.pointer_moved(point(px(110.), px(10.)), now + Duration::from_secs(5)));
        s.menu = Some("peer".into());
        assert!(!s.hide_idle_controls(now + Duration::from_secs(10)));
        s.menu = None;
        assert!(s.hide_idle_controls(now + Duration::from_secs(11)));
    }

    #[test]
    fn local_volume_sliders_keep_peer_and_stream_levels_independent() {
        let mut settings = crate::sound::Settings::default();
        for (key, value) in [
            (super::GAIN, 0),
            (super::OUTPUT, 175),
            ("guest", 45),
            ("stream:guest", 250),
        ] {
            super::write_level(&mut settings, key, value);
        }
        assert_eq!(settings.gain, 0);
        assert_eq!(settings.volume, 175);
        assert_eq!(settings.levels.len(), 2);
        assert_eq!(super::read_level(&settings, "guest"), 45);
        assert_eq!(super::read_level(&settings, "stream:guest"), 200);
        assert_eq!(super::read_level(&settings, "other"), 100);
    }
    #[test]
    fn levels_follow_track_position_and_clamp_at_both_ends() {
        let area = Bounds::new(point(px(30.), px(45.)), size(px(120.), px(28.)));
        for (x, level) in [
            (0., 0),
            (30., 0),
            (60., 50),
            (90., 100),
            (150., 200),
            (325., 200),
        ] {
            assert_eq!(super::volume_from_x(area, px(x), 200), level);
        }
    }
    #[test]
    fn boosted_sliders_have_reachable_resets_and_fine_adjustment() {
        use super::{GAIN, level_step, slider_fraction, volume_from_x};
        let area = Bounds::new(point(px(0.), px(10.)), size(px(200.), px(14.)));
        for max in [200, 250, 400, 17783] {
            for value in [0, 5, 50, 100, 200, 250, 400, 500, 700, 4000, 17783]
                .into_iter()
                .filter(|v| *v <= max)
            {
                let f = slider_fraction(value, max);
                assert_eq!(volume_from_x(area, px(f * 200.), max), value);
            }
        }
        assert_eq!(level_step(GAIN, 250, 250, true), 250);
        assert!(level_step(GAIN, 250, 17783, true) > 250);
        assert_eq!(level_step(GAIN, 251, 17783, false), 250);
        assert_eq!(level_step(GAIN, 250, 17783, false), 245);
        assert_eq!(level_step(GAIN, 17783, 17783, true), 17783);
    }
    #[test]
    fn default_sound_is_scoped_to_a_supported_application() {
        use super::{AudioScope, Kind, initial_sound};
        assert_eq!(initial_sound(Kind::Window, true), AudioScope::Application);
        assert_eq!(initial_sound(Kind::Window, false), AudioScope::None);
        assert_eq!(initial_sound(Kind::Screen, true), AudioScope::None);
    }
    #[test]
    fn pointer_ignores_bars_and_preserves_crop() {
        let bounds = Bounds::new(point(px(10.), px(10.)), size(px(400.), px(400.)));
        let fit = fitted(bounds, 1920, 1080, false);
        assert!(normalized(fit, point(px(100.), px(25.))).is_none());
        assert_eq!(
            normalized(fit, point(px(210.), px(210.))),
            Some((5000, 5000))
        );
        let fill = fitted(bounds, 1920, 1080, true);
        assert_eq!(
            normalized(fill, point(px(210.), px(210.))),
            Some((5000, 5000))
        );
        // The mathematical result is 2187.5. Either nearest integer is valid after f32 layout rounding.
        let left = normalized(fill, point(px(10.), px(210.))).unwrap().0;
        assert!((2187..=2188).contains(&left));
        assert_eq!(
            left + normalized(fill, point(px(410.), px(210.))).unwrap().0,
            10000
        );
    }
}

#[cfg(feature = "loopback-test")]
impl Desktop {
    pub(crate) fn fixture_picker(&mut self, advanced: bool) {
        let items: Vec<_> = [
            "Notes",
            "Browser",
            "Calendar",
            "A long project title for checking truncation in the picker",
            "Documents",
            "Music",
            "Photos",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, name)| Source {
            id: format!("fixture-{i}"),
            name: name.into(),
            kind: Kind::Window,
            minimized: i == 0,
            handle: 0,
            pid: 0,
        })
        .collect();
        self.screens.pick = Some(Picker {
            advanced,
            chosen: advanced.then(|| items[3].clone()),
            items,
            tab: Kind::Window,
            page: 0,
            quality: Settings::quality(720, 15),
            bandwidth: 750_000,
            sound: AudioScope::Application,
            window_sound: AudioScope::Application,
            batch: None,
            images: Default::default(),
            error: String::new(),
            still: true,
        });
    }

    fn test_sources(mut items: Vec<Source>) -> Vec<Source> {
        let Ok(pid) = std::env::var("DORHAM_CAPTURE_PID")
            .unwrap_or_default()
            .parse::<u32>()
        else {
            return vec![];
        };
        let Ok(key) = std::env::var("DORHAM_CAPTURE_NAME") else {
            return vec![];
        };
        items.retain(|s| {
            s.pid == pid
                && s.kind == Kind::Window
                && s.name.starts_with(&format!("Dorham QA {key} "))
        });
        items.sort_by_key(|s| s.name.clone());
        items
    }
    fn exercise_capture(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.route != "Local test" || self.screens.busy {
            return;
        }
        let image = self
            .screens
            .surface
            .get(&self.snapshot.me.id)
            .and_then(|v| v.read(cx).frame.as_ref());
        let color = image.and_then(|im| {
            let x = (im.w * 9 / 10) as usize;
            let y = (im.h * 3 / 4) as usize;
            let index = (y * im.w as usize + x) * 4;
            im.image
                .as_bytes(0)
                .map(|p| (p[index], p[index + 1], p[index + 2]))
        });
        match self.screens.fixture {
            0 => {
                self.open_picker(w, cx);
                self.screens.fixture = 1;
            }
            1 | 3 => {
                let Some(p) = &mut self.screens.pick else {
                    return;
                };
                if p.images.len() != 2 {
                    return;
                }
                let index = if self.screens.fixture == 1 { 0 } else { 1 };
                p.chosen = Some(p.items[index].clone());
                p.sound = AudioScope::None; // Fixtures must never capture desktop audio.
                p.quality = if index == 0 {
                    Settings::quality(720, 15)
                } else {
                    Settings::quality(1080, 30)
                };
                self.apply_picker(w, cx);
                self.screens.fixture += 1
            }
            2 => {
                if !self.screens.preview && self.rt.sending.is_some() {
                    self.screens.preview = true;
                    self.screen_sync(w, cx);
                }
                if color
                    .is_some_and(|(b, g, r)| b > g.saturating_add(35) && b > r.saturating_add(35))
                {
                    self.open_picker(w, cx);
                    self.screens.fixture = 3
                }
            }
            4 if color.is_some_and(|(b, g, r)| g > r.saturating_add(40) && g > b) => {
                let dir = std::env::var_os("DORHAM_FIXTURE_PROFILE").unwrap();
                std::fs::write(
                    std::path::PathBuf::from(dir).join("capture-ok"),
                    b"switched",
                )
                .unwrap();
                self.screens.fixture = 5
            }
            _ => {}
        }
    }
}
