use super::*;
use visual::icon;

fn quick(id: &'static str, glyph: &'static str, title: &'static str) -> Stateful<Div> {
    option(id, glyph, title, false).py_1().px_2().h(px(30.))
}

impl Desktop {
    pub fn member_listener(
        user: User,
        cx: &Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static + use<> {
        let owner = cx.entity().downgrade();
        move |e: &MouseDownEvent, w: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            let _ = owner.update(cx, |v, cx| v.show_member_menu(&user, e.position, w, cx));
        }
    }

    pub fn member_more(
        &self,
        user: User,
        group: &'static str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        control(
            "member-more",
            "ellipsis",
            self.tr("Volume and member actions"),
            false,
        )
        .invisible()
        .group_hover(group, |d| d.visible())
        .on_click(cx.listener(move |v, e: &ClickEvent, w, cx| {
            cx.stop_propagation();
            v.show_member_menu(&user, e.position(), w, cx)
        }))
    }

    pub fn show_member_menu(
        &mut self,
        u: &User,
        position: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.screens.menu = None;
        self.open_panel("person-menu", json!(u), w, cx);
        self.panel.anchor = Some(position);
    }

    pub(super) fn can_manage_person(&self, u: &User) -> bool {
        self.members
            .iter()
            .find(|m| m.user.id == u.id)
            .is_some_and(|m| {
                let (roles, tags) = self.assignment_options(m);
                roles
                    || tags
                    || self
                        .space()
                        .is_some_and(|s| s.owner_id == self.snapshot.me.id)
                    || self.can_moderate_member(&u.id)
            })
    }

    pub fn member_menu(&self, position: Point<Pixels>, cx: &Context<Self>) -> Stateful<Div> {
        let u = serde_json::from_value::<User>(self.panel.target.clone()).unwrap_or_default();
        let id = &u.id;
        let mine = self.snapshot.me.id == *id;
        let here = self.rt.call.active()
            && self
                .voice_members(&self.rt.call.room)
                .iter()
                .any(|(person, _)| person.id == *id);
        let dm = self.snapshot.dms.iter().find(|m| m.user.id == *id);
        let profile = self.panel.target.clone();
        let mut d = column().id("member-actions").child(
            row()
                .id("view-profile")
                .flex_none()
                .rounded_md()
                .p_1()
                .cursor_pointer()
                .hover(|d| d.bg(rgb(0x333541)))
                .child(self.portrait(&u, 32., self.rt.online.contains(id)))
                .child(
                    column()
                        .flex_1()
                        .gap_0()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(u.display_name.clone()),
                        )
                        .child(label(self.tr("View profile")).text_color(rgb(0xb4b9d1))),
                )
                .child(icon("chevron-right", 15., 0xa6afc2))
                .on_click(
                    cx.listener(move |v, _, w, cx| v.panel_go("person", profile.clone(), w, cx)),
                ),
        );
        if let Some(handle) = &self.panel.menu_focus {
            d = d.track_focus(handle)
        }
        if mine || here {
            d = d.child(separator());
            let add_level = |name, key: String| {
                column()
                    .gap_0()
                    .flex_none()
                    .child(label(self.tr(name)).px_1().text_color(rgb(0xbcc1d6)))
                    .child(self.level_controls(key, cx))
            };
            if mine {
                d = d
                    .child(add_level("Input gain", ":local:gain".into()))
                    .child(add_level("Output volume", ":local:volume".into()))
                    .child(
                        quick("audio", "headphones", self.tr("Voice & audio")).on_click(
                            cx.listener(|v, _, w, cx| {
                                v.panel_go("settings-audio", json!({}), w, cx)
                            }),
                        ),
                    );
            } else {
                d = d.child(add_level("Voice volume", id.clone()));
                if self.rt.call.watching.contains(id) {
                    d = d.child(add_level("Stream volume", format!("stream:{id}")));
                }
            }
            d = d.child(separator());
        }
        if !mine
            && !u.deleted
            && u.kind.as_deref() != Some("music")
            && self.catalog["soundboard"] != false
        {
            let uid = id.clone();
            let silent = self.sender_muted(id);
            d = d.child(
                quick(
                    "clip-mute",
                    if silent { "volume-2" } else { "volume-x" },
                    self.tr(if silent {
                        "Unmute their soundboard"
                    } else {
                        "Mute their soundboard"
                    }),
                )
                .on_click(cx.listener(move |v, _, _, cx| v.mute_sender(&uid, cx))),
            );
        }
        if here && self.rt.stage {
            let uid = id.clone();
            let focused = self.rt.focus == *id;
            d = d.child(
                quick(
                    "focus",
                    if focused { "grid-2x2" } else { "maximize" },
                    self.tr(if focused {
                        "Show in grid"
                    } else {
                        "Focus tile"
                    }),
                )
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.rt.focus = if focused { String::new() } else { uid.clone() };
                    v.close_panel(w, cx)
                })),
            );
        }
        if !mine
            && !u.deleted
            && dm.is_none_or(|m| !m.blocked)
            && !self.snapshot.blocked_users.iter().any(|b| b.id == *id)
        {
            let uid = id.clone();
            d = d.child(
                quick("message", "message-square", self.tr("Send message")).on_click(cx.listener(
                    move |v, _, _, cx| {
                        v.panel_request("dm", "POST", "/dms", Some(json!({"userId":uid})), cx)
                    },
                )),
            );
        }
        if !u.username.is_empty() {
            let username = u.username.clone();
            d = d.child(
                quick("copy-user", "copy", self.tr("Copy username")).on_click(cx.listener(
                    move |v, _, w, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(username.clone()));
                        v.close_panel(w, cx)
                    },
                )),
            );
        }
        if self.server.is_empty()
            && let Some(dm) = dm
        {
            let target = dm.id.clone();
            d = d.child(
                quick("close-dm", "x", self.tr("Close direct message")).on_click(cx.listener(
                    move |v, _, _, cx| {
                        v.panel_request(
                            "close",
                            "POST",
                            format!("/dms/{target}/close"),
                            Some(json!({})),
                            cx,
                        )
                    },
                )),
            );
        }
        if self.can_manage_person(&u) {
            let target = self.panel.target.clone();
            d = d.child(separator()).child(
                quick("manage", "shield", self.tr("Manage member"))
                    .child(icon("chevron-right", 14., 0xa6afc2))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.panel_go("manage-person", target.clone(), w, cx)
                    })),
            );
            if !mine {
                d = self.moderation_actions(d, &u, cx);
            }
        }
        if !self.panel.error.is_empty() {
            d = d.child(muted(self.panel.error.clone()).text_color(rgb(0xffa19b)))
        }
        quick_menu("member-menu", position, d, cx, |v, w, cx| {
            v.close_panel(w, cx)
        })
    }
}
