use super::*;
use crate::{
    settings::setting_switch,
    sound::check::Mode,
    widgets::{chip, column, row, separator},
};
use std::{collections::HashSet, time::Duration};

fn group() -> Div {
    column()
        .gap_1()
        .px_3()
        .py_2()
        .rounded_lg()
        .bg(rgb(0x23252e))
        .flex_none()
}
fn gauge(level: u32) -> Div {
    let mut bars = row().gap(px(2.)).flex_1().min_w_0();
    for i in 0..28 {
        let color = if i * 100 >= level * 28 {
            0x404452
        } else if i > 24 {
            0xf48080
        } else if i > 18 {
            0xf2bc6e
        } else {
            0x60d6af
        };
        bars = bars.child(div().flex_1().h(px(8.)).rounded_sm().bg(rgb(color)));
    }
    bars
}
impl Desktop {
    pub(super) fn device_help(&self, cx: &Context<Self>) -> Div {
        row()
            .flex_wrap()
            .child(
                chip("mic-access", self.tr("Microphone privacy"), false).on_click(
                    cx.listener(|_, _, _, cx| cx.open_url("ms-settings:privacy-microphone")),
                ),
            )
            .child(
                chip("speaker-panel", self.tr("Windows sound settings"), false)
                    .on_click(cx.listener(|_, _, _, cx| cx.open_url("ms-settings:sound"))),
            )
    }
    fn device_choice(&self, input: bool, cx: &Context<Self>) -> Div {
        let s = &self.rt.settings;
        let (key, title, devices, current, glyph) = if input {
            (
                "choice-input",
                "Microphone",
                &self.rt.devices.inputs,
                &s.input,
                "mic",
            )
        } else {
            (
                "choice-output",
                "Speakers",
                &self.rt.devices.outputs,
                &s.output,
                "headphones",
            )
        };
        let open = self.rt.audio_list == Some(input);
        let available = current.is_empty() || devices.contains(current);
        let value = if current.is_empty() {
            self.tr("Windows default").to_owned()
        } else {
            current.clone()
        };
        let mut d = column().gap_1().child(
            row()
                .id(key)
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|d| d.bg(rgb(0x333744)))
                .child(icon(glyph, 16., 0xb3b6d2))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.tr(title)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_right()
                        .text_sm()
                        .text_color(rgb(if available { 0xc6cadc } else { 0xffbc82 }))
                        .child(value),
                )
                .child(icon(
                    if open { "chevron-up" } else { "chevron-down" },
                    15.,
                    0xa2a9bf,
                ))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.rt.audio_list = (!open).then_some(input);
                    cx.notify()
                })),
        );
        if !available {
            d = d.child(label(self.tr("Selected device unavailable")).text_color(rgb(0xffbe80)));
        }
        if open {
            let mut seen = HashSet::new();
            for (idx, name) in std::iter::once(String::new())
                .chain(devices.iter().cloned())
                .enumerate()
            {
                if !seen.insert(name.clone()) {
                    continue;
                }
                let active = &name == current;
                let display = if name.is_empty() {
                    self.tr("Windows default").to_owned()
                } else {
                    name.clone()
                };
                d = d.child(
                    row()
                        .id((key, idx))
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .when(active, |d| d.bg(rgb(0x383c5e)))
                        .hover(|d| d.bg(rgb(0x393e4b)))
                        .child(icon(
                            if active { "circle-check" } else { "circle" },
                            14.,
                            if active { 0x9ca5fc } else { 0x999dab },
                        ))
                        .child(div().flex_1().min_w_0().truncate().text_sm().child(display))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.rt.audio_check = Default::default();
                            v.rt.audio_list = None;
                            if input {
                                v.rt.settings.input = name.clone()
                            } else {
                                v.rt.settings.output = name.clone()
                            }
                            v.configure_audio();
                            v.save_local(cx);
                            cx.notify()
                        })),
                );
            }
        }
        d
    }
    fn run_audio_check(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        if self.windows_session_blocked() || self.rt.audio_check.mode().is_some() {
            return;
        }
        self.rt.audio_list = None;
        self.rt.audio_check.start(mode, self.rt.settings.clone());
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(65))
                    .await;
                let result = this.update_in(cx, |v, w, cx| {
                    if v.windows_session_blocked() || !w.is_window_active() {
                        v.rt.audio_check = Default::default();
                        cx.notify();
                        return false;
                    }
                    let more = v.rt.audio_check.poll();
                    cx.notify();
                    more
                });
                if !matches!(result, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
    fn test_controls(&self, cx: &Context<Self>) -> Div {
        let check = &self.rt.audio_check;
        let mut d = group().child(label(self.tr("Private audio check")).text_color(rgb(0xbcc4db)));
        if let Some(mode) = check.mode() {
            let name = match mode {
                Mode::Play => "Playing locally",
                Mode::Tone => "Test speakers",
                Mode::Record => "Recording locally",
                Mode::Monitor => "Microphone level",
            };
            let length = if mode == Mode::Record {
                format!(" · {:.1} / 5 s", check.seconds())
            } else {
                String::new()
            };
            d = d
                .child(
                    row()
                        .child(label(format!("{}{length}", self.tr(name))))
                        .child(gauge(check.level()))
                        .child(
                            chip("test-stop", self.tr("Stop"), true).on_click(cx.listener(
                                |v, _, _, cx| {
                                    v.rt.audio_check.stop();
                                    cx.notify()
                                },
                            )),
                        ),
                )
                .child(label(
                    self.tr("Only you can hear this test. Call audio is paused."),
                ));
        } else {
            let mut buttons = row().gap_1().flex_wrap();
            for (id, name, mode) in [
                ("check-record", "Record 5 seconds", Mode::Record),
                ("check-play", "Play voice test", Mode::Play),
                ("check-level", "Test microphone", Mode::Monitor),
                ("check-tone", "Test speakers", Mode::Tone),
            ] {
                if mode == Mode::Play && !check.has_clip() {
                    continue;
                }
                buttons = buttons.child(
                    chip(
                        id,
                        self.tr(name),
                        if check.has_clip() {
                            mode == Mode::Play
                        } else {
                            mode == Mode::Record
                        },
                    )
                    .on_click(cx.listener(move |v, _, w, cx| v.run_audio_check(mode, w, cx))),
                );
            }
            if check.has_clip() {
                buttons = buttons.child(
                    control(
                        "clear-recording",
                        "trash-2",
                        self.tr("Discard recording"),
                        false,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.rt.audio_check = Default::default();
                        cx.notify()
                    })),
                );
            }
            d = d.child(buttons);
            if !check.error.is_empty() {
                d = d
                    .child(label(self.tr_diagnostic(&check.error)).text_color(rgb(0xffab99)))
                    .child(self.device_help(cx));
            } else if check.has_clip() {
                d = d.child(label(format!(
                    "{:.1} s · {}",
                    check.seconds(),
                    self.tr("Adjust the controls and play again to compare.")
                )));
            } else {
                d = d.child(label(self.tr(
                    "Tests pause call audio. Recordings stay on this PC until you close this page.",
                )));
            }
        }
        if check.clipped {
            d = d.child(
                label(self.tr(
                    "The signal is clipping. Reduce microphone gain or your device input level.",
                ))
                .text_color(rgb(0xffb574)),
            );
        }
        d
    }
    pub fn audio_form(&self, cx: &Context<Self>) -> Div {
        let s = &self.rt.settings;
        let mut devices = group()
            .child(self.device_choice(true, cx))
            .child(self.level_controls(":local:gain".into(), cx));
        if self.rt.call.connected && self.rt.audio_check.mode().is_none() {
            let muted = self.rt.call.muted();
            let peak = if muted { 0 } else { self.rt.peak };
            devices = devices.child(row().px_2().child(gauge(peak)).child(label(if muted {
                self.tr("Muted").to_owned()
            } else {
                format!("{peak}%")
            })));
        }
        devices = devices
            .child(separator())
            .child(self.device_choice(false, cx))
            .child(self.level_controls(":local:volume".into(), cx));
        let noise = if !s.suppress {
            0
        } else if s.strong {
            2
        } else {
            1
        };
        let mut modes = row().gap_1().flex_wrap().px_2().py_1().child(
            div()
                .flex_1()
                .min_w(px(95.))
                .child(self.tr("Noise removal")),
        );
        for (i, name) in ["Off", "Standard", "Strong"].into_iter().enumerate() {
            modes = modes.child(chip(("noise-mode", i), self.tr(name), i == noise).on_click(
                cx.listener(move |v, _, _, cx| {
                    v.rt.settings.suppress = i != 0;
                    v.rt.settings.strong = i == 2;
                    v.configure_audio();
                    v.save_local(cx);
                    cx.notify();
                }),
            ));
        }
        let mut processing = group().child(modes);
        if s.strong {
            processing = processing.child(
                label(self.tr("Strong mode filters more background noise and uses more CPU."))
                    .px_2(),
            );
        }
        let mut boost = group().child(
            label(self.tr("Extra volume"))
                .px_2()
                .text_color(rgb(0xbcc4db)),
        );
        for (id, title, enabled) in [
            ("clarity", "Voice clarity", s.clarity),
            ("echo", "Echo cancellation", s.echo),
            ("auto-level", "Automatic input level", s.automatic),
            ("gate", "Filter quiet sounds", s.gate),
            (
                "boost-microphone",
                "Allow microphone boost up to +45 dB",
                s.mic_boost,
            ),
            (
                "boost-speaker",
                "Allow playback up to 400%",
                s.playback_boost,
            ),
        ] {
            let switch = setting_switch(id, self.tr(title), enabled)
                .py_1()
                .on_click(cx.listener(move |v, _, _, cx| {
                    let s = &mut v.rt.settings;
                    let selected = match id {
                        "echo" => &mut s.echo,
                        "auto-level" => &mut s.automatic,
                        "gate" => &mut s.gate,
                        "clarity" => &mut s.clarity,
                        "boost-microphone" => &mut s.mic_boost,
                        _ => &mut s.playback_boost,
                    };
                    *selected = !*selected;
                    s.normalize();
                    v.clamp_remembered_levels();
                    v.configure_audio();
                    v.save_local(cx);
                    cx.notify()
                }));
            if id.starts_with("boost-") {
                boost = boost.child(switch);
            } else {
                processing = processing.child(switch);
            }
        }
        if s.gate {
            let mut threshold = row()
                .px_2()
                .child(div().flex_1().child(self.tr("Voice activation threshold")))
                .child(label(format!("{}%", s.sensitivity)));
            for up in [false, true] {
                threshold = threshold.child(
                    chip(
                        if up { "threshold-up" } else { "threshold-down" },
                        if up { "+" } else { "−" },
                        false,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let n = &mut v.rt.settings.sensitivity;
                        *n = if up {
                            n.saturating_add(1).min(100)
                        } else {
                            n.saturating_sub(1)
                        };
                        v.configure_audio();
                        v.save_local(cx);
                        cx.notify()
                    })),
                );
            }
            processing = processing.child(threshold);
        }
        if s.mic_boost {
            boost=boost.child(label(self.tr("High boost also amplifies noise and can distort your voice. Start low and use the private voice test.")).text_color(rgb(0xffbf7c)).px_2());
        }
        boost = boost.child(
            label(self.tr(if s.playback_boost {
                "Raise volume gradually. Speaker and individual volume multiply."
            } else {
                "Applies to your speakers, individual voices and streams."
            }))
            .px_2()
            .when(s.playback_boost, |d| d.text_color(rgb(0xffbf7c))),
        );
        column()
            .gap_2()
            .child(devices)
            .child(boost)
            .child(self.test_controls(cx))
            .child(processing)
    }
}
