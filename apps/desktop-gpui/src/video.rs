//! An attachment starts only on click. At most one in-memory player is kept,
//! scoped to the current chat. Superseded frames never queue on the UI thread.
mod decoder;
use super::*;
use anyhow::{Result, ensure};
use decoder::{Decoder, Packet};
use std::{
    borrow::Cow,
    cell::Cell,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use visual::label;
use widgets::{column, row};
const NONE: u64 = u64::MAX;

#[derive(Default)]
struct Display {
    image: Option<Arc<RenderImage>>,
    ready: bool,
    failed: bool,
    silent: bool,
}
struct Controls {
    pause: AtomicBool,
    mute: AtomicBool,
    stop: AtomicBool,
    end: AtomicBool,
    position: AtomicU64,
    duration: AtomicU64,
    seek: AtomicU64,
    display: Mutex<Display>,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            pause: false.into(),
            mute: false.into(),
            stop: false.into(),
            end: false.into(),
            position: 0.into(),
            duration: 0.into(),
            seek: NONE.into(),
            display: Default::default(),
        }
    }
}
impl Controls {
    fn failed(&self) {
        self.stop.store(true, Ordering::Release);
        if let Ok(mut d) = self.display.lock() {
            d.failed = true;
        }
    }
    fn jump(&self, ms: u64) {
        let t = ms.min(self.duration.load(Ordering::Acquire).saturating_sub(1));
        self.end.store(false, Ordering::Release);
        self.seek.store(t, Ordering::Release);
        self.pause.store(false, Ordering::Release);
    }
    fn toggle(&self) {
        if self.end.load(Ordering::Acquire) {
            self.jump(0);
        } else {
            self.pause.fetch_xor(true, Ordering::AcqRel);
        }
    }
}
fn play(bytes: Vec<u8>, webm: bool, ctl: &Controls, settings: sound::Settings) -> Result<()> {
    let mut decoder = Decoder::open(&bytes, webm)?;
    drop(bytes);
    ctl.duration.store(decoder.duration, Ordering::Release);
    let mix = sound::Mixer::new(settings.clone());
    let (fail, mut errors) = tokio::sync::mpsc::unbounded_channel();
    let mut output = if decoder.has_audio {
        sound::speaker(&settings, mix.clone(), fail).ok()
    } else {
        None
    };
    if let Ok(mut d) = ctl.display.lock() {
        d.ready = true;
        d.silent = output.is_none();
    }
    let mut base = Instant::now();
    let mut offset = 0;
    let mut next = decoder.next()?;
    ensure!(next.is_some());
    let mut paused = false;
    let mut muted = false;
    let mut seen = false;
    while !ctl.stop.load(Ordering::Acquire) {
        if errors.try_recv().is_ok() {
            output = None;
            if let Ok(mut d) = ctl.display.lock() {
                d.silent = true;
            }
        }
        let seek = ctl.seek.swap(NONE, Ordering::AcqRel);
        if seek != NONE {
            mix.deafen(true);
            decoder.seek(seek)?;
            next = decoder.next()?;
            // Source readers may land on the preceding keyframe.
            while next.as_ref().is_some_and(|(t, _)| t + 45 < seek) {
                if ctl.stop.load(Ordering::Acquire) || ctl.seek.load(Ordering::Acquire) != NONE {
                    break;
                }
                next = decoder.next()?;
            }
            base = Instant::now();
            offset = seek;
            ctl.position.store(seek, Ordering::Release);
            mix.deafen(muted);
        }
        if ctl.pause.load(Ordering::Acquire) {
            if !paused {
                paused = true;
                mix.deafen(true);
                // A window can lose focus before the very first frame arrives.
                // Show the still without playing audio or consuming the packet.
                if !seen
                    && let Some((_, Packet::Video(frame))) = &next
                    && let Ok(mut d) = ctl.display.lock()
                {
                    d.image = Some(frame.clone());
                }
            }
            thread::sleep(Duration::from_millis(25));
            continue;
        }
        let silent = ctl.mute.load(Ordering::Acquire);
        if paused || silent != muted {
            if paused {
                base = Instant::now();
                offset = ctl.position.load(Ordering::Acquire);
                paused = false;
            }
            muted = silent;
            mix.deafen(muted);
        }
        let Some((ms, packet)) = next.take() else {
            ensure!(seen, "No video frames");
            ctl.end.store(true, Ordering::Release);
            ctl.pause.store(true, Ordering::Release);
            continue;
        };
        let now = offset + base.elapsed().as_millis() as u64;
        ctl.position.store(now, Ordering::Release);
        let ahead = if matches!(packet, Packet::Audio(_)) {
            35
        } else {
            4
        };
        if ms > now + ahead {
            next = Some((ms, packet));
            thread::sleep(Duration::from_millis((ms - now - ahead).min(10)));
            continue;
        }
        match packet {
            Packet::Video(frame) => {
                seen = true;
                if let Ok(mut d) = ctl.display.lock() {
                    d.image = Some(frame);
                }
            }
            Packet::Audio(data) if output.is_some() && !muted && ms + 200 >= now => {
                mix.push(
                    "attachment",
                    "attachment",
                    &livekit::webrtc::audio_frame::AudioFrame {
                        sample_rate: 48000,
                        num_channels: 2,
                        samples_per_channel: (data.len() / 2) as u32,
                        data: Cow::Borrowed(&data),
                    },
                );
            }
            _ => {}
        }
        next = decoder.next()?;
    }
    Ok(())
}
pub struct Current {
    ctrl: Arc<Controls>,
    pub id: String,
    room: String,
    pub expanded: bool,
    pub view: Entity<Player>,
}
impl Current {
    pub fn is_playing(&self) -> bool {
        !self.ctrl.pause.load(Ordering::Acquire) && !self.ctrl.stop.load(Ordering::Acquire)
    }
}
pub struct Player {
    owner: WeakEntity<Desktop>,
    ctrl: Arc<Controls>,
    image: Option<Arc<RenderImage>>,
    caption: &'static str,
    error: &'static str,
    silent: &'static str,
    expanded: bool,
    failed: bool,
    no_sound: bool,
    ready: bool,
}
impl Drop for Player {
    fn drop(&mut self) {
        self.ctrl.stop.store(true, Ordering::Release);
    }
}
fn time(ms: u64) -> String {
    format!("{}:{:02}", ms / 60000, ms / 1000 % 60)
}
impl Player {
    fn controls(&self, cx: &Context<Self>) -> Div {
        let ctrl = &self.ctrl;
        let done = ctrl.end.load(Ordering::Acquire);
        let running = !done && !ctrl.pause.load(Ordering::Acquire);
        let silent = ctrl.mute.load(Ordering::Acquire);
        let duration = ctrl.duration.load(Ordering::Acquire);
        let pos = if done && duration != 0 {
            duration
        } else {
            ctrl.position.load(Ordering::Acquire)
        };
        let frac = (pos as f32 / duration.max(1) as f32).min(1.);
        let area = Rc::new(Cell::new(Bounds::default()));
        let measure = area.clone();
        let seek = div()
            .id("play-position")
            .flex_1()
            .min_w_0()
            .h(px(20.))
            .relative()
            .cursor_pointer()
            .flex()
            .items_center()
            .child(
                canvas(move |bounds, _, _| measure.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .inset_0()
                    .size_full(),
            )
            .child(
                div()
                    .rounded_full()
                    .bg(rgb(0x474a56))
                    .w_full()
                    .h(px(4.))
                    .child(
                        div()
                            .rounded_full()
                            .h_full()
                            .bg(rgb(0xa6a7ff))
                            .w(relative(frac)),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                    let b = area.get();
                    if duration > 0 {
                        let f =
                            f32::from(e.position.x - b.origin.x) / f32::from(b.size.width).max(1.);
                        v.ctrl.jump((f.clamp(0., 1.) * duration as f32) as u64);
                    }
                    cx.stop_propagation();
                    cx.notify()
                }),
            );
        let owner = self.owner.clone();
        let tr = |s| owner.upgrade().map(|o| o.read(cx).tr(s)).unwrap_or(s);
        row()
            .gap_1()
            .px_1()
            .h(px(36.))
            .flex_none()
            .child(
                call_ui::control(
                    "clip-play",
                    if running { "pause" } else { "play" },
                    tr(if running { "Pause" } else { "Play" }),
                    false,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.ctrl.toggle();
                    cx.notify()
                })),
            )
            .child(label(format!(
                "{} / {}",
                time(pos),
                if duration > 0 {
                    time(duration)
                } else {
                    "—".into()
                }
            )))
            .child(seek)
            .when(self.no_sound, |d| d.child(label(self.silent)))
            .when(!self.no_sound, |d| {
                d.child(
                    call_ui::control(
                        "clip-sound",
                        if silent { "volume-x" } else { "volume-2" },
                        tr(if silent { "Unmute" } else { "Mute" }),
                        false,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.ctrl.mute.fetch_xor(true, Ordering::AcqRel);
                        cx.notify()
                    })),
                )
            })
            .child(
                call_ui::control(
                    "clip-expand",
                    if self.expanded {
                        "minimize"
                    } else {
                        "maximize"
                    },
                    tr(if self.expanded {
                        "Restore video"
                    } else {
                        "Expand video"
                    }),
                    false,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.expanded = !v.expanded;
                    let _ = v.owner.update(cx, |o, cx| {
                        if let Some(c) = &mut o.files.video {
                            c.expanded = v.expanded;
                        }
                        cx.notify()
                    });
                    cx.notify()
                })),
            )
    }
}
impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut box_ = column()
            .gap_0()
            .size_full()
            .rounded_md()
            .overflow_hidden()
            .bg(rgb(0x0b0c11))
            .relative();
        let video = div()
            .id("video-surface")
            .relative()
            .overflow_hidden()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .justify_center()
            .items_center()
            .p_1()
            .when(!self.failed && self.ready, |d| {
                d.cursor_pointer().on_click(cx.listener(|v, _, _, cx| {
                    v.ctrl.toggle();
                    cx.notify()
                }))
            });
        box_ = box_.child(if self.failed {
            video.child(label(self.error).mx_5())
        } else if let Some(im) = &self.image {
            video.child(
                img(im.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .object_fit(ObjectFit::Contain),
            )
        } else {
            video.child(label(self.caption))
        });
        if self.ready && !self.failed {
            box_ = box_.child(self.controls(cx));
        }
        let exit = self
            .owner
            .upgrade()
            .map(|o| o.read(cx).tr("Close video"))
            .unwrap_or("Close video");
        box_.child(
            call_ui::control("clip-close", "x", exit, false)
                .absolute()
                .right_1()
                .top_1()
                .bg(rgb(0x1b1d25))
                .on_click(cx.listener(|v, _, _, cx| {
                    v.ctrl.stop.store(true, Ordering::Release);
                    let _ = v.owner.update(cx, |owner, cx| {
                        owner.files.video = None;
                        cx.notify();
                    });
                })),
        )
    }
}
impl Desktop {
    #[cfg(feature = "loopback-test")]
    pub fn fixture_clip(&mut self, cmd: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if cmd == "clip-close" {
            self.files.video = None;
            cx.notify();
            return true;
        }
        let Some(current) = &mut self.files.video else {
            let Some(id) = self
                .feed
                .rows
                .iter()
                .flat_map(|m| &m.attachments)
                .find(|f| f["name"] == "tester.mp4")
                .and_then(|f| f["id"].as_str())
                .map(str::to_owned)
            else {
                return false;
            };
            self.start_video(id, false, w, cx);
            return false;
        };
        assert!(!current.view.read(cx).failed, "Local clip failed to load");
        if current.view.read(cx).image.is_none() {
            return false;
        }
        current.expanded = cmd == "clip-expanded";
        current.view.update(cx, |p, cx| {
            p.expanded = current.expanded;
            cx.notify();
        });
        true
    }

    pub fn video_valid(&self) -> bool {
        let Some(video) = &self.files.video else {
            return true;
        };
        video.room == self.current
            && !self.screens.expanded
            && (!self.rt.stage || self.rt.chat)
            && self
                .feed
                .rows
                .iter()
                .chain(self.chat.browse.results.iter())
                .any(|m| {
                    !m.deleted
                        && m.conversation_id == self.current
                        && m.attachments.iter().any(|a| {
                            a["id"] == video.id
                                && a["available"] != false
                                && a["expiresAt"].as_i64().is_none_or(|t| t > vault::now())
                        })
                })
    }
    pub fn video_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(video) = &mut self.files.video else {
            return false;
        };
        if !video.expanded {
            return false;
        }
        if key == "escape" {
            video.expanded = false;
            video.view.update(cx, |v, cx| {
                v.expanded = false;
                cx.notify()
            });
        } else if key == "space" {
            video.view.update(cx, |v, cx| {
                v.ctrl.toggle();
                cx.notify()
            });
        }
        cx.notify();
        true
    }
    pub fn start_video(&mut self, id: String, webm: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !widgets::safe_key(&id) {
            return;
        }
        let Some(endpoint) = self
            .files
            .endpoint
            .clone()
            .filter(|_| self.route != "Offline")
        else {
            self.error = self.tr("Reconnect to play this video.").into();
            cx.notify();
            return;
        };
        let ctl = Arc::new(Controls::default());
        let background = ctl.clone();
        let settings = sound::Settings {
            output: self.rt.settings.output.clone(),
            volume: self.rt.settings.volume,
            playback_boost: self.rt.settings.playback_boost,
            ..Default::default()
        };
        let path = format!("/attachments/{id}/media");
        transfer::run(async move {
            let load = endpoint.bytes(&path, 100 * 1024 * 1024);
            tokio::pin!(load);
            let result = loop {
                tokio::select! {
                    r=&mut load=>break r,
                    _=tokio::time::sleep(Duration::from_millis(125))=>if background.stop.load(Ordering::Acquire){return;},
                }
            };
            let Ok(bytes) = result else {
                background.failed();
                return;
            };
            if background.stop.load(Ordering::Acquire) {
                return;
            }
            let job = background.clone();
            if thread::Builder::new()
                .name("dorham-video".into())
                .spawn(move || {
                    if play(bytes, webm, &job, settings).is_err() {
                        job.failed();
                    }
                })
                .is_err()
            {
                background.failed();
            }
        });
        let owner = cx.entity().downgrade();
        let controls = ctl.clone();
        let view = cx.new(|cx| {
            cx.on_release(|v: &mut Player, cx| {
                if let Some(old) = v.image.take() {
                    cx.drop_image(old, None);
                }
            })
            .detach();
            cx.spawn_in(w, async move |view, cx| {
                let mut delay = 25;
                let mut last_position = None;
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(delay))
                        .await;
                    let Ok(next) = view.update_in(cx, |v, w, cx| {
                        let mut changed = (!w.is_window_active() || sound::check::active())
                            && !v.ctrl.pause.swap(true, Ordering::AcqRel);
                        if let Ok(mut d) = v.ctrl.display.lock() {
                            changed |= v.no_sound != d.silent
                                || v.failed != d.failed
                                || v.ready != d.ready
                                || d.image.is_some();
                            v.no_sound = d.silent;
                            v.failed = d.failed;
                            v.ready = d.ready;
                            if let Some(frame) = d.image.take()
                                && let Some(old) = v.image.replace(frame)
                            {
                                cx.drop_image(old, Some(w));
                            }
                        }
                        let position = (
                            v.ctrl.position.load(Ordering::Acquire) / 100,
                            v.ctrl.end.load(Ordering::Acquire),
                        );
                        if changed || last_position != Some(position) {
                            last_position = Some(position);
                            cx.notify();
                        }
                        if v.failed {
                            0
                        } else if v.ctrl.pause.load(Ordering::Acquire) || !v.ready {
                            125
                        } else {
                            25
                        }
                    }) else {
                        break;
                    };
                    if next == 0 {
                        break;
                    }
                    delay = next;
                }
            })
            .detach();
            Player {
                owner,
                ctrl: ctl,
                image: None,
                caption: self.tr("Loading video…"),
                error: self
                    .tr("Can’t play this video here. Save it and open it in a video player."),
                silent: self.tr("No audio"),
                expanded: false,
                failed: false,
                no_sound: false,
                ready: false,
            }
        });
        self.files.video = Some(Current {
            id,
            room: self.current.clone(),
            expanded: false,
            view,
            ctrl: controls,
        });
        cx.notify();
    }
}
