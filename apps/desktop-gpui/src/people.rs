use super::*;
mod contacts;
mod menu;
mod moves;
use call_ui::control;
use community::color;
use panels::{Panel, items, link, text};
use serde_json::json;
use visual::label;
use widgets::*;

impl Desktop {
    pub(crate) fn rank_label(&self, u: &User) -> Option<Div> {
        let (rank, color) = match u.rank_badge.as_deref()? {
            "plus" => ("Plus", 0x7991ff),
            "pro" => ("Pro", 0x20bbab),
            "ultra" => ("Ultra", 0xcd8cfa),
            "max" => ("Max", 0xf4bd62),
            _ => return None,
        };
        Some(
            label(rank)
                .rounded_md()
                .px_1()
                .bg(rgb(0x282b35))
                .text_color(rgb(color))
                .flex_none(),
        )
    }
    fn can_moderate_member(&self, id: &str) -> bool {
        id != self.snapshot.me.id
            && (self.can("moderate")
                || self.can("manageMembers")
                || self.moderated_voice(id).is_some())
    }
    fn assignment_options(&self, m: &Member) -> (bool, bool) {
        let actor = self.server_role();
        let lower = community::options_for(actor)
            .iter()
            .any(|(role, _)| *role == m.role);
        let roles = !m.user.guest && (actor == "owner" || actor == "administrator" && lower);
        let tags = self.can("manageChannels")
            && (lower || self.snapshot.me.instance_admin || self.snapshot.me.id == m.user.id);
        (roles, tags)
    }
    pub fn setup_people(&self, p: &mut Panel, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let id = text(&p.target, "id").to_string();
        let server = &self.server;
        p.icon = "users";
        p.title = match p.kind.as_str() {
            "members" => {
                p.add("query", self.tr("Name or username"), "", false, w, cx);
                let _ = self.tx.send(Command::Members(server.clone()));
                self.tr("Members")
            }
            "person-menu" => self.tr("Member"),
            "person" => {
                p.width = 420.;
                if !id.is_empty()
                    && id != self.snapshot.me.id
                    && p.target["deleted"] != true
                    && !self.snapshot.blocked_users.iter().any(|b| b.id == id)
                    && !self
                        .snapshot
                        .dms
                        .iter()
                        .any(|m| m.user.id == id && m.blocked)
                {
                    p.add("quick", self.tr("Write a message"), "", false, w, cx)
                }
                self.tr("Profile")
            }
            "manage-person" => {
                if !server.is_empty()
                    && self.members.iter().any(|m| m.user.id == id)
                    && self.can_moderate_member(&id)
                {
                    self.start_load(p, format!("/servers/{server}/members/{id}/moderation"))
                }
                self.tr("Manage member")
            }
            "moderation-log" | "bans" => {
                self.start_load(p, format!("/servers/{server}/{}", p.kind));
                if p.kind == "bans" {
                    self.tr("Banned users")
                } else {
                    self.tr("Moderation log")
                }
            }
            "member-roles" | "member-tags" => {
                let role = p.kind == "member-roles";
                let path = if role { "roles" } else { "tags" };
                self.start_load(p, format!("/servers/{server}/{path}"));
                if role {
                    self.tr("Assign roles")
                } else {
                    self.tr("Assign voice tags")
                }
            }
            "moderate" => {
                p.add("reason", self.tr("Optional reason"), "", false, w, cx);
                p.choices["seconds"] = json!("600");
                match text(&p.target, "action") {
                    "timeout" => self.tr("Time out member"),
                    "untimeout" => self.tr("Remove timeout"),
                    "ban" => self.tr("Ban member"),
                    "unban" => self.tr("Remove ban"),
                    _ => self.tr("Remove member"),
                }
            }
            _ => return false,
        }
        .into();
        true
    }
    pub fn people_submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let s = &self.panel;
        if s.kind == "person" {
            self.quick_message(cx);
            return;
        }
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
        } else if matches!(s.kind.as_str(), "members" | "people") && s.choices["tab"] != "active" {
            let q = norm(&s.value("query", cx));
            if q.is_empty() {
                return;
            }
            let matches = |u: &&User| norm(&u.username) == q.trim_start_matches('@');
            let found = self.people_list().into_iter().find(matches);
            if let Some(person) = found.cloned() {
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
            .on_mouse_down(MouseButton::Right, Self::member_listener(other, cx))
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
        let status = self.person_status(u);
        let manage = p.kind == "manage-person";
        if !manage && let Some(b) = self.art.get(u.profile_banner.as_deref()) {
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
                    .child(muted(format!("@{}  ·  {}", u.username, status)))
                    .when(online && self.rt.socket, |d| {
                        d.child(self.member_latency(id))
                    })
                    .when_some(self.rank_label(u), |d, b| d.child(b))
                    .when(u.instance_admin, |x| {
                        x.child(label(self.tr("Instance administrator")).text_color(rgb(0x9ea8ff)))
                    }),
            ),
        );
        if !manage && !u.bio.is_empty() {
            d = d.child(div().child(u.bio.clone()))
        }
        if member.is_some() || !u.tags.is_empty() {
            let mut badges = row().flex_wrap();
            if let Some(m) = member {
                let role = match m.role.as_str() {
                    "owner" => self.tr("owner"),
                    "administrator" => self.tr("administrator"),
                    "moderator" => self.tr("moderator"),
                    "member" => self.tr("member"),
                    other => other,
                };
                badges = badges.child(label(role.to_owned()).text_color(rgb(0xc9caea)));
            }
            for item in member
                .into_iter()
                .flat_map(|m| items(&m.details["customRoles"]))
                .chain(&u.tags)
            {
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
        if !manage && !mine && !u.deleted {
            let blocked = dm.is_some_and(|d| d.blocked_by_me)
                || self.snapshot.blocked_users.iter().any(|b| b.id == id);
            if !blocked && dm.is_none_or(|m| !m.blocked) {
                let uid = id.to_owned();
                d = d.child(
                    row()
                        .child(
                            button("open-dm", self.tr("Message"), true)
                                .flex_1()
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.panel_request(
                                        "dm",
                                        "POST",
                                        "/dms",
                                        Some(json!({"userId":uid})),
                                        cx,
                                    )
                                })),
                        )
                        .when(self.callable_person(u), |d| {
                            d.child(self.call_person(u, cx))
                        }),
                );
                if p.fields.contains_key("quick") {
                    d = d.child(
                        row()
                            .when(!p.busy, |d| d.child(p.input("quick", "").flex_1()))
                            .when(!p.value("quick", cx).is_empty(), |d| {
                                d.child(p.submit(self.tr("Send message"), cx))
                            }),
                    )
                }
            }
            if self.catalog["soundboard"] != false && u.kind.as_deref() != Some("music") {
                let uid = id.to_owned();
                let silent = self.sender_muted(id);
                d = d.child(
                    option(
                        "clip-mute",
                        if silent { "volume-2" } else { "volume-x" },
                        self.tr(if silent {
                            "Unmute their soundboard"
                        } else {
                            "Mute their soundboard"
                        }),
                        silent,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| v.mute_sender(&uid, cx))),
                )
            }
            if self.rt.call.active()
                && self
                    .voice_members(&self.rt.call.room)
                    .iter()
                    .any(|(u, _)| u.id == id)
            {
                d = d
                    .child(label(self.tr("Voice volume")))
                    .child(self.level_controls(id.to_owned(), cx));
                if self.rt.call.watching.contains(id) {
                    d = d
                        .child(label(self.tr("Stream volume")))
                        .child(self.level_controls(format!("stream:{id}"), cx))
                }
            }
            let uid = id.to_owned();
            d = d.child(
                option(
                    "block",
                    if blocked { "check" } else { "ban" },
                    if blocked {
                        self.tr("Unblock")
                    } else {
                        self.tr("Block direct messages")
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
                    option("close-dm", "x", self.tr("Close direct message"), false).on_click(
                        cx.listener(move |v, _, _, cx| {
                            v.panel_request(
                                "close",
                                "POST",
                                format!("/dms/{target}/close"),
                                Some(json!({})),
                                cx,
                            )
                        }),
                    ),
                );
            }
        }
        if !manage {
            if mine {
                d = d.child(link(
                    "settings-profile",
                    "settings",
                    self.tr("Edit profile"),
                    json!({}),
                    cx,
                ));
            }
            if self.can_manage_person(u) {
                d = d.child(separator()).child(link(
                    "manage-person",
                    "shield",
                    self.tr("Manage member"),
                    json!(u),
                    cx,
                ))
            }
            return d;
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
                            self.tr("Show in member list")
                        } else {
                            self.tr("Hide from member list")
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
            let (roles, tags) = self.assignment_options(m);
            if roles {
                d = d.child(link(
                    "member-roles",
                    "shield",
                    self.tr("Assign custom roles"),
                    json!(u),
                    cx,
                ))
            }
            if tags {
                d = d.child(link(
                    "member-tags",
                    "tag",
                    self.tr("Assign voice tags"),
                    json!(u),
                    cx,
                ));
            }
            let powers = &info["actions"];
            if powers["kick"] == true && !u.guest {
                let mut roles = row().flex_wrap();
                let authority = self
                    .members
                    .iter()
                    .find(|m| m.user.id == self.snapshot.me.id)
                    .and_then(|m| m.authority.as_deref())
                    .unwrap_or_else(|| self.server_role());
                for &(role, title) in community::options_for(authority) {
                    let uid = id.to_string();
                    roles = roles.child(chip(role, self.tr(title), m.role == role).on_click(
                        cx.listener(move |v, _, _, cx| {
                            v.panel_request(
                                "close",
                                "PATCH",
                                format!("/servers/{}/members/{uid}", v.server),
                                Some(json!({"role":role})),
                                cx,
                            )
                        }),
                    ))
                }
                d = d.child(label(self.tr("Server role"))).child(roles)
            }
            if !mine && info["voice"].is_object() {
                let voice = &info["voice"];
                let ch = text(voice, "channelId");
                if powers["voice"] == true {
                    d = d
                        .child(separator())
                        .child(label(self.tr("Voice moderation · affects everyone")));
                    let mut controls = row().flex_wrap();
                    for (key, yes, no, positive, negative) in [
                        (
                            "serverMuted",
                            "unmute",
                            "mute",
                            self.tr("Unmute"),
                            self.tr("Mute"),
                        ),
                        (
                            "serverDeafened",
                            "undeafen",
                            "deafen",
                            self.tr("Undeafen"),
                            self.tr("Deafen"),
                        ),
                        (
                            "sharingAllowed",
                            "denyShare",
                            "allowShare",
                            self.tr("Disable sharing"),
                            self.tr("Allow sharing"),
                        ),
                        (
                            "",
                            "stopShare",
                            "stopShare",
                            self.tr("Stop stream"),
                            self.tr("Stop stream"),
                        ),
                        (
                            "",
                            "kick",
                            "kick",
                            self.tr("Disconnect"),
                            self.tr("Disconnect"),
                        ),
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
                    for c in self
                        .snapshot
                        .channels
                        .iter()
                        .filter(|c| moves::destination(c, &self.server, ch))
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
                    d = d
                        .child(label(self.tr("Move to voice channel")))
                        .child(moves)
                }
            }
            for (key, action, title) in [
                ("timeout", "timeout", self.tr("Time out")),
                ("timeout", "untimeout", self.tr("Remove timeout")),
                ("kick", "kick", self.tr("Remove from server")),
                ("ban", "ban", self.tr("Ban from server")),
            ] {
                if powers[key] != true {
                    continue;
                }
                if key == "timeout"
                    && (action == "untimeout")
                        != (info["timeoutUntil"].as_i64().unwrap_or_default() > vault::now())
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
            "person" | "manage-person" => self.person_view(d, cx),
            "members" | "people" => {
                let q = norm(&p.value("query", cx));
                let all = p.kind == "people";
                if all {
                    let online = format!(
                        "{} · {}",
                        self.tr("Online"),
                        self.snapshot
                            .users
                            .iter()
                            .filter(|u| u.id != self.snapshot.me.id
                                && !u.deleted
                                && self.rt.online.contains(&u.id)
                                && !self.snapshot.blocked_users.iter().any(|b| b.id == u.id))
                            .count()
                    );
                    let blocked = format!(
                        "{} · {}",
                        self.tr("Blocked"),
                        self.snapshot.blocked_users.len()
                    );
                    d = d.child(p.select(
                        "tab",
                        &[
                            ("online", &online),
                            ("all", self.tr("All")),
                            ("blocked", &blocked),
                            ("active", self.tr("Active Now")),
                        ],
                        cx,
                    ))
                }
                if all && p.choices["tab"] == "active" {
                    return self.activity_rooms(d, cx);
                }
                d = d.child(p.input("query", ""));
                let users = self.people_list();
                let mut shown = 0;
                for u in users {
                    if !q.is_empty()
                        && !norm(&format!("{} @{}", u.display_name, u.username)).contains(&q)
                    {
                        continue;
                    }
                    let id = u.id.clone();
                    let direct = self.snapshot.dms.iter().find(|m| m.user.id == id);
                    let chatted = all
                        && p.choices["tab"] != "blocked"
                        && direct.is_some_and(|dm| dm.last_message_at.unwrap_or_default() > 0);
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
                                    .child(
                                        label(format!(
                                            "@{} · {}",
                                            u.username,
                                            if p.choices["tab"] == "blocked" {
                                                self.tr("Blocked")
                                            } else {
                                                self.person_status(u)
                                            }
                                        ))
                                        .truncate(),
                                    ),
                            )
                            .when(chatted, |d| d.child(label(self.tr("Already chatted"))))
                            .when(self.callable_person(u), |d| {
                                d.child(self.call_person(u, cx))
                            })
                            .when(all && p.choices["tab"] == "blocked", |d| {
                                let uid = u.id.clone();
                                d.child(button("unblock", self.tr("Unblock"), false).on_click(
                                    cx.listener(move |v, _, _, cx| {
                                        cx.stop_propagation();
                                        v.panel_request(
                                            "close",
                                            "POST",
                                            format!("/users/{uid}/block"),
                                            Some(json!({"blocked":false})),
                                            cx,
                                        )
                                    }),
                                ))
                            })
                            .when(
                                id != self.snapshot.me.id
                                    && !u.deleted
                                    && direct.is_none_or(|m| !m.blocked)
                                    && !self.snapshot.blocked_users.iter().any(|b| b.id == id),
                                |d| {
                                    d.child(
                                        control(
                                            "dm",
                                            "message-circle",
                                            self.tr("Send a direct message"),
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
                    let empty = match text(&p.choices, "tab") {
                        "online" if q.is_empty() => "No one is online right now",
                        "blocked" if q.is_empty() => "No blocked accounts",
                        _ => "No matching people.",
                    };
                    d = d.child(muted(self.tr(empty)));
                    if all && q.is_empty() {
                        d = d.child(muted(self.tr(
                            "Start a direct message or join a server to connect with your people.",
                        )))
                    }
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
                        d = d.child(muted(self.tr("Create one in server settings first.")))
                    }
                }
                d
            }
            "moderate" => {
                let timeout = p.target["action"] == "timeout";
                d = d
                    .child(heading(text(&p.target, "name").to_owned()))
                    .child(muted(self.tr(match text(&p.target, "action") {
                        "kick" => {
                            "They will leave this server and voice. An invite lets them rejoin."
                        }
                        "ban" => "They cannot rejoin this server until unbanned.",
                        "timeout" => {
                            "Temporarily blocks messages, reactions and voice in this server."
                        }
                        "untimeout" => "Restore this member’s access now.",
                        _ => "They can join this server again.",
                    })))
                    .child(p.input("reason", self.tr("Reason (optional)")));
                if timeout {
                    d = d.child(p.select(
                        "seconds",
                        &[
                            ("60", self.tr("1 min")),
                            ("600", self.tr("10 min")),
                            ("3600", self.tr("1 hour")),
                            ("86400", self.tr("1 day")),
                            ("604800", self.tr("7 days")),
                        ],
                        cx,
                    ))
                }
                d.child(
                    danger("moderate", self.tr("Confirm"))
                        .on_click(cx.listener(|v, _, w, cx| v.submit_panel(w, cx))),
                )
            }
            "moderation-log" | "bans" => {
                let bans = p.kind == "bans";
                let records = items(&p.data[if bans { "bans" } else { "events" }]);
                if !p.busy && records.is_empty() {
                    d = d.child(muted(self.tr("Nothing to show.")))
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
                                d.child(button("unban", self.tr("Unban"), false).on_click(
                                    cx.listener(move |v, _, w, cx| {
                                        v.panel_go("moderate", target.clone(), w, cx)
                                    }),
                                ))
                            }),
                    )
                }
                d
            }
            _ => d,
        }
    }
}
