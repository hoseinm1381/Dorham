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
fn role_access(role: &str, key: &str, choice: &Value) -> bool {
    choice.as_bool().unwrap_or_else(|| match key {
        "manageChannels" => role == "administrator",
        "manageMembers" | "moderate" => matches!(role, "administrator" | "moderator"),
        _ => true,
    })
}

impl Desktop {
    fn permission_form(&self, cx: &Context<Desktop>, channel: bool) -> Div {
        let p = &self.panel;
        let mut list = column().gap_1();
        for (key, name) in PERMISSIONS {
            let mut title = column().gap_0().flex_1().child(self.tr(name));
            if channel {
                let allowed = role_access(text(&p.choices, "role"), key, &p.choices[key]);
                title = title.child(
                    label(self.tr(if allowed { "Allowed" } else { "Denied" }))
                        .text_color(rgb(if allowed { 0x76d7ac } else { 0xff9b9b })),
                )
            }
            let mut line = row().child(title);
            for (ix, (name, value)) in [
                ("Inherit", Value::Null),
                ("Allow", json!(true)),
                ("Deny", json!(false)),
            ]
            .into_iter()
            .enumerate()
            {
                line = line.child(
                    chip(
                        format!("{key}-{ix}"),
                        self.tr(name),
                        p.choices[key] == value,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.panel.choices[key] = value.clone();
                        cx.notify()
                    })),
                )
            }
            list = list.child(line)
        }
        list
    }
}
impl Desktop {
    fn validate_number(
        &self,
        p: &Panel,
        id: &str,
        min: u64,
        max: u64,
        cx: &App,
    ) -> Result<u64, String> {
        parse_count(&p.value(id, cx))
            .filter(|n| (*n >= min) && (*n <= max))
            .ok_or_else(|| {
                self.tr("Enter a whole number from {min} to {max}.")
                    .replace("{min}", &min.to_string())
                    .replace("{max}", &max.to_string())
            })
    }
}
fn valid_public_id(value: &str) -> bool {
    value.is_empty()
        || ((3..=32).contains(&value.len())
            && !value.starts_with('-')
            && value
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'))
}
fn parse_count(value: &str) -> Option<u64> {
    value
        .chars()
        .map(|c| match c {
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            _ => c,
        })
        .collect::<String>()
        .parse()
        .ok()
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
    pub(crate) fn can_list_channels(&self) -> bool {
        self.can("manageMembers")
            && self
                .snapshot
                .channels
                .iter()
                .any(|c| c.server_id == self.server && c.permissions["manageChannels"] == true)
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
            "folders" => {
                named(p, self.tr("Server folders"), "folder");
                p.add("name", self.tr("Folder name"), "", false, w, cx)
            }
            "create" => {
                named(p, self.tr("Add a server"), "plus");
                p.choices["mode"] = json!(if self.snapshot.me.guest || target["join"] == true {
                    "join"
                } else {
                    "create"
                });
                p.add("name", self.tr("Name your new server"), "", false, w, cx);
                p.add("code", self.tr("Invite link or code"), "", false, w, cx)
            }
            "discover" => {
                named(p, self.tr("Discover public channels"), "globe");
                p.width = 520.;
                p.add(
                    "query",
                    self.tr("Channel name or public ID"),
                    "",
                    false,
                    w,
                    cx,
                );
                self.start_load(p, "/discovery/channels".into())
            }
            "people" => {
                named(
                    p,
                    self.tr(if self.legacy { "People" } else { "Friends" }),
                    "messages-square",
                );
                p.width = 550.;
                p.choices["tab"] = json!(target["tab"].as_str().unwrap_or("all"));
                p.add("query", self.tr("Find a person"), "", false, w, cx)
            }
            "server" => {
                let Some(s) = self.space() else { return false };
                named(p, &s.name, "users");
                p.width = 800.;
            }
            "server-edit" => {
                let Some(s) = self.space() else { return false };
                named(p, self.tr("Server settings"), "settings");
                p.width = 560.;
                p.add("name", self.tr("Server name"), &s.name, false, w, cx);
                p.choices = json!({"allowGuests":s.allow_guests,"allowMemberInvites":s.allow_member_invites});
            }
            "invites" => {
                named(p, self.tr("Invite people"), "user-plus");
                p.width = 518.;
                let ch = self
                    .channel(id)
                    .or_else(|| self.active_channel())
                    .filter(|c| c.server_id == *server);
                p.add("uses", self.tr("Maximum uses"), "10", false, w, cx);
                p.choices =
                    json!({"destination":ch.map(|c|c.id.as_str()).unwrap_or(""),"hours":"24"});
                p.add(
                    "public",
                    self.tr("Public ID"),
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
                        (true, true) => self.tr("Create category"),
                        (true, false) => self.tr("Edit category"),
                        (false, true) => self.tr("Create channel"),
                        _ => self.tr("Edit channel"),
                    },
                    if category { "folder" } else { "hash" },
                );
                p.add(
                    "name",
                    if category {
                        self.tr("Category name")
                    } else {
                        self.tr("Channel name")
                    },
                    text(&target, "name"),
                    false,
                    w,
                    cx,
                );
                p.add(
                    "position",
                    self.tr("Position"),
                    &target["position"].as_u64().unwrap_or_default().to_string(),
                    false,
                    w,
                    cx,
                );
                p.choices = json!({"kind":target["kind"].as_str().unwrap_or("text"),"category":text(&target,"categoryId")})
            }
            "permissions" => {
                named(p, self.tr("Channel permissions"), "shield");
                p.width = 490.;
                let role = target["role"].as_str().unwrap_or("member");
                p.choices["role"] = json!(role);
                self.start_load(p, format!("/channels/{id}/overrides?role={role}"))
            }
            "voice-policy" => {
                named(p, self.tr("Voice channel access"), "radio");
                p.add(
                    "limit",
                    self.tr("Maximum people"),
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
                    named(p, self.tr("Voice tags"), "tag")
                } else {
                    named(p, self.tr("Custom roles"), "shield")
                }
                self.start_load(p, format!("/servers/{server}/{kind}"))
            }
            "role" | "tag" => {
                named(
                    p,
                    if kind == "tag" {
                        self.tr("Voice tag")
                    } else {
                        self.tr("Custom role")
                    },
                    "tag",
                );
                p.add("name", self.tr("Name"), text(&target, "name"), false, w, cx);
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
        if self.panel.kind == "invites" {
            if self
                .panel
                .fields
                .get("public")
                .is_some_and(|e| e.read(cx).focus_handle(cx).is_focused(w))
            {
                self.save_public_id(cx)
            } else {
                self.create_invitation(cx)
            }
            return;
        }
        if self.panel.kind == "folders" {
            return self.create_folder(w, cx);
        }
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
                        body["position"] = json!(self.validate_number(s, "position", 0, 1000, cx)?);
                        ("close", "PATCH", format!("/{path}/{id}"), Some(body))
                    }
                }
                "permissions" => {
                    if !s.data["revision"].is_number()
                        || s.data["channelId"] != id
                        || s.data["role"] != c["role"]
                    {
                        return Err(self.tr("Reload the current permissions first.").into());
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
                        json!({"locked":c["locked"],"userLimit":self.validate_number(s,"limit",1,self.snapshot.limits["voice"].as_u64().unwrap_or(16),cx)?,"requiredTags":c["tags"],"tagMode":c["mode"]}),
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
                "confirm" => return Err(self.tr("Confirm the action with the red button.").into()),
                _ => return Err(String::new()),
            })
        };
        if s.kind == "create" && s.choices["mode"] == "join" {
            let raw = s.value("code", cx);
            if let Ok(url) = url::Url::parse(&raw)
                && url.origin().ascii_serialization() != self.origin
            {
                self.panel.error = self
                    .tr("That link belongs to a different Dorham server.")
                    .into();
                cx.notify();
                return;
            }
            let code = auth::invite_code(&raw);
            if !safe_key(&code) || code.len() < 10 {
                self.panel.error = self.tr("Enter an invitation link or code.").into();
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
            "revoked" => {
                self.panel.choices["new"] = Value::Null;
                self.panel_request(
                    "load",
                    "GET",
                    format!("/servers/{}/invites", self.server),
                    None,
                    cx,
                )
            }
            "listed" => {
                self.panel.notice = self.tr("Public listing updated.").into();
                let _ = self.tx.send(Command::Reload);
            }
            "quick-message" | "quick-sent" | "call-person" => {
                self.contact_response(action, value, w, cx)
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
        let mut options = vec![("", self.tr("No category"))];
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
                            ("create", self.tr("Create a server")),
                            ("join", self.tr("Join with an invite")),
                        ],
                        cx,
                    ))
                }
                if p.choices["mode"] == "join" {
                    d.child(p.input("code", self.tr("Invite link or code")))
                        .child(p.submit(self.tr("View invitation"), cx))
                } else {
                    d.child(p.input("name", self.tr("Server name")))
                        .child(muted(self.tr(
                            "Your new server starts with a text channel and a voice lounge.",
                        )))
                        .child(p.submit(self.tr("Create server"), cx))
                }
                .child(separator())
                .child(link(
                    "discover",
                    "globe",
                    self.tr("Explore public channels"),
                    Value::Null,
                    cx,
                ))
            }
            "discover" => {
                d = d.child(
                    row()
                        .child(p.input("query", "").flex_1())
                        .child(p.submit(self.tr("Search"), cx)),
                );
                if !p.busy && items(&p.data).is_empty() && p.error.is_empty() {
                    d = d.child(muted(self.tr("No public channels found.")))
                }
                for (i, c) in items(&p.data).iter().enumerate() {
                    let public = text(c, "publicId").to_string();
                    let label = if c["joined"] == true {
                        self.tr("Open")
                    } else {
                        self.tr("Join")
                    };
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
            "folders" => self.folders_view(d, cx),
            "server" => {
                let fa = self.snapshot.me.language.as_deref() == Some("fa-IR");
                if let Some(space) = self.space().cloned() {
                    let manage = self.can("manageChannels");
                    let can_invites = self.can("createInvites") || self.can_list_channels();
                    let can_roles = matches!(space.role.as_str(), "administrator" | "owner");
                    let can_mod = self.can("manageMembers");

                    let mut nav = column()
                        .w(px(212.))
                        .flex_none()
                        .gap_1()
                        .p_2()
                        .rounded_lg()
                        .bg(rgb(0x191b22))
                        .border_1()
                        .border_color(rgb(0x2c3040));

                    if let Some(image) = self.art.get(space.banner.as_deref()) {
                        nav = nav.child(
                            img(image)
                                .w_full()
                                .h(px(64.))
                                .rounded_md()
                                .object_fit(ObjectFit::Cover),
                        );
                    }
                    nav = nav.child(
                        column()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .truncate()
                                    .child(space.name.clone()),
                            )
                            .child(
                                row()
                                    .gap_1()
                                    .items_center()
                                    .child(
                                        div()
                                            .px_2()
                                            .py(px(1.))
                                            .rounded_full()
                                            .text_xs()
                                            .bg(rgb(0x2e3552))
                                            .text_color(rgb(0xaeb9ff))
                                            .child(space.role.clone()),
                                    )
                                    .child(muted(format!(
                                        "{} {}",
                                        self.members.len(),
                                        self.tr("Members")
                                    ))),
                            ),
                    );
                    nav = nav.child(separator()).child(
                        div()
                            .px_2()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0x8891ad))
                            .child(if fa {
                                "تنظیمات سرور"
                            } else {
                                "SERVER"
                            }),
                    );
                    if manage {
                        nav = nav.child(link(
                            "server-edit",
                            "settings",
                            self.tr("Server settings"),
                            Value::Null,
                            cx,
                        ));
                    }
                    if can_invites {
                        nav = nav.child(link(
                            "invites",
                            "user-plus",
                            self.tr("Invite people & public ID"),
                            Value::Null,
                            cx,
                        ));
                    }
                    nav = nav.child(link(
                        "folders",
                        "folder",
                        self.tr("Server folders"),
                        json!({"id":space.id}),
                        cx,
                    ));

                    nav = nav.child(separator()).child(
                        div()
                            .px_2()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0x8891ad))
                            .child(if fa {
                                "اعضا و دسترسی‌ها"
                            } else {
                                "COMMUNITY"
                            }),
                    );
                    nav = nav.child(link(
                        "members",
                        "users",
                        self.tr("Members"),
                        Value::Null,
                        cx,
                    ));
                    if manage {
                        nav =
                            nav.child(link("tags", "tag", self.tr("Voice tags"), Value::Null, cx));
                    }
                    if can_roles {
                        nav = nav.child(link(
                            "roles",
                            "shield",
                            self.tr("Custom roles"),
                            Value::Null,
                            cx,
                        ));
                    }
                    if can_mod {
                        nav = nav
                            .child(link(
                                "bans",
                                "ban",
                                self.tr("Banned users"),
                                Value::Null,
                                cx,
                            ))
                            .child(link(
                                "moderation-log",
                                "rotate-ccw-clock",
                                self.tr("Moderation log"),
                                Value::Null,
                                cx,
                            ));
                    }
                    nav = nav.child(separator()).child(
                        option("reload", "refresh-cw", self.tr("Refresh server"), false).on_click(
                            cx.listener(|v, _, w, cx| {
                                v.close_panel(w, cx);
                                let _ = v.tx.send(Command::Reload);
                            }),
                        ),
                    );
                    if space.owner_id != self.snapshot.me.id && !self.snapshot.me.instance_admin {
                        nav = nav.child(confirmed(
                            self.tr("Leave server"),
                            self.tr("You will need an invitation or a public channel to return to {name}.")
                                .replace("{name}", &space.name),
                            "POST",
                            format!("/servers/{server}/leave"),
                            json!({}),
                            cx,
                        ));
                    }

                    // Right content area: modern Channels & Categories Workspace
                    let mut cats: Vec<_> = self
                        .snapshot
                        .categories
                        .iter()
                        .filter(|c| text(c, "serverId") == space.id)
                        .cloned()
                        .collect();
                    cats.sort_by_key(|c| c["position"].as_i64().unwrap_or(0));
                    let mut chans: Vec<_> = self
                        .snapshot
                        .channels
                        .iter()
                        .filter(|c| c.server_id == space.id)
                        .cloned()
                        .collect();
                    chans.sort_by_key(|c| (c.kind != "text", c.position));

                    let mut content = column().flex_1().min_w_0().gap_3();
                    content = content.child(
                        row()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(16.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(if fa {
                                                "کانال‌ها و دسته‌بندی‌ها"
                                            } else {
                                                "Channels & Categories"
                                            }),
                                    )
                                    .child(muted(if fa {
                                        format!("{} کانال  ·  {} دسته‌بندی", chans.len(), cats.len())
                                    } else {
                                        format!(
                                            "{} channels  ·  {} categories",
                                            chans.len(),
                                            cats.len()
                                        )
                                    })),
                            )
                            .when(manage, |r| {
                                r.child(
                                    chip(
                                        "ws-new-channel",
                                        format!("+ {}", self.tr("Create channel")),
                                        true,
                                    )
                                    .on_click(cx.listener(
                                        |v, _, w, cx| v.open_panel("channel", Value::Null, w, cx),
                                    )),
                                )
                                .child(
                                    chip(
                                        "ws-new-category",
                                        format!("+ {}", self.tr("Create category")),
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        |v, _, w, cx| v.open_panel("category", Value::Null, w, cx),
                                    )),
                                )
                            }),
                    );

                    let channel_row = |ch: &model::Channel, ix: usize| {
                        let cid = ch.id.clone();
                        let cname = ch.name.clone();
                        let ckind = ch.kind.clone();
                        let cpos = ch.position;
                        let ccat = ch.category_id.clone().unwrap_or_default();
                        let target = json!({"id":cid,"name":cname,"kind":ckind,"position":cpos,"categoryId":ccat});
                        let target_edit = target.clone();
                        let target_perm = json!({"id":ch.id});
                        let target_vp = target.clone();
                        let can_edit = ch.permissions["manageChannels"] == true;
                        let is_voice = ch.kind == "voice";
                        row()
                            .id(("ws-ch", ix))
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py(px(6.))
                            .rounded_md()
                            .bg(rgb(0x252936))
                            .border_1()
                            .border_color(rgb(0x33384a))
                            .child(icon(
                                if is_voice { "volume-2" } else { "hash" },
                                15.,
                                if is_voice { 0x86e5bd } else { 0xaeb9ff },
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(ch.name.clone()),
                            )
                            .when_some(ch.public_id.clone(), |r, pid| {
                                r.child(
                                    div()
                                        .px_2()
                                        .py(px(1.))
                                        .rounded_full()
                                        .text_xs()
                                        .bg(rgb(0x243b35))
                                        .text_color(rgb(0x86e5bd))
                                        .child(pid),
                                )
                            })
                            .when(can_edit, |r| {
                                r.child(
                                    chip(
                                        ("ws-edit", ix),
                                        if fa { "ویرایش" } else { "Edit" },
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, w, cx| {
                                            v.open_panel("channel", target_edit.clone(), w, cx)
                                        },
                                    )),
                                )
                                .when(!options_for(self.server_role()).is_empty(), |r| {
                                    r.child(
                                        chip(
                                            ("ws-perm", ix),
                                            if fa {
                                                "دسترسی‌ها"
                                            } else {
                                                "Permissions"
                                            },
                                            false,
                                        )
                                        .on_click(
                                            cx.listener(move |v, _, w, cx| {
                                                v.open_panel(
                                                    "permissions",
                                                    target_perm.clone(),
                                                    w,
                                                    cx,
                                                )
                                            }),
                                        ),
                                    )
                                })
                                .when(is_voice, |r| {
                                    r.child(
                                        chip(
                                            ("ws-vp", ix),
                                            if fa {
                                                "قوانین ویس"
                                            } else {
                                                "Voice access"
                                            },
                                            false,
                                        )
                                        .on_click(
                                            cx.listener(move |v, _, w, cx| {
                                                v.open_panel(
                                                    "voice-policy",
                                                    target_vp.clone(),
                                                    w,
                                                    cx,
                                                )
                                            }),
                                        ),
                                    )
                                })
                            })
                    };

                    let mut row_idx = 0usize;
                    for (ci, cat) in cats.iter().enumerate() {
                        let cat_id = text(cat, "id");
                        let cat_name = text(cat, "name");
                        let cat_pos = cat["position"].as_i64().unwrap_or(0);
                        let cat_chans: Vec<_> = chans
                            .iter()
                            .filter(|c| c.category_id.as_deref() == Some(cat_id))
                            .collect();
                        let cat_target = json!({"id":cat_id,"name":cat_name,"position":cat_pos});
                        let mut card = column()
                            .gap_2()
                            .p_3()
                            .rounded_lg()
                            .bg(rgb(0x1d202b))
                            .border_1()
                            .border_color(rgb(0x2f3447))
                            .child(
                                row()
                                    .items_center()
                                    .gap_2()
                                    .child(icon("folder", 15., 0x9aa4c7))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(format!("{cat_name} ({})", cat_chans.len())),
                                    )
                                    .when(manage, |r| {
                                        r.child(
                                            chip(
                                                ("ws-cat-edit", ci),
                                                if fa { "ویرایش دسته" } else { "Edit" },
                                                false,
                                            )
                                            .on_click(
                                                cx.listener(move |v, _, w, cx| {
                                                    v.open_panel(
                                                        "category",
                                                        cat_target.clone(),
                                                        w,
                                                        cx,
                                                    )
                                                }),
                                            ),
                                        )
                                    }),
                            );
                        if cat_chans.is_empty() {
                            card = card.child(muted(if fa {
                                "هنوز کانالی در این دسته‌بندی نیست."
                            } else {
                                "No channels in this category yet."
                            }));
                        } else {
                            for ch in cat_chans {
                                card = card.child(channel_row(ch, row_idx));
                                row_idx += 1;
                            }
                        }
                        content = content.child(card);
                    }

                    let uncat: Vec<_> = chans
                        .iter()
                        .filter(|c| {
                            c.category_id
                                .as_deref()
                                .is_none_or(|cid| !cats.iter().any(|cat| text(cat, "id") == cid))
                        })
                        .collect();
                    if !uncat.is_empty() {
                        let mut card = column()
                            .gap_2()
                            .p_3()
                            .rounded_lg()
                            .bg(rgb(0x1d202b))
                            .border_1()
                            .border_color(rgb(0x2f3447))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0x9aa4c7))
                                    .child(if cats.is_empty() {
                                        if fa {
                                            format!("کانال‌ها ({})", uncat.len())
                                        } else {
                                            format!("Channels ({})", uncat.len())
                                        }
                                    } else if fa {
                                        format!("بدون دسته‌بندی ({})", uncat.len())
                                    } else {
                                        format!("Uncategorized ({})", uncat.len())
                                    }),
                            );
                        for ch in uncat {
                            card = card.child(channel_row(ch, row_idx));
                            row_idx += 1;
                        }
                        content = content.child(card);
                    }

                    d = d.child(
                        div()
                            .flex()
                            .items_start()
                            .gap_3()
                            .w_full()
                            .child(nav)
                            .child(content),
                    );
                }
                d
            }
            "server-edit" => {
                let Some(space) = self.space() else { return d };
                d = d.child(p.input("name", self.tr("Server name")));
                d = d.child(p.toggle("allowGuests", self.tr("Allow guest accounts"), cx));
                if space.role == "owner" {
                    d = d.child(p.toggle(
                        "allowMemberInvites",
                        self.tr("Allow member invitations"),
                        cx,
                    ));
                }
                d = d.child(p.submit(self.tr("Save changes"), cx));
                d = d.child(
                    option("upload-icon", "image", self.tr("Upload server icon"), false).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.choose_photo(format!("/servers/{}/icon", v.server), "close", cx)
                        }),
                    ),
                );
                if self.snapshot.me.instance_admin {
                    d = d.child(link(
                        "settings-banner",
                        "image",
                        self.tr("Community branding"),
                        json!({"id":server}),
                        cx,
                    ))
                }
                if space.icon.is_some() {
                    d = d.child(confirmed(
                        self.tr("Remove server icon"),
                        self.tr("Your server will show its initials.").into(),
                        "DELETE",
                        format!("/servers/{server}/icon"),
                        json!({}),
                        cx,
                    ))
                }
                if space.role == "owner" {
                    d = d.child(separator()).child(confirmed(
                        self.tr("Delete server"),
                        self.tr("Permanently remove {name} and its channels for everyone.")
                            .replace("{name}", &space.name),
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
                d = d.child(p.input("name", self.tr("Name")));
                if !new {
                    d = d.child(p.input("position", self.tr("Position")))
                }
                if is_channel {
                    if new {
                        d = d.child(p.select(
                            "kind",
                            &[("text", self.tr("Text")), ("voice", self.tr("Voice"))],
                            cx,
                        ))
                    }
                    d = d
                        .child(label(self.tr("Category")))
                        .child(self.category_choices(p, cx));
                }
                d = d.child(p.submit(
                    if new {
                        self.tr("Create")
                    } else {
                        self.tr("Save changes")
                    },
                    cx,
                ));
                if !new {
                    d = d.child(separator());
                    if is_channel {
                        if !options_for(self.server_role()).is_empty() {
                            d = d.child(link(
                                "permissions",
                                "shield",
                                self.tr("Role permissions"),
                                json!({"id":id}),
                                cx,
                            ))
                        }
                        if self.can("createInvites") || self.can("manageMembers") {
                            d = d.child(link(
                                "invites",
                                "mail",
                                self.tr("Invitations & public ID"),
                                json!({"id":id}),
                                cx,
                            ));
                        }
                        if p.target["kind"] == "voice" {
                            d = d.child(link(
                                "voice-policy",
                                "lock",
                                self.tr("Voice access & capacity"),
                                p.target.clone(),
                                cx,
                            ))
                        }
                    }
                    let (what, msg, path) = if is_channel {
                        (
                            self.tr("Delete channel"),
                            self.tr("All messages in this channel will be removed."),
                            format!("/channels/{id}"),
                        )
                    } else {
                        (
                            self.tr("Delete category"),
                            self.tr("The channels in this category will remain available."),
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
                    roles = roles.child(
                        chip(role, self.tr(title), p.choices["role"] == role).on_click(
                            cx.listener(move |v, _, w, cx| {
                                v.open_panel("permissions", json!({"id":ch,"role":role}), w, cx)
                            }),
                        ),
                    )
                }
                if let Some(ch) = self.channel(id) {
                    d = d.child(heading(ch.name.clone()))
                }
                d = d.child(roles);
                if !p.busy && !p.error.is_empty() {
                    let reload = json!({"id":id,"role":p.choices["role"]});
                    d = d.child(
                        button("reload", self.tr("Retry"), false).on_click(cx.listener(
                            move |v, _, w, cx| v.open_panel("permissions", reload.clone(), w, cx),
                        )),
                    );
                }
                if p.data["revision"].is_number()
                    && p.data["channelId"] == id
                    && p.data["role"] == p.choices["role"]
                {
                    d = d
                        .child(muted(
                            self.tr("Access shown includes role defaults and channel overrides. Custom roles can also affect access."),
                        ))
                        .child(self.permission_form(cx, true))
                        .child(p.submit(self.tr("Save permissions"), cx))
                }
                d
            }
            "voice-policy" => {
                d = d
                    .child(p.input("limit", self.tr("Maximum people")))
                    .child(p.toggle("locked", self.tr("Lock this voice channel"), cx))
                    .child(label(self.tr("Required voice tags")))
                    .child(p.select(
                        "mode",
                        &[
                            ("ANY", self.tr("Any matching tag")),
                            ("ALL", self.tr("All selected tags")),
                        ],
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
                        self.tr("Create voice tags in server settings to restrict access."),
                    ))
                }
                d.child(p.submit(self.tr("Save access"), cx))
            }
            "tags" | "roles" => {
                let role = p.kind == "roles";
                let key = if role { "role" } else { "tag" };
                d = d.child(link(
                    key,
                    "plus",
                    if role {
                        self.tr("Create custom role")
                    } else {
                        self.tr("Create voice tag")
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
                d = d.child(p.input("name", self.tr("Name"))).child(
                    row()
                        .child(p.input("color", self.tr("Color")).flex_1())
                        .child(
                            div()
                                .size(px(32.))
                                .rounded_full()
                                .bg(rgb(color(&p.value("color", cx)))),
                        ),
                );
                if p.kind == "role" {
                    d = d.child(self.permission_form(cx, false))
                }
                d = d.child(p.submit(self.tr("Save"), cx));
                if !id.is_empty() {
                    let mut b = json!({"delete":true});
                    b[format!("{}Id", p.kind)] = json!(id);
                    d = d.child(confirmed(
                        if p.kind == "role" {
                            self.tr("Delete role")
                        } else {
                            self.tr("Delete voice tag")
                        },
                        self.tr("This removes the assignment from every member.")
                            .into(),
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
                        button("cancel", self.tr("Cancel"), false)
                            .on_click(cx.listener(|v, _, w, cx| v.close_panel(w, cx))),
                    )
                    .child(danger("execute", self.tr("Confirm")).on_click(cx.listener(
                        |v, _, _, cx| {
                            let data = v.panel.target.clone();
                            v.panel_request(
                                "close",
                                text(&data, "method"),
                                text(&data, "path").to_owned(),
                                Some(data["body"].clone()),
                                cx,
                            )
                        },
                    ))),
            ),
            _ => self.people_view(d, cx),
        }
    }
    fn create_invitation(&mut self, cx: &mut Context<Self>) {
        if !self.can("createInvites") || self.panel.busy {
            return;
        }
        let c = &self.panel.choices;
        let uses = match self.validate_number(&self.panel, "uses", 1, 100, cx) {
            Ok(uses) => uses,
            Err(e) => {
                self.panel.error = e;
                cx.notify();
                return;
            }
        };
        let mut body = json!({"hours":text(c,"hours").parse::<u64>().unwrap_or(24),"uses":uses});
        if !text(c, "destination").is_empty() {
            body["channelId"] = c["destination"].clone()
        }
        self.panel_request(
            "created-invite",
            "POST",
            format!("/servers/{}/invites", self.server),
            Some(body),
            cx,
        )
    }
    fn save_public_id(&mut self, cx: &mut Context<Self>) {
        let id = text(&self.panel.choices, "destination");
        if !self.can("manageMembers")
            || !self.channel(id).is_some_and(|c| {
                c.server_id == self.server && c.permissions["manageChannels"] == true
            })
        {
            return;
        }
        let public = self
            .panel
            .value("public", cx)
            .trim_start_matches('@')
            .to_lowercase();
        if !valid_public_id(&public) {
            self.panel.error = self
                .tr("Use 3–32 letters (a–z), digits or hyphens. Start with a letter or digit.")
                .into();
            cx.notify();
            return;
        }
        self.panel_request(
            "listed",
            "PATCH",
            format!("/channels/{id}"),
            Some(json!({"publicId":public})),
            cx,
        )
    }
    fn invite_destination(&mut self, channel: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel.busy || self.panel.choices["destination"] == channel {
            return;
        }
        self.panel.choices["new"] = Value::Null;
        let public = self
            .channel(channel)
            .and_then(|c| c.public_id.clone())
            .unwrap_or_default();
        self.panel.choices["destination"] = json!(channel);
        if let Some(e) = self.panel.fields.get("public") {
            field(e, public, w, cx)
        }
        self.panel.error.clear();
        self.panel.notice.clear();
        cx.notify()
    }
    fn invites_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let s = &self.panel;
        let channel = text(&s.choices, "destination");
        let mut choices = row().flex_wrap();
        if self.can("createInvites") {
            choices = choices.child(
                chip(
                    "first-text",
                    self.tr("First available text channel"),
                    channel.is_empty(),
                )
                .on_click(cx.listener(|v, _, w, cx| v.invite_destination("", w, cx))),
            );
        }
        for r in self.rooms.iter().filter(|r| r.server == self.server) {
            let ch = r.channel.clone();
            choices = choices.child(
                chip(format!("dest-{ch}"), r.title.clone(), ch == channel)
                    .on_click(cx.listener(move |v, _, w, cx| v.invite_destination(&ch, w, cx))),
            );
        }
        d = d.child(label(self.tr("Invite to"))).child(choices);
        if self.can("manageMembers")
            && self.channel(channel).is_some_and(|c| {
                c.server_id == self.server && c.permissions["manageChannels"] == true
            })
        {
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
                                    .child(self.tr("Public channel ID")),
                            )
                            .child(label(if listed {
                                self.tr("LISTED")
                            } else {
                                self.tr("PRIVATE")
                            })),
                    )
                    .child(muted(self.tr(
                        "Choose a searchable ID or clear it to remove the listing.",
                    )))
                    .child(
                        row()
                            .child(div().child("@"))
                            .child(s.input("public", "").flex_1())
                            .child(
                                button("list", self.tr("Save ID"), false)
                                    .on_click(cx.listener(|v, _, _, cx| v.save_public_id(cx))),
                            ),
                    ),
            );
        }
        if self.can("createInvites") {
            d = d
                .child(label(self.tr("Link expires in")))
                .child(s.select(
                    "hours",
                    &[
                        ("1", self.tr("1 hour")),
                        ("6", self.tr("6 hours")),
                        ("24", self.tr("1 day")),
                        ("72", self.tr("3 days")),
                        ("168", self.tr("7 days")),
                    ],
                    cx,
                ))
                .child(s.input("uses", self.tr("Maximum uses")))
                .child(
                    row()
                        .flex_wrap()
                        .children([1, 5, 10, 25, 50, 100].into_iter().map(|n| {
                            let uses = n.to_string();
                            chip(
                                format!("uses-{n}"),
                                uses.clone(),
                                s.value("uses", cx) == uses,
                            )
                            .on_click(cx.listener(
                                move |v, _, w, cx| {
                                    if let Some(e) = v.panel.fields.get("uses") {
                                        field(e, uses.clone(), w, cx)
                                    }
                                    cx.notify()
                                },
                            ))
                        })),
                )
                .child(
                    button("create-invite", self.tr("Create invite link"), true)
                        .on_click(cx.listener(|v, _, _, cx| v.create_invitation(cx))),
                );
            if let Some(url) = s.choices["new"].as_str() {
                let url = url.to_owned();
                d = d.child(
                    row()
                        .p_2()
                        .rounded_md()
                        .bg(rgb(0x282b35))
                        .child(div().min_w_0().flex_1().truncate().child(url.clone()))
                        .child(button("copy-link", self.tr("Copy link"), false).on_click(
                            cx.listener(move |v, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                v.panel.notice = v.tr("Link copied").into();
                                cx.notify()
                            }),
                        )),
                )
            }
            if !items(&s.data["invites"]).is_empty() {
                d = d.child(separator()).child(label(self.tr("Active invites")))
            }
            for (ix, item) in items(&s.data["invites"]).iter().enumerate() {
                let url = text(item, "url").to_owned();
                let path = format!("/servers/{}/invites/{}", self.server, text(item, "code"));
                let expires = time_label(item["expiresAt"].as_i64().unwrap_or_default());
                let name = self
                    .channel(text(item, "channelId"))
                    .map_or(self.tr("Server"), |c| c.name.as_str());
                d = d.child(
                    row()
                        .id(("invite", ix))
                        .child(
                            column()
                                .flex_1()
                                .gap_1()
                                .child(div().truncate().child(name.to_string()))
                                .child(label(format!(
                                    "{} {} · {} {expires}",
                                    item["remaining"],
                                    self.tr("joins remaining"),
                                    self.tr("Expires")
                                ))),
                        )
                        .child(
                            control("copy", "copy", self.tr("Copy invite"), false).on_click(
                                cx.listener(move |v, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                    v.panel.notice = v.tr("Link copied").into();
                                    cx.notify()
                                }),
                            ),
                        )
                        .child(
                            control("revoke", "x", self.tr("Revoke this invitation"), true)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.panel_request(
                                        "revoked",
                                        "DELETE",
                                        path.clone(),
                                        Some(json!({})),
                                        cx,
                                    )
                                })),
                        ),
                )
            }
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::{Panel, Value, json, parse_count, permissions, role_access, valid_public_id};
    #[test]
    fn public_channel_ids_allow_unlisting_but_reject_invalid_names() {
        assert!(valid_public_id(""));
        assert!(valid_public_id("board-games-2"));
        assert!(!valid_public_id("-game"));
        assert!(!valid_public_id("ab"));
        assert!(!valid_public_id("two words"));
        assert!(!valid_public_id(&"x".repeat(33)));
    }
    #[test]
    fn invite_count_accepts_persian_arabic_and_ascii_digits() {
        assert_eq!(parse_count("۴۲"), Some(42));
        assert_eq!(parse_count("٨"), Some(8));
        assert_eq!(parse_count("17"), Some(17));
        assert_eq!(parse_count("1.5"), None);
    }
    #[test]
    fn permission_inheritance_preserves_explicit_denies_and_allows() {
        let mut p = Panel::default();
        p.choices = json!({"role":"moderator","write":false,"share":null,"manageChannels":true});
        assert_eq!(
            permissions(&p),
            json!({"write":false,"manageChannels":true})
        );
        assert!(!role_access("moderator", "write", &p.choices["write"]));
        assert!(role_access("moderator", "share", &p.choices["share"]));
        assert!(!role_access("member", "moderate", &Value::Null));
        assert!(role_access("moderator", "moderate", &Value::Null));
        assert!(!role_access("moderator", "manageChannels", &Value::Null));
        assert!(role_access("administrator", "manageChannels", &Value::Null));
    }
}
