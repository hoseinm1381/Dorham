//! Membership, invitations, channels and permission-aware community controls.
use super::*;
use call_ui::control;
use panels::{Panel, items, link, text};
use serde_json::{Value, json};
use visual::{icon, label};
use widgets::*;

const PERMISSIONS: [(&str, &str); 8] = [
    ("view", "View channels"),
    ("write", "Send messages"),
    ("speak", "Speak"),
    ("share", "Share screen"),
    ("createInvites", "Create invitations"),
    ("moderate", "Moderate"),
    ("manageChannels", "Manage channels"),
    ("manageMembers", "Manage members"),
];
const ROLES: [(&str, &str); 3] = [
    ("member", "Member"),
    ("moderator", "Moderator"),
    ("administrator", "Administrator"),
];
pub fn permission_keys() -> impl Iterator<Item = &'static str> {
    PERMISSIONS.into_iter().map(|(k, _)| k)
}
fn named(p: &mut Panel, title: &str, glyph: &'static str) {
    p.title = title.into();
    p.icon = glyph
}
fn permission_form(p: &Panel, cx: &Context<Desktop>, inherit: bool) -> Div {
    let mut list = column().gap_1();
    for (key, name) in PERMISSIONS {
        if inherit {
            let mut line = row().child(div().min_w_0().flex_1().child(name));
            for (ix, (name, value)) in [
                ("Default", Value::Null),
                ("Allow", json!(true)),
                ("Deny", json!(false)),
            ]
            .into_iter()
            .enumerate()
            {
                line = line.child(
                    chip(format!("{key}-{ix}"), name, p.choices[key] == value).on_click(
                        cx.listener(move |v, _, _, cx| {
                            v.panel.choices[key] = value.clone();
                            cx.notify()
                        }),
                    ),
                )
            }
            list = list.child(line)
        } else {
            list = list.child(p.toggle(key, name, cx))
        }
    }
    list
}
fn validate_number(p: &Panel, id: &str, min: u64, max: u64, cx: &App) -> Result<u64, String> {
    p.value(id, cx)
        .parse::<u64>()
        .ok()
        .filter(|n| (*n >= min) && (*n <= max))
        .ok_or_else(|| format!("Enter a whole number from {min} to {max} for {id}."))
}
fn permissions(p: &Panel) -> Value {
    let mut out = json!({});
    for key in permission_keys() {
        if p.choices[key].is_boolean() {
            out[key] = p.choices[key].clone()
        }
    }
    out
}
pub fn color(value: &str) -> u32 {
    u32::from_str_radix(value.trim_start_matches('#'), 16)
        .ok()
        .filter(|v| *v <= 0xffffff)
        .unwrap_or(0xa6aec3)
}
pub fn options_for(role: &str) -> &'static [(&'static str, &'static str)] {
    &ROLES[..match role {
        "owner" => 3,
        "administrator" => 2,
        "moderator" => 1,
        _ => 0,
    }]
}
fn confirmed(
    label: &'static str,
    about: String,
    method: &'static str,
    path: String,
    body: Value,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    let target = json!({"name":label,"about":about,"method":method,"path":path,"body":body});
    option(label, "trash", label, false)
        .text_color(rgb(0xff8894))
        .on_click(cx.listener(move |v, _, w, cx| v.panel_go("confirm", target.clone(), w, cx)))
}
impl Desktop {
    pub fn space(&self) -> Option<&model::Server> {
        self.snapshot.servers.iter().find(|r| r.id == self.server)
    }
    pub fn can(&self, action: &str) -> bool {
        self.space().is_some_and(|s| s.permissions[action] == true)
    }
    pub fn channel(&self, id: &str) -> Option<&model::Channel> {
        self.snapshot.channels.iter().find(|c| c.id == id)
    }
    pub fn active_channel(&self) -> Option<&model::Channel> {
        self.snapshot
            .channels
            .iter()
            .find(|c| c.conversation_id.as_ref() == Some(&self.current))
    }
    pub fn server_role(&self) -> &str {
        self.space().map_or("member", |s| &s.role)
    }
    pub fn start_load(&self, p: &mut Panel, path: String) {
        p.busy = true;
        self.request(&format!("ui/{}/load", p.id), "GET", path, None)
    }
    pub fn setup_community(&self, p: &mut Panel, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let target = p.target.clone();
        let id = text(&target, "id");
        let server = &self.server;
        let kind = p.kind.clone();
        match kind.as_str() {
            "create" => {
                named(p, "Add a server", "plus");
                p.choices["mode"] = json!(if self.snapshot.me.guest {
                    "join"
                } else {
                    "create"
                });
                p.add("name", "Name your new server", "", false, w, cx);
                p.add("code", "Invite link or code", "", false, w, cx)
            }
            "discover" => {
                named(p, "Discover public channels", "globe");
                p.width = 520.;
                p.add("query", "Channel name or public ID", "", false, w, cx);
                self.start_load(p, "/discovery/channels".into())
            }
            "people" => {
                named(p, "Direct messages", "messages-square");
                p.add("query", "Find a person", "", false, w, cx)
            }
            "server" => {
                let Some(s) = self.space() else { return false };
                named(p, &s.name, "users");
            }
            "server-edit" => {
                let Some(s) = self.space() else { return false };
                named(p, "Server settings", "settings");
                p.add("name", "Server name", &s.name, false, w, cx);
                p.choices = json!({"allowGuests":s.allow_guests,"allowMemberInvites":s.allow_member_invites});
            }
            "invites" => {
                named(p, "Invite people", "user-plus");
                p.width = 518.;
                let ch = self.channel(id).or_else(|| self.active_channel());
                p.choices = json!({"destination":ch.map(|c|c.id.as_str()).unwrap_or(""),"hours":"24","uses":"10"});
                p.add(
                    "public",
                    "Public ID",
                    ch.and_then(|c| c.public_id.as_deref()).unwrap_or(""),
                    false,
                    w,
                    cx,
                );
                if self.can("createInvites") {
                    self.start_load(p, format!("/servers/{server}/invites"))
                }
            }
            "channel" | "category" => {
                let category = kind == "category";
                named(
                    p,
                    match (category, id.is_empty()) {
                        (true, true) => "Create category",
                        (true, false) => "Edit category",
                        (false, true) => "Create channel",
                        _ => "Edit channel",
                    },
                    if category { "folder" } else { "hash" },
                );
                p.add(
                    "name",
                    if category {
                        "Category name"
                    } else {
                        "Channel name"
                    },
                    text(&target, "name"),
                    false,
                    w,
                    cx,
                );
                p.add(
                    "position",
                    "Position",
                    &target["position"].as_u64().unwrap_or_default().to_string(),
                    false,
                    w,
                    cx,
                );
                p.choices = json!({"kind":target["kind"].as_str().unwrap_or("text"),"category":text(&target,"categoryId")})
            }
            "permissions" => {
                named(p, "Channel permissions", "shield");
                p.width = 490.;
                let role = target["role"].as_str().unwrap_or("member");
                p.choices["role"] = json!(role);
                self.start_load(p, format!("/channels/{id}/overrides?role={role}"))
            }
            "voice-policy" => {
                named(p, "Voice channel access", "radio");
                p.add(
                    "limit",
                    "Maximum people",
                    &target["userLimit"].as_u64().unwrap_or(16).to_string(),
                    false,
                    w,
                    cx,
                );
                p.choices = json!({"locked":target["locked"]==true,"mode":if target["tagMode"]=="ALL"{"ALL"}else{"ANY"},"tags":items(&target["requiredTags"])});
                self.start_load(p, format!("/servers/{server}/tags"))
            }
            "roles" | "tags" => {
                if kind == "tags" {
                    named(p, "Voice tags", "tag")
                } else {
                    named(p, "Custom roles", "shield")
                }
                self.start_load(p, format!("/servers/{server}/{kind}"))
            }
            "role" | "tag" => {
                named(
                    p,
                    if kind == "tag" {
                        "Voice tag"
                    } else {
                        "Custom role"
                    },
                    "tag",
                );
                p.add("name", "Name", text(&target, "name"), false, w, cx);
                p.add(
                    "color",
                    "#5865F2",
                    target["color"].as_str().unwrap_or("#5865F2"),
                    false,
                    w,
                    cx,
                );
                if target["permissions"].is_object() {
                    p.choices = target["permissions"].clone()
                }
            }
            "confirm" => named(p, text(&target, "name"), "circle-alert"),
            _ => return self.setup_people(p, w, cx),
        }
        true
    }
    pub fn community_submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let s = &self.panel;
        let id = text(&s.target, "id").to_owned();
        let server = self.server.clone();
        let name = s.value("name", cx);
        let send = || -> Result<(&'static str, &'static str, String, Option<Value>), String> {
            let c = &s.choices;
            Ok(match s.kind.as_str() {
                "create" => (
                    "joined",
                    "POST",
                    "/servers".into(),
                    Some(json!({"name":name})),
                ),
                "discover" => (
                    "load",
                    "GET",
                    format!(
                        "/discovery/channels?q={}",
                        encoded(s.value("query", cx).trim_start_matches('@'))
                    ),
                    None,
                ),
                "server-edit" => {
                    let mut body = json!({"name":name});
                    if self
                        .space()
                        .is_some_and(|v| v.allow_guests != (c["allowGuests"] == true))
                    {
                        body["allowGuests"] = c["allowGuests"].clone()
                    }
                    if self.space().is_some_and(|v| {
                        v.allow_member_invites != (c["allowMemberInvites"] == true)
                    }) {
                        body["allowMemberInvites"] = c["allowMemberInvites"].clone()
                    }
                    ("close", "PATCH", format!("/servers/{server}"), Some(body))
                }
                "invites" => {
                    let mut body = json!({"hours":text(c,"hours").parse::<u64>().unwrap_or(24),"uses":text(c,"uses").parse::<u64>().unwrap_or(10)});
                    if !text(c, "destination").is_empty() {
                        body["channelId"] = c["destination"].clone()
                    }
                    (
                        "created-invite",
                        "POST",
                        format!("/servers/{server}/invites"),
                        Some(body),
                    )
                }
                "channel" | "category" => {
                    let channel = s.kind == "channel";
                    let path = if channel { "channels" } else { "categories" };
                    let mut body = json!({"name":name});
                    if channel {
                        body["categoryId"] = if text(c, "category").is_empty() {
                            Value::Null
                        } else {
                            c["category"].clone()
                        }
                    }
                    if id.is_empty() {
                        if channel {
                            body["kind"] = c["kind"].clone()
                        }
                        (
                            if channel { "created-channel" } else { "close" },
                            "POST",
                            format!("/servers/{server}/{path}"),
                            Some(body),
                        )
                    } else {
                        body["position"] = json!(validate_number(s, "position", 0, 1000, cx)?);
                        ("close", "PATCH", format!("/{path}/{id}"), Some(body))
                    }
                }
                "permissions" => {
                    if !s.data["revision"].is_number() {
                        return Err("Reload the current permissions first.".into());
                    }
                    (
                        "close",
                        "PATCH",
                        format!("/channels/{id}"),
                        Some(
                            json!({"role":s.data["role"],"expectedRevision":s.data["revision"],"permissions":permissions(s)}),
                        ),
                    )
                }
                "voice-policy" => (
                    "close",
                    "PATCH",
                    format!("/voice/{id}/policy"),
                    Some(
                        json!({"locked":c["locked"],"userLimit":validate_number(s,"limit",1,self.snapshot.limits["voice"].as_u64().unwrap_or(16),cx)?,"requiredTags":c["tags"],"tagMode":c["mode"]}),
                    ),
                ),
                "role" | "tag" => {
                    let mut body = json!({"name":name,"color":s.value("color",cx)});
                    if s.kind == "role" {
                        body["permissions"] = permissions(s)
                    }
                    if !id.is_empty() {
                        body[format!("{}Id", s.kind)] = json!(id)
                    }
                    (
                        "close",
                        "POST",
                        format!("/servers/{server}/{}s", s.kind),
                        Some(body),
                    )
                }
                "confirm" => return Err("Confirm the action with the red button.".into()),
                _ => return Err(String::new()),
            })
        };
        if s.kind == "create" && s.choices["mode"] == "join" {
            let raw = s.value("code", cx);
            if let Ok(url) = url::Url::parse(&raw)
                && url.origin().ascii_serialization() != self.origin
            {
                self.panel.error = "That link belongs to a different Dorham server.".into();
                cx.notify();
                return;
            }
            let code = auth::invite_code(&raw);
            if !safe_key(&code) || code.len() < 10 {
                self.panel.error = "Enter an invitation link or code.".into();
                cx.notify();
                return;
            }
            self.panel_go("invite-preview", json!({"code":code}), w, cx);
            return;
        }
        match send() {
            Ok((action, method, path, body)) => self.panel_request(action, method, path, body, cx),
            Err(e) if e.is_empty() => self.people_submit(w, cx),
            Err(e) => {
                self.panel.error = e;
                cx.notify()
            }
        }
    }
    pub fn community_result(
        &mut self,
        action: &str,
        value: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            "created-channel" => {
                self.navigate_after = Some(json!({"id":self.server,"channelId":value["id"]}));
                self.close_panel(w, cx);
                let _ = self.tx.send(Command::Reload);
            }
            "created-invite" => {
                self.panel.choices["new"] = value["url"].clone();
                self.panel_request(
                    "load",
                    "GET",
                    format!("/servers/{}/invites", self.server),
                    None,
                    cx,
                )
            }
            "revoked" => self.panel_request(
                "load",
                "GET",
                format!("/servers/{}/invites", self.server),
                None,
                cx,
            ),
            "listed" => {
                self.panel.notice = "Public listing updated.".into();
                let _ = self.tx.send(Command::Reload);
            }
            "dm" => {
                self.navigate_after = Some(json!({"dm":value["id"]}));
                self.close_panel(w, cx);
                let _ = self.tx.send(Command::Reload);
            }
            _ => {}
        }
        cx.notify();
    }

    fn category_choices(&self, s: &Panel, cx: &Context<Self>) -> Div {
        let mut options = vec![("", "No category")];
        for cat in self
            .snapshot
            .categories
            .iter()
            .filter(|v| v["serverId"] == self.server)
        {
            options.push((text(cat, "id"), text(cat, "name")))
        }
        s.select("category", &options, cx)
    }
    pub fn community_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let id = text(&p.target, "id");
        let server = &self.server;
        match p.kind.as_str() {
            "create" => {
                if !self.snapshot.me.guest {
                    d = d.child(p.select(
                        "mode",
                        &[
                            ("create", "Create a server"),
                            ("join", "Join with an invite"),
                        ],
                        cx,
                    ))
                }
                if p.choices["mode"] == "join" {
                    d.child(p.input("code", "Invite link or code"))
                        .child(p.submit("View invitation", cx))
                } else {
                    d.child(p.input("name", "Server name"))
                        .child(muted(
                            "Your new server starts with a text channel and a voice lounge.",
                        ))
                        .child(p.submit("Create server", cx))
                }
                .child(separator())
                .child(link(
                    "discover",
                    "globe",
                    "Explore public channels",
                    Value::Null,
                    cx,
                ))
            }
            "discover" => {
                d = d.child(
                    row()
                        .child(p.input("query", "").flex_1())
                        .child(p.submit("Search", cx)),
                );
                if !p.busy && items(&p.data).is_empty() && p.error.is_empty() {
                    d = d.child(muted("No public channels found."))
                }
                for (i, c) in items(&p.data).iter().enumerate() {
                    let public = text(c, "publicId").to_string();
                    let label = if c["joined"] == true { "Open" } else { "Join" };
                    let mut line = row().id(("public", i)).bg(rgb(0x282b35)).p_2().rounded_md();
                    if let Some(pic) = self.art.get(c["serverIcon"].as_str()) {
                        line = line.child(
                            img(pic)
                                .size(px(38.))
                                .object_fit(ObjectFit::Cover)
                                .rounded_lg(),
                        )
                    } else {
                        line = line.child(icon(
                            if c["kind"] == "voice" {
                                "radio"
                            } else {
                                "hash"
                            },
                            22.,
                            0xaaaaff,
                        ))
                    }
                    d = d.child(
                        line.child(
                            column()
                                .flex_1()
                                .gap_1()
                                .child(div().truncate().child(format!(
                                    "{}    @{}",
                                    text(c, "name"),
                                    public
                                )))
                                .child(muted(text(c, "serverName").to_owned()).truncate()),
                        )
                        .child(
                            button("select-channel", label, true).on_click(cx.listener(
                                move |v, _, _, cx| {
                                    v.panel_request(
                                        "joined",
                                        "POST",
                                        "/discovery/channels/join",
                                        Some(json!({"publicId":public})),
                                        cx,
                                    )
                                },
                            )),
                        ),
                    );
                }
                d
            }
            "server" => {
                if let Some(space) = self.space() {
                    if let Some(image) = self.art.get(space.banner.as_deref()) {
                        d = d.child(
                            img(image)
                                .w_full()
                                .h(px(100.))
                                .rounded_md()
                                .object_fit(ObjectFit::Cover),
                        )
                    }
                    d = d.child(label(format!(
                        "{}   ·   {}",
                        space.role,
                        self.members.len().to_string() + " members"
                    )));
                    if self.can("createInvites")
                        || self.can("manageMembers") && self.can("manageChannels")
                    {
                        d = d.child(link(
                            "invites",
                            "user-plus",
                            "Invite people & public ID",
                            Value::Null,
                            cx,
                        ));
                    }
                    d = d.child(link("members", "users", "Members", Value::Null, cx));
                    if self.can("manageChannels") {
                        d = d
                            .child(separator())
                            .child(link(
                                "server-edit",
                                "settings",
                                "Server settings",
                                Value::Null,
                                cx,
                            ))
                            .child(link("channel", "hash", "Create channel", Value::Null, cx))
                            .child(link(
                                "category",
                                "folder-plus",
                                "Create category",
                                Value::Null,
                                cx,
                            ))
                            .child(link("tags", "tag", "Voice tags", Value::Null, cx));
                        if matches!(space.role.as_str(), "administrator" | "owner") {
                            d = d.child(link("roles", "shield", "Custom roles", Value::Null, cx));
                        }
                    }
                    if self.can("manageMembers") {
                        d = d
                            .child(link("bans", "ban", "Banned users", Value::Null, cx))
                            .child(link(
                                "moderation-log",
                                "rotate-ccw-clock",
                                "Moderation log",
                                Value::Null,
                                cx,
                            ))
                    }
                    if space.owner_id != self.snapshot.me.id && !self.snapshot.me.instance_admin {
                        d = d.child(separator()).child(confirmed(
                            "Leave server",
                            format!(
                                "You will need an invitation or a public channel to return to {}.",
                                space.name
                            ),
                            "POST",
                            format!("/servers/{server}/leave"),
                            json!({}),
                            cx,
                        ))
                    }
                }
                d.child(
                    option("reload", "refresh-cw", "Refresh server", false).on_click(cx.listener(
                        |v, _, w, cx| {
                            v.close_panel(w, cx);
                            let _ = v.tx.send(Command::Reload);
                        },
                    )),
                )
            }
            "server-edit" => {
                let Some(space) = self.space() else { return d };
                d = d.child(p.input("name", "Server name"));
                if space.role == "owner" {
                    d = d
                        .child(p.toggle("allowGuests", "Allow guest accounts", cx))
                        .child(p.toggle("allowMemberInvites", "Allow member invitations", cx));
                }
                d = d.child(p.submit("Save changes", cx));
                d = d.child(
                    option("upload-icon", "image", "Upload server icon", false).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.choose_photo(format!("/servers/{}/icon", v.server), "close", cx)
                        }),
                    ),
                );
                if self.snapshot.me.instance_admin {
                    d = d.child(link(
                        "settings-banner",
                        "image",
                        "Community branding",
                        json!({"id":server}),
                        cx,
                    ))
                }
                if space.icon.is_some() {
                    d = d.child(confirmed(
                        "Remove server icon",
                        "Your server will show its initials.".into(),
                        "DELETE",
                        format!("/servers/{server}/icon"),
                        json!({}),
                        cx,
                    ))
                }
                if space.owner_id == self.snapshot.me.id || self.snapshot.me.instance_admin {
                    d = d.child(separator()).child(confirmed(
                        "Delete server",
                        format!(
                            "Permanently remove {} and its channels for everyone.",
                            space.name
                        ),
                        "PATCH",
                        format!("/servers/{server}"),
                        json!({"delete":true}),
                        cx,
                    ))
                }
                d
            }
            "invites" => self.invites_view(d, cx),
            "category" | "channel" => {
                let is_channel = p.kind == "channel";
                let new = id.is_empty();
                d = d.child(p.input("name", "Name"));
                if !new {
                    d = d.child(p.input("position", "Position"))
                }
                if is_channel {
                    if new {
                        d = d.child(p.select("kind", &[("text", "Text"), ("voice", "Voice")], cx))
                    }
                    d = d
                        .child(label("Category"))
                        .child(self.category_choices(p, cx));
                }
                d = d.child(p.submit(if new { "Create" } else { "Save changes" }, cx));
                if !new {
                    d = d.child(separator());
                    if is_channel {
                        d = d
                            .child(link(
                                "permissions",
                                "shield",
                                "Role permissions",
                                json!({"id":id}),
                                cx,
                            ))
                            .child(link(
                                "invites",
                                "mail",
                                "Invitations & public ID",
                                json!({"id":id}),
                                cx,
                            ));
                        if p.target["kind"] == "voice" {
                            d = d.child(link(
                                "voice-policy",
                                "lock",
                                "Voice access & capacity",
                                p.target.clone(),
                                cx,
                            ))
                        }
                    }
                    let (what, msg, path) = if is_channel {
                        (
                            "Delete channel",
                            "All messages in this channel will be removed.",
                            format!("/channels/{id}"),
                        )
                    } else {
                        (
                            "Delete category",
                            "The channels in this category will remain available.",
                            format!("/categories/{id}"),
                        )
                    };
                    d = d.child(confirmed(
                        what,
                        msg.into(),
                        "PATCH",
                        path,
                        json!({"delete":true}),
                        cx,
                    ));
                }
                d
            }
            "permissions" => {
                let mut roles = row();
                for &(role, title) in options_for(self.server_role()) {
                    let ch = id.to_string();
                    roles = roles.child(chip(role, title, p.choices["role"] == role).on_click(
                        cx.listener(move |v, _, w, cx| {
                            v.open_panel("permissions", json!({"id":ch,"role":role}), w, cx)
                        }),
                    ))
                }
                d = d.child(roles);
                if p.data["revision"].is_number() {
                    d = d
                        .child(muted(
                            "Default uses the server role. Changes only affect this channel.",
                        ))
                        .child(permission_form(p, cx, true))
                        .child(p.submit("Save permissions", cx))
                }
                d
            }
            "voice-policy" => {
                d = d
                    .child(p.input("limit", "Maximum people"))
                    .child(p.toggle("locked", "Lock this voice channel", cx))
                    .child(label("Required voice tags"))
                    .child(p.select(
                        "mode",
                        &[("ANY", "Any matching tag"), ("ALL", "All selected tags")],
                        cx,
                    ));
                for (ix, t) in items(&p.data["tags"]).iter().enumerate() {
                    let key = t["id"].clone();
                    let on = items(&p.choices["tags"]).contains(&key);
                    d = d.child(
                        option(
                            ("require", ix),
                            if on { "check" } else { "tag" },
                            text(t, "name").to_owned(),
                            on,
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(list) = v.panel.choices["tags"].as_array_mut() {
                                if on {
                                    list.retain(|i| i != &key)
                                } else {
                                    list.push(key.clone())
                                }
                            }
                            cx.notify()
                        })),
                    )
                }
                if items(&p.data["tags"]).is_empty() {
                    d = d.child(muted(
                        "Create voice tags in server settings to restrict access.",
                    ))
                }
                d.child(p.submit("Save access", cx))
            }
            "tags" | "roles" => {
                let role = p.kind == "roles";
                let key = if role { "role" } else { "tag" };
                d = d.child(link(
                    key,
                    "plus",
                    if role {
                        "Create custom role"
                    } else {
                        "Create voice tag"
                    },
                    Value::Null,
                    cx,
                ));
                for (i, v) in items(&p.data[&p.kind]).iter().enumerate() {
                    let target = v.clone();
                    d = d.child(
                        option(("manage", i), "pencil", text(v, "name").to_owned(), false)
                            .child(
                                div()
                                    .size(px(13.))
                                    .rounded_full()
                                    .bg(rgb(color(text(v, "color")))),
                            )
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.panel_go(key, target.clone(), w, cx)
                            })),
                    )
                }
                d
            }
            "tag" | "role" => {
                d = d.child(p.input("name", "Name")).child(
                    row().child(p.input("color", "Color").flex_1()).child(
                        div()
                            .size(px(32.))
                            .rounded_full()
                            .bg(rgb(color(&p.value("color", cx)))),
                    ),
                );
                if p.kind == "role" {
                    d = d.child(permission_form(p, cx, false))
                }
                d = d.child(p.submit("Save", cx));
                if !id.is_empty() {
                    let mut b = json!({"delete":true});
                    b[format!("{}Id", p.kind)] = json!(id);
                    d = d.child(confirmed(
                        if p.kind == "role" {
                            "Delete role"
                        } else {
                            "Delete voice tag"
                        },
                        "This removes the assignment from every member.".into(),
                        "POST",
                        format!("/servers/{server}/{}s", p.kind),
                        b,
                        cx,
                    ))
                }
                d
            }
            "confirm" => d.child(muted(text(&p.target, "about").to_owned())).child(
                row()
                    .justify_end()
                    .child(
                        button("cancel", "Cancel", false)
                            .on_click(cx.listener(|v, _, w, cx| v.close_panel(w, cx))),
                    )
                    .child(
                        danger("execute", "Confirm").on_click(cx.listener(|v, _, _, cx| {
                            let data = v.panel.target.clone();
                            v.panel_request(
                                "close",
                                text(&data, "method"),
                                text(&data, "path").to_owned(),
                                Some(data["body"].clone()),
                                cx,
                            )
                        })),
                    ),
            ),
            _ => self.people_view(d, cx),
        }
    }
    fn invites_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let s = &self.panel;
        let channel = text(&s.choices, "destination");
        let mut choices = row().flex_wrap();
        for r in self.rooms.iter().filter(|r| r.server == self.server) {
            let ch = r.channel.clone();
            choices = choices.child(
                chip(format!("dest-{ch}"), r.title.clone(), ch == channel).on_click(
                    cx.listener(move |v, _, w, cx| {
                        v.open_panel("invites", json!({"id":ch}), w, cx)
                    }),
                ),
            );
        }
        d = d.child(label("Invite to")).child(choices);
        if self.can("manageChannels") && self.can("manageMembers") && !channel.is_empty() {
            let listed = self
                .channel(channel)
                .and_then(|c| c.public_id.as_ref())
                .is_some();
            d = d.child(
                column()
                    .rounded_lg()
                    .bg(rgb(0x272a36))
                    .p_3()
                    .child(
                        row()
                            .child(icon("globe", 18., 0x939af9))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Public channel ID"),
                            )
                            .child(label(if listed { "LISTED" } else { "PRIVATE" })),
                    )
                    .child(muted(
                        "Choose a searchable ID or clear it to remove the listing.",
                    ))
                    .child(
                        row()
                            .child(div().child("@"))
                            .child(s.input("public", "").flex_1())
                            .child(button("list", "Save ID", false).on_click(cx.listener(
                                |v, _, _, cx| {
                                    let path = format!(
                                        "/channels/{}",
                                        text(&v.panel.choices, "destination")
                                    );
                                    let public = v
                                        .panel
                                        .value("public", cx)
                                        .trim_start_matches('@')
                                        .to_lowercase();
                                    v.panel_request(
                                        "listed",
                                        "PATCH",
                                        path,
                                        Some(json!({"publicId":public})),
                                        cx,
                                    )
                                },
                            ))),
                    ),
            );
        }
        if self.can("createInvites") {
            d = d
                .child(label("Link expires in"))
                .child(s.select(
                    "hours",
                    &[
                        ("1", "1 hour"),
                        ("6", "6 hours"),
                        ("24", "1 day"),
                        ("72", "3 days"),
                        ("168", "7 days"),
                    ],
                    cx,
                ))
                .child(label("Maximum uses"))
                .child(s.select(
                    "uses",
                    &[
                        ("1", "1"),
                        ("5", "5"),
                        ("10", "10"),
                        ("25", "25"),
                        ("50", "50"),
                        ("100", "100"),
                    ],
                    cx,
                ))
                .child(s.submit("Create invite link", cx));
            if let Some(url) = s.choices["new"].as_str() {
                let url = url.to_owned();
                d = d.child(
                    row()
                        .p_2()
                        .rounded_md()
                        .bg(rgb(0x282b35))
                        .child(div().min_w_0().flex_1().truncate().child(url.clone()))
                        .child(
                            button("copy-link", "Copy link", false).on_click(cx.listener(
                                move |v, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                    v.panel.notice = "Link copied".into();
                                    cx.notify()
                                },
                            )),
                        ),
                )
            }
            if !items(&s.data["invites"]).is_empty() {
                d = d.child(separator()).child(label("Active invites"))
            }
            for (ix, item) in items(&s.data["invites"]).iter().enumerate() {
                let url = text(item, "url").to_owned();
                let path = format!("/servers/{}/invites/{}", self.server, text(item, "code"));
                let expires = time_label(item["expiresAt"].as_i64().unwrap_or_default());
                let name = self
                    .channel(text(item, "channelId"))
                    .map_or("Server", |c| c.name.as_str());
                d =
                    d.child(
                        row()
                            .id(("invite", ix))
                            .child(
                                column()
                                    .flex_1()
                                    .gap_1()
                                    .child(div().truncate().child(name.to_string()))
                                    .child(label(format!(
                                        "{} uses left  ·  Expires {expires}",
                                        item["remaining"]
                                    ))),
                            )
                            .child(control("copy", "copy", "Copy invite", false).on_click(
                                cx.listener(move |v, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                    v.panel.notice = "Link copied".into();
                                    cx.notify()
                                }),
                            ))
                            .child(
                                control("revoke", "x", "Revoke this invitation", true).on_click(
                                    cx.listener(move |v, _, _, cx| {
                                        v.panel_request(
                                            "revoked",
                                            "DELETE",
                                            path.clone(),
                                            Some(json!({})),
                                            cx,
                                        )
                                    }),
                                ),
                            ),
                    )
            }
        }
        d
    }
}
