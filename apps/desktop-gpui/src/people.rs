use super::*;
use call_ui::control;
use community::color;
use panels::{Panel, items, link, text};
use serde_json::json;
use visual::label;
use widgets::*;

impl Desktop {
    pub fn setup_people(&self, p: &mut Panel, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let id = text(&p.target, "id").to_string();
        let server = &self.server;
        p.icon = "users";
        p.title = match p.kind.as_str() {
            "members" => {
                p.add("query", "Name or username", "", false, w, cx);
                let _ = self.tx.send(Command::Members(server.clone()));
                "Members"
            }
            "person" => {
                if !server.is_empty()
                    && self.members.iter().any(|m| m.user.id == id)
                    && self.snapshot.me.id != id
                    && (self.can("moderate") || self.can("manageMembers"))
                {
                    self.start_load(p, format!("/servers/{server}/members/{id}/moderation"))
                }
                "Profile"
            }
            "moderation-log" | "bans" => {
                self.start_load(p, format!("/servers/{server}/{}", p.kind));
                if p.kind == "bans" {
                    "Banned users"
                } else {
                    "Moderation log"
                }
            }
            "member-roles" | "member-tags" => {
                let role = p.kind == "member-roles";
                let path = if role { "roles" } else { "tags" };
                self.start_load(p, format!("/servers/{server}/{path}"));
                if role {
                    "Assign roles"
                } else {
                    "Assign voice tags"
                }
            }
            "moderate" => {
                p.add("reason", "Optional reason", "", false, w, cx);
                p.choices["seconds"] = json!("600");
                match text(&p.target, "action") {
                    "timeout" => "Time out member",
                    "untimeout" => "Remove timeout",
                    "ban" => "Ban member",
                    "unban" => "Remove ban",
                    _ => "Remove member",
                }
            }
            _ => return false,
        }
        .into();
        true
    }
    pub fn people_submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let s = &self.panel;
        if s.kind == "moderate" {
            let action = text(&s.target, "action");
            let mut body = json!({"action":action,"reason":s.value("reason",cx)});
            if action == "timeout" {
                body["seconds"] = json!(text(&s.choices, "seconds").parse::<u64>().unwrap_or(600))
            }
            let path = format!(
                "/servers/{}/members/{}/moderate",
                self.server,
                text(&s.target, "id")
            );
            self.panel_request("close", "POST", path, Some(body), cx);
        } else if matches!(s.kind.as_str(), "members" | "people") {
            let q = norm(&s.value("query", cx));
            if q.is_empty() {
                return;
            }
            if let Some(person) = self
                .snapshot
                .users
                .iter()
                .find(|u| norm(&u.username) == q.trim_start_matches('@'))
                .cloned()
            {
                self.profile(&person, w, cx)
            }
        }
    }
    pub fn profile(&mut self, u: &User, w: &mut Window, cx: &mut Context<Self>) {
        self.panel_go("person", json!(u), w, cx)
    }
    pub fn person_button(
        &self,
        u: &User,
        id: impl Into<ElementId>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let target = u.clone();
        let other = u.clone();
        div()
            .id(id)
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, w, cx| v.profile(&target, w, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |v, _, w, cx| {
                    cx.stop_propagation();
                    v.profile(&other, w, cx)
                }),
            )
    }
    fn person_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let id = text(&p.target, "id");
        let target = serde_json::from_value::<User>(p.target.clone()).unwrap_or_default();
        let member = self.members.iter().find(|m| m.user.id == id);
        let u = member
            .map(|m| &m.user)
            .or_else(|| self.snapshot.users.iter().find(|u| u.id == id))
            .unwrap_or(&target);
        let mine = self.snapshot.me.id == id;
        let online = self.rt.online.contains(id) || mine && self.rt.socket;
        let status = if !online {
            "Offline"
        } else {
            match u.status.as_str() {
                "away" => "Away",
                "busy" => "Do not disturb",
                _ => "Online",
            }
        };
        if let Some(b) = self.art.get(u.profile_banner.as_deref()) {
            d = d.child(
                img(b)
                    .rounded_lg()
                    .w_full()
                    .h(px(100.))
                    .object_fit(ObjectFit::Cover),
            )
        }
        d = d.child(
            row().gap_3().child(self.portrait(u, 68., online)).child(
                column()
                    .flex_1()
                    .gap_1()
                    .child(heading(u.display_name.clone()).text_color(rgb(
                        u.profile_accent.as_deref().map(color).unwrap_or(0xeceefa),
                    )))
                    .child(muted(format!("@{}  ·  {status}", u.username)))
                    .when(u.instance_admin, |x| {
                        x.child(label("Instance administrator").text_color(rgb(0x9ea8ff)))
                    }),
            ),
        );
        if !u.bio.is_empty() {
            d = d.child(div().child(u.bio.clone()))
        }
        if let Some(m) = member {
            let mut badges = row()
                .flex_wrap()
                .child(label(m.role.clone()).text_color(rgb(0xc9caea)));
            for item in items(&m.details["customRoles"]).iter().chain(&u.tags) {
                badges = badges.child(
                    label(text(item, "name").to_owned())
                        .bg(rgb(0x282b35))
                        .rounded_md()
                        .py_1()
                        .px_2()
                        .text_color(rgb(color(text(item, "color")))),
                )
            }
            d = d.child(badges)
        }
        let dm = self.snapshot.dms.iter().find(|m| m.user.id == id);
        if !mine && !u.deleted {
            let blocked = self.snapshot.blocked_users.iter().any(|b| b.id == id);
            if !blocked && dm.is_none_or(|m| !m.blocked) {
                let uid = id.to_owned();
                d = d.child(button("open-dm", "Message", true).on_click(cx.listener(
                    move |v, _, _, cx| {
                        v.panel_request("dm", "POST", "/dms", Some(json!({"userId":uid})), cx)
                    },
                )))
            }
            if self.rt.call.active()
                && self
                    .voice_members(&self.rt.call.room)
                    .iter()
                    .any(|(u, _)| u.id == id)
            {
                d = d
                    .child(label("Voice volume"))
                    .child(self.level_controls(id.to_owned(), cx));
                if self.rt.call.watching.contains(id) {
                    d = d
                        .child(label("Stream volume"))
                        .child(self.level_controls(format!("stream:{id}"), cx))
                }
            }
            let uid = id.to_owned();
            d = d.child(
                option(
                    "block",
                    if blocked { "check" } else { "ban" },
                    if blocked {
                        "Unblock"
                    } else {
                        "Block direct messages"
                    },
                    false,
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.panel_request(
                        "close",
                        "POST",
                        format!("/users/{uid}/block"),
                        Some(json!({"blocked":!blocked})),
                        cx,
                    )
                })),
            );
            if let Some(dm) = dm {
                let target = dm.id.clone();
                d = d.child(
                    option("close-dm", "x", "Close direct message", false).on_click(cx.listener(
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
        }
        if let Some(m) = member {
            let info = &p.data;
            if self
                .space()
                .is_some_and(|s| s.owner_id == self.snapshot.me.id)
            {
                let hidden = m.details["hiddenFromMemberList"] == true;
                let uid = id.to_string();
                d = d.child(
                    option(
                        "hide",
                        "eye-off",
                        if hidden {
                            "Show in member list"
                        } else {
                            "Hide from member list"
                        },
                        false,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.panel_request(
                            "close",
                            "PATCH",
                            format!("/servers/{}/members/{uid}/visibility", v.server),
                            Some(json!({"hidden":!hidden})),
                            cx,
                        )
                    })),
                );
            }
            if self.can("manageChannels") && !u.guest {
                if matches!(self.server_role(), "owner" | "administrator") {
                    d = d.child(link(
                        "member-roles",
                        "shield",
                        "Assign custom roles",
                        json!(u),
                        cx,
                    ))
                }
                d = d.child(link(
                    "member-tags",
                    "tag",
                    "Assign voice tags",
                    json!(u),
                    cx,
                ));
            }
            let powers = &info["actions"];
            if powers["kick"] == true && !u.guest {
                let mut roles = row().flex_wrap();
                for &(role, title) in community::options_for(self.server_role()) {
                    let uid = id.to_string();
                    roles = roles.child(chip(role, title, m.role == role).on_click(cx.listener(
                        move |v, _, _, cx| {
                            v.panel_request(
                                "close",
                                "PATCH",
                                format!("/servers/{}/members/{uid}", v.server),
                                Some(json!({"role":role})),
                                cx,
                            )
                        },
                    )))
                }
                d = d.child(label("Server role")).child(roles)
            }
            if !mine && info["voice"].is_object() {
                let voice = &info["voice"];
                let ch = text(voice, "channelId");
                if powers["voice"] == true {
                    d = d.child(separator()).child(label("Voice moderation"));
                    let mut controls = row().flex_wrap();
                    for (key, yes, no, positive, negative) in [
                        ("serverMuted", "unmute", "mute", "Unmute", "Mute"),
                        ("serverDeafened", "undeafen", "deafen", "Undeafen", "Deafen"),
                        (
                            "sharingAllowed",
                            "denyShare",
                            "allowShare",
                            "Disable sharing",
                            "Allow sharing",
                        ),
                        ("", "stopShare", "stopShare", "Stop stream", "Stop stream"),
                        ("", "kick", "kick", "Disconnect", "Disconnect"),
                    ] {
                        let state = voice[key] == true;
                        let action = if state { yes } else { no };
                        let uid = id.to_string();
                        let channel = ch.to_owned();
                        controls = controls.child(
                            chip(action, if state { positive } else { negative }, false).on_click(
                                cx.listener(move |v, _, _, cx| {
                                    v.panel_request(
                                        "close",
                                        "POST",
                                        format!("/voice/{channel}/moderate"),
                                        Some(json!({"userId":uid,"action":action})),
                                        cx,
                                    )
                                }),
                            ),
                        );
                    }
                    d = d.child(controls)
                }
                if powers["move"] == true {
                    let mut moves = row().flex_wrap();
                    for c in
                        self.snapshot.channels.iter().filter(|c| {
                            c.server_id == self.server && c.kind == "voice" && c.id != ch
                        })
                    {
                        let uid = id.to_owned();
                        let src = ch.to_owned();
                        let dest = c.id.clone();
                        moves = moves.child(
                            chip(format!("move-{dest}"), c.name.clone(), false).on_click(
                                cx.listener(move |v, _, _, cx| {
                                    v.panel_request(
                                        "close",
                                        "POST",
                                        format!("/voice/{src}/move"),
                                        Some(json!({"userId":uid,"channelId":dest})),
                                        cx,
                                    )
                                }),
                            ),
                        )
                    }
                    d = d.child(label("Move to")).child(moves)
                }
            }
            for (key, action, title) in [
                ("timeout", "timeout", "Time out"),
                ("timeout", "untimeout", "Remove timeout"),
                ("kick", "kick", "Remove from server"),
                ("ban", "ban", "Ban from server"),
            ] {
                if powers[key] != true {
                    continue;
                }
                if action == "untimeout"
                    && info["timeoutUntil"].as_i64().unwrap_or_default() <= vault::now()
                {
                    continue;
                }
                let target = json!({"id":id,"name":u.display_name,"action":action});
                d = d.child(
                    option(action, "shield-alert", title, false)
                        .text_color(rgb(0xff95a2))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.panel_go("moderate", target.clone(), w, cx)
                        })),
                )
            }
        }
        d
    }
    pub fn people_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        match p.kind.as_str() {
            "person" => self.person_view(d, cx),
            "members" | "people" => {
                let q = norm(&p.value("query", cx));
                let all = p.kind == "people";
                d = d.child(p.input("query", ""));
                let users = if all {
                    self.snapshot
                        .users
                        .iter()
                        .filter(|u| u.id != self.snapshot.me.id)
                        .collect::<Vec<_>>()
                } else {
                    self.members.iter().map(|m| &m.user).collect::<Vec<_>>()
                };
                let mut shown = 0;
                for u in users {
                    if !q.is_empty()
                        && !norm(&format!("{} @{}", u.display_name, u.username)).contains(&q)
                    {
                        continue;
                    }
                    let id = u.id.clone();
                    shown += 1;
                    d = d.child(
                        self.person_button(u, format!("person-{id}"), cx)
                            .flex()
                            .items_center()
                            .p_2()
                            .rounded_md()
                            .hover(|d| d.bg(rgb(0x2d3041)))
                            .gap_3()
                            .child(self.portrait(u, 34., self.rt.online.contains(&u.id)))
                            .child(
                                column()
                                    .gap_0()
                                    .flex_1()
                                    .child(div().truncate().child(u.display_name.clone()))
                                    .child(label(format!("@{}", u.username))),
                            )
                            .when(
                                id != self.snapshot.me.id
                                    && !self.snapshot.blocked_users.iter().any(|b| b.id == id),
                                |d| {
                                    d.child(
                                        control(
                                            "dm",
                                            "message-circle",
                                            "Send a direct message",
                                            false,
                                        )
                                        .on_click(
                                            cx.listener(move |v, _, _, cx| {
                                                cx.stop_propagation();
                                                v.panel_request(
                                                    "dm",
                                                    "POST",
                                                    "/dms",
                                                    Some(json!({"userId":id})),
                                                    cx,
                                                )
                                            }),
                                        ),
                                    )
                                },
                            ),
                    );
                }
                if shown == 0 {
                    d = d.child(muted("No matching people."))
                }
                d
            }
            "member-roles" | "member-tags" => {
                let role = p.kind == "member-roles";
                let path = if role { "roles" } else { "tags" };
                let uid = text(&p.target, "id");
                if let Some(m) = self.members.iter().find(|m| m.user.id == uid) {
                    d = d.child(label(m.user.display_name.clone()));
                    for t in items(&p.data[path]) {
                        let assigned = if role {
                            items(&m.details["customRoles"])
                        } else {
                            &m.user.tags
                        }
                        .iter()
                        .any(|r| r["id"] == t["id"]);
                        let mut body = json!({"userId":uid,"assigned":!assigned});
                        body[if role { "roleId" } else { "tagId" }] = t["id"].clone();
                        d = d.child(
                            option(
                                format!("assign-{}", t["id"]),
                                if assigned { "check" } else { "plus" },
                                text(t, "name").to_owned(),
                                assigned,
                            )
                            .on_click(cx.listener(
                                move |v, _, _, cx| {
                                    v.panel_request(
                                        "close",
                                        "POST",
                                        format!("/servers/{}/{path}", v.server),
                                        Some(body.clone()),
                                        cx,
                                    )
                                },
                            )),
                        );
                    }
                    if !p.busy && items(&p.data[path]).is_empty() {
                        d = d.child(muted("Create one in server settings first."))
                    }
                }
                d
            }
            "moderate" => {
                let timeout = p.target["action"] == "timeout";
                d = d
                    .child(heading(text(&p.target, "name").to_owned()))
                    .child(p.input("reason", "Reason"));
                if timeout {
                    d = d.child(p.select(
                        "seconds",
                        &[
                            ("60", "1 min"),
                            ("600", "10 min"),
                            ("3600", "1 hour"),
                            ("86400", "1 day"),
                            ("604800", "7 days"),
                        ],
                        cx,
                    ))
                }
                d.child(
                    danger("moderate", "Confirm")
                        .on_click(cx.listener(|v, _, w, cx| v.submit_panel(w, cx))),
                )
            }
            "moderation-log" | "bans" => {
                let bans = p.kind == "bans";
                let records = items(&p.data[if bans { "bans" } else { "events" }]);
                if !p.busy && records.is_empty() {
                    d = d.child(muted("Nothing to show."))
                }
                for (i, e) in records.iter().enumerate() {
                    let target = json!({"id":e["userId"],"action":"unban","name":e["displayName"]});
                    let title = if bans {
                        text(e, "displayName").to_owned()
                    } else {
                        format!(
                            "{}   ·   {}   ·   {}",
                            text(e, "actor"),
                            text(e, "action"),
                            text(e, "target")
                        )
                    };
                    d = d.child(
                        row()
                            .id(("record", i))
                            .child(
                                column()
                                    .flex_1()
                                    .child(div().child(title))
                                    .child(label(time_label(
                                        e["createdAt"].as_i64().unwrap_or_default(),
                                    )))
                                    .child(muted(text(e, "reason").to_owned())),
                            )
                            .when(bans && e["canUnban"] == true, |d| {
                                d.child(button("unban", "Unban", false).on_click(cx.listener(
                                    move |v, _, w, cx| {
                                        v.panel_go("moderate", target.clone(), w, cx)
                                    },
                                )))
                            }),
                    )
                }
                d
            }
            _ => d,
        }
    }
}
