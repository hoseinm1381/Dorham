//! These controls mirror the instance settings in AccountControls.tsx.
//! Server membership, permissions and moderation live in community.rs.
use super::*;
use panels::link;

const USERS: u64 = 250;
const PAGE: usize = 25;
pub(super) fn title(key: &str) -> Option<&'static str> {
    Some(match key {
        "settings-advanced" => "Administration",
        "settings-manage" => "Global administration",
        "settings-audit" => "Administration audit",
        "settings-communities" => "Community branding",
        "settings-banner" => "Community branding",
        _ => return None,
    })
}
fn offset(target: &Value) -> u64 {
    target["offset"].as_u64().unwrap_or_default().min(1_000_000)
}
fn elevated(me: &User) -> bool {
    !me.guest && me.instance_admin && !me.must_change_password
}
fn allowed(actor: &str, user: &Value, op: &str) -> bool {
    let id = text(user, "id");
    if !safe_key(id)
        || actor.is_empty()
        || id == actor
        || text(user, "username").is_empty()
        || user["instanceAdmin"] != false
        || user["deleted"] == true
    {
        return false;
    }
    match op {
        "ban" => user["banned"] == false,
        "unban" => user["banned"] == true,
        "revoke" => true,
        "resetPassword" => user["guest"] == false,
        _ => false,
    }
}
fn admin_operation(actor: &str, user: &Value, op: &str, typed: &str) -> Option<(String, Value)> {
    if !allowed(actor, user, op) || !text(user, "username").eq_ignore_ascii_case(typed.trim()) {
        return None;
    }
    Some((
        format!("/admin/users/{}", text(user, "id")),
        json!({"action":op}),
    ))
}
fn global_features_enabled(data: &Value) -> bool {
    data["settings"]["communityPlus"] != false
}
fn grant_valid(server: &Value, now: i64) -> bool {
    server["expires_at"]
        .as_i64()
        .is_some_and(|t| t == 0 || t > now)
}
fn catalog_banner_url(row: &Value) -> Option<String> {
    let id = text(row, "id");
    let digest = text(row, "digest");
    if !safe_key(id) || !safe_key(digest) {
        return None;
    }
    Some(format!("/catalog/{id}/{digest}"))
}
fn selectable_banner(item: &Value, server: &str) -> bool {
    let scope = text(item, "server_id");
    item["kind"] == "banner"
        && (scope.is_empty() || scope == server)
        && (item["active"] == true || item["active"] == 1)
        && (item["published"] == true || item["published"] == 1)
        && catalog_banner_url(item).is_some()
}
fn branding_payload(
    data: &Value,
    id: &str,
    banner: &str,
    blurb: &str,
    raw: &str,
    now: i64,
) -> Result<Value, &'static str> {
    if !safe_key(id)
        || text(&data["server"], "id") != id
        || !global_features_enabled(data)
        || !grant_valid(&data["server"], now)
    {
        return Err("Community Plus is required to edit this server’s branding.");
    }
    if !banner.is_empty()
        && !items(&data["catalog"])
            .iter()
            .any(|e| selectable_banner(e, id) && e["id"] == banner)
    {
        return Err("Choose an available banner or remove the current banner.");
    }
    if blurb.trim().encode_utf16().count() > 240 {
        return Err("Use up to 240 characters for the invitation.");
    }
    let Some(slots) = raw
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|n| (8..=64).contains(n))
    else {
        return Err("Choose between 8 and 64 emoji slots.");
    };
    Ok(json!({"bannerId":banner,"blurb":blurb.trim(),"emojiSlots":slots}))
}
const OPS: &[(&str, &str, &str, &str)] = &[
    (
        "ban",
        "ban",
        "Ban globally",
        "This disconnects the account from voice, signs out every device and prevents future sign-ins.",
    ),
    (
        "unban",
        "shield-check",
        "Unban",
        "This allows the account to sign in again.",
    ),
    (
        "revoke",
        "log-out",
        "Revoke sessions",
        "This disconnects the account from voice and signs out all its devices.",
    ),
    (
        "resetPassword",
        "key-round",
        "Temporary password",
        "This signs out all devices and removes this account’s recovery codes and supporting question.",
    ),
];

impl Desktop {
    pub(super) fn setup_admin(
        &self,
        p: &mut Panel,
        load: &mut Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let me = &self.snapshot.me;
        if me.guest || me.must_change_password {
            return false;
        }
        if !me.instance_admin {
            if p.kind != "settings-advanced" {
                return false;
            }
            p.add("secret", self.tr("Setup code"), "", true, w, cx);
            return true;
        }
        let query = text(&p.target, "filter").to_owned();
        match p.kind.as_str() {
            "settings-advanced" => {
                p.add("filter", self.tr("Find an account"), &query, false, w, cx);
                p.choices["page"] = p.target["page"].clone();
                *load = Some(format!("/admin/users?offset={}", offset(&p.target)));
            }
            "settings-manage" => {
                if !allowed(&me.id, &p.target["user"], "revoke") {
                    return false;
                }
                p.add(
                    "confirm",
                    self.tr("Confirm target username"),
                    "",
                    false,
                    w,
                    cx,
                );
            }
            "settings-audit" => {
                let before = p.target["before"].as_i64().filter(|i| *i > 0);
                p.add("filter", self.tr("Search activity"), "", false, w, cx);
                *load = Some(
                    before
                        .map(|ts| format!("/admin/audit?before={ts}"))
                        .unwrap_or_else(|| "/admin/audit".into()),
                );
            }
            "settings-communities" => {
                p.add("filter", self.tr("Find a server"), "", false, w, cx);
                *load = Some("/admin/features".into());
            }
            "settings-banner" if safe_key(text(&p.target, "id")) => {
                p.busy = true;
                self.request(
                    &format!("ui/{}/admin-branding", p.id),
                    "GET",
                    "/admin/features",
                    None,
                );
            }
            _ => return false,
        }
        true
    }
    fn admin_search(&self, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        if !elevated(&self.snapshot.me) {
            if self.snapshot.me.instance_admin {
                return column().child(muted(
                    self.tr("Change your temporary password before continuing."),
                ));
            }
            if p.choices["claimed"] == true {
                return column().child(muted(self.tr("Administrator access granted.")));
            }
            return column()
                .gap_3()
                .child(label(self.tr("Claim instance administration")))
                .child(muted(self.tr(
                    "Only the operator setting up this Dorham instance needs this one-time code.",
                )))
                .child(p.input("secret", self.tr("Setup code")))
                .child(row().child(p.submit(self.tr("Claim administration"), cx)));
        }
        let query = p.value("filter", cx);
        let norm_query = norm(query.trim_start_matches('@'));
        let off = offset(&p.target);
        let users = items(&p.data["users"]);
        let found = users
            .iter()
            .filter(|u| {
                norm_query.is_empty()
                    || norm(text(u, "displayName")).contains(&norm_query)
                    || norm(text(u, "username")).contains(&norm_query)
            })
            .collect::<Vec<_>>();
        let pages = found.len().max(1).div_ceil(PAGE);
        let page = (p.choices["page"].as_u64().unwrap_or_default() as usize).min(pages - 1);
        let mut d=column().gap_1()
            .child(label(self.tr("Global administration")))
            .child(muted(self.tr("Account bans and password resets affect the entire instance. The super-admin account is protected.")))
            .child(link("settings-audit","rotate-ccw-clock",self.tr("Administration audit"),Value::Null,cx))
            .child(link("settings-communities","image",self.tr("Community branding"),Value::Null,cx))
            .child(separator()).child(p.input("filter",self.tr("Find an account")));
        if users.is_empty() && !p.busy && p.error.is_empty() {
            d = d.child(muted(self.tr("No accounts on this page.")))
        } else if found.is_empty() && !p.busy && p.error.is_empty() {
            d = d.child(muted(self.tr("No matching accounts on this page.")))
        }
        let mut controls = row().flex_wrap().gap_2().py_2().flex_none();
        if off > 0 {
            let filter = query.clone();
            controls = controls.child(
                chip("previous-accounts", self.tr("Previous 250"), false).on_click(cx.listener(
                    move |v, _, w, cx| {
                        v.open_panel(
                            "settings-advanced",
                            json!({"offset":off.saturating_sub(USERS),"filter":filter}),
                            w,
                            cx,
                        )
                    },
                )),
            );
        }
        controls = controls.child(muted(format!(
            "{}–{}  ·  {} {}",
            off + u64::from(!users.is_empty()),
            off + users.len() as u64,
            found.len(),
            self.tr("matches")
        )));
        if users.len() == USERS as usize && off + USERS <= 1_000_000 {
            let filter = query.clone();
            controls = controls.child(chip("next-accounts", self.tr("Next 250"), false).on_click(
                cx.listener(move |v, _, w, cx| {
                    v.open_panel(
                        "settings-advanced",
                        json!({"offset":off+USERS,"filter":filter}),
                        w,
                        cx,
                    )
                }),
            ));
        }
        controls = controls.child(
            control("refresh-admin", "refresh-cw", self.tr("Refresh"), false).on_click(
                cx.listener(move |v, _, _, cx| {
                    v.panel_request(
                        "load",
                        "GET",
                        format!("/admin/users?offset={off}"),
                        None,
                        cx,
                    )
                }),
            ),
        );
        d = d.child(controls);
        if pages > 1 {
            let mut numbers = row().flex_wrap().gap_1();
            for index in 0..pages {
                numbers = numbers.child(
                    chip(
                        ("account-page", index),
                        (index + 1).to_string(),
                        page == index,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.panel.choices["page"] = json!(index);
                        cx.notify();
                    })),
                );
            }
            d = d.child(numbers);
        }
        for (i, u) in found.into_iter().skip(page * PAGE).take(PAGE).enumerate() {
            let Ok(user) = serde_json::from_value::<User>(u.clone()) else {
                continue;
            };
            let manage = allowed(&self.snapshot.me.id, u, "revoke");
            let dest = json!({"user":u,"offset":off,"filter":query,"page":page});
            let mut line = row()
                .id(("admin-account", i))
                .px_2()
                .py_2()
                .rounded_md()
                .flex_none()
                .child(self.portrait(&user, 34., false))
                .child(
                    column()
                        .gap_0()
                        .flex_1()
                        .child(label(user.display_name).truncate())
                        .child(muted(format!("@{}", user.username)).truncate()),
                );
            if user.instance_admin {
                line = line.child(muted(self.tr("Super-admin")).text_color(rgb(0x9ca5fc)));
            } else if u["banned"] == true {
                line = line.child(muted(self.tr("Banned")).text_color(rgb(0xff9fa9)));
            } else if user.guest {
                line = line.child(muted(self.tr("Guest")));
            }
            if manage {
                line = line
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(0x313442)))
                    .child(icon("chevron-right", 16., 0xa6aec3))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.panel.target = json!({"offset":off,"filter":dest["filter"],"page":page});
                        v.panel_go("settings-manage", dest.clone(), w, cx);
                    }));
            }
            d = d.child(line);
        }
        d
    }
    fn manage_account(&self, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let u = &p.target["user"];
        let Ok(user) = serde_json::from_value::<User>(u.clone()) else {
            return column();
        };
        let mut d = column().gap_3().child(
            row()
                .rounded_lg()
                .p_3()
                .bg(rgb(0x272a35))
                .child(self.portrait(&user, 44., false))
                .child(
                    column()
                        .gap_0()
                        .flex_1()
                        .child(heading(user.display_name))
                        .child(muted(format!("@{}", user.username)).truncate()),
                ),
        );
        if p.data["temporaryPassword"].is_string() {
            d = d.child(muted(self.tr(
                "Share this password privately. The user must change it after signing in.",
            )));
            if p.choices["reveal"] == true {
                d = d
                    .child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(18.))
                            .rounded_md()
                            .bg(rgb(0x13151c))
                            .p_3()
                            .child(text(&p.data, "temporaryPassword").to_owned()),
                    )
                    .child(row().child(
                        button("hide-password", self.tr("Hide password"), false).on_click(
                            cx.listener(|v, _, w, cx| {
                                v.panel.data = Value::Null;
                                v.return_to_accounts(w, cx);
                            }),
                        ),
                    ));
            } else {
                d = d.child(row().child(
                    button("reveal-password", self.tr("Reveal once"), false).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.panel.choices["reveal"] = json!(true);
                            cx.notify()
                        },
                    )),
                ));
            }
            return d;
        }
        let chosen = text(&p.choices, "operation");
        for &(op, symbol, name, _) in OPS {
            if !allowed(&self.snapshot.me.id, u, op) {
                continue;
            }
            d = d.child(
                option(op, symbol, self.tr(name), chosen == op).on_click(cx.listener(
                    move |v, _, _, cx| {
                        if !v.panel.busy {
                            v.panel.choices["operation"] = json!(op);
                            v.panel.error.clear();
                            cx.notify()
                        }
                    },
                )),
            );
        }
        if let Some((_, _, name, warning)) = OPS.iter().find(|(op, _, _, _)| *op == chosen) {
            let ready = admin_operation(&self.snapshot.me.id, u, chosen, &p.value("confirm", cx))
                .is_some()
                && !p.busy;
            d = d
                .child(separator())
                .child(muted(self.tr(warning)).text_color(rgb(0xffbb95)))
                .child(p.input("confirm", self.tr("Confirm target username")))
                .child(
                    row().child(
                        danger("execute-admin", self.tr(name))
                            .when(!ready, |d| d.opacity(0.45))
                            .when(ready, |d| {
                                d.on_click(cx.listener(|v, _, _, cx| v.perform_admin_action(cx)))
                            }),
                    ),
                );
        }
        d
    }
    fn return_to_accounts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let t = &self.panel.target;
        let next = json!({"offset":offset(t),"page":t["page"],"filter":t["filter"]});
        self.open_panel("settings-advanced", next, w, cx)
    }
    fn perform_admin_action(&mut self, cx: &mut Context<Self>) {
        let p = &self.panel;
        if p.kind != "settings-manage"
            || p.busy
            || !elevated(&self.snapshot.me)
            || p.data["temporaryPassword"].is_string()
        {
            return;
        }
        let Some((path, body)) = admin_operation(
            &self.snapshot.me.id,
            &p.target["user"],
            text(&p.choices, "operation"),
            &p.value("confirm", cx),
        ) else {
            return self.settings_error("Confirm target username", cx);
        };
        self.panel_request("admin-account", "POST", path, Some(body), cx)
    }

    fn admin_audit(&self, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let q = norm(&p.value("filter", cx));
        let events = items(&p.data["events"]);
        let mut d = column()
            .gap_1()
            .child(p.input("filter", self.tr("Search activity")));
        let mut nav = row().flex_wrap().py_2().child(
            chip("audit-latest", self.tr("Latest"), false).on_click(
                cx.listener(|v, _, w, cx| v.open_panel("settings-audit", Value::Null, w, cx)),
            ),
        );
        if events.len() == 100
            && let Some(before) = events
                .last()
                .and_then(|e| e["created_at"].as_i64())
                .filter(|t| *t > 0)
        {
            nav = nav.child(
                chip("audit-older", self.tr("Older"), false).on_click(cx.listener(
                    move |v, _, w, cx| {
                        v.open_panel("settings-audit", json!({"before":before}), w, cx)
                    },
                )),
            );
        }
        d = d.child(nav);
        let mut matches = 0;
        for event in events {
            let action = text(event, "action");
            let actor = text(event, "actor_id");
            let target = text(event, "target_id");
            if !q.is_empty() && !norm(&format!("{action} {actor} {target}")).contains(&q) {
                continue;
            }
            let date = time_label(event["created_at"].as_i64().unwrap_or_default());
            let mut line = column()
                .gap_1()
                .py_2()
                .px_3()
                .flex_none()
                .rounded_md()
                .bg(rgb(0x252731))
                .child(
                    row()
                        .child(label(action.to_owned()).truncate().flex_1())
                        .child(muted(date)),
                );
            if !actor.is_empty() {
                line = line.child(muted(format!("{}  {actor}", self.tr("By"))).truncate())
            }
            if !target.is_empty() {
                line = line.child(muted(format!("{}  {target}", self.tr("Target"))).truncate())
            }
            d = d.child(line);
            matches += 1;
        }
        if matches == 0 && !p.busy && p.error.is_empty() {
            d = d.child(muted(self.tr("No matching activity.")))
        }
        d
    }
    fn community_list(&self, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let q = norm(&p.value("filter", cx));
        let now = vault::now();
        let mut d = column()
            .gap_1()
            .child(muted(self.tr(
                "Community Plus is required to edit this server’s branding.",
            )))
            .child(p.input("filter", self.tr("Find a server")));
        let mut rows = items(&p.data["communities"])
            .iter()
            .filter(|s| norm(text(s, "name")).contains(&q))
            .collect::<Vec<_>>();
        rows.sort_by_key(|s| !grant_valid(s, now));
        if rows.is_empty() && !p.busy && p.error.is_empty() {
            d = d.child(muted(self.tr("No matching servers.")))
        }
        for (i, s) in rows.into_iter().enumerate() {
            let id = text(s, "id").to_owned();
            let available =
                global_features_enabled(&p.data) && grant_valid(s, now) && safe_key(&id);
            d = d.child(
                option(
                    ("brand-server", i),
                    if available { "image" } else { "lock-keyhole" },
                    text(s, "name").to_owned(),
                    false,
                )
                .when(available, |d| {
                    d.child(icon("chevron-right", 16., 0xa6aec3))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.panel_go("settings-banner", json!({"id":id}), w, cx)
                        }))
                })
                .when(!available, |d| d.opacity(0.55).cursor_default()),
            );
        }
        d
    }
    fn admin_banner(&self, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let mut d = column().gap_3();
        let server = &p.data["server"];
        if server.is_null() {
            if !p.busy {
                d = d.child(row().child(
                    button("retry-branding", self.tr("Retry"), false).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.panel_request("admin-branding", "GET", "/admin/features", None, cx)
                        },
                    )),
                ));
            }
            return d;
        }
        d = d.child(label(text(server, "name").to_owned()));
        if !global_features_enabled(&p.data) || !grant_valid(server, vault::now()) {
            return d.child(muted(
                self.tr("Community Plus is required to edit this server’s branding."),
            ));
        }
        let current = text(&p.choices, "banner");
        let mut grid = row().flex_wrap().gap_2();
        let mut known = current.is_empty();
        for e in items(&p.data["catalog"]) {
            let id = text(e, "id").to_owned();
            let active = current == id;
            known |= active;
            let source = catalog_banner_url(e);
            let mut tile = column()
                .id(format!("banner-{id}"))
                .gap_1()
                .w(px(158.))
                .max_w_full()
                .p_1()
                .rounded_md()
                .cursor_pointer()
                .border_1()
                .border_color(rgb(if active { 0x9ca5fc } else { 0x3e414e }))
                .bg(rgb(0x262933))
                .hover(|d| d.bg(rgb(0x373a55)));
            tile = if let Some(pic) = self.art.get(source.as_deref()) {
                tile.child(
                    img(pic)
                        .w_full()
                        .h(px(50.))
                        .object_fit(ObjectFit::Cover)
                        .rounded_md(),
                )
            } else {
                tile.child(
                    row()
                        .h(px(50.))
                        .justify_center()
                        .child(icon("image", 22., 0x99a3be)),
                )
            };
            grid = grid.child(
                tile.child(label(text(e, "label").to_owned()).truncate())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.panel.choices["banner"] = json!(id);
                        cx.notify();
                    })),
            );
        }
        if !known {
            d = d.child(
                muted(self.tr("Choose an available banner or remove the current banner."))
                    .text_color(rgb(0xffbb95)),
            )
        }
        if items(&p.data["catalog"]).is_empty() {
            d = d.child(muted(self.tr("No published banners are available.")))
        } else {
            d = d.child(grid)
        }
        d.child(row().child(
            chip("no-banner", self.tr("No banner"), current.is_empty()).on_click(cx.listener(
                |v, _, _, cx| {
                    v.panel.choices["banner"] = json!("");
                    cx.notify()
                },
            )),
        ))
        .child(p.input("blurb", self.tr("Invitation message")))
        .child(p.input("slots", self.tr("Emoji slots (8–64)")))
        .child(row().child(p.submit(self.tr("Save"), cx)))
    }
    pub(super) fn admin_body(&self, cx: &Context<Self>) -> Div {
        let key = self.panel.kind.as_str();
        if self.snapshot.me.guest || (key != "settings-advanced" && !elevated(&self.snapshot.me)) {
            return column().child(muted(self.tr("Administrator access is required.")));
        }
        match key {
            "settings-advanced" => self.admin_search(cx),
            "settings-manage" => self.manage_account(cx),
            "settings-audit" => self.admin_audit(cx),
            "settings-communities" => self.community_list(cx),
            "settings-banner" => self.admin_banner(cx),
            _ => column(),
        }
    }
    pub(super) fn admin_submit(&mut self, cx: &mut Context<Self>) {
        let me = &self.snapshot.me;
        let p = &self.panel;
        if me.guest || me.must_change_password || p.busy {
            return;
        }
        match p.kind.as_str() {
            "settings-advanced" if !me.instance_admin && p.choices["claimed"] != true => {
                let secret = zeroize::Zeroizing::new(p.text("secret", cx));
                if secret.is_empty() || secret.encode_utf16().count() > 256 {
                    return self.settings_error("Enter the setup code for this instance.", cx);
                }
                self.panel_request(
                    "admin-claim",
                    "POST",
                    "/admin/claim",
                    Some(json!({"secret":secret.as_str()})),
                    cx,
                )
            }
            "settings-banner" if elevated(me) => {
                let id = text(&p.target, "id");
                let request = branding_payload(
                    &p.data,
                    id,
                    text(&p.choices, "banner"),
                    &p.value("blurb", cx),
                    &p.value("slots", cx),
                    vault::now(),
                );
                match request {
                    Ok(body) => self.panel_request(
                        "admin-brand-saved",
                        "PUT",
                        format!("/admin/features/communityBranding/{id}"),
                        Some(body),
                        cx,
                    ),
                    Err(message) => self.settings_error(message, cx),
                }
            }
            // Pressing Enter in a filter or a target-name field never applies
            // an instance-wide action. Require the labeled action button.
            _ => {}
        }
    }
    pub(super) fn admin_result(
        &mut self,
        action: &str,
        value: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            "admin-claim" if value["success"] == true => {
                self.panel.fields.remove("secret");
                self.panel.choices["claimed"] = json!(true);
                self.panel.notice = self.tr("Administrator access granted.").into();
                let _ = self.tx.send(Command::Reload);
            }
            _ if !elevated(&self.snapshot.me) => {
                self.settings_error("Administrator access is required.", cx)
            }
            "admin-account" if value["success"] == true => {
                self.panel.fields.remove("confirm");
                if self.panel.choices["operation"] == "resetPassword" {
                    if text(&value, "temporaryPassword").is_empty() {
                        return self
                            .settings_error("The server did not return a temporary password.", cx);
                    }
                    self.panel.data = json!({"temporaryPassword":value["temporaryPassword"]});
                    self.panel.choices["reveal"] = json!(false);
                } else {
                    self.return_to_accounts(w, cx);
                    self.panel.notice = self.tr("Saved").into();
                }
                let _ = self.tx.send(Command::Reload);
            }
            "admin-branding" => {
                let id = text(&self.panel.target, "id");
                let Some(server) = items(&value["communities"]).iter().find(|s| s["id"] == id)
                else {
                    return self.settings_error("This server is unavailable for branding.", cx);
                };
                let choices: Vec<_> = items(&value["catalog"])
                    .iter()
                    .filter(|e| selectable_banner(e, id))
                    .collect();
                let url = text(server, "community_banner");
                let selected = if url.is_empty() {
                    ""
                } else {
                    choices
                        .iter()
                        .find(|e| catalog_banner_url(e).as_deref() == Some(url))
                        .map(|e| text(e, "id"))
                        .unwrap_or("!unavailable")
                };
                let slots = server["community_emoji_slots"]
                    .as_i64()
                    .unwrap_or(8)
                    .to_string();
                self.panel.data = json!({"server":server,"catalog":choices,"settings":{"communityPlus":global_features_enabled(&value)}});
                self.panel.choices["banner"] = json!(selected);
                self.panel.add(
                    "blurb",
                    self.tr("Invitation message"),
                    text(server, "invite_blurb"),
                    false,
                    w,
                    cx,
                );
                self.panel.add("slots", "8–64", &slots, false, w, cx);
            }
            "admin-brand-saved" if value["success"] == true => {
                self.panel.notice = self.tr("Saved").into();
                let _ = self.tx.send(Command::Reload);
            }
            _ => self.settings_error("The server did not confirm the change.", cx),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{admin_operation, allowed, branding_payload, selectable_banner};
    use serde_json::json;
    #[test]
    fn moderation_needs_typed_name_and_excludes_protected_accounts() {
        let mut u = json!({"id":"user-1","instanceAdmin":false,"guest":false,"banned":false,"username":"guest_name"});
        assert_eq!(
            admin_operation("op", &u, "ban", "  Guest_NAME  "),
            Some(("/admin/users/user-1".into(), json!({"action":"ban"})))
        );
        assert!(admin_operation("op", &u, "ban", "").is_none());
        for action in ["delete", "setPassword", "unban", "unknown"] {
            assert!(!allowed("op", &u, action))
        }
        assert!(!allowed("user-1", &u, "ban"));
        assert!(allowed("op", &u, "resetPassword"));
        u["guest"] = json!(true);
        assert!(!allowed("op", &u, "resetPassword"));
        u["banned"] = json!(true);
        assert!(allowed("op", &u, "unban"));
        u["instanceAdmin"] = json!(true);
        for action in ["revoke", "unban", "resetPassword", "ban"] {
            assert!(!allowed("op", &u, action))
        }
    }
    #[test]
    fn branding_preserves_scope_membership_expiry_and_limits() {
        let item = json!({"id":"banner1","kind":"banner","active":1,"published":1,"server_id":"server-1","digest":"0af345"});
        assert!(selectable_banner(&item, "server-1"));
        assert!(!selectable_banner(&item, "server-2"));
        let d = json!({"server":{"id":"server-1","expires_at":349},"catalog":[item]});
        assert_eq!(
            branding_payload(&d, "server-1", "banner1", " Hello! ", "8", 348).unwrap(),
            json!({"bannerId":"banner1","blurb":"Hello!","emojiSlots":8})
        );
        assert!(branding_payload(&d, "server-1", "", "", "64", 348).is_ok());
        assert!(branding_payload(&d, "server-1", "", "", "64", 349).is_err());
        assert!(branding_payload(&d, "server-1", "missing", "", "8", 348).is_err());
        assert!(branding_payload(&d, "server-2", "", "", "8", 348).is_err());
        assert!(branding_payload(&d, "server-1", "", "", "7", 348).is_err());
        assert!(branding_payload(&d, "server-1", "", &"🦊".repeat(121), "64", 348).is_err());
    }
}
