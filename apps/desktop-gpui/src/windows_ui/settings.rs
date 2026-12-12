//! Device preferences stay local. Changes across tabs are staged until Save.
use super::*;
use panels::{Panel, text};
use visual::{icon, label};
use widgets::{chip, column, row, separator};

const TABS: [(&str, &str); 4] = [
    ("overlay", "Voice overlay"),
    ("keys", "Shortcuts"),
    ("desktop", "Desktop"),
    ("updates", "Updates"),
];
fn controls(p: &Preferences) -> Value {
    let mut value = json!(p.overlay);
    value["mode"] = json!(p.keys.mode);
    value["background"] = json!(p.keys.background);
    value["hotkeys"] = json!(p.keys.enabled);
    value["voice"] = json!(p.keys.voice);
    value["mute"] = json!(p.keys.mute);
    value["deaf"] = json!(p.keys.deaf);
    value["close"] = json!(p.close);
    value["auto"] = json!(p.auto);
    value["autoInstall"] = json!(p.auto_install);
    value
}
fn decode(choices: &Value) -> Result<Preferences, String> {
    let mut overlay: paint::Preferences =
        serde_json::from_value(choices.clone()).map_err(|_| "Check your overlay settings.")?;
    overlay.clean();
    let mut key_value = choices.clone();
    key_value["enabled"] = choices["hotkeys"].clone();
    key_value["scopeSaved"] = json!(true);
    let keys: keys::Preferences =
        serde_json::from_value(key_value).map_err(|_| "Check your shortcut choices.")?;
    if !keys.valid() {
        return Err("Use a different shortcut for each voice control.".into());
    }
    let close =
        serde_json::from_value(choices["close"].clone()).map_err(|_| "Select a close behavior.")?;
    Ok(Preferences {
        overlay,
        keys,
        close,
        auto: choices["auto"] == true,
        auto_install: choices["autoInstall"] == true,
    })
}
pub(super) fn changed(s: &Panel, prefs: &Preferences) -> bool {
    decode(&s.choices).as_ref() != Ok(prefs) || s.choices["startup"] != s.choices["originalStartup"]
}
fn hint(text: impl Into<SharedString>) -> Div {
    muted(text)
        .text_size(px(12.))
        .line_height(px(18.))
        .flex_none()
}
fn scale_control(
    key: &'static str,
    title: &'static str,
    min: u8,
    max: u8,
    step: u8,
    selection: u8,
    cx: &Context<Desktop>,
) -> Div {
    let mut result = row()
        .flex_none()
        .gap_1()
        .child(div().child(title).flex_1().min_w_0());
    for (name, value) in [
        ("−", selection.saturating_sub(step).max(min)),
        ("+", selection.saturating_add(step).min(max)),
    ] {
        result = result.child(
            chip(format!("{key}{name}"), name, false).on_click(cx.listener(move |v, _, _, cx| {
                v.panel.choices[key] = json!(value);
                cx.notify()
            })),
        );
        if name == "−" {
            result = result.child(
                div()
                    .w(px(52.))
                    .text_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{selection}%")),
            );
        }
    }
    result
}
fn shortcut(key: &'static str, title: &'static str, s: &Panel, cx: &Context<Desktop>) -> Div {
    let active = s.choices["capture"] == key;
    let button = if active {
        "Press keys…".into()
    } else {
        serde_json::from_value::<keys::Binding>(s.choices[key].clone())
            .ok()
            .map_or_else(|| "Choose".into(), |binding| binding.format())
    };
    row()
        .flex_none()
        .child(div().flex_1().min_w_0().child(title))
        .child(
            chip(key, button, active).on_click(cx.listener(move |v, _, w, cx| {
                v.panel.error.clear();
                v.panel.notice.clear();
                v.panel.choices["capture"] = if active { Value::Null } else { json!(key) };
                if !active {
                    v.panel.choices["capsWhenArmed"] = json!(w.capslock().on);
                    v.windows.shortcut_focus.focus(w, cx)
                }
                cx.notify()
            })),
        )
}

impl Desktop {
    pub fn windows_panel_init(&mut self, s: &mut Panel, _w: &mut Window, _cx: &mut Context<Self>) {
        s.title = "Windows settings".into();
        s.width = 620.;
        s.icon = "monitor";
        s.choices = controls(&self.windows.prefs);
        let tab = text(&s.target, "tab");
        s.choices["tab"] = json!(if TABS.iter().any(|(id, _)| *id == tab) {
            tab
        } else {
            "overlay"
        });
        if !self.windows.warning.is_empty() {
            s.error = self.windows.warning.clone()
        }
        #[cfg(all(feature = "installed", not(any(test, feature = "loopback-test"))))]
        match native::startup::enabled() {
            Ok(enabled) => {
                s.choices["startup"] = json!(enabled);
                s.choices["originalStartup"] = json!(enabled);
            }
            Err(error) => s.choices["startupError"] = json!(error),
        }
    }
    pub fn windows_panel_save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.panel;
        if s.kind != "windows" {
            return;
        }
        if s.choices["capture"].is_string() {
            s.error = "Press a shortcut or Escape to cancel recording.".into();
            cx.notify();
            return;
        }
        let prefs = match decode(&s.choices) {
            Ok(p) => p,
            Err(message) => {
                s.error = message;
                cx.notify();
                return;
            }
        };
        #[cfg(all(feature = "installed", not(any(test, feature = "loopback-test"))))]
        let startup = s.choices["startup"]
            .as_bool()
            .filter(|b| s.choices["originalStartup"] != *b);
        #[cfg(all(feature = "installed", not(any(test, feature = "loopback-test"))))]
        if let Some(value) = startup
            && let Err(message) = native::startup::change(value)
        {
            s.error = message;
            cx.notify();
            return;
        }
        if let Err(message) = prefs.save() {
            #[cfg(all(feature = "installed", not(any(test, feature = "loopback-test"))))]
            if let Some(value) = startup {
                let _ = native::startup::change(!value);
            }
            s.error = message;
            cx.notify();
            return;
        }
        let key_change = prefs.keys != self.windows.prefs.keys;
        if !prefs.auto && self.windows.prefs.auto && self.windows.updater.job != Some(Job::Install)
        {
            self.windows.updater.pause(true);
        } else if prefs.auto && !self.windows.prefs.auto {
            self.windows.updater.paused = false;
            self.windows.updater.next = Instant::now();
        }
        self.windows.prefs = prefs;
        if key_change {
            self.action(Action::ManualMic(self.windows_manual_mic()));
            if self.windows_manual_mic() {
                self.action(Action::SafetyMute)
            }
        }
        self.close_panel(w, cx);
        if !cfg!(any(test, feature = "loopback-test")) {
            self.windows_tick(w, cx)
        }
    }
    pub fn windows_record_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if self.rt.call.connected
            && !self.windows_input_blocked()
            && !self.windows.guard.blocked()
            && !ev.prefer_character_input
            && !cfg!(any(test, feature = "loopback-test"))
            && let Some(binding) = keys::Binding::record(&ev.keystroke)
            && self.windows.prefs.keys.consumes(binding)
        {
            cx.stop_propagation();
            return true;
        }
        let s = &mut self.panel;
        if s.kind != "windows" || s.choices["tab"] != "keys" {
            return false;
        }
        let field = text(&s.choices, "capture").to_owned();
        if !matches!(field.as_str(), "voice" | "mute" | "deaf") {
            return false;
        }
        cx.stop_propagation();
        if ev.is_held {
            return true;
        }
        s.error.clear();
        if ev.keystroke.key == "escape" {
            s.choices["capture"] = Value::Null;
        } else if let Some(binding) = keys::Binding::record(&ev.keystroke) {
            s.choices[field] = json!(binding);
            s.choices["capture"] = Value::Null;
            if let Err(error) = decode(&s.choices) {
                s.error = error
            }
        } else {
            s.error = "Try Caps Lock, a letter, a symbol, a function key or a numpad key.".into();
        }
        cx.notify();
        true
    }
    fn overlay_preview(&self, pref: paint::Preferences) -> Div {
        let fa = self.snapshot.me.language.as_deref() == Some("fa-IR");
        let mut scene =
            paint::Scene::sample(pref, fa, self.art.get(self.snapshot.me.avatar.as_deref()));
        // At standard scale show the actual readable glyphs and avatar size.
        // Limiting the sample to two people keeps all four anchors in view.
        scene.members.truncate(2);
        scene.viewers = scene.members.iter().filter(|m| m.watching).count();
        let mut cache = self.windows.preview.borrow_mut();
        if cache.as_ref().is_none_or(|(old, ..)| *old != scene) {
            *cache =
                paint::preview(&scene).map(|(image, width, height)| (scene, image, width, height))
        }
        let mut pane = div()
            .flex()
            .flex_none()
            .w(px(306.))
            .h(px(156.))
            .rounded_lg()
            .overflow_hidden()
            .bg(rgb(0x121622))
            .border_1()
            .border_color(rgb(0x393e51))
            .p_1();
        pane = if matches!(
            pref.position,
            paint::Corner::TopRight | paint::Corner::BottomRight
        ) {
            pane.justify_end()
        } else {
            pane.justify_start()
        };
        pane = if matches!(
            pref.position,
            paint::Corner::BottomLeft | paint::Corner::BottomRight
        ) {
            pane.items_end()
        } else {
            pane.items_start()
        };
        if let Some((_, image, width, height)) = cache.as_ref() {
            let scale = 1_f32.min(144. / height).min(294. / width);
            pane = pane.child(
                img(image.clone())
                    .w(px(width * scale))
                    .h(px(height * scale))
                    .object_fit(ObjectFit::Contain),
            );
        } else {
            pane = pane.child(hint("Preview unavailable"))
        }
        pane
    }
    fn overlay_settings(&self, s: &Panel, cx: &Context<Self>) -> Div {
        let pref =
            serde_json::from_value::<paint::Preferences>(s.choices.clone()).unwrap_or_default();
        let mut displays = row().flex_none().flex_wrap().gap_1().child(
            chip("display-auto", "Follow Dorham", pref.monitor.is_none()).on_click(cx.listener(
                |v, _, _, cx| {
                    v.panel.choices["monitor"] = Value::Null;
                    cx.notify()
                },
            )),
        );
        for (i, title) in self.windows.displays.iter().enumerate() {
            displays = displays.child(
                chip(
                    format!("display-{i}"),
                    title.clone(),
                    pref.monitor == Some(i),
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.panel.choices["monitor"] = json!(i);
                    cx.notify()
                })),
            );
        }
        let appearance = column()
            .flex_1()
            .gap_3()
            .child(s.select(
                "layout",
                &[
                    ("classic", "Classic"),
                    ("pills", "Pills"),
                    ("tiles", "Tiles"),
                ],
                cx,
            ))
            .child(s.select(
                "avatarShape",
                &[
                    ("round", "Round avatars"),
                    ("rounded-square", "Soft squares"),
                ],
                cx,
            ))
            .child(scale_control("scale", "Scale", 75, 150, 5, pref.scale, cx))
            .child(scale_control(
                "opacity",
                "Opacity",
                10,
                100,
                5,
                pref.opacity,
                cx,
            ));
        let position = s.select(
            "position",
            &[
                ("top-left", "Top left"),
                ("top-right", "Top right"),
                ("bottom-left", "Bottom left"),
                ("bottom-right", "Bottom right"),
            ],
            cx,
        );
        column()
            .flex_none()
            .child(
                row()
                    .flex_none()
                    .gap_4()
                    .child(
                        s.toggle("enabled", "Show overlay during calls", cx)
                            .w(px(306.))
                            .py_1(),
                    )
                    .child(
                        s.toggle("speakersOnly", "Active speakers only", cx)
                            .py_1()
                            .flex_1(),
                    ),
            )
            .child(
                row()
                    .flex_none()
                    .gap_4()
                    .child(self.overlay_preview(pref))
                    .child(appearance),
            )
            .child(
                row()
                    .flex_none()
                    .child(label("POSITION").w(px(68.)))
                    .child(position),
            )
            .child(
                row()
                    .flex_none()
                    .child(label("DISPLAY").w(px(68.)))
                    .child(displays.flex_1()),
            )
            .when(
                pref.monitor
                    .is_some_and(|i| i >= self.windows.displays.len()),
                |d| {
                    d.child(hint(
                        "Saved display disconnected. The overlay follows Dorham until it returns.",
                    ))
                },
            )
    }
    fn shortcut_settings(&self, s: &Panel, cx: &Context<Self>) -> Div {
        let push = s.choices["mode"] == "push";
        column()
            .gap_2()
            .flex_none()
            .child(label("MICROPHONE MODE"))
            .child(s.select(
                "mode",
                &[
                    ("open", "Open mic"),
                    ("push", "Push to talk"),
                    ("toggle", "Toggle to talk"),
                ],
                cx,
            ))
            .when(s.choices["mode"] != "open", |d| {
                d.child(shortcut(
                    "voice",
                    if push {
                        "Hold to speak"
                    } else {
                        "Toggle microphone"
                    },
                    s,
                    cx,
                ))
                .child(hint(if push {
                    "Join muted. Release the shortcut to mute again."
                } else {
                    "Join muted. Press once to talk and again to mute."
                }))
            })
            .child(separator())
            .child(s.toggle("hotkeys", "Mute and deafen shortcuts", cx).py_1())
            .when(s.choices["hotkeys"] == true, |d| {
                d.child(shortcut("mute", "Mute / unmute", s, cx))
                    .child(shortcut("deaf", "Deafen / undeafen", s, cx))
            })
            .child(
                s.toggle(
                    "background",
                    "Global shortcuts · work in games and other apps",
                    cx,
                )
                .py_1(),
            )
            .child(hint(if s.choices["capture"].is_string() {
                "Press a key or combination now. Escape cancels."
            } else if s.choices["background"] == false {
                "Shortcuts only work when Dorham is in focus."
            } else {
                "Click a shortcut to change it. Try Caps Lock, −, * or /. Numpad keys are separate."
            }))
    }
    fn desktop_settings(&self, s: &Panel, cx: &Context<Self>) -> Div {
        let startup = s.choices["startup"].is_boolean();
        let startup_reason = s.choices["startupError"]
            .as_str()
            .unwrap_or("Start with Windows is available in the installed app.");
        let tray = self.windows.guard.tray.load(Ordering::Acquire);
        let voice = if self.rt.call.connected {
            "Connected"
        } else if self.rt.call.connecting {
            "Connecting"
        } else {
            "Idle"
        };
        let report = format!(
            "Dorham Windows {}\nLayout: {}\nRoute: {}\nRealtime: {}\nVoice: {}\nTray: {}\nDisplays: {}\nOverlay: {}\nVoice mode: {:?}",
            env!("CARGO_PKG_VERSION"),
            if self.legacy { "Legacy" } else { "Modern" },
            self.route,
            if self.rt.socket {
                "Connected"
            } else {
                "Disconnected"
            },
            voice,
            tray,
            self.windows.displays.len(),
            self.windows.prefs.overlay.enabled,
            self.windows.prefs.keys.mode
        );
        column().gap_3().flex_none()
            .child(label("CLOSE TO THE NOTIFICATION AREA"))
            .child(s.select("close",&[("call","During calls"),("always","Always"),("never","Never")],cx))
            .child(hint(if tray{"When hidden, Dorham stays connected. Right-click its tray icon to reopen, manage voice or quit."}else{"The tray icon is unavailable. Closing the window will quit Dorham."}))
            .when(startup,|d|d.child(s.toggle("startup","Start Dorham when I sign in to Windows",cx)))
            .when(!startup,|d|d.child(hint(startup_reason.to_owned())))
            .child(separator()).child(label("CONNECTION"))
            .child(row().flex_wrap().child(icon("monitor",16.,0xbfc4f2)).child(muted(self.route))
                .child(div().flex_1()).child(label(format!("Voice · {voice}"))))
            .child(row().child(chip("copy-windows-details","Copy diagnostics",false)
                .on_click(cx.listener(move|v,_,_,cx|{
                    cx.write_to_clipboard(ClipboardItem::new_string(report.clone()));
                    v.panel.notice="Diagnostics copied.".into();
                    cx.notify()
                })))
                .child(hint("No names, messages or sign-in data.").flex_1()))
    }
    fn update_settings(&self, s: &Panel, cx: &Context<Self>) -> Div {
        let state = &self.windows.updater;
        let mut d = column()
            .gap_3()
            .flex_none()
            .child(
                row()
                    .child(img(self.logo.clone()).size(px(44.)).rounded_lg())
                    .child(
                        column()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Dorham for Windows"),
                            )
                            .child(hint(format!(
                                "Version {} · 64-bit",
                                env!("CARGO_PKG_VERSION")
                            ))),
                    ),
            )
            .child(hint(state.message.clone()).text_color(rgb(if state.failed {
                0xff9fa9
            } else {
                0xbec5dc
            })));
        if !update::allowed() || state.install_pending {
            return d;
        }
        if state.ready
            && !state.failed
            && !state.interrupted
            && !state.paused
            && self.windows.prefs.auto
            && self.windows.prefs.auto_install
        {
            d = d.child(hint(
                "Close settings to start the automatic restart countdown, or install now.",
            ));
        }
        if state.job == Some(Job::Download) {
            d = d.child(
                div().h(px(5.)).rounded_full().bg(rgb(0x313442)).child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(rgb(0x8881ff))
                        .w(relative(state.progress as f32 / 100.)),
                ),
            );
        }
        if state.job.is_some() {
            d = d.child(
                button(
                    "pause-update",
                    if state.job == Some(Job::Download) {
                        "Pause download"
                    } else {
                        "Cancel"
                    },
                    false,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.windows.updater.pause(true);
                    cx.notify()
                })),
            );
        } else if !self.updates_online() {
            d = d.child(hint(
                "Reconnect to the official Dorham server to check for updates.",
            ));
        } else if state.ready && changed(s, &self.windows.prefs) {
            d = d.child(hint("Save your settings before restarting Dorham."));
        } else if self.windows_busy() {
            d = d.child(hint(
                "Updates pause during calls, transfers and pending messages.",
            ));
        } else {
            let (action, label) = if state.ready {
                (Job::Install, "Install and restart")
            } else if state.candidate.is_some() {
                (
                    Job::Download,
                    if state.progress > 0 {
                        "Resume download"
                    } else {
                        "Download update"
                    },
                )
            } else {
                (Job::Check, "Check for updates")
            };
            d = d.child(button("run-update", label, true).on_click(cx.listener(
                move |v, _, _, cx| {
                    if v.updates_online() && !v.windows_busy() {
                        if action == Job::Install {
                            if changed(&v.panel, &v.windows.prefs) {
                                return;
                            }
                            v.windows.install_panel = Some(v.panel.id.clone());
                        }
                        v.windows.updater.begin(action, v.windows.tx.clone())
                    }
                    cx.notify()
                },
            )));
        }
        d.child(separator())
            .child(s.toggle("auto", "Check and download automatically", cx))
            .when(s.choices["auto"] == true, |d| {
                d.child(s.toggle(
                    "autoInstall",
                    "Install after a 30-second countdown when idle",
                    cx,
                ))
            })
            .child(hint(
                "Dorham verifies each download. Calls and transfers pause updates.",
            ))
    }
    pub fn windows_panel(&self, d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let s = &self.panel;
        let active = text(&s.choices, "tab");
        let mut tabs = row().flex_wrap().flex_none().gap_1();
        for (key, title) in TABS {
            tabs = tabs.child(
                chip(format!("win-tab-{key}"), title, active == key).on_click(cx.listener(
                    move |v, _, _, cx| {
                        v.panel.choices["tab"] = json!(key);
                        v.panel.choices["capture"] = Value::Null;
                        v.panel.notice.clear();
                        v.panel.error.clear();
                        cx.notify()
                    },
                )),
            )
        }
        let section = match active {
            "keys" => self.shortcut_settings(s, cx),
            "updates" => self.update_settings(s, cx),
            "desktop" => self.desktop_settings(s, cx),
            _ => self.overlay_settings(s, cx),
        };
        let reset = matches!(active, "overlay" | "keys");
        let dirty = changed(s, &self.windows.prefs);
        let footer = if dirty {
            s.submit("Save changes", cx)
        } else {
            button("done-windows", "Done", true)
                .on_click(cx.listener(|v, _, w, cx| v.close_panel(w, cx)))
        };
        d.track_focus(&self.windows.shortcut_focus)
            .on_modifiers_changed(
                cx.listener(|v, event: &gpui::ModifiersChangedEvent, w, cx| {
                    // GPUI sends Caps Lock as a modifier update, never a KeyDown.
                    let s = &mut v.panel;
                    let field = text(&s.choices, "capture").to_owned();
                    if s.kind != "windows"
                        || s.choices["tab"] != "keys"
                        || !matches!(field.as_str(), "voice" | "mute" | "deaf")
                        || !w.is_window_active()
                        || s.choices["capsWhenArmed"] == event.capslock.on
                    {
                        return;
                    }
                    s.choices["capsWhenArmed"] = json!(event.capslock.on);
                    if let Some(binding) = keys::Binding::caps_lock(event.modifiers) {
                        s.choices[field] = json!(binding);
                        s.choices["capture"] = Value::Null;
                        s.error = decode(&s.choices).err().unwrap_or_default();
                        cx.stop_propagation();
                        cx.notify();
                    }
                }),
            )
            .gap_2()
            .p_3()
            .overflow_hidden()
            .child(tabs)
            .child(
                column()
                    .id(format!("windows-body-{active}"))
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(section),
            )
            .child(
                row()
                    .flex_none()
                    .when(reset, |d| {
                        d.child(
                            button(
                                "reset-desktop-tab",
                                if active == "overlay" {
                                    "Reset overlay"
                                } else {
                                    "Reset shortcuts"
                                },
                                false,
                            )
                            .py_1()
                            .on_click(cx.listener(|v, _, _, cx| {
                                let settings = &mut v.panel.choices;
                                let defaults = controls(&Preferences::default());
                                let fields: &[&str] = if settings["tab"] == "keys" {
                                    &["mode", "voice", "mute", "deaf", "hotkeys", "background"]
                                } else {
                                    &[
                                        "enabled",
                                        "layout",
                                        "avatarShape",
                                        "scale",
                                        "opacity",
                                        "speakersOnly",
                                        "position",
                                        "monitor",
                                    ]
                                };
                                for &field in fields {
                                    settings[field] = defaults[field].clone()
                                }
                                settings["capture"] = Value::Null;
                                v.panel.error.clear();
                                v.panel.notice.clear();
                                cx.notify()
                            })),
                        )
                    })
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(0x373944))
                    .child(div().flex_1())
                    .when(active == "overlay", |d| {
                        d.child(hint("Use a windowed or borderless game."))
                    })
                    .child(footer.py_1()),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{Close, Preferences, controls, decode, keys, paint};
    use serde_json::{Value, json};
    #[test]
    fn prefs_round_trip_across_all_tabs() {
        let mut prefs = Preferences::default();
        for mode in [keys::Mode::Open, keys::Mode::Push, keys::Mode::Toggle] {
            prefs.keys.mode = mode;
            prefs.keys.enabled = false;
            prefs.overlay.enabled = true;
            prefs.overlay.layout = paint::Layout::Tiles;
            prefs.overlay.avatar_shape = paint::Avatar::RoundedSquare;
            prefs.overlay.monitor = Some(2);
            prefs.close = Close::Never;
            prefs.auto = false;
            let mut value = controls(&prefs);
            value["tab"] = json!("keys");
            value["capture"] = Value::Null;
            assert_eq!(decode(&value), Ok(prefs.clone()));
        }
    }
    #[test]
    fn invalid_key_or_out_of_range_appearance_does_not_bleed_to_disk() {
        let mut value = controls(&Preferences::default());
        value["scale"] = json!(0);
        value["opacity"] = json!(192);
        value["monitor"] = json!(74);
        let normalized = decode(&value).unwrap();
        assert_eq!(normalized.overlay.scale, 75);
        assert_eq!(normalized.overlay.opacity, 100);
        assert_eq!(normalized.overlay.monitor, None);
        value["deaf"] = value["mute"].clone();
        assert!(decode(&value).is_err());
    }
}
