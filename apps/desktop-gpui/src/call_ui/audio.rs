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
        let fa = self.snapshot.me.language.as_deref() == Some("fa-IR");
        let s = &self.rt.settings;

        // 1. Input & Output Devices Card (Discord-style)
        let devices = group()
            .child(
                div()
                    .px_2()
                    .pt_1()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0x9aa4c7))
                    .child(if fa {
                        "دستگاه‌های ورودی و خروجی"
                    } else {
                        "INPUT & OUTPUT DEVICES"
                    }),
            )
            .child(self.device_choice(true, cx))
            .child(self.level_controls(":local:gain".into(), cx))
            .child(separator())
            .child(self.device_choice(false, cx))
            .child(self.level_controls(":local:volume".into(), cx));

        // 2. Discord-style Input Sensitivity Card with Live Orange/Green Threshold Bar
        let live_peak = if self.rt.audio_check.mode().is_some() {
            self.rt.audio_check.peak()
        } else if self.rt.call.connected && !self.rt.call.muted() {
            self.rt.peak
        } else {
            0
        };
        let threshold_pct = s.sensitivity.min(100);
        let db_val = crate::sound::processing::sensitivity_db(threshold_pct).round() as i32;
        let auto_sensitivity = !s.gate;
        let above_threshold = |n| live_peak >= crate::sound::processing::sensitivity_threshold(n);
        let active_speaking = above_threshold(threshold_pct);

        // Build 25 interactive segments (0..100% in 4% steps) for click-anywhere Discord threshold bar
        let mut meter_bar = div()
            .id("discord-threshold-bar")
            .w_full()
            .h(px(22.))
            .rounded_md()
            .overflow_hidden()
            .bg(rgb(0x161820))
            .border_1()
            .border_color(rgb(0x32374a))
            .flex()
            .items_center();
        for seg in 0..25u16 {
            let seg_pct = seg * 4;
            let seg_next = (seg + 1) * 4;
            let is_handle = !auto_sensitivity
                && (threshold_pct >= seg_pct && threshold_pct < seg_next
                    || (seg == 24 && threshold_pct == 100));
            let lit = above_threshold(seg_pct);
            let bg = if auto_sensitivity {
                if lit { 0x7299ef } else { 0x282e44 }
            } else if is_handle {
                0xffffff
            } else if seg_pct < threshold_pct {
                if lit { 0xf0a020 } else { 0x4a3418 }
            } else if lit {
                0x23a55a
            } else {
                0x173626
            };
            let target_val = if seg == 24 { 100 } else { seg_pct + 2 };
            meter_bar = meter_bar.child(
                div()
                    .id(("thresh-seg", seg as usize))
                    .flex_1()
                    .h_full()
                    .bg(rgb(bg))
                    .when(is_handle, |d| d.w(px(6.)).rounded_sm())
                    .cursor_pointer()
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.rt.settings.gate = true;
                        v.rt.settings.sensitivity = target_val.min(100);
                        v.configure_audio();
                        v.save_local(cx);
                        cx.notify();
                    })),
            );
        }

        let sensitivity_card = group()
            .child(
                div()
                    .px_2()
                    .pt_1()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0x9aa4c7))
                    .child(if fa { "حساسیت ورودی میکروفون" } else { "INPUT SENSITIVITY" }),
            )
            .child(
                setting_switch(
                    "auto-sensitivity",
                    if fa {
                        "تنظیم خودکار حساسیت ورودی"
                    } else {
                        "Automatically determine input sensitivity"
                    },
                    auto_sensitivity,
                )
                .py_1()
                .on_click(cx.listener(|v, _, _, cx| {
                    v.rt.settings.gate = !v.rt.settings.gate;
                    v.configure_audio();
                    v.save_local(cx);
                    cx.notify();
                })),
            )
            .child(
                column()
                    .px_2()
                    .py_1()
                    .gap_2()
                    .child(
                        row()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .text_xs()
                                    .text_color(rgb(if !auto_sensitivity && active_speaking {
                                        0x57f287
                                    } else {
                                        0xb5bac1
                                    }))
                                    .child(if auto_sensitivity {
                                        if fa {
                                            "حالت خودکار فعال است (برای تنظیم دستی سوییچ بالا را خاموش کنید یا روی نوار کلیک کنید)"
                                        } else {
                                            "Automatic mode active — click the bar or turn off automatic to set a manual threshold."
                                        }
                                    } else if fa {
                                        "نارنجی: زیر آستانه  ·  سبز: بالای آستانه"
                                    } else {
                                        "Orange below threshold · Green above threshold"
                                    }),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py(px(2.))
                                    .rounded_md()
                                    .bg(rgb(0x252936))
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(if auto_sensitivity { 0x8891ad } else { 0x57f287 }))
                                    .child(if auto_sensitivity {
                                        if fa { "خودکار".to_owned() } else { "Auto".to_owned() }
                                    } else {
                                        format!("{db_val} dB")
                                    }),
                            ),
                    )
                    .child(meter_bar)
                    .child(
                        row()
                            .items_center()
                            .gap_2()
                            .child(muted("-50 dB"))
                            .child(div().flex_1())
                            .child(
                                chip("threshold-down", "−", false).on_click(cx.listener(|v, _, _, cx| {
                                    v.rt.settings.gate = true;
                                    v.rt.settings.sensitivity = v.rt.settings.sensitivity.saturating_sub(2);
                                    v.configure_audio();
                                    v.save_local(cx);
                                    cx.notify();
                                })),
                            )
                            .child(
                                chip("threshold-up", "+", false).on_click(cx.listener(|v, _, _, cx| {
                                    v.rt.settings.gate = true;
                                    v.rt.settings.sensitivity = v.rt.settings.sensitivity.saturating_add(2).min(100);
                                    v.configure_audio();
                                    v.save_local(cx);
                                    cx.notify();
                                })),
                            )
                            .child(div().flex_1())
                            .child(muted("-6 dB")),
                    ),
            );

        // 3. Voice Processing Card (Noise Suppression + Echo + AGC + Clarity)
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
        let mut processing = group()
            .child(
                div()
                    .px_2()
                    .pt_1()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0x9aa4c7))
                    .child(if fa {
                        "پردازش صدا"
                    } else {
                        "VOICE PROCESSING"
                    }),
            )
            .child(modes);
        if s.strong {
            processing = processing.child(
                label(self.tr("Strong mode filters more background noise and uses more CPU."))
                    .px_2(),
            );
        }
        for (id, title, enabled) in [
            ("clarity", "Voice clarity", s.clarity),
            ("echo", "Echo cancellation", s.echo),
            ("auto-level", "Automatic input level", s.automatic),
        ] {
            processing =
                processing.child(setting_switch(id, self.tr(title), enabled).py_1().on_click(
                    cx.listener(move |v, _, _, cx| {
                        let s = &mut v.rt.settings;
                        match id {
                            "echo" => s.echo = !s.echo,
                            "auto-level" => s.automatic = !s.automatic,
                            _ => s.clarity = !s.clarity,
                        }
                        s.normalize();
                        v.clamp_remembered_levels();
                        v.configure_audio();
                        v.save_local(cx);
                        cx.notify()
                    }),
                ));
        }

        // 4. Extra Volume / Boost Card
        let mut boost = group().child(
            div()
                .px_2()
                .pt_1()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0x9aa4c7))
                .child(self.tr("Extra volume")),
        );
        for (id, title, enabled) in [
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
            boost = boost.child(setting_switch(id, self.tr(title), enabled).py_1().on_click(
                cx.listener(move |v, _, _, cx| {
                    let s = &mut v.rt.settings;
                    if id == "boost-microphone" {
                        s.mic_boost = !s.mic_boost;
                    } else {
                        s.playback_boost = !s.playback_boost;
                    }
                    s.normalize();
                    v.clamp_remembered_levels();
                    v.configure_audio();
                    v.save_local(cx);
                    cx.notify()
                }),
            ));
        }
        if s.mic_boost {
            boost = boost.child(
                label(self.tr("High boost also amplifies noise and can distort your voice. Start low and use the private voice test."))
                    .text_color(rgb(0xffbf7c))
                    .px_2(),
            );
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
            .gap_3()
            .child(devices)
            .child(sensitivity_card)
            .child(self.test_controls(cx))
            .child(processing)
            .child(boost)
    }
}
