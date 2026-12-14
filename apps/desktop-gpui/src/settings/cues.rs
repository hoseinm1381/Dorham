//! Small, bounded notification stream. No microphone, external files or HTTP.
//! One worker manages the output device and releases it after six idle seconds.
use super::*;
use cpal::{
    FromSample, SampleFormat, SizedSample, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    sync::{
        OnceLock,
        mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cue {
    Message,
    Sent,
    Join,
    Leave,
    Mute,
    Unmute,
    Preview,
}
impl Cue {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "message" => Self::Message,
            "sent" => Self::Sent,
            "join" => Self::Join,
            "leave" => Self::Leave,
            "mute" => Self::Mute,
            "unmute" => Self::Unmute,
            "preview" => Self::Preview,
            _ => return None,
        })
    }
    fn notes(self) -> [f32; 2] {
        match self {
            Self::Message | Self::Preview => [660., 880.],
            Self::Sent => [520., 0.],
            Self::Join => [440., 660.],
            Self::Leave => [660., 440.],
            Self::Mute => [520., 350.],
            Self::Unmute => [350., 520.],
        }
    }
    fn volume(self, prefs: &Preferences, busy: bool) -> f32 {
        let feedback = matches!(self, Self::Mute | Self::Unmute);
        let enabled = match self {
            Self::Preview => true,
            Self::Message | Self::Sent => prefs.messages && !busy,
            _ => prefs.voice && (!busy || feedback),
        };
        if !enabled {
            return 0.;
        }
        (prefs.volume.min(100) as f32 / 100.) * if feedback { 0.48 } else { 0.42 }
    }
}
#[derive(Clone, Copy)]
struct Tone {
    notes: [f32; 2],
    volume: f32,
}
impl Tone {
    fn sample(self, t: f32) -> f32 {
        let mut x = 0.;
        for (i, pitch) in self.notes.into_iter().enumerate() {
            let elapsed = t - i as f32 * 0.1;
            if pitch == 0. || !(0.0..0.14).contains(&elapsed) {
                continue;
            }
            let envelope = if elapsed < 0.01 {
                elapsed / 0.01
            } else {
                (-40.4 * (elapsed - 0.01)).exp()
            };
            x += envelope * (elapsed * pitch * std::f32::consts::TAU).sin();
        }
        (self.volume * x).clamp(-1., 1.)
    }
}
#[derive(Default)]
struct Playback {
    current: Option<Tone>,
    pos: u32,
}
impl Playback {
    fn fill<T: Copy>(
        &mut self,
        samples: &mut [T],
        channels: usize,
        rate: f32,
        rx: &Receiver<Tone>,
        convert: impl Fn(f32) -> T,
    ) {
        samples.fill(convert(0.));
        for frame in samples.chunks_exact_mut(channels) {
            if self.current.is_none() {
                let Ok(tone) = rx.try_recv() else { break };
                self.current = Some(tone);
                self.pos = 0;
            }
            if let Some(tone) = self.current {
                let value = convert(tone.sample(self.pos as f32 / rate));
                for slot in frame.iter_mut().take(2) {
                    *slot = value;
                }
                self.pos += 1;
                if self.pos as f32 >= rate * 0.24 {
                    self.current = None;
                }
            }
        }
    }
}
fn stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    rx: Receiver<Tone>,
    broken: Sender<()>,
) -> anyhow::Result<Stream> {
    let rate = config.sample_rate.0 as f32;
    let channels = (config.channels as usize).max(1);
    let mut playback = Playback::default();
    Ok(device.build_output_stream(
        config,
        move |samples: &mut [T], _| {
            playback.fill(samples, channels, rate, &rx, T::from_sample);
        },
        move |_| {
            let _ = broken.send(());
        },
        None,
    )?)
}
struct Output {
    device: String,
    tx: SyncSender<Tone>,
    fail: Receiver<()>,
    _stream: Stream,
}
impl Output {
    fn start(name: &str) -> anyhow::Result<Self> {
        let host = cpal::default_host();
        let device = if name.is_empty() {
            host.default_output_device()
        } else {
            host.output_devices()?
                .find(|d| d.name().ok().as_deref() == Some(name))
        }
        .ok_or_else(|| anyhow::anyhow!("Check the chosen speaker in Audio settings."))?;
        let config = device.default_output_config()?;
        let (tx, rx) = sync_channel(2);
        let (broken, fail) = channel();
        let audio = match config.sample_format() {
            SampleFormat::F32 => stream::<f32>(&device, &config.config(), rx, broken)?,
            SampleFormat::I16 => stream::<i16>(&device, &config.config(), rx, broken)?,
            SampleFormat::U16 => stream::<u16>(&device, &config.config(), rx, broken)?,
            SampleFormat::I32 => stream::<i32>(&device, &config.config(), rx, broken)?,
            _ => return Err(anyhow::anyhow!("Choose a different output device.")),
        };
        audio.play()?;
        Ok(Self {
            device: name.to_owned(),
            tx,
            fail,
            _stream: audio,
        })
    }
}
fn volume_at(left: f32, width: f32, x: f32) -> u8 {
    if width <= 0. || !width.is_finite() {
        return 0;
    }
    (((x - left) / width).clamp(0., 1.) * 100.).round() as u8
}
struct Play {
    cue: Cue,
    volume: f32,
    device: String,
    at: Instant,
    error: Option<(String, async_channel::Sender<Event>, &'static str)>,
}
fn worker(rx: Receiver<Play>) {
    let mut output: Option<Output> = None;
    let mut recent: Option<Instant> = None;
    loop {
        let signal = if output.is_some() {
            rx.recv_timeout(Duration::from_secs(6))
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let next = match signal {
            Ok(item) => item,
            Err(RecvTimeoutError::Timeout) => {
                output = None;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if next.at.elapsed() > Duration::from_secs(1) {
            continue;
        }
        if matches!(next.cue, Cue::Message | Cue::Sent)
            && recent.is_some_and(|t| t.elapsed() < Duration::from_millis(120))
        {
            continue;
        }
        if output
            .as_ref()
            .is_none_or(|o| o.device != next.device || o.fail.try_recv().is_ok())
        {
            output = Output::start(&next.device).ok();
        }
        if let Some(o) = &output {
            let _ = o.tx.try_send(Tone {
                notes: next.cue.notes(),
                volume: next.volume,
            });
            recent = Some(Instant::now())
        } else if let Some((id, pipe, error)) = next.error {
            let _ = pipe.try_send(Event::Result(
                format!("ui/{id}/preview-failed"),
                Err(error.into()),
            ));
        }
    }
}
impl Desktop {
    pub fn sound_cue(&self, name: &str) {
        // Isolated QA may inject synthetic signals only. Never open real devices.
        if cfg!(any(test, feature = "loopback-test")) {
            return;
        }
        let Some(cue) = Cue::parse(name) else { return };
        let volume = cue.volume(&self.preferences, self.snapshot.me.status == "busy");
        if volume == 0. || self.me.is_none() {
            return;
        }
        static BUS: OnceLock<Option<SyncSender<Play>>> = OnceLock::new();
        let tx = BUS.get_or_init(|| {
            let (send, recv) = sync_channel(4);
            std::thread::Builder::new()
                .name("dorham-notifications".into())
                .spawn(move || worker(recv))
                .ok()?;
            Some(send)
        });
        if let Some(tx) = tx {
            let _ = tx.try_send(Play {
                cue,
                volume,
                device: self.rt.settings.output.clone(),
                at: Instant::now(),
                error: (cue == Cue::Preview)
                    .then(|| (self.panel.id.clone(), self.event_sender.clone(),self.tr("Can’t play a notification. Check the speaker selected in Audio settings."))),
            });
        }
    }
    fn set_notification_level(&mut self, area: Bounds<Pixels>, at: Pixels, cx: &mut Context<Self>) {
        if self.panel.kind != "settings-notifications" || self.panel.choices["drag-volume"] != true
        {
            return;
        }
        self.preferences.volume =
            volume_at(area.origin.x.into(), area.size.width.into(), at.into());
        self.panel.notice.clear();
        cx.notify();
    }
    fn finish_notification_level(&mut self, cx: &mut Context<Self>) {
        if self.panel.kind != "settings-notifications" || self.panel.choices["drag-volume"] != true
        {
            return;
        }
        self.panel.choices["drag-volume"] = json!(false);
        // Keep disk encryption and serialization out of the pointer-move path.
        self.save_local(cx);
        cx.notify()
    }
    fn notification_level(&self, cx: &Context<Self>) -> Div {
        use std::{cell::Cell, rc::Rc};
        let area = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let measure = area.clone();
        let press = area.clone();
        let mut meter = row().relative().h(px(28.)).gap_1().cursor_pointer().child(
            gpui::canvas(move |bounds, _, _| measure.set(bounds), |_, _, _, _| {})
                .absolute()
                .inset_0()
                .size_full(),
        );
        for i in 0..20u8 {
            let part = self.preferences.volume.saturating_sub(i * 5).min(5) as f32 / 5.;
            meter = meter.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(10.))
                    .rounded_sm()
                    .bg(rgb(0x373a48))
                    .overflow_hidden()
                    .child(div().h_full().w(relative(part)).bg(rgb(0x8e94ff))),
            );
        }
        meter
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                    v.panel.choices["drag-volume"] = json!(true);
                    v.set_notification_level(press.get(), e.position.x, cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    v.set_notification_level(area.get(), e.position.x, cx)
                } else {
                    v.finish_notification_level(cx)
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|v, _, _, cx| v.finish_notification_level(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|v, _, _, cx| v.finish_notification_level(cx)),
            )
    }
    pub(super) fn notifications_body(&self, cx: &Context<Self>) -> Div {
        let prefs = &self.preferences;
        let meter = self.notification_level(cx);
        column()
            .gap_2()
            .child(
                setting_switch(
                    "desktop-alerts",
                    self.tr("Windows notifications"),
                    prefs.desktop_alerts,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.preferences.desktop_alerts = !v.preferences.desktop_alerts;
                    v.preferences.notice_revision = v.preferences.notice_revision.wrapping_add(1);
                    v.save_local(cx);
                    cx.notify()
                })),
            )
            .when(prefs.desktop_alerts, |d| {
                d.child(
                    setting_switch(
                        "message-previews",
                        self.tr("Show sender and message preview"),
                        prefs.message_previews,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.preferences.message_previews = !v.preferences.message_previews;
                        v.preferences.notice_revision =
                            v.preferences.notice_revision.wrapping_add(1);
                        v.save_local(cx);
                        cx.notify()
                    })),
                )
            })
            .child(
                setting_switch("message-alerts", self.tr("Message sounds"), prefs.messages)
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.preferences.messages = !v.preferences.messages;
                        v.save_local(cx);
                        cx.notify()
                    })),
            )
            .child(
                setting_switch(
                    "voice-alerts",
                    self.tr("Voice join, leave, mute and unmute sounds"),
                    prefs.voice,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.preferences.voice = !v.preferences.voice;
                    v.save_local(cx);
                    cx.notify()
                })),
            )
            .child(panels::link(
                "settings-alerts",
                "bell",
                self.tr("Chat notifications"),
                Value::Null,
                cx,
            ))
            .child(separator())
            .child(
                row()
                    .child(div().flex_1().child(self.tr("Notification volume")))
                    .child(heading(format!("{}%", prefs.volume))),
            )
            .child(
                row()
                    .child(
                        control("lower", "volume-1", self.tr("Lower volume"), false).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.preferences.volume = v.preferences.volume.saturating_sub(1);
                                v.save_local(cx);
                                cx.notify()
                            }),
                        ),
                    )
                    .child(meter.flex_1())
                    .child(
                        control("louder", "volume-2", self.tr("Raise volume"), false).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.preferences.volume =
                                    v.preferences.volume.saturating_add(1).min(100);
                                v.save_local(cx);
                                cx.notify()
                            }),
                        ),
                    ),
            )
            .child(row().child(
                button("preview-cue", self.tr("Preview notification sound"), true).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.panel.error.clear();
                        v.panel.notice.clear();
                        if v.preferences.volume == 0 {
                            v.panel.notice =
                                v.tr("Increase the volume to hear this preview.").into()
                        } else {
                            v.sound_cue("preview")
                        }
                        cx.notify()
                    }),
                ),
            ))
            .child(muted(self.tr(
                "Do not disturb silences incoming notifications. Microphone feedback still plays.",
            )))
    }
}
#[cfg(test)]
mod tests {
    use super::{Cue, Playback, Tone, sync_channel};
    #[test]
    fn rapid_join_and_leave_each_play_once_in_order() {
        let (tx, rx) = sync_channel(2);
        let mut playback = Playback::default();
        let mut samples = vec![0.; 25_000];
        for cue in [Cue::Join, Cue::Leave] {
            tx.send(Tone {
                notes: cue.notes(),
                volume: 0.42,
            })
            .unwrap();
        }
        for chunk in samples.chunks_mut(512) {
            playback.fill(chunk, 1, 48000., &rx, |x| x);
        }
        for (n, cue) in [Cue::Join, Cue::Leave].into_iter().enumerate() {
            let tone = Tone {
                notes: cue.notes(),
                volume: 0.42,
            };
            for i in 0..11520 {
                assert_eq!(samples[n * 11520 + i], tone.sample(i as f32 / 48000.));
            }
        }
        assert!(samples[23040..].iter().all(|v| *v == 0.));
    }

    #[test]
    fn notification_volume_drag_covers_each_percent_and_clamps_outside() {
        for value in 0..=100u8 {
            assert_eq!(super::volume_at(10., 200., 10. + value as f32 * 2.), value)
        }
        assert_eq!(super::volume_at(20., 100., -1.), 0);
        assert_eq!(super::volume_at(10., 100., 500.), 100);
        assert_eq!(super::volume_at(0., 0., 0.), 0);
    }
    #[test]
    fn sound_controls_and_bounded_synth() {
        use super::{Cue, Preferences, Tone};
        let mut prefs = Preferences::default();
        for name in [
            "join", "leave", "sent", "message", "mute", "unmute", "preview",
        ] {
            let cue = Cue::parse(name).unwrap();
            let tone = Tone {
                notes: cue.notes(),
                volume: cue.volume(&prefs, false),
            };
            let waveform: Vec<_> = (0..12000).map(|k| tone.sample(k as f32 / 48000.)).collect();
            assert!(waveform.iter().all(|v| v.abs() < 0.5 && v.is_finite()));
            assert!(waveform.iter().any(|v| v.abs() > 0.1));
            assert_eq!(waveform[0], 0.);
            assert_eq!(waveform[11999], 0.);
        }
        assert_eq!(Cue::Message.volume(&prefs, true), 0.);
        assert!(Cue::Mute.volume(&prefs, true) > 0.);
        prefs.messages = false;
        prefs.voice = false;
        assert_eq!(Cue::Message.volume(&prefs, false), 0.);
        assert_eq!(Cue::Join.volume(&prefs, false), 0.);
        assert!(Cue::Preview.volume(&prefs, true) > 0.);
        prefs.volume = 0;
        assert_eq!(Cue::Preview.volume(&prefs, false), 0.);
    }
}
