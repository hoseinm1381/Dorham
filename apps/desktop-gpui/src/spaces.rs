use super::*;
use call_ui::control;
use gpui_component::tooltip::Tooltip;
use serde_json::{Value, json};
use visual::{icon, label};
use widgets::{column, row};

impl Desktop {
    fn select_space(&mut self, server: &str, w: &mut Window, cx: &mut Context<Self>) {
        let recent = self.chat.browse.recent.iter().find_map(|id| {
            self.rooms
                .iter()
                .find(|r| &r.id == id && r.server == server)
        });
        if let Some(first) = recent.or_else(|| self.rooms.iter().find(|r| r.server == server)) {
            if self.server != server {
                self.open(first.id.clone(), w, cx)
            }
        } else if server.is_empty() {
            self.open_panel("people", Value::Null, w, cx)
        } else {
            self.open(String::new(), w, cx);
            self.server = server.to_owned();
            self.members.clear();
            let _ = self.tx.send(Command::Members(server.to_owned()));
        }
        cx.notify()
    }
    pub fn rail(&self, cx: &Context<Self>) -> Div {
        let mut list = column()
            .id("spaces")
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .py_2()
            .items_center();
        let unread_dm = self.snapshot.dms.iter().any(|d| self.unread(&d.id) > 0);
        let logo = div()
            .id("messages")
            .cursor_pointer()
            .relative()
            .child(
                img(self.logo.clone())
                    .size(px(46.))
                    .rounded(px(if self.legacy { 14. } else { 23. })),
            )
            .when(unread_dm, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .right_0()
                        .size(px(12.))
                        .bg(rgb(0xff637a))
                        .border_2()
                        .border_color(rgb(0x121318))
                        .rounded_full(),
                )
            })
            .tooltip(|w, cx| Tooltip::new("Direct messages").build(w, cx))
            .on_click(cx.listener(|v, _, w, cx| v.select_space("", w, cx)));
        for s in &self.snapshot.servers {
            let active = self.server == s.id;
            let id = s.id.clone();
            let menu = id.clone();
            let unread = self
                .rooms
                .iter()
                .any(|r| r.server == id && self.unread(&r.id) > 0);
            let talking = self.snapshot.channels.iter().any(|c| {
                c.server_id == id
                    && c.kind == "voice"
                    && self
                        .directory(&c.id)
                        .is_some_and(|d| !panels::items(&d["members"]).is_empty())
            });
            let radius = if self.legacy || active { 15. } else { 23. };
            let name = s.name.clone();
            let hint = if talking {
                format!("{name} · Voice active")
            } else {
                name.clone()
            };
            let mut item = row()
                .id(format!("space-{id}"))
                .text_color(rgb(0xf2f3ff))
                .relative()
                .size(px(46.))
                .flex_none()
                .rounded(px(radius))
                .bg(rgb(if active {
                    if self.legacy { 0x504476 } else { 0x5865f2 }
                } else {
                    0x262730
                }))
                .hover(|d| d.bg(rgb(0x5865f2)))
                .justify_center()
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .on_click(cx.listener(move |v, _, w, cx| v.select_space(&id, w, cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |v, _, w, cx| {
                        v.select_space(&menu, w, cx);
                        v.open_panel("server", Value::Null, w, cx);
                    }),
                );
            if let Some(pic) = self.art.get(s.icon.as_deref()) {
                item = item.child(
                    img(pic)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .rounded(px(radius)),
                )
            } else {
                item = item.child(visual::initials(&name))
            }
            if talking {
                item = item.child(
                    row()
                        .absolute()
                        .right(px(-3.))
                        .bottom(px(-2.))
                        .justify_center()
                        .size(px(19.))
                        .rounded_full()
                        .bg(rgb(0x246e59))
                        .border_2()
                        .border_color(rgb(0x14151a))
                        .child(icon("volume-2", 11., 0xe9fff7)),
                )
            }
            list = list.child(
                row()
                    .relative()
                    .w_full()
                    .justify_center()
                    .flex_none()
                    .when(active || unread, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left_0()
                                .w(px(4.))
                                .h(px(if active { 35. } else { 8. }))
                                .rounded_r_full()
                                .bg(rgb(0xf2f3ff)),
                        )
                    })
                    .child(item),
            );
        }
        for (page, glyph, hint) in [
            ("create", "plus", "Create or join a server"),
            ("discover", "globe", "Explore public channels"),
        ] {
            list = list.child(
                row()
                    .id(page)
                    .size(px(46.))
                    .rounded_full()
                    .flex_none()
                    .justify_center()
                    .bg(rgb(0x1b1d22))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(0x203d36)))
                    .child(icon(glyph, 23., 0x38bf83))
                    .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
                    .on_click(
                        cx.listener(move |v, _, w, cx| v.open_panel(page, Value::Null, w, cx)),
                    ),
            );
        }
        column()
            .w(px(72.))
            .flex_none()
            .items_center()
            .h_full()
            .gap_1()
            .py_3()
            .bg(rgb(self.palette().rail))
            .child(logo)
            .child(div().mt_2().h(px(1.)).w(px(34.)).bg(rgb(0x30313b)))
            .child(list)
            .child(label("2.5").text_size(px(9.)))
            .child(
                div()
                    .size(px(5.))
                    .rounded_full()
                    .bg(rgb(if self.route == "Offline" {
                        0xf47477
                    } else if self.route == crate::connection::BACKUP {
                        0xffc257
                    } else {
                        0x53cb97
                    })),
            )
    }
    pub fn room_link(&self, r: &Room, cx: &Context<Self>) -> Stateful<Div> {
        let id = r.id.clone();
        let channel = r.clone();
        let room = r.clone();
        let dm = r.server.is_empty();
        let voice = r.voice;
        let current = self.current == id;
        let active = voice
            && self
                .directory(&r.channel)
                .is_some_and(|d| !panels::items(&d["members"]).is_empty());
        let target = self.channel(&r.channel);
        let direct = self.snapshot.dms.iter().find(|d| d.id == id);
        let details = target
            .map(|t| json!(t))
            .or_else(|| direct.map(|d| json!(d.user)))
            .unwrap_or_default();
        let edit = target.is_some_and(|t| t.permissions["manageChannels"] == true);
        let target2 = details.clone();
        let menu = if dm {
            "person"
        } else if edit {
            "channel"
        } else {
            "invites"
        };
        let can_menu = dm || edit || self.can("createInvites");
        let mut d = row()
            .id(format!("room-{id}"))
            .group("room")
            .gap_2()
            .cursor_pointer()
            .px_2()
            .h(px(if dm {
                42.
            } else if self.legacy {
                37.
            } else {
                34.
            }))
            .rounded_md()
            .flex_none()
            .when(self.unread(&id) > 0, |x| {
                x.font_weight(FontWeight::BOLD)
                    .child(div().size(px(5.)).rounded_full().bg(rgb(0xd0d5ff)))
            })
            .when(current, |x| x.bg(rgb(self.palette().active)))
            .hover({
                let hover = if self.palette().light {
                    0xdde1e8
                } else {
                    0x373943
                };
                move |x| x.bg(rgb(hover))
            })
            .when(can_menu, |d| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |v, _, w, cx| v.open_panel(menu, details.clone(), w, cx)),
                )
            });
        if let Some(dm) = direct {
            d = d.child(self.portrait(&dm.user, 28., self.rt.online.contains(&dm.user.id)));
        } else {
            let glyph = if voice {
                if target.is_some_and(|c| c.locked) {
                    "lock"
                } else {
                    "radio"
                }
            } else {
                "hash"
            };
            d = d.child(icon(
                glyph,
                17.,
                if self.palette().light {
                    if active { 0x097254 } else { 0x505664 }
                } else if active {
                    0x53d69b
                } else {
                    0xaeb5c6
                },
            ));
        }
        d = d.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(r.title.trim_start_matches(['#', '◖', ' ']).to_string()),
        );
        if voice {
            d = d.child(self.room_timer(&r.channel)).child(
                control(
                    "chat",
                    "message-square",
                    self.tr("Open chat without joining"),
                    false,
                )
                .size(px(22.))
                .on_click(cx.listener(move |v, _, w, cx| {
                    cx.stop_propagation();
                    v.open(room.id.clone(), w, cx)
                })),
            )
        }
        if can_menu {
            d = d.child(
                control(
                    "menu",
                    if dm {
                        "ellipsis"
                    } else if edit {
                        "settings"
                    } else {
                        "user-plus"
                    },
                    if dm {
                        "Profile"
                    } else if edit {
                        "Edit channel"
                    } else {
                        "Invite people"
                    },
                    false,
                )
                .size(px(20.))
                .invisible()
                .group_hover("room", |x| x.visible())
                .on_click(cx.listener(move |v, _, w, cx| {
                    cx.stop_propagation();
                    v.open_panel(menu, target2.clone(), w, cx)
                })),
            )
        }
        d.on_click(cx.listener(move |v, _, w, cx| {
            if !v.busy {
                if voice {
                    v.enter_voice(&channel, w, cx)
                } else {
                    v.open(id.clone(), w, cx)
                }
            }
        }))
    }
    pub fn sidebar_list(&self, cx: &Context<Self>) -> Stateful<Div> {
        let mut list = div()
            .id("channels")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_2()
            .pt(px(if self.legacy { 13. } else { 4. }));
        let dm = self.server.is_empty();
        let edit = self.can("manageChannels");
        let mut groups = if dm {
            vec![("dms", "", self.tr("DIRECT MESSAGES"), None)]
        } else {
            vec![
                ("text", "", self.tr("TEXT CHANNELS"), Some(false)),
                (
                    "voice",
                    "",
                    if self.legacy {
                        self.tr("VOICE LOUNGES")
                    } else {
                        self.tr("VOICE CHANNELS")
                    },
                    Some(true),
                ),
            ]
        };
        for cat in self
            .snapshot
            .categories
            .iter()
            .filter(|v| v["serverId"] == self.server)
        {
            let id = panels::text(cat, "id");
            groups.push((id, id, panels::text(cat, "name"), None))
        }
        for (kind, cat, caption, voice) in groups {
            let key = format!("{}/{}", self.server, kind);
            let collapsed = self.local.collapsed.contains(&key);
            let group = self
                .rooms
                .iter()
                .filter(|r| {
                    r.server == self.server
                        && voice.is_none_or(|f| r.voice == f)
                        && self
                            .channel(&r.channel)
                            .and_then(|c| c.category_id.as_deref())
                            .unwrap_or_default()
                            == cat
                })
                .collect::<Vec<_>>();
            if group.is_empty() && !dm && !edit {
                continue;
            }
            let catdata = self
                .snapshot
                .categories
                .iter()
                .find(|v| v["id"] == cat)
                .cloned();
            let meta = json!({"kind":if voice==Some(true){"voice"}else{"text"},"categoryId":cat});
            let mut heading = row()
                .id(format!("group-{key}"))
                .pt_3()
                .pb_1()
                .px_1()
                .gap_1()
                .cursor_pointer()
                .child(icon(
                    if collapsed {
                        "chevron-right"
                    } else {
                        "chevron-down"
                    },
                    12.,
                    0x9299ad,
                ))
                .child(
                    label(caption.to_uppercase())
                        .when(self.palette().light, |d| {
                            d.text_color(rgb(self.palette().muted))
                        })
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_size(px(10.5)),
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    if !v.local.collapsed.remove(&key) {
                        v.local.collapsed.insert(key.clone());
                    }
                    v.save_local(cx);
                    cx.notify()
                }));
            if edit && let Some(data) = catdata {
                heading = heading.child(
                    control("category-menu", "settings", "Edit category", false)
                        .size(px(20.))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            cx.stop_propagation();
                            v.open_panel("category", data.clone(), w, cx)
                        })),
                )
            }
            if edit || dm {
                heading = heading.child(
                    control(
                        "create-channel",
                        "plus",
                        if dm {
                            "Start a conversation"
                        } else {
                            "Create channel"
                        },
                        false,
                    )
                    .size(px(20.))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        cx.stop_propagation();
                        v.open_panel(if dm { "people" } else { "channel" }, meta.clone(), w, cx)
                    })),
                )
            }
            list = list.child(heading);
            for r in group {
                if collapsed && r.id != self.current && self.unread(&r.id) == 0 {
                    continue;
                }
                list = list.child(self.room_link(r, cx));
                if r.voice {
                    list = list.child(self.channel_guests(r, cx))
                }
            }
        }
        if edit {
            list = list.child(
                row()
                    .id("category")
                    .mt_2()
                    .px_2()
                    .py_2()
                    .cursor_pointer()
                    .rounded_md()
                    .hover(|d| d.bg(rgb(0x2a2b33)).text_color(rgb(0xf1f2fa)))
                    .child(icon("folder-plus", 15., 0xa8afc2))
                    .child(
                        label(self.tr("Create category")).when(self.palette().light, |d| {
                            d.text_color(rgb(self.palette().muted))
                        }),
                    )
                    .on_click(
                        cx.listener(|v, _, w, cx| v.open_panel("category", Value::Null, w, cx)),
                    ),
            )
        }
        if !dm
            && (self.can("createInvites")
                || self.can("manageChannels") && self.can("manageMembers"))
        {
            list = list.child(
                button("invite-people", self.tr("Invite people"), false)
                    .mt_3()
                    .py_3()
                    .w_full()
                    .bg(rgb(0x25262c))
                    .border_1()
                    .border_color(rgb(0x353640))
                    .on_click(
                        cx.listener(|v, _, w, cx| v.open_panel("invites", Value::Null, w, cx)),
                    ),
            )
        }
        if dm {
            list = list.child(
                button("new-dm", self.tr("Find people"), false)
                    .mt_3()
                    .w_full()
                    .on_click(
                        cx.listener(|v, _, w, cx| v.open_panel("people", Value::Null, w, cx)),
                    ),
            )
        }
        list
    }
    pub fn space_header(&self, cx: &Context<Self>) -> Stateful<Div> {
        let dm = self.server.is_empty();
        row()
            .id("server-header")
            .h(px(if self.legacy { 56. } else { 48. }))
            .flex_none()
            .px_4()
            .border_b_1()
            .border_color(rgb(0x30313a))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(0x262730)))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .child(
                        self.space()
                            .map(|s| s.name.clone())
                            .unwrap_or_else(|| self.tr("Direct messages").into()),
                    ),
            )
            .child(icon(
                if dm { "search" } else { "chevron-down" },
                17.,
                0xa5adbc,
            ))
            .on_click(cx.listener(move |v, _, w, cx| {
                v.open_panel(if dm { "people" } else { "server" }, Value::Null, w, cx)
            }))
    }
}
