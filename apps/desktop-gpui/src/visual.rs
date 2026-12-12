use super::*;
use crate::call_ui::control;
use gpui_component::tooltip::Tooltip;
pub(super) fn icon(name: &'static str, sz: f32, color: u32) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(sz))
        .text_color(rgb(color))
}
pub(super) fn tool(id: &'static str, name: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(30.))
        .rounded_md()
        .flex()
        .justify_center()
        .items_center()
        .cursor_pointer()
        .hover(|d| d.bg(rgb(0x393b49)))
        .child(icon(name, 17., 0xa8adc4))
}
pub(super) fn label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0x9299ad))
        .child(text.into())
}
fn initials(s: &str) -> String {
    let parts = s
        .split_whitespace()
        .filter_map(|s| s.chars().next())
        .take(2)
        .collect::<String>();
    if parts.chars().count() > 1 {
        parts.to_uppercase()
    } else {
        s.chars().take(2).collect::<String>().to_uppercase()
    }
}
fn line() -> Div {
    div().flex_1().h(px(1.)).bg(rgb(0x30313b))
}
impl Desktop {
    pub(super) fn welcome(&self, w: &Window, cx: &Context<Self>) -> Div {
        let wide = w.viewport_size().width >= px(660.);
        let tall = w.viewport_size().height >= px(630.);
        let brand = || {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(img(self.logo.clone()).size(px(36.)))
                .child(
                    div()
                        .text_size(px(24.))
                        .font_weight(FontWeight::BOLD)
                        .child("dorham"),
                )
                .child(
                    label("BETA")
                        .border_1()
                        .border_color(rgb(0x343448))
                        .rounded_md()
                        .px_1(),
                )
        };
        let mut left = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .px(px(if w.viewport_size().width < px(860.) {
                26.
            } else {
                44.
            }))
            .py_7()
            .bg(rgb(0x191927))
            .overflow_hidden()
            .child(brand());
        let mut copy = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(label("GOOD COMPANY. GREAT CONVERSATIONS.").text_color(rgb(0xaca6ff)));
        let sz = if tall && w.viewport_size().width >= px(860.) {
            76.
        } else {
            52.
        };
        for (s, c) in [("A little", 0xf4f5fd), ("closer.", 0xa29bff)] {
            copy = copy.child(
                div()
                    .text_size(px(sz))
                    .line_height(px(sz * 0.94))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(c))
                    .child(s),
            );
        }
        copy = copy.child(
            muted("Your people, your own space.\nDrop in, catch up, and share what’s happening.")
                .line_height(px(24.)),
        );
        if tall && w.viewport_size().width >= px(810.) {
            let mut art = div()
                .relative()
                .h(px(202.))
                .w(px(332.))
                .flex()
                .items_center()
                .justify_center();
            for size in [138., 232., 316.] {
                art = art.child(
                    div()
                        .absolute()
                        .left(px(166. - size / 2.))
                        .top(px(101. - size / 2.))
                        .size(px(size))
                        .rounded_full()
                        .border_1()
                        .border_color(rgba(0xa29bff16)),
                )
            }
            for (n, x, y, size, bg, fg) in [
                ("volume-2", 120., 55., 91., 0x62599a, 0xe4dfff),
                ("message-circle", 22., 27., 50., 0x31304e, 0xc6c1fc),
                ("monitor-up", 257., 112., 57., 0x2e4543, 0x96dec4),
                ("headphones", 226., 5., 44., 0x343344, 0xe6d4a8),
            ] {
                art = art.child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .size(px(size))
                        .rounded(px(size * 0.3))
                        .bg(rgb(bg))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(n, size * 0.5, fg)),
                );
            }
            copy = copy.child(
                art.child(
                    label("●   A conversation starts here")
                        .absolute()
                        .left_7()
                        .bottom_1()
                        .bg(rgb(0x262538))
                        .rounded_md()
                        .p_2(),
                ),
            );
        }
        left = left
            .child(copy)
            .child(label("Your community, on your terms"));
        let mut form = div().flex().flex_col().w(px(355.)).max_w_full().gap_3();
        if !wide {
            form = form.child(brand());
        }
        if tall {
            form = form.child(label("●   A SPACE FOR YOUR PEOPLE").text_color(rgb(0xaba5fb)));
        }
        form = self.auth_form(form, cx);
        if tall {
            form = form.child(
                div()
                    .mt_4()
                    .pt_4()
                    .border_t_1()
                    .border_color(rgb(0x282932))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(icon("shield-check", 17., 0x9299ad))
                    .child(label("No ads. No noise.\nJust a place to be together.")),
            )
        }
        div()
            .size_full()
            .flex()
            .bg(rgb(0x101218))
            .when(wide, |d| d.child(left))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .id("auth")
                    .overflow_y_scroll()
                    .child(
                        div()
                            .min_h_full()
                            .flex()
                            .justify_center()
                            .items_center()
                            .p_6()
                            .child(form),
                    ),
            )
    }
    pub(super) fn rail(&self, cx: &Context<Self>) -> Div {
        let mut items = div()
            .id("servers")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .py_2()
            .flex()
            .flex_col()
            .items_center()
            .gap_2();
        let mut seen = std::collections::HashSet::new();
        for (i, r) in self.rooms.iter().enumerate() {
            if !seen.insert(&r.server) {
                continue;
            }
            let id = r.id.clone();
            let active = r.server == self.server;
            items = items.child(
                div()
                    .id(("space", i))
                    .size(px(46.))
                    .flex_none()
                    .rounded(px(if active || self.legacy { 15. } else { 23. }))
                    .bg(rgb(if active {
                        if self.legacy { 0x504476 } else { 0x5865f2 }
                    } else {
                        0x252731
                    }))
                    .hover(|d| d.bg(rgb(0x5865f2)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .map(|d| {
                        if let Some(picture) = self
                            .art
                            .get(r.icon.as_deref().filter(|_| !r.server.is_empty()))
                        {
                            d.child(
                                img(picture)
                                    .size_full()
                                    .object_fit(ObjectFit::Cover)
                                    .rounded(px(if active || self.legacy { 15. } else { 23. })),
                            )
                        } else {
                            d.child(if r.server.is_empty() {
                                "DM".into()
                            } else {
                                initials(&r.group)
                            })
                        }
                    })
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if !this.busy && !active {
                            this.open(id.clone(), w, cx)
                        }
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .h_full()
            .items_center()
            .w(px(72.))
            .flex_none()
            .bg(rgb(if self.legacy { 0x10121b } else { 0x111113 }))
            .py_3()
            .child(
                img(self.logo.clone())
                    .size(px(46.))
                    .rounded(px(if self.legacy { 14. } else { 23. })),
            )
            .child(div().mt_3().h(px(1.)).w(px(34.)).bg(rgb(0x30313b)))
            .child(items)
            .child(label("2.5"))
    }
    pub(super) fn channels(
        &self,
        me: &User,
        room: Option<&Room>,
        cx: &Context<Self>,
        compact: bool,
    ) -> Div {
        let legacy = self.legacy;
        let mut list = div()
            .id("channels")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_2()
            .pt(px(if legacy { 24. } else { 4. }));
        for voice in [false, true] {
            let mut first = true;
            for (idx, r) in self
                .rooms
                .iter()
                .enumerate()
                .filter(|(_, r)| r.server == self.server && r.voice == voice)
            {
                if first {
                    let text = if self.server.is_empty() {
                        "DIRECT MESSAGES"
                    } else if !voice {
                        "TEXT CHANNELS"
                    } else if legacy {
                        "VOICE LOUNGES"
                    } else {
                        "VOICE CHANNELS"
                    };
                    list = list.child(
                        div()
                            .flex()
                            .items_center()
                            .px_2()
                            .gap_1()
                            .pt_4()
                            .pb_2()
                            .child(icon("chevron-down", 12., 0x9299ad))
                            .child(label(text)),
                    );
                    first = false;
                }
                let id = r.id.clone();
                let channel = r.clone();
                let room = r.clone();
                list = list.child(
                    div()
                        .id(("channel", idx))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .px_2()
                        .h(px(if legacy { 38. } else { 34. }))
                        .rounded_md()
                        .when(r.id == self.current, |d| {
                            d.bg(rgb(if legacy { 0x2d3041 } else { 0x313135 }))
                        })
                        .hover(|d| d.bg(rgb(0x373943)))
                        .child(icon(
                            if voice {
                                "radio"
                            } else if r.server.is_empty() {
                                "message-circle"
                            } else {
                                "hash"
                            },
                            17.,
                            0xb3b6c4,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(r.title.trim_start_matches(['#', '◖', ' ']).to_string()),
                        )
                        .when(voice, |d| {
                            d.child(self.room_timer(&r.channel)).child(
                                div()
                                    .id(("channel-chat", idx))
                                    .flex()
                                    .items_center()
                                    .p_1()
                                    .rounded_sm()
                                    .hover(|d| d.bg(rgb(0x505369)))
                                    .child(icon("message-square", 14., 0x9ca1b3))
                                    .tooltip(|w, cx| Tooltip::new("Open chat").build(w, cx))
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        cx.stop_propagation();
                                        v.open(room.id.clone(), w, cx)
                                    })),
                            )
                        })
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if !v.busy {
                                if voice {
                                    v.enter_voice(&channel, w, cx)
                                } else {
                                    v.open(id.clone(), w, cx)
                                }
                            }
                        })),
                );
                if voice {
                    list = list.child(self.channel_guests(r, cx));
                }
            }
        }
        let profile = div()
            .flex()
            .items_center()
            .gap_1()
            .when(compact, |d| d.p_1().gap_0())
            .when(!compact, |d| d.p_2())
            .rounded_lg()
            .bg(rgb(if legacy { 0x151720 } else { 0x141417 }))
            .child(self.portrait(me, if compact { 26. } else { 32. }, self.rt.socket))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .pl_1()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(13.))
                            .child(me.display_name.clone()),
                    )
                    .child(
                        label(self.route)
                            .truncate()
                            .text_size(px(10.))
                            .text_color(rgb(if self.route == "Botkeep" {
                                0xffbf65
                            } else if self.route == "Offline" {
                                0xf7a2a3
                            } else {
                                0x76dfbb
                            })),
                    ),
            )
            .child(self.mic("mic", cx).when(compact, |d| d.size(px(24.))))
            .child(
                self.headphones("deafen", cx)
                    .when(compact, |d| d.size(px(24.))),
            )
            .child(
                control("settings", "settings", "Voice & audio", false)
                    .when(compact, |d| d.size(px(24.)))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.audio_preferences();
                        cx.notify()
                    })),
            );
        div()
            .flex()
            .flex_col()
            .w(px(if compact {
                212.
            } else if legacy {
                241.
            } else {
                248.
            }))
            .flex_none()
            .h_full()
            .bg(rgb(if legacy { 0x191d28 } else { 0x1a1a1e }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .border_b_1()
                    .border_color(rgb(0x30313a))
                    .h(px(if legacy { 70. } else { 48. }))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::BOLD)
                            .child(room.map(|r| r.group.clone()).unwrap_or("Dorham".into())),
                    )
                    .child(
                        tool("reload", "refresh-cw").on_click(cx.listener(|this, _, _, cx| {
                            if !this.busy {
                                this.busy = true;
                                let _ = this.tx.send(Command::Reload);
                                cx.notify()
                            }
                        })),
                    ),
            )
            .child(list)
            .child(self.call_card(cx))
            .child(div().p_2().child(profile))
    }

    pub(super) fn roster(&self) -> Stateful<Div> {
        let mut panel = div()
            .id("roster")
            .overflow_y_scroll()
            .flex_none()
            .w(px(240.))
            .h_full()
            .bg(rgb(if self.legacy { 0x191d28 } else { 0x1a1a1e }))
            .p_4()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(icon("users", 15., 0x9299ad))
                    .child(label("IN THIS SPACE")),
            );
        for online in [true, false] {
            let rows = self
                .members
                .iter()
                .filter(|m| {
                    (m.user.status != "offline" && self.rt.online.contains(&m.user.id)) == online
                })
                .collect::<Vec<_>>();
            panel = panel.child(
                label(format!(
                    "{}  —  {}",
                    if online { "ONLINE" } else { "OFFLINE" },
                    rows.len()
                ))
                .mt_6()
                .mb_3(),
            );
            for m in rows {
                panel = panel.child(
                    div()
                        .flex()
                        .py_2()
                        .items_center()
                        .gap_3()
                        .child(self.portrait(&m.user, 32., online))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().child(m.user.display_name.clone()))
                                .child(label(m.role.clone())),
                        ),
                );
            }
        }
        panel
    }
    pub(super) fn top(&self, room: Option<&Room>, cx: &Context<Self>, width: Pixels) -> Div {
        let r = room.map(|r| r.title.clone()).unwrap_or("Messages".into());
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(if self.legacy { 70. } else { 48. }))
            .px_4()
            .gap_3()
            .border_b_1()
            .border_color(rgb(0x33343e))
            .bg(rgb(if self.legacy { 0x252a38 } else { 0x202126 }))
            .child(icon(
                if room.is_some_and(|r| r.voice) {
                    "radio"
                } else if room.is_some_and(|r| r.server.is_empty()) {
                    "message-circle"
                } else {
                    "hash"
                },
                18.,
                0x979bab,
            ))
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .child(r.trim_start_matches(['#', '◖', ' ']).to_owned()),
            )
            .when(
                self.snapshot.direct_calls
                    && room.is_some_and(|r| r.server.is_empty() && r.writable),
                |d| {
                    d.child(control("direct", "phone", "Start a call", false).on_click(
                        cx.listener(|v, _, _, _| {
                            v.rpc(
                                "direct",
                                "dm:call",
                                serde_json::json!({"action":"start","conversationId":v.current}),
                            )
                        }),
                    ))
                },
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(width >= px(950.), |d| {
                        d.child(label("A little conversation goes a long way."))
                    }),
            )
            .child(
                div()
                    .id("layout")
                    .cursor_pointer()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(0x3a3b46))
                    .px_2()
                    .py_1()
                    .hover(|d| d.bg(rgb(0x343542)))
                    .child(if self.legacy {
                        "Discord layout"
                    } else {
                        "Legacy layout"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.legacy = !this.legacy;
                        placement::save_mode(this.legacy);
                        cx.notify()
                    })),
            )
            .when(width >= px(1080.) && !self.server.is_empty(), |d| {
                d.child(
                    tool("members", "panel-right").on_click(cx.listener(|this, _, _, cx| {
                        this.show_members = !this.show_members;
                        cx.notify()
                    })),
                )
            })
    }
    pub(super) fn intro(&self, room: &Room) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .pt_5()
            .pb_4()
            .child(
                div()
                    .size(px(if self.legacy { 58. } else { 68. }))
                    .rounded(px(if self.legacy { 16. } else { 34. }))
                    .bg(rgb(if self.legacy { 0x323548 } else { 0x27282f }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(
                        if room.voice { "radio" } else { "hash" },
                        32.,
                        0xdfe0f8,
                    )),
            )
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .child(format!("Welcome to {}", room.title.replace("#  ", "#"))),
            )
            .child(div().child("This is where your conversation begins. Make yourself at home."))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .my_4()
                    .child(line())
                    .child(label("THE START OF SOMETHING GOOD").text_size(px(8.)))
                    .child(line()),
            )
    }
    pub(super) fn compose(&self, cx: &Context<Self>) -> Div {
        let input = div()
            .flex()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .rounded_lg()
            .border_1()
            .border_color(rgb(0x393a45))
            .bg(rgb(if self.legacy { 0x161924 } else { 0x25262e }))
            .when(!self.snapshot.me.guest, |d| {
                d.child(
                    tool("attach", "plus")
                        .rounded_full()
                        .bg(rgb(0x434658))
                        .on_click(cx.listener(|v, _, _, cx| v.choose_files(cx))),
                )
            })
            .child(div().min_w_0().flex_1().child(self.chat_input(cx)))
            .child(
                tool("send", "send")
                    .bg(rgb(if self.files.pending(&self.current) {
                        0x454451
                    } else {
                        0x57579d
                    }))
                    .on_click(cx.listener(|this, _, w, cx| this.send(w, cx))),
            );
        div()
            .px_4()
            .pb_3()
            .when(!self.snapshot.me.guest, |d| d.child(self.transfers_bar(cx)))
            .child(input)
            .child(
                div()
                    .mt_1()
                    .flex()
                    .justify_between()
                    .child(label("Enter to send · Shift + Enter for a new line"))
                    .child(label("Your conversation, your space")),
            )
    }
}
