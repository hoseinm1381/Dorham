use super::*;
use super::{
    account::Prompt,
    visual::{icon, label},
    voice::Action,
};
use gpui_component::tooltip::Tooltip;
use serde_json::{Value, json};
use std::collections::HashSet;
pub(super) fn control(
    id: &'static str,
    symbol: &'static str,
    tip: &'static str,
    active: bool,
) -> Stateful<Div> {
    surface_control(id, symbol, tip, active, false)
}
pub(super) fn surface_control(
    id: &'static str,
    symbol: &'static str,
    tip: &'static str,
    active: bool,
    light: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(30.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .cursor_pointer()
        .hover(move |d| d.bg(rgb(if light && !active { 0xd7dbe3 } else { 0x3e404a })))
        .when(active, |d| d.bg(rgb(0x462429)))
        .child(icon(
            symbol,
            16.,
            if active {
                0xff747c
            } else if light {
                0x505664
            } else {
                0xb3b6c4
            },
        ))
        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
}
fn clock(start: i64) -> String {
    let seconds = (vault::now() - start).max(0) / 1000;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}
fn rows(n: usize, w: f32, h: f32) -> Vec<usize> {
    if n == 0 {
        return vec![];
    }
    let mut best = (f32::INFINITY, vec![n]);
    for count in 1..=n {
        let r: Vec<_> = (0..count)
            .map(|i| n / count + usize::from(i < n % count))
            .collect();
        let cost = r
            .iter()
            .map(|&k| {
                let ratio = w / (k as f32) / (h / (count as f32)).max(1.);
                let d = (ratio / 1.53).max(0.01).ln();
                d * d * k as f32
            })
            .sum::<f32>();
        if cost < best.0 {
            best = (cost, r);
        }
    }
    best.1
}
impl Desktop {
    pub fn voice_members(&self, room: &Value) -> Vec<(User, Value)> {
        room["members"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| Some((serde_json::from_value(m["user"].clone()).ok()?, m.clone())))
            .collect()
    }
    pub fn directory(&self, id: &str) -> Option<&Value> {
        if self.rt.call.channel == id && self.rt.call.room.is_object() {
            Some(&self.rt.call.room)
        } else {
            self.rt.directory.iter().find(|r| r["channelId"] == id)
        }
    }
    pub fn enter_voice(&mut self, room: &Room, w: &mut Window, cx: &mut Context<Self>) {
        if self.rt.call.channel != room.channel {
            if !self.rt.socket {
                self.error = self
                    .tr("Reconnecting to voice. Please try again in a moment.")
                    .into();
                cx.notify();
                return;
            }
            if self.rt.transfer["channelId"] == room.channel {
                self.rt.prompt = Some(Prompt::Transfer(self.rt.transfer.clone()));
                cx.notify();
                return;
            }
            if self.rt.call.active() {
                self.rt.prompt = Some(Prompt::Switch(room.channel.clone()));
                cx.notify();
                return;
            }
            self.action(Action::Join(room.channel.clone(), None));
            self.rt.last_voice = Some(room.channel.clone());
        }
        if self.current != room.id {
            self.open(room.id.clone(), w, cx)
        }
        self.rt.stage = true;
        self.rt.chat = false;
        self.error.clear();
        cx.notify()
    }
    pub fn listen(&mut self, muted: bool, deaf: bool, confirmed: bool) {
        if self.windows_blocks_unmute(muted) {
            self.error = self.tr("Hold your push-to-talk shortcut to speak.").into();
            return;
        }
        if self.rt.call.restricted && !muted {
            self.error = self.tr("Your microphone is muted by a moderator.").into();
            return;
        }
        if self.rt.call.silenced && !deaf {
            self.error = self.tr("You were deafened by a moderator.").into();
            return;
        }
        if !muted && deaf && !confirmed {
            self.rt.prompt = Some(Prompt::Deaf);
            return;
        }
        self.action(Action::Controls {
            muted,
            deaf,
            confirmed,
        });
    }
    pub fn leave_voice(&mut self) {
        self.rt.stage = false;
        self.rt.focus.clear();
        self.rt.last_voice = None;
        self.action(Action::Leave)
    }
    pub fn audio_preferences(&mut self) {
        self.rt.devices = sound::devices();
        self.rt.prompt = Some(Prompt::Audio)
    }
    pub fn mic(&self, id: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        let c = &self.rt.call;
        control(
            id,
            if c.muted() { "mic-off" } else { "mic" },
            self.tr(if c.muted() { "Unmute" } else { "Mute" }),
            c.muted(),
        )
        .on_click(cx.listener(|v, _, _, cx| {
            v.listen(!v.rt.call.muted(), v.rt.call.deaf(), false);
            cx.notify()
        }))
    }
    pub fn headphones(&self, id: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        let c = &self.rt.call;
        control(
            id,
            if c.deaf() {
                "headphone-off"
            } else {
                "headphones"
            },
            self.tr(if c.deaf() { "Undeafen" } else { "Deafen" }),
            c.deaf(),
        )
        .on_click(cx.listener(|v, _, _, cx| {
            let deaf = !v.rt.call.deaf();
            v.listen(deaf || v.rt.call.muted(), deaf, false);
            cx.notify()
        }))
    }
    pub fn call_card(&self, cx: &Context<Self>) -> Div {
        let c = &self.rt.call;
        let mut d = div()
            .flex()
            .flex_none()
            .flex_col()
            .mx_2()
            .rounded_lg()
            .bg(rgb(0x15161a))
            .text_color(rgb(0xf1f2fa));
        if c.active() || c.connecting {
            let room = self
                .rooms
                .iter()
                .find(|r| r.voice && r.channel == c.channel);
            let name = room
                .map(|r| format!("{} / {}", r.title.trim_start_matches(['◖', ' ']), r.group))
                .unwrap_or_else(|| {
                    c.dm["peerName"]
                        .as_str()
                        .unwrap_or(self.tr("Joining…"))
                        .to_owned()
                });
            let connected = c.connected && self.rt.socket;
            let col = if connected { 0x4fde9f } else { 0xf6c978 };
            d = d.child(
                div()
                    .flex()
                    .p_2()
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .id("return-call")
                            .min_w_0()
                            .flex_1()
                            .cursor_pointer()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(icon("radio", 15., col))
                                    .child(
                                        label(self.tr(if connected {
                                            "Voice connected"
                                        } else if c.connected {
                                            "Reconnecting…"
                                        } else {
                                            "Connecting…"
                                        }))
                                        .text_color(rgb(col))
                                        .text_size(px(13.)),
                                    ),
                            )
                            .child(label(name).truncate())
                            .on_click(cx.listener(|v, _, w, cx| {
                                if let Some(r) = v
                                    .rooms
                                    .iter()
                                    .find(|r| r.voice && r.channel == v.rt.call.channel)
                                    .cloned()
                                {
                                    v.enter_voice(&r, w, cx);
                                } else if let Some(id) = v.rt.call.dm["conversationId"].as_str() {
                                    v.open(id.to_owned(), w, cx)
                                }
                            })),
                    )
                    .child(
                        control("end-call", "phone-off", self.tr("Disconnect"), true).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.leave_voice();
                                cx.notify()
                            }),
                        ),
                    ),
            );
            if c.connected && !c.channel.is_empty() {
                if self.rt.sending.is_some() {
                    d = d.child(self.stream_status(cx))
                }
                d = d.child(self.sharing_controls(cx));
            }
        } else if c.dm.is_object() {
            let incoming = c.dm["phase"] == "incoming";
            d = d.child(
                div()
                    .p_2()
                    .child(label(self.tr(if incoming {
                        "INCOMING CALL"
                    } else {
                        "CALLING…"
                    })))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(c.dm["peerName"].as_str().unwrap_or("Dorham").to_owned()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .mt_2()
                            .when(incoming, |d| {
                                d.child(
                                    button("answer", self.tr("Answer"), true)
                                        .bg(rgb(0x197e59))
                                        .on_click(cx.listener(|v, _, _, _| {
                                            v.rpc(
                                                "direct",
                                                "dm:call",
                                                json!({"action":"accept","id":v.rt.call.dm["id"]}),
                                            )
                                        })),
                                )
                            })
                            .child(
                                button(
                                    "decline",
                                    self.tr(if incoming { "Decline" } else { "Cancel" }),
                                    false,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.leave_voice();
                                        cx.notify()
                                    },
                                )),
                            ),
                    ),
            );
        } else if self.rt.transfer.is_object() {
            d = d.child(
                button("transfer", self.tr("Move call here"), true).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.rt.prompt = Some(Prompt::Transfer(v.rt.transfer.clone()));
                        cx.notify()
                    },
                )),
            );
        }
        if !c.mic_error.is_empty() {
            d = d.child(
                div()
                    .flex()
                    .p_2()
                    .items_center()
                    .child(
                        label(self.tr_diagnostic(&c.mic_error))
                            .flex_1()
                            .text_color(rgb(0xff9a99)),
                    )
                    .child(
                        control(
                            "mic-help",
                            "circle-question-mark",
                            self.tr("Microphone help"),
                            true,
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.rt.prompt = Some(Prompt::Help);
                            cx.notify()
                        })),
                    ),
            );
        }
        d
    }
    pub fn channel_guests(&self, r: &Room, cx: &Context<Self>) -> Div {
        let palette = self.palette();
        let mut d = div().flex().flex_col().pl_5().pr_1();
        let Some(room) = self.directory(&r.channel) else {
            return d;
        };
        let users = self.voice_members(room);
        for (person, m) in users {
            if person.id == "dorham-music" {
                d = d.child(self.music_guest(r, &m, cx));
                continue;
            }
            let muted = m["muted"] == true || m["serverMuted"] == true;
            let deaf = m["deafened"] == true || m["serverDeafened"] == true;
            let live = room["sharingUserIds"]
                .as_array()
                .is_some_and(|ids| ids.iter().any(|a| a == &person.id))
                || room["shares"]
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|a| a["userId"] == person.id));
            let speaking = self.rt.call.speakers.contains(&person.id);
            let profile = person.clone();
            let guest = person.id.clone();
            let ch = r.clone();
            d = d.child(
                div()
                    .id(SharedString::from(format!(
                        "guest-{}-{}",
                        r.channel, person.id
                    )))
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(30.))
                    .rounded_md()
                    .px_1()
                    .cursor_pointer()
                    .hover(move |d| {
                        d.bg(rgb(if palette.light {
                            palette.active
                        } else {
                            0x323340
                        }))
                    })
                    .child(
                        self.portrait(&person, 22., false)
                            .when(speaking, |d| d.border_2().border_color(rgb(0x34cd80))),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(rgb(if palette.light {
                                if speaking { 0x126544 } else { palette.muted }
                            } else if speaking {
                                0xecfff6
                            } else {
                                0xb2b4c6
                            }))
                            .child(person.display_name),
                    )
                    .when(live, |d| {
                        d.child(
                            label(self.tr("LIVE"))
                                .px_1()
                                .rounded_sm()
                                .bg(rgb(0xc22e40))
                                .text_color(rgb(0xffffff))
                                .text_size(px(9.)),
                        )
                    })
                    .when(muted || deaf, |d| {
                        d.child(icon(
                            if deaf { "headphone-off" } else { "mic-off" },
                            14.,
                            if palette.light {
                                palette.muted
                            } else {
                                0x969aad
                            },
                        ))
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |v, _, w, cx| v.profile(&profile, w, cx)),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.enter_voice(&ch, w, cx);
                        if v.rt.stage {
                            v.rt.focus = guest.clone()
                        }
                    })),
            );
        }
        d
    }
    pub fn room_timer(&self, id: &str) -> Div {
        let mut d = div();
        if let Some(start) = self
            .directory(id)
            .and_then(|r| r["startedAt"].as_i64())
            .filter(|n| *n > 0)
        {
            d = d.child(
                label(clock(start))
                    .text_color(rgb(if self.palette().light {
                        0x116c49
                    } else {
                        0x66ce9a
                    }))
                    .text_size(px(10.)),
            );
        }
        d
    }
    fn tile(&self, user: User, state: &Value, sz: f32, cx: &Context<Self>) -> Stateful<Div> {
        if let Some(share) = self.rt.call.room["shares"]
            .as_array()
            .and_then(|a| a.iter().find(|s| s["userId"] == user.id))
        {
            return self.stream_tile(&user, share, sz <= 36., cx);
        }
        let who = user.id.clone();
        let talking = self.rt.call.speakers.contains(&who);
        let muted = if self.snapshot.me.id == who {
            self.rt.call.muted()
        } else {
            state["muted"] == true || state["serverMuted"] == true
        };
        let deaf = if self.snapshot.me.id == who {
            self.rt.call.deaf()
        } else {
            state["deafened"] == true || state["serverDeafened"] == true
        };
        let hue = if self.legacy { 0x242a3a } else { 0x232633 };
        div()
            .id(SharedString::from(format!("tile-{who}")))
            .relative()
            .min_w_0()
            .min_h_0()
            .flex_1()
            .h_full()
            .rounded_lg()
            .overflow_hidden()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgb(hue))
            .cursor_pointer()
            .border_2()
            .border_color(if talking {
                rgb(0x43b581).into()
            } else {
                rgba(0x00000000)
            })
            .hover(|d| d.bg(rgb(0x282c3a)))
            .child(self.portrait(&user, sz, false))
            .child(
                div()
                    .absolute()
                    .bottom_2()
                    .left_2()
                    .max_w_full()
                    .bg(rgba(0x101117cc))
                    .rounded_md()
                    .py_1()
                    .px_2()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(user.display_name),
                    )
                    .when(muted, |d| d.child(icon("mic-off", 13., 0xdfe0e7)))
                    .when(deaf, |d| d.child(icon("headphone-off", 13., 0xff7373))),
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.rt.focus = if v.rt.focus == who {
                    String::new()
                } else {
                    who.clone()
                };
                cx.notify()
            }))
    }
    pub fn stage(
        &self,
        room: Option<&Room>,
        width: Pixels,
        height: Pixels,
        cx: &Context<Self>,
    ) -> Div {
        let condition = &self.rt.call;
        let side = if self.screens.expanded {
            0.
        } else if width < px(860.) {
            306.
        } else if width >= px(1080.) && self.show_members {
            588.
        } else {
            344.
        };
        let w = (f32::from(width) - side).max(168.);
        let h = (f32::from(height) - if self.screens.expanded { 64. } else { 118. }).max(122.);
        let chat = self.rt.chat && !self.screens.expanded;
        let h = if chat { (h * 0.4).max(102.) } else { h };
        let mut stage = div()
            .flex()
            .flex_col()
            .min_h_0()
            .gap_2()
            .px_3()
            .py_2()
            .bg(rgb(0x0d0e11))
            .text_color(rgb(0xf1f2fa));
        stage = if chat {
            stage.flex_none().h(px(h + 49.))
        } else {
            stage.flex_1()
        };
        let mut people = self.voice_members(&condition.room);
        if people.is_empty()
            && let Some(me) = &self.me
        {
            people.push((me.clone(), Value::Null))
        }
        people.sort_by_key(|(u, _)| {
            !condition.room["shares"]
                .as_array()
                .is_some_and(|a| a.iter().any(|s| s["userId"] == u.id))
        });
        let selected = people.iter().position(|(u, _)| u.id == self.rt.focus);
        if let Some(i) = selected
            && people.len() > 1
        {
            let (user, m) = people.remove(i);
            let mut strip = div()
                .id("filmstrip")
                .flex()
                .gap_2()
                .w_full()
                .h(px((h * 0.22).clamp(50., 110.)))
                .overflow_x_scroll();
            for (p, s) in people {
                strip = strip.child(self.tile(p, &s, 36., cx).w(px(144.)).flex_none())
            }
            stage = stage
                .child(self.tile(user, &m, (h * 0.24).clamp(34., 108.), cx))
                .when(!self.screens.hidden_strip && h > 175., |d| d.child(strip));
        } else {
            let layout = rows(people.len(), w, h);
            let sz = (h / layout.len().max(1) as f32 * 0.34)
                .min(w / layout[0] as f32 * 0.45)
                .clamp(18., 76.);
            let mut it = people.into_iter();
            for count in layout {
                let mut row = div().flex().flex_1().min_h_0().gap_2();
                for (u, m) in it.by_ref().take(count) {
                    row = row.child(self.tile(u, &m, sz, cx));
                }
                stage = stage.child(row);
            }
        }
        let title = self.tr(if condition.connected {
            "Connected"
        } else {
            "Connecting…"
        });
        let mut tools = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(div().min_w_0().flex_1().truncate().child(label(format!(
                "{title}  ·  {}",
                room.map_or(self.tr("Voice"), |r| r.title.trim_start_matches(['◖', ' ']))
            ))))
            .child(self.mic("stage-mic", cx))
            .child(self.headphones("stage-deaf", cx));
        if !self.rt.focus.is_empty()
            && condition.room["members"]
                .as_array()
                .is_some_and(|a| a.len() > 1)
        {
            if w > 390. {
                tools = tools.child(
                    control(
                        "strip",
                        "gallery-horizontal-end",
                        self.tr("Toggle participants"),
                        false,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.screens.hidden_strip = !v.screens.hidden_strip;
                        cx.notify()
                    })),
                )
            }

            tools = tools.child(
                control("grid", "layout-grid", self.tr("Grid view"), false).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.rt.focus.clear();
                        cx.notify()
                    },
                )),
            );
        }
        if !self.screens.expanded && w < 460. {
            tools = tools.gap_1()
        }
        tools = tools.child(
            control(
                "maximize-call",
                if self.screens.expanded {
                    "minimize-2"
                } else {
                    "maximize-2"
                },
                self.tr("Toggle expanded view"),
                false,
            )
            .on_click(cx.listener(|v, _, w, cx| {
                v.expand_screen(w, false);
                cx.notify()
            })),
        );
        if w > 425. {
            tools = tools.child(
                control(
                    "fullscreen-call",
                    if self.screens.full {
                        "minimize"
                    } else {
                        "maximize"
                    },
                    self.tr("Full screen"),
                    false,
                )
                .on_click(cx.listener(|v, _, w, cx| {
                    v.expand_screen(w, true);
                    cx.notify()
                })),
            )
        }
        stage.child(
            tools
                .child(
                    control(
                        "call-chat",
                        "message-square",
                        self.tr(if self.rt.chat {
                            "Hide chat"
                        } else {
                            "Show chat"
                        }),
                        false,
                    )
                    .when(self.rt.chat, |d| d.bg(rgb(0x4c5198)))
                    .on_click(cx.listener(|v, _, w, cx| {
                        if v.screens.expanded {
                            v.expand_screen(w, false);
                            v.rt.chat = false;
                        }
                        v.rt.chat = !v.rt.chat;
                        cx.notify()
                    })),
                )
                .child(
                    control(
                        "compact-call",
                        "panel-top-close",
                        self.tr("Minimize call"),
                        false,
                    )
                    .on_click(cx.listener(|v, _, w, cx| {
                        if v.screens.expanded {
                            v.expand_screen(w, false)
                        }
                        v.rt.stage = false;
                        cx.notify()
                    })),
                )
                .child(
                    control("disconnect", "phone-off", self.tr("Disconnect"), true).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.leave_voice();
                            cx.notify()
                        }),
                    ),
                ),
        )
    }
    fn audio_form(&self, cx: &Context<Self>) -> Div {
        let mut form = div().flex().flex_col().gap_2();
        let s = &self.rt.settings;
        for (input, devices, current, title) in [
            (true, &self.rt.devices.inputs, &s.input, "Microphone"),
            (false, &self.rt.devices.outputs, &s.output, "Speakers"),
        ] {
            form = form.child(label(self.tr(title)));
            if input && self.rt.call.connected {
                let peak = if self.rt.call.muted() {
                    0
                } else {
                    self.rt.peak
                };
                let mut bars = widgets::row().gap(px(2.)).flex_1();
                for i in 0..28 {
                    let color = if i * 100 >= peak * 28 {
                        0x3c404b
                    } else if i > 24 {
                        0xe78b82
                    } else if i > 18 {
                        0xead270
                    } else {
                        0x60d6af
                    };
                    bars = bars.child(div().flex_1().h(px(9.)).rounded_sm().bg(rgb(color)));
                }
                form = form.child(widgets::row().child(bars).child(label(
                    if self.rt.call.muted() {
                        self.tr("Muted").into()
                    } else {
                        format!("{peak}%")
                    },
                )));
            }
            let mut seen = HashSet::new();
            for (idx, name) in std::iter::once(String::new())
                .chain(devices.iter().cloned())
                .enumerate()
            {
                if !seen.insert(name.clone()) {
                    continue;
                }
                let active = &name == current;
                form = form.child(
                    div()
                        .id((if input { "in-dev" } else { "out-dev" }, idx))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .gap_2()
                        .p_2()
                        .rounded_md()
                        .bg(rgb(if active { 0x353853 } else { 0x21232a }))
                        .hover(|d| d.bg(rgb(0x3c3e4c)))
                        .child(icon(
                            if active { "circle-check" } else { "circle" },
                            15.,
                            if active { 0x9ca5fc } else { 0x999dab },
                        ))
                        .child(div().truncate().child(if name.is_empty() {
                            self.tr("Windows default").into()
                        } else {
                            name.clone()
                        }))
                        .on_click(cx.listener(move |v, _, _, cx| {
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
        for (i, (title, n)) in [
            ("Input gain", s.gain),
            ("Output volume", s.volume),
            ("Voice activation threshold", s.sensitivity),
        ]
        .into_iter()
        .enumerate()
        {
            let mut row = div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().child(self.tr(title)))
                .child(label(format!("{n}%")));
            for up in [false, true] {
                row = row.child(
                    div()
                        .id((if up { "up" } else { "down" }, i))
                        .size(px(30.))
                        .rounded_md()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .bg(rgb(0x383b4a))
                        .child(icon(if up { "plus" } else { "minus" }, 14., 0xe9ebfc))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            let s = &mut v.rt.settings;
                            let n = match i {
                                0 => &mut s.gain,
                                1 => &mut s.volume,
                                _ => &mut s.sensitivity,
                            };
                            let step = if i == 2 { 1 } else { 5 };
                            *n = if up {
                                (*n + step).min(if i == 2 { 100 } else { 200 })
                            } else {
                                n.saturating_sub(step)
                            };
                            v.configure_audio();
                            v.save_local(cx);
                            cx.notify()
                        })),
                );
            }
            form = form.child(row)
        }
        for (i, (name, on)) in [
            ("Echo cancellation", s.echo),
            ("Noise suppression", s.suppress),
            ("Automatic input level", s.automatic),
            ("Voice activation threshold", s.gate),
        ]
        .into_iter()
        .enumerate()
        {
            form = form.child(
                div()
                    .id(("sound-option", i))
                    .flex()
                    .items_center()
                    .justify_between()
                    .py_1()
                    .cursor_pointer()
                    .child(self.tr(name))
                    .child(icon(
                        if on { "toggle-right" } else { "toggle-left" },
                        24.,
                        if on { 0x8894ff } else { 0x9b9fad },
                    ))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let s = &mut v.rt.settings;
                        let x = match i {
                            0 => &mut s.echo,
                            1 => &mut s.suppress,
                            2 => &mut s.automatic,
                            _ => &mut s.gate,
                        };
                        *x = !*x;
                        v.configure_audio();
                        v.save_local(cx);
                        cx.notify()
                    })),
            );
        }
        form
    }
    pub fn call_prompt(&self, cx: &Context<Self>) -> Stateful<Div> {
        let kind = self.rt.prompt.as_ref().unwrap();
        let (title, details, apply) = match kind {
            Prompt::Deaf => (
                "Speak while deafened?",
                "People in the room will hear you, but you won’t hear them. Your microphone stays muted until you agree.",
                "Enable microphone",
            ),
            Prompt::Help => (
                "Microphone help",
                "Open Windows Settings → Privacy & security → Microphone. Enable microphone access and desktop app access. In System → Sound, verify the input level and check that the correct device is enabled. Close apps using exclusive mode, then reselect your device in Dorham.",
                "Audio settings",
            ),
            Prompt::Audio => (
                "Voice & audio",
                "Select a device or use your Windows defaults. Changes apply immediately.",
                "Done",
            ),
            Prompt::Logout => (
                "Sign out of Dorham?",
                "This will remove your saved sign-in on this device.",
                "Sign out",
            ),
            Prompt::Transfer(_) => (
                "Move call here?",
                "Your other device will disconnect from the call. Your microphone and headphone preferences will follow you.",
                "Move call here",
            ),
            Prompt::Switch(_) => (
                "Switch voice channels?",
                "You will leave the current conversation and join the selected voice channel.",
                "Switch channel",
            ),
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(px(21.))
                    .font_weight(FontWeight::BOLD)
                    .child(self.tr(title)),
            )
            .child(muted(self.tr(details)));
        if matches!(kind, Prompt::Audio) {
            body = body.child(self.audio_form(cx)).child(
                button("logout", self.tr("Sign out"), false).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.rt.prompt = Some(Prompt::Logout);
                        cx.notify()
                    },
                )),
            );
        }
        let footer = div()
            .flex()
            .items_center()
            .gap_2()
            .justify_end()
            .when(!matches!(kind, Prompt::Audio), |d| {
                d.child(
                    button("cancel", self.tr("Cancel"), false).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.rt.prompt = None;
                            cx.notify()
                        },
                    )),
                )
            })
            .child(
                button("confirm", self.tr(apply), true).on_click(cx.listener(|v, _, w, cx| {
                    match v.rt.prompt.take() {
                        Some(Prompt::Deaf) => v.listen(false, true, true),
                        Some(Prompt::Logout) => {
                            v.busy = true;
                            let _ = v.tx.send(Command::Logout);
                        }
                        Some(Prompt::Help) => v.audio_preferences(),
                        Some(p @ (Prompt::Transfer(_) | Prompt::Switch(_))) => {
                            let (id, t) = match p {
                                Prompt::Transfer(t) => (
                                    t["channelId"].as_str().unwrap_or_default().to_owned(),
                                    Some(t),
                                ),
                                Prompt::Switch(id) => (id, None),
                                _ => unreachable!(),
                            };
                            if let Some(r) =
                                v.rooms.iter().find(|r| r.voice && r.channel == id).cloned()
                            {
                                v.open(r.id, w, cx);
                                v.rt.stage = true;
                                v.rt.chat = false;
                                v.rt.last_voice = Some(id.clone());
                                v.action(Action::Join(id, t));
                            }
                        }
                        _ => {}
                    }
                    cx.notify()
                })),
            );
        div()
            .id("call-confirm")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x070810b0))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                div()
                    .w(px(466.))
                    .max_h_full()
                    .rounded_xl()
                    .bg(rgb(0x1c1e26))
                    .text_color(rgb(0xf1f2fa))
                    .border_1()
                    .border_color(rgb(0x393c47))
                    .flex()
                    .flex_col()
                    .p_5()
                    .gap_4()
                    .child(
                        div()
                            .id("confirm-scroll")
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .child(footer),
            )
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn grid_uses_all_available_rows() {
        for n in 1..=24 {
            for width in [320., 720., 1440., 2300.] {
                for height in [170., 600., 910.] {
                    let r = super::rows(n, width, height);
                    assert_eq!(r.iter().sum::<usize>(), n);
                    assert!(!r.contains(&0));
                    assert!(r[0] - r.last().unwrap() <= 1);
                }
            }
        }
    }
}
