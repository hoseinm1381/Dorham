use super::*;
use serde_json::{Value, json};
use visual::{icon, label};
use widgets::*;

pub struct PanelRoute {
    kind: String,
    title: String,
    target: Value,
    anchor: Option<Point<Pixels>>,
}

#[derive(Default)]
pub struct Panel {
    pub anchor: Option<Point<Pixels>>,
    pub menu_focus: Option<FocusHandle>,
    pub multiline: Option<Entity<TextareaState>>,
    pub id: String,
    pub kind: String,
    pub title: String,
    pub icon: &'static str,
    pub width: f32,
    pub fields: HashMap<&'static str, Entity<InputState>>,
    pub target: Value,
    pub data: Value,
    pub choices: Value,
    pub notice: String,
    pub error: String,
    pub busy: bool,
    pub history: Vec<PanelRoute>,
}
impl Panel {
    pub fn active(&self) -> bool {
        !self.kind.is_empty()
    }
    pub fn text(&self, key: &str, cx: &App) -> String {
        self.fields
            .get(key)
            .map(|v| v.read(cx).value().to_string())
            .unwrap_or_default()
    }
    pub fn value(&self, key: &str, cx: &App) -> String {
        self.text(key, cx).trim().to_owned()
    }
    pub fn input(&self, key: &str, title: &'static str) -> Div {
        let d = column().gap_1().flex_none().when(!title.is_empty(), |d| {
            d.child(label(title).text_color(rgb(0xc9ccdc)))
        });
        if let Some(q) = self.fields.get(key) {
            d.child(Input::new(q).aria_label(title))
        } else {
            d
        }
    }
    pub fn add(
        &mut self,
        key: &'static str,
        hint: &'static str,
        initial: &str,
        secret: bool,
        w: &mut Window,
        cx: &mut Context<Desktop>,
    ) {
        let e = cx.new(|cx| InputState::new(w, cx).placeholder(hint).masked(secret));
        if !initial.is_empty() {
            field(&e, initial.to_string(), w, cx)
        }
        if self.fields.is_empty() {
            e.update(cx, |v, cx| v.focus(w, cx))
        }
        let id = self.id.clone();
        cx.subscribe_in(&e, w, move |v, _, ev, w, cx| {
            if v.panel.id == id {
                if matches!(ev, InputEvent::Change) {
                    cx.notify()
                } else if matches!(ev, InputEvent::PressEnter { .. }) {
                    v.submit_panel(w, cx)
                }
            }
        })
        .detach();
        self.fields.insert(key, e);
    }
    pub fn toggle(
        &self,
        key: &'static str,
        title: impl Into<SharedString>,
        cx: &Context<Desktop>,
    ) -> Stateful<Div> {
        let on = self.choices[key] == true;
        row()
            .id(key)
            .flex_none()
            .cursor_pointer()
            .py_2()
            .px_2()
            .rounded_md()
            .hover(|d| d.bg(rgb(0x292c36)))
            .child(div().flex_1().min_w_0().child(title.into()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .p(px(3.))
                    .w(px(34.))
                    .h(px(20.))
                    .rounded_full()
                    .bg(rgb(if on { 0x6a66f0 } else { 0x505562 }))
                    .when(on, |d| d.justify_end())
                    .child(div().size(px(14.)).bg(rgb(0xfafafe)).rounded_full()),
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.panel.choices[key] = json!(!on);
                cx.notify()
            }))
    }
    pub fn select(
        &self,
        key: &'static str,
        options: &[(&str, &str)],
        cx: &Context<Desktop>,
    ) -> Div {
        let mut d = row().flex_wrap().gap_1().flex_none();
        for (i, (value, title)) in options.iter().enumerate() {
            let val = value.to_string();
            let active = self.choices[key] == val;
            d = d.child(
                chip(format!("{key}-{i}"), title.to_string(), active).on_click(cx.listener(
                    move |v, _, _, cx| {
                        v.panel.choices[key] = json!(val);
                        cx.notify()
                    },
                )),
            )
        }
        d
    }
    pub fn submit(&self, title: &'static str, cx: &Context<Desktop>) -> Stateful<Div> {
        button(
            "submit-panel",
            if self.busy { "Working…" } else { title },
            true,
        )
        .flex_none()
        .on_click(cx.listener(|v, _, w, cx| v.submit_panel(w, cx)))
    }
}
pub fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
pub fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn link(
    key: &'static str,
    glyph: &'static str,
    title: impl Into<SharedString>,
    target: Value,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    option(key, glyph, title, false)
        .child(icon("chevron-right", 15., 0xa6afc2))
        .on_click(cx.listener(move |v, _, w, cx| v.panel_go(key, target.clone(), w, cx)))
}
impl Desktop {
    pub fn panel_go(&mut self, kind: &str, target: Value, w: &mut Window, cx: &mut Context<Self>) {
        let id = self.panel.id.clone();
        let mut history = std::mem::take(&mut self.panel.history);
        let parent = self.panel.active().then(|| PanelRoute {
            kind: self.panel.kind.clone(),
            title: self.panel.title.clone(),
            target: if self.panel.kind == "people" {
                json!({"tab":self.panel.choices["tab"],"query":self.panel.text("query", cx)})
            } else {
                self.panel.target.clone()
            },
            anchor: self.panel.anchor,
        });
        self.open_panel(kind, target, w, cx);
        if self.panel.id != id {
            history.extend(parent);
        }
        self.panel.history = history;
    }
    pub fn panel_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(parent) = self.panel.history.pop() else {
            self.close_panel(w, cx);
            return;
        };
        let id = self.panel.id.clone();
        let history = std::mem::take(&mut self.panel.history);
        self.open_panel(&parent.kind, parent.target, w, cx);
        if self.panel.id == id {
            self.close_panel(w, cx);
            return;
        }
        self.panel.anchor = parent.anchor;
        self.panel.history = history;
    }
    pub fn open_panel(
        &mut self,
        kind: &str,
        target: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.chat.browse.page = None;
        let mut s = Panel {
            id: uuid::Uuid::new_v4().to_string(),
            kind: kind.into(),
            target,
            width: 470.,
            icon: "settings",
            choices: json!({}),
            ..Default::default()
        };
        match kind {
            k if k.starts_with("activity") => {
                if !self.setup_activity(&mut s, w, cx) {
                    return;
                }
            }
            "room-menu" => s.title = self.tr("Channel").into(),
            "windows" => self.windows_panel_init(&mut s, w, cx),
            "connection" => {
                s.title = self.tr("Connection details").into();
                s.icon = "signal";
                s.width = 420.;
                self.rt.last_stats = None;
            }
            "invite-preview" => {
                s.title = "Server invitation".into();
                s.icon = "mail";
                s.busy = true;
                self.request(
                    &format!("ui/{}/load", s.id),
                    "GET",
                    format!("/invites/{}/preview", text(&s.target, "code")),
                    None,
                )
            }
            k if k.starts_with("settings") => {
                if !self.setup_settings(&mut s, w, cx) {
                    return;
                }
            }
            _ => {
                if !self.setup_community(&mut s, w, cx) {
                    self.error = "This option is no longer available.".into();
                    cx.notify();
                    return;
                }
            }
        }
        if matches!(kind, "person-menu" | "room-menu") {
            let focus = cx.focus_handle();
            focus.focus(w, cx);
            s.menu_focus = Some(focus);
        }
        self.panel = s;
        if kind == "people" {
            self.fetch_directory();
        }
        cx.notify()
    }
    pub fn close_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.panel = Default::default();
        if self
            .rooms
            .iter()
            .any(|r| r.id == self.current && r.writable)
            && (!self.rt.stage || self.rt.chat)
        {
            self.composer.update(cx, |v, cx| v.focus(w, cx))
        }
        cx.notify();
    }
    pub fn show_invite(&mut self, code: &str, w: &mut Window, cx: &mut Context<Self>) {
        if safe_key(code) && code.len() >= 10 {
            self.open_panel("invite-preview", json!({"code":code}), w, cx)
        }
    }
    pub fn panel_request(
        &mut self,
        action: &str,
        method: &str,
        path: impl Into<String>,
        body: Option<Value>,
        cx: &mut Context<Self>,
    ) {
        if self.panel.busy {
            return;
        }
        // Inline Friends actions share the contact handlers. Give each request
        // an identity so a late reply cannot take over a different conversation.
        if !self.panel.active() && self.friends.is_some() {
            self.panel.id = uuid::Uuid::new_v4().to_string();
        }
        self.panel.busy = true;
        self.panel.error.clear();
        self.panel.notice.clear();
        self.request(
            &format!("ui/{}/{action}", self.panel.id),
            method,
            path,
            body,
        );
        cx.notify()
    }
    pub fn submit_panel(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        let p = &self.panel;
        if p.busy {
            return;
        }
        match p.kind.as_str() {
            k if k.starts_with("activity") => self.activity_submit(_w, cx),
            "windows" => self.windows_panel_save(_w, cx),
            "connection" => self.route_switch(_w, cx),
            "invite-preview" if p.data["serverName"].is_string() => self.panel_request(
                "joined",
                "POST",
                "/invites/join",
                Some(json!({"code":p.target["code"]})),
                cx,
            ),
            k if k.starts_with("settings") => self.settings_submit(_w, cx),
            _ => self.community_submit(_w, cx),
        }
    }
    pub fn panel_result(
        &mut self,
        tag: &str,
        r: wire::Reply,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((id, action)) = tag[3..].split_once('/') else {
            return;
        };
        if self.panel.id != id {
            if let Some(codes) = r
                .as_ref()
                .ok()
                .and_then(|value| settings::issued_codes(action, value, &self.snapshot.me.id))
            {
                self.access.codes = codes;
                cx.notify();
                return;
            }
            if r.as_ref().is_ok_and(|value| {
                settings::confirmed_global_signout(action, value, &self.snapshot.me.id)
            }) {
                let _ = self.tx.send(Command::Logout);
                return;
            }
            if r.is_ok() && !matches!(action, "load" | "act-load" | "act-member-load") {
                let _ = self.tx.send(Command::Reload);
            }
            return;
        }
        self.panel.busy = false;
        let value = match r {
            Ok(v) => v,
            Err(e) => {
                self.panel.error = e;
                cx.notify();
                return;
            }
        };
        match action {
            "load" => {
                if self.panel.kind == "permissions" {
                    self.panel.choices = value["permissions"].clone();
                    self.panel.choices["role"] = value["role"].clone()
                }
                self.panel.data = value
            }
            "joined" => {
                self.navigate_after = Some(value);
                self.close_panel(w, cx);
                let _ = self.tx.send(Command::Reload);
            }
            "close" => {
                self.close_panel(w, cx);
                let _ = self.tx.send(Command::Reload);
            }
            _ if self.panel.kind.starts_with("activity") => {
                self.activity_result(action, value, w, cx)
            }
            _ if action == "speech-saved" || self.panel.kind.starts_with("settings") => {
                self.settings_result(action, value, w, cx)
            }
            _ => self.community_result(action, value, w, cx),
        }
        cx.notify()
    }
    pub fn render_panel(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        if let Some(position) = p.anchor {
            if p.kind == "room-menu" {
                return self.room_menu(position, cx);
            }
            return self.member_menu(position, cx);
        }
        let mut d = sheet(p.title.clone(), p.icon, p.width, cx, |v, w, cx| {
            v.close_panel(w, cx)
        });
        if let Some(parent) = p.history.last() {
            let caption = format!("{} · {}", self.tr("Back"), parent.title);
            d = d.child(
                option("back", "arrow-left", caption, false)
                    .text_color(rgb(0xb4b9d1))
                    .on_click(cx.listener(|v, _, w, cx| v.panel_back(w, cx))),
            )
        }
        if !p.error.is_empty() {
            d = d.child(muted(p.error.clone()).text_color(rgb(0xffa19b)))
        }
        if !p.notice.is_empty() {
            d = d.child(muted(p.notice.clone()).text_color(rgb(0x7de3bd)))
        }
        if p.busy && p.data.is_null() {
            d = d.child(muted("Loading…"))
        }
        d = match p.kind.as_str() {
            k if k.starts_with("activity") => self.activity_view(d, cx),
            "windows" => self.windows_panel(d, cx),
            "connection" => self.connection_view(d, cx),
            "invite-preview" if p.data["serverName"].is_string() => {
                let v = &p.data;
                d.child(self.invite_summary(v)).child(p.submit(
                    if v["joined"] == true {
                        "Open channel"
                    } else {
                        "Join server"
                    },
                    cx,
                ))
            }
            k if k.starts_with("settings") => self.settings_view(d, cx),
            _ => self.community_view(d, cx),
        };
        overlay("panel-overlay").child(d)
    }
    pub fn invite_summary(&self, v: &Value) -> Div {
        let mut d = row().bg(rgb(0x282b36)).rounded_lg().p_3();
        if let Some(im) = self.art.get(v["serverIcon"].as_str()) {
            d = d.child(
                img(im)
                    .size(px(42.))
                    .object_fit(ObjectFit::Cover)
                    .rounded_lg(),
            )
        } else {
            d = d.child(icon("users", 28., 0xa1abfc))
        }
        d.child(
            column()
                .flex_1()
                .gap_1()
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(text(v, "serverName").to_owned()),
                )
                .when(v["channelName"].is_string(), |d| {
                    d.child(muted(format!(
                        "{} {}",
                        if v["kind"] == "voice" {
                            "Voice ·"
                        } else {
                            "#"
                        },
                        text(v, "channelName")
                    )))
                }),
        )
    }
}

#[cfg(feature = "loopback-test")]
impl Desktop {
    pub fn fixture_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.exercised
            || self.route != "Local test"
            || self.snapshot.me.username != "preview_test"
            || std::env::var_os("DORHAM_FIXTURE_PANELS").is_none()
        {
            return;
        }
        let Some(dir) = std::env::var_os("DORHAM_FIXTURE_PROFILE").map(std::path::PathBuf::from)
        else {
            return;
        };
        let Ok(cmd) = std::fs::read_to_string(dir.join("show-panel")) else {
            return;
        };
        if cmd.is_empty()
            || cmd.len() > 55
            || std::fs::read_to_string(dir.join("panel-ready"))
                .ok()
                .as_deref()
                == Some(&cmd)
        {
            return;
        }
        self.panel = Default::default();
        self.rt.prompt = None;
        self.chat.browse.page = None;
        if cmd != "picture-review" {
            self.files.cancel_review();
        }
        self.close_picker(w, cx);
        let friends = matches!(cmd.as_str(), "friends" | "friends-all");
        if friends {
            self.preferences.speech_notice_seen = true;
            self.select_space("", w, cx);
            if cmd == "friends-all" {
                self.fixture_all_friends();
            }
        } else if matches!(cmd.as_str(), "share-picker" | "share-advanced") {
            self.fixture_picker(cmd == "share-advanced");
        } else if cmd == "message-menu" {
            let Some(message) = self.feed.rows.last().cloned() else {
                return;
            };
            self.chat_view(navigation::View::Actions, Some(message), w, cx);
            self.chat.browse.menu_position = point(px(500.), px(120.));
        } else if cmd == "channel-menu" {
            self.open_panel("room-menu", json!(self.current), w, cx);
            self.panel.anchor = Some(point(px(270.), px(180.)));
        } else if cmd == "my-menu" {
            self.show_member_menu(&self.snapshot.me.clone(), point(px(100.), px(900.)), w, cx)
        } else if cmd == "peer-menu" {
            let Some(user) = self
                .members
                .iter()
                .find(|m| m.user.id != self.snapshot.me.id)
                .map(|m| m.user.clone())
            else {
                return;
            };
            self.rt.call.channel = "fixture-display".into();
            self.rt.call.room = json!({"members":[{"user":user},{"user":self.snapshot.me}]});
            self.rt.stage = true;
            self.show_member_menu(&user, point(px(1400.), px(700.)), w, cx)
        } else if cmd == "my-profile" {
            self.profile(&self.snapshot.me.clone(), w, cx)
        } else if cmd == "audio" {
            self.audio_preferences()
        } else if cmd == "audio-boost" {
            self.rt.settings.mic_boost = true;
            self.rt.settings.playback_boost = true;
            self.rt.settings.gain = 500;
            self.rt.settings.volume = 240;
            self.rt.settings.strong = true;
            self.open_panel("settings-audio", Value::Null, w, cx);
        } else if cmd == "folder-menu" {
            self.open_panel("folders", json!({"id":self.server}), w, cx);
        } else if matches!(cmd.as_str(), "clip" | "clip-expanded" | "clip-close") {
            if !self.fixture_clip(&cmd, w, cx) {
                return;
            }
        } else if cmd == "picture-review" {
            if !self.files.review_active() {
                let path = dir.join("review.png");
                if path.is_file() {
                    self.stage_files(&[path], cx);
                }
                return;
            }
            if !self.files.review_ready() {
                return;
            }
            assert!(!self.files.running());
        } else if cmd == "inbox" {
            self.chat_view(navigation::View::Inbox, None, w, cx)
        } else if cmd == "switch" {
            self.chat_view(navigation::View::Switch, None, w, cx)
        } else if let Some(tab) = cmd.strip_prefix("windows-") {
            self.open_panel("windows", json!({"tab":tab}), w, cx)
        } else if cmd != "none" {
            self.open_panel(&cmd, Value::Null, w, cx)
        }
        if (friends && self.friends.is_some() && self.current.is_empty())
            || self.picker_open()
            || self.panel.active()
            || self.chat.browse.page.is_some()
            || matches!(
                cmd.as_str(),
                "none" | "audio" | "picture-review" | "clip" | "clip-expanded" | "clip-close"
            )
        {
            std::fs::write(dir.join("panel-ready"), cmd).unwrap();
        }
        cx.notify();
    }
}
