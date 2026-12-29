use super::*;
use crate::call_ui::{control, surface_control};
use gpui_component::tooltip::Tooltip;
pub(super) fn icon(name: &'static str, sz: f32, color: u32) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(sz))
        .text_color(rgb(color))
}
fn tool(id: &'static str, name: &'static str, tip: &'static str, light: bool) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(30.))
        .rounded_md()
        .flex()
        .justify_center()
        .items_center()
        .cursor_pointer()
        .hover(move |d| d.bg(rgb(if light { 0xd7dbe3 } else { 0x393b49 })))
        .child(icon(
            name,
            17.,
            if light {
                0x505664
            } else if id == "send" {
                0xf1f2fa
            } else {
                0xa8adc4
            },
        ))
        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
}
pub(super) fn label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0x9299ad))
        .child(text.into())
}
pub(super) fn initials(s: &str) -> String {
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
        let wide = w.viewport_size().width >= px(632.);
        let compact = w.viewport_size().width < px(735.) || w.viewport_size().height < px(462.);
        let tall = w.viewport_size().height >= px(630.);
        let room_for_art = w.viewport_size().height >= px(428.) && wide;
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
                    label(self.tr("BETA"))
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
            .px(px(if compact {
                18.
            } else if w.viewport_size().width < px(860.) {
                26.
            } else {
                44.
            }))
            .py(px(if compact { 17. } else { 28. }))
            .bg(rgb(0x191927))
            .overflow_hidden()
            .child(brand());
        let mut copy =
            div().flex().flex_col().gap_3().child(
                label(self.tr("GOOD COMPANY. GREAT CONVERSATIONS.")).text_color(rgb(0xaca6ff)),
            );
        let sz = if compact {
            43.
        } else if tall && w.viewport_size().width >= px(860.) {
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
                    .child(self.tr(s)),
            );
        }
        copy = copy.child(
            muted(format!(
                "{}\n{}",
                self.tr("Your people, your own space."),
                self.tr("Drop in, catch up, and share what’s happening.")
            ))
            .line_height(px(24.)),
        );
        if room_for_art {
            let scale = if compact {
                0.40
            } else if tall && w.viewport_size().width >= px(810.) {
                1.
            } else if w.viewport_size().height >= px(550.) {
                0.72
            } else {
                0.50
            };
            let mut art = div()
                .relative()
                .h(px(202. * scale))
                .w(px(332. * scale))
                .flex_none()
                .flex()
                .items_center()
                .justify_center();
            for size in [138., 232., 316.] {
                art = art.child(
                    div()
                        .absolute()
                        .left(px((166. - size / 2.) * scale))
                        .top(px((101. - size / 2.) * scale))
                        .size(px(size * scale))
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
                        .left(px(x * scale))
                        .top(px(y * scale))
                        .size(px(size * scale))
                        .rounded(px(size * scale * 0.3))
                        .bg(rgb(bg))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(n, size * scale * 0.5, fg)),
                );
            }
            copy = copy.child(art.when(scale >= 0.95, |a| {
                a.child(
                    label(format!("●   {}", self.tr("A conversation starts here")))
                        .absolute()
                        .left_7()
                        .bottom_1()
                        .bg(rgb(0x262538))
                        .rounded_md()
                        .p_2(),
                )
            }));
        }
        left = left.child(copy).child(
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(icon("shield-check", 15., 0x9299ad))
                .child(label(self.tr("Your community, on your terms")))
                .when(w.viewport_size().width >= px(1060.), |d| {
                    d.child(div().flex_1())
                        .child(label(self.tr("Text · Voice · Shared screens")))
                }),
        );
        let mut form = div()
            .flex()
            .flex_col()
            .w(px(355.))
            .max_w_full()
            .gap(px(if compact { 8. } else { 12. }));
        if !wide {
            form = form.child(brand());
        }
        if tall {
            form = form.child(
                label(format!("●   {}", self.tr("A SPACE FOR YOUR PEOPLE")))
                    .text_color(rgb(0xaba5fb)),
            );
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
                    .child(label(format!(
                        "{}\n{}",
                        self.tr("No ads. No noise."),
                        self.tr("Just a place to be together.")
                    ))),
            )
        }
        div()
            .size_full()
            .flex()
            .bg(rgb(0x101218))
            .text_color(rgb(0xf1f2fa))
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
                            .p(px(if compact { 14. } else { 24. }))
                            .child(form),
                    ),
            )
    }
    pub(super) fn channels(
        &self,
        me: &User,
        _room: Option<&Room>,
        cx: &Context<Self>,
        compact: bool,
    ) -> Div {
        let legacy = self.legacy;
        let list = self.sidebar_list(cx);
        let profile = div()
            .flex()
            .items_center()
            .gap_1()
            .when(compact, |d| d.p_1().gap_0())
            .when(!compact, |d| d.p_2())
            .rounded_lg()
            .bg(rgb(if legacy { 0x151720 } else { 0x141417 }))
            .when(self.palette().light, |d| d.text_color(rgb(0xf1f2fa)))
            .child(
                self.person_button(me, "own-profile", cx)
                    .child(self.portrait(me, if compact { 26. } else { 32. }, self.rt.socket)),
            )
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
                    .child(self.connection_link(cx)),
            )
            .child(self.mic("mic", cx).when(compact, |d| d.size(px(24.))))
            .child(
                self.headphones("deafen", cx)
                    .when(compact, |d| d.size(px(24.))),
            )
            .child(
                control("settings", "settings", self.tr("Settings"), false)
                    .when(compact, |d| d.size(px(24.)))
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.open_panel("settings", serde_json::Value::Null, w, cx);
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
            .bg(rgb(self.palette().side))
            .child(self.space_header(cx))
            .child(list)
            .child(self.call_card(cx))
            .child(div().p_2().child(profile))
    }

    pub(super) fn roster(&self, cx: &Context<Self>) -> Stateful<Div> {
        let palette = self.palette();
        let secondary = if palette.light {
            palette.muted
        } else {
            0x9299ad
        };
        let mut panel = div()
            .id("roster")
            .overflow_y_scroll()
            .flex_none()
            .w(px(240.))
            .h_full()
            .bg(rgb(self.palette().side))
            .p_4()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(icon("users", 15., secondary))
                    .child(label(self.tr("IN THIS SPACE")).text_color(rgb(secondary))),
            );
        if let Some(lobbies) = self.lobby_members(false, cx) {
            panel = panel.child(lobbies);
        }
        for online in [true, false] {
            let rows = self
                .members
                .iter()
                .filter(|m| {
                    (m.details["hiddenFromMemberList"] != true
                        || self
                            .space()
                            .is_some_and(|s| s.owner_id == self.snapshot.me.id))
                        && (m.user.status != "offline" && self.rt.online.contains(&m.user.id))
                            == online
                })
                .collect::<Vec<_>>();
            panel = panel.child(
                label(format!(
                    "{}  —  {}",
                    self.tr(if online { "ONLINE" } else { "OFFLINE" }),
                    rows.len()
                ))
                .text_color(rgb(secondary))
                .mt_6()
                .mb_3(),
            );
            for m in rows {
                panel = panel.child(
                    self.draggable_member(
                        self.person_button(&m.user, format!("roster-{}", m.user.id), cx),
                        &m.user,
                    )
                    .rounded_md()
                    .hover(move |d| {
                        d.bg(rgb(if palette.light {
                            palette.active
                        } else {
                            0x282931
                        }))
                    })
                    .flex()
                    .py_2()
                    .items_center()
                    .gap_3()
                    .child(self.portrait(&m.user, 32., online))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .items_center()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .child(m.user.display_name.clone()),
                                    )
                                    .when_some(self.rank_label(&m.user), |d, badge| d.child(badge))
                                    .when(m.details["hiddenFromMemberList"] == true, |d| {
                                        d.child(icon("eye-off", 14., secondary))
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .items_center()
                                    .min_w_0()
                                    .child(
                                        label(
                                            match m.role.as_str() {
                                                "owner" => self.tr("owner"),
                                                "administrator" => self.tr("administrator"),
                                                "moderator" => self.tr("moderator"),
                                                "member" => self.tr("member"),
                                                "guest" => self.tr("guest"),
                                                custom => custom,
                                            }
                                            .to_owned(),
                                        )
                                        .text_color(rgb(secondary))
                                        .flex_1()
                                        .min_w_0()
                                        .truncate(),
                                    )
                                    .when(
                                        online && self.rt.socket && self.route != "Offline",
                                        |row| row.child(self.member_latency(&m.user.id)),
                                    ),
                            ),
                    ),
                );
            }
        }
        panel
    }
    pub(super) fn top(&self, room: Option<&Room>, cx: &Context<Self>, width: Pixels) -> Div {
        let palette = self.palette();
        let lobby_notice = self.lobby_notice(cx);
        let has_notice = lobby_notice.is_some();
        let friends = self.friends.is_some() && !self.rt.stage;
        let r = room
            .map(|r| r.title.clone())
            .unwrap_or(self.tr(if friends { "Friends" } else { "Messages" }).into());
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(if self.legacy { 56. } else { 48. }))
            .px_4()
            .gap_3()
            .border_b_1()
            .border_color(rgb(if palette.light {
                palette.border
            } else {
                0x33343e
            }))
            .bg(rgb(self.palette().main))
            .child(icon(
                if friends {
                    "users"
                } else if room.is_some_and(|r| r.voice) {
                    "radio"
                } else if room.is_some_and(|r| r.server.is_empty()) {
                    "message-circle"
                } else {
                    "hash"
                },
                18.,
                if palette.light {
                    palette.muted
                } else {
                    0x979bab
                },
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
                    d.child(
                        surface_control(
                            "direct",
                            "phone",
                            self.tr("Start a call"),
                            false,
                            palette.light,
                        )
                        .on_click(cx.listener(|v, _, _, _| {
                            v.rpc(
                                "direct",
                                "dm:call",
                                serde_json::json!({"action":"start","conversationId":v.current}),
                            )
                        })),
                    )
                },
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when_some(lobby_notice, |d, notice| d.child(notice))
                    .when(!has_notice && width >= px(950.), |d| {
                        d.child(
                            label(self.tr(if room.is_some_and(|r| r.voice) {
                                "Voice channel text chat"
                            } else if room.is_some_and(|r| r.server.is_empty()) {
                                "A conversation just for you two"
                            } else if room.is_none() {
                                "Your people, all in one place."
                            } else {
                                "A little conversation goes a long way."
                            }))
                            .when(palette.light, |d| d.text_color(rgb(palette.muted))),
                        )
                    }),
            )
            .child(self.activity_buttons(cx))
            .child(self.inbox_buttons(cx, width < px(735.)))
            .when(width >= px(1080.) && !self.server.is_empty(), |d| {
                d.child(
                    tool(
                        "members",
                        "panel-right",
                        self.tr(if self.show_members {
                            "Hide members"
                        } else {
                            "Show members"
                        }),
                        palette.light,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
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
                    .child(self.tr("Welcome to {channel}").replace(
                        "{channel}",
                        &room.title.trim_start_matches("◖  ").replace("#  ", "#"),
                    )),
            )
            .child(
                div().child(
                    self.tr("This is where your conversation begins. Make yourself at home."),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .my_4()
                    .child(line())
                    .child(
                        label(self.tr("THE START OF SOMETHING GOOD"))
                            .text_size(px(8.))
                            .when(self.palette().light, |d| {
                                d.text_color(rgb(self.palette().muted))
                            }),
                    )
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
            .border_color(rgb(if self.palette().light {
                self.palette().border
            } else {
                0x393a45
            }))
            .bg(rgb(self.palette().composer))
            .when(!self.snapshot.me.guest, |d| {
                d.child(
                    control("attach", "plus", self.tr("Attach files"), false)
                        .rounded_full()
                        .bg(rgb(0x434658))
                        .on_click(cx.listener(|v, _, _, cx| v.choose_files(cx))),
                )
            })
            .child(div().min_w_0().flex_1().child(self.chat_input(cx)))
            .child(
                surface_control(
                    "emoji",
                    "face-slightly-smiling",
                    self.tr("Emoji"),
                    false,
                    self.palette().light,
                )
                .on_click(
                    cx.listener(|v, _, w, cx| v.chat_view(navigation::View::Emoji, None, w, cx)),
                ),
            )
            .child(
                tool("send", "send", self.tr("Send"), false)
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
            .when(!self.server.is_empty(), |d| d.child(self.speech_bar(cx)))
            .child(self.compose_status(cx))
            .child(input)
            .child(self.type_hint(cx))
    }
}
