// Screen control is an opt-in per share, independent of temporary pointer markers.
use super::*;
use crate::assist_win::{self, Grant};

#[derive(Default)]
pub(super) struct Assist {
    pub(super) sessions: HashMap<String, Session>,
    grant: Option<LocalGrant>,
    armed: Option<String>,
    last_poll: Option<Instant>,
    keyboard_choice: bool,
    notice: Option<(String, Instant)>,
}
struct LocalGrant {
    id: String,
    source: String,
    token: String,
    viewer: String,
    keyboard: bool,
    native: Grant,
}
pub(super) struct Session {
    pub(super) state: Value,
    pub(super) host: bool,
    confirmed: Instant,
}
impl Session {
    fn token(&self) -> Option<&str> {
        self.state["token"].as_str().filter(|s| !s.is_empty())
    }
    fn active(&self) -> bool {
        self.state["state"] == "active" && self.confirmed.elapsed() < Duration::from_secs(9)
    }
    fn matches_input(&self, event: &Value) -> bool {
        self.host
            && self.active()
            && self.token().is_some()
            && self.state["token"] == event["token"]
            && self.state["userId"] == event["userId"]
            && self.state["id"] == event["id"]
            && self.state["rev"] == event["rev"]
            && (!matches!(event["kind"].as_str(), Some("key" | "text"))
                || self.state["keyboard"] == true)
    }
}
impl Assist {
    pub(super) fn token(&self, id: &str) -> Option<&str> {
        let s = self.sessions.get(id)?;
        if s.host || !s.active() {
            return None;
        }
        s.token()
    }
    pub(super) fn controlling(&self, id: &str) -> bool {
        self.token(id).is_some()
    }
    pub(super) fn keyboard(&self, id: &str) -> bool {
        self.controlling(id) && self.sessions[id].state["keyboard"] == true
    }
    fn status(&self, id: &str) -> &str {
        self.sessions
            .get(id)
            .and_then(|s| s.state["state"].as_str())
            .unwrap_or("off")
    }
}
impl Desktop {
    pub(crate) fn reset_assist(&mut self) {
        self.screens.assist = Assist::default();
    }
    fn host_source(&self, id: &str) -> Option<&Source> {
        self.rt
            .sending
            .as_ref()
            .filter(|s| s.lease["id"] == id)
            .map(|s| &s.options.selection.source)
    }
    fn watching_lease(&self, id: &str) -> bool {
        self.rt.call.room["shares"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|s| {
                s["id"] == id
                    && s["userId"]
                        .as_str()
                        .is_some_and(|who| self.rt.call.watching.contains(who))
            })
    }
    fn assist_rpc(&self, id: &str, action: &str) {
        let mut b = json!({"id":id,"action":action});
        if matches!(action, "stop" | "accept" | "heartbeat") {
            let Some(token) = self
                .screens
                .assist
                .sessions
                .get(id)
                .and_then(Session::token)
            else {
                return;
            };
            b["token"] = json!(token);
        }
        if action == "accept" {
            b["keyboard"] = json!(self.screens.assist.keyboard_choice);
        }
        self.rpc(&format!("assist/{action}/{id}"), "share:control", b);
    }
    pub(super) fn assist_input(&self, id: &str, mut b: Value) {
        if !self.rt.socket
            || !self.rt.call.connected
            || !self.watching_lease(id)
            || self.windows_session_blocked()
        {
            return;
        }
        let Some(token) = self.screens.assist.token(id) else {
            return;
        };
        if matches!(b["kind"].as_str(), Some("key" | "text")) && !self.screens.assist.keyboard(id) {
            return;
        }
        b["id"] = json!(id);
        b["token"] = json!(token);
        self.rpc(&format!("assist/input/{id}"), "share:input", b)
    }
    pub(super) fn assist_stop(&mut self, id: &str) {
        let host = self.screens.assist.armed.as_deref() == Some(id);
        if host {
            self.screens.assist.grant = None;
            self.screens.assist.armed = None;
        }
        self.assist_rpc(id, if host { "disable" } else { "stop" });
        if let Some(s) = self.screens.assist.sessions.get_mut(id) {
            s.state = json!({"state":"off","rev":s.state["rev"]});
        }
    }
    pub(super) fn assist_end_host(&mut self) {
        if let Some(id) = self.screens.assist.armed.clone() {
            self.assist_stop(&id)
        }
    }
    pub(super) fn assist_tick(&mut self, cx: &mut Context<Self>) {
        if !self.rt.socket || !self.rt.call.connected || self.windows_session_blocked() {
            if self.screens.assist.armed.is_some() || !self.screens.assist.sessions.is_empty() {
                self.assist_end_host();
                self.reset_assist();
                cx.notify();
            }
            return;
        }
        if self
            .screens
            .assist
            .notice
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(5))
        {
            self.screens.assist.notice = None;
            cx.notify()
        }
        if let Some(id) = self.screens.assist.armed.clone() {
            let valid = self.host_source(&id).is_some_and(|src| {
                self.screens
                    .assist
                    .grant
                    .as_ref()
                    .is_none_or(|g| g.source == src.id && g.native.alive())
            });
            if !valid {
                self.assist_stop(&id);
                cx.notify()
            }
        }
        if self.screens.assist.sessions.is_empty() && self.rt.call.watching.is_empty() {
            return;
        }
        if self
            .screens
            .assist
            .last_poll
            .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            return;
        }
        self.screens.assist.last_poll = Some(Instant::now());
        let keys: Vec<_> = self.screens.assist.sessions.keys().cloned().collect();
        for id in keys {
            let s = &self.screens.assist.sessions[&id];
            if (s.host && self.host_source(&id).is_none()) || (!s.host && !self.watching_lease(&id))
            {
                if s.token().is_some() {
                    self.assist_stop(&id)
                }
                self.screens.assist.sessions.remove(&id);
                cx.notify();
                continue;
            }
            if s.token().is_some() {
                if s.confirmed.elapsed() >= Duration::from_secs(9) {
                    self.assist_stop(&id);
                    cx.notify()
                } else {
                    self.assist_rpc(&id, "heartbeat")
                }
            } else if s.confirmed.elapsed() >= Duration::from_secs(9) {
                self.assist_rpc(&id, "status")
            }
        }
        for share in self.rt.call.room["shares"].as_array().into_iter().flatten() {
            if let Some(id) = share["id"].as_str()
                && self.watching_lease(id)
                && !self.screens.assist.sessions.contains_key(id)
            {
                self.assist_rpc(id, "status")
            }
        }
    }
    pub(crate) fn assist_result(
        &mut self,
        tag: &str,
        r: crate::wire::Reply,
        cx: &mut Context<Self>,
    ) {
        let Some((action, id)) = tag.trim_start_matches("assist/").split_once('/') else {
            return;
        };
        match r {
            Ok(data) if action != "input" && data["id"] == id => {
                self.assist_event("share:control", data, cx)
            }
            Err(e) if matches!(action, "enable" | "request" | "accept") => {
                if action != "request" {
                    self.assist_end_host()
                }
                self.screens.assist.notice = Some((e, Instant::now()));
                cx.notify()
            }
            _ => {}
        }
    }
    pub(super) fn assist_event(&mut self, tag: &str, data: Value, cx: &mut Context<Self>) {
        let Some(id) = data["id"].as_str().map(str::to_owned) else {
            return;
        };
        if !self.rt.socket || !self.rt.call.connected || self.windows_session_blocked() {
            return;
        }
        let host = self.host_source(&id).is_some();
        let a = &self.screens.assist;
        if tag == "share:input" {
            if host
                && let Some(g) = &a.grant
                && g.id == id
                && g.token == data["token"]
                && g.viewer == data["userId"]
                && self.host_source(&id).is_some_and(|src| src.id == g.source)
                && a.sessions.get(&id).is_some_and(|s| s.matches_input(&data))
                && g.native.alive()
            {
                g.native.apply(&data)
            }
            return;
        }
        if host && a.armed.as_ref() != Some(&id) || !host && !self.watching_lease(&id) {
            return;
        }
        let Some(rev) = data["rev"].as_u64() else {
            return;
        };
        if let Some(s) = a.sessions.get(&id)
            && let Some(prev) = s.state["rev"].as_u64()
        {
            if prev > rev || prev == rev && s.state["state"] != data["state"] {
                return;
            }
            if prev == rev && s.state == data {
                self.screens.assist.sessions.get_mut(&id).unwrap().confirmed = Instant::now();
                return;
            }
        }
        let pending = data["state"] == "pending";
        let active = data["state"] == "active";
        if (pending || active)
            && (data["token"].as_str().is_none_or(str::is_empty)
                || !host && data["userId"] != self.snapshot.me.id)
        {
            return;
        }
        if host
            && active
            && !a.grant.as_ref().is_some_and(|g| {
                g.token == data["token"]
                    && g.viewer == data["userId"]
                    && data["keyboard"] == g.keyboard
            })
        {
            self.assist_stop(&id);
            cx.notify();
            return;
        }
        if host && !active {
            self.screens.assist.grant = None;
            self.screens.assist.keyboard_choice = false;
            if data["state"] == "off" {
                self.screens.assist.armed = None
            }
            if pending {
                let room = self.current.clone();
                self.windows_notice(
                    &room,
                    self.tr("Control request").into(),
                    data["name"].as_str().unwrap_or_default().into(),
                );
            }
        }
        self.screens.assist.sessions.insert(
            id.clone(),
            Session {
                host,
                state: data,
                confirmed: Instant::now(),
            },
        );
        for view in self.screens.surface.values() {
            if view.read(cx).lease == id {
                view.update(cx, |v, cx| {
                    v.point = false;
                    cx.notify()
                })
            }
        }
        cx.notify()
    }
}
impl Desktop {
    pub(super) fn assist_host_button(&self, id: &str, cx: &Context<Self>) -> Stateful<Div> {
        let id = id.to_owned();
        let on = self.screens.assist.armed.as_ref() == Some(&id);
        let active = self.screens.assist.grant.is_some();
        let tip = if active {
            "Stop control"
        } else if on {
            "Turn off control requests"
        } else {
            "Allow control requests"
        };
        control("assist-host", "shield", self.tr(tip), active)
            .bg(rgb(if active {
                0xb63046
            } else if on {
                0x196755
            } else {
                0x27282f
            }))
            .on_click(cx.listener(move |v, _, _, cx| {
                cx.stop_propagation();
                if v.host_source(&id).is_none() {
                    return;
                }
                if on {
                    v.assist_end_host()
                } else if !v.windows_session_blocked() && v.rt.socket && v.rt.call.connected {
                    v.screens.assist.armed = Some(id.clone());
                    v.screens.assist.notice = Some((
                        v.tr("Viewers can ask. You decide who gets control.").into(),
                        Instant::now(),
                    ));
                    v.assist_rpc(&id, "enable")
                }
                cx.notify()
            }))
    }
    pub(super) fn assist_viewer_button(&self, id: &str, cx: &Context<Self>) -> Div {
        let a = &self.screens.assist;
        let (text, color, action) = match a.status(id) {
            "available" => ("Request control", 0x444cb4, "request"),
            "pending" => ("Cancel request", 0x70552b, "stop"),
            "active" => ("Stop control", 0xb22d48, "stop"),
            "busy" => ("In use", 0x343849, ""),
            _ => return div().absolute(),
        };
        let lease = id.to_owned();
        let tip = self.tr(if action == "request" {
            "Ask the sharer for control"
        } else if a.keyboard(id) {
            "Click video to type · Esc to stop"
        } else {
            text
        });
        div().absolute().bottom_2().right_2().child(
            chip("viewer-control", self.tr(text), true)
                .bg(rgb(color))
                .shadow_sm()
                .child(icon(
                    if action == "stop" {
                        "x"
                    } else {
                        "mouse-pointer-2"
                    },
                    14.,
                    0xffffff,
                ))
                .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                .when(action == "request", |d| {
                    d.invisible().group_hover("stream", |d| d.visible())
                })
                .on_click(cx.listener(move |v, _, _, cx| {
                    cx.stop_propagation();
                    if !v.watching_lease(&lease) {
                        return;
                    }
                    if action == "request" && v.screens.assist.status(&lease) == "available" {
                        v.assist_rpc(&lease, "request")
                    } else if action == "stop" {
                        v.assist_stop(&lease)
                    }
                    cx.notify()
                })),
        )
    }
    fn accept_assist(&mut self, id: &str, token: &str) {
        let Some(s) = self.screens.assist.sessions.get(id) else {
            return;
        };
        if !s.host
            || s.state["state"] != "pending"
            || s.token() != Some(token)
            || self.screens.assist.grant.is_some()
            || self.windows_session_blocked()
            || !self.rt.socket
            || !self.rt.call.connected
        {
            return;
        }
        let Some(source) = self.host_source(id).map(|s| s.id.clone()) else {
            return;
        };
        let keyboard = self.screens.assist.keyboard_choice;
        let Some(viewer) = s.state["userId"].as_str() else {
            return;
        };
        let name = s.state["name"].as_str().unwrap_or_default();
        match assist_win::start(
            &source,
            name,
            keyboard,
            self.snapshot.me.language.as_deref() == Some("fa-IR"),
        ) {
            Ok(native) => {
                self.screens.assist.grant = Some(LocalGrant {
                    id: id.into(),
                    source,
                    token: token.into(),
                    viewer: viewer.into(),
                    keyboard,
                    native,
                });
                self.assist_rpc(id, "accept");
            }
            Err(e) => {
                self.assist_end_host();
                self.screens.assist.notice = Some((e, Instant::now()));
            }
        }
    }
    pub(crate) fn assist_prompt(&self, cx: &Context<Self>) -> Div {
        let a = &self.screens.assist;
        let mut layer = div()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .flex()
            .justify_center();
        if let Some(id) = a.armed.as_ref()
            && let Some(src) = self.host_source(id)
            && let Some(s) = a.sessions.get(id)
            && s.host
            && s.state["state"] == "pending"
            && let Some(token) = s.token()
            && a.grant.is_none()
        {
            let name = s.state["name"].as_str().unwrap_or_default().to_owned();
            let person = self
                .voice_members(&self.rt.call.room)
                .into_iter()
                .map(|(u, _)| u)
                .find(|u| s.state["userId"] == u.id);
            let mut identity = div()
                .flex()
                .items_center()
                .gap_3()
                .when_some(person.as_ref(), |d, u| d.child(self.portrait(u, 42., true)));
            let username = person
                .map(|u| u.username)
                .filter(|name| !name.is_empty())
                .or_else(|| s.state["username"].as_str().map(str::to_owned))
                .map(|name| format!("@{name}"))
                .unwrap_or_default();
            identity = identity.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(17.))
                            .child(name),
                    )
                    .child(muted(username).truncate()),
            );
            let decline = id.clone();
            let allow = id.clone();
            let expected = token.to_string();
            let choice = a.keyboard_choice;
            let mut options = div().flex().gap_2();
            for (key, title, symbol) in [
                (false, "Mouse only", "mouse-pointer-2"),
                (true, "Mouse and keyboard", "keyboard"),
            ] {
                options = options.child(
                    chip(
                        if key { "assist-keys" } else { "assist-mouse" },
                        self.tr(title),
                        choice == key,
                    )
                    .h(px(38.))
                    .flex_1()
                    .border_1()
                    .border_color(rgb(if choice == key { 0x969fff } else { 0x383c4e }))
                    .child(icon(symbol, 15., 0xe9eaff))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.screens.assist.keyboard_choice = key;
                        cx.notify()
                    })),
                );
            }
            let card=div().id("assist-confirm").occlude().w(px(418.)).max_w_full().p_4().rounded_xl()
                .bg(rgb(0x191b25)).border_1().border_color(rgb(0x424761)).shadow_lg()
                .text_color(rgb(0xf5f6ff)).flex().flex_col().gap_3()
                .child(div().flex().items_center().gap_2().child(icon("shield",17.,0xa6adff))
                    .child(label(self.tr("Control request")).text_color(rgb(0xb7bdff))))
                .child(identity)
                .child(div().flex().items_center().gap_2().rounded_md().bg(rgb(0x11131b)).px_3().py_2()
                    .child(icon("monitor",16.,0xaeb4cd)).child(div().flex_1().truncate().text_sm().child(src.name.clone())))
                .child(muted(self.tr(if src.kind==Kind::Screen{"This person can interact with apps you focus on this display. Only allow someone you trust."}else{"Only this window can receive input. Bring it to the front to start."})))
                .child(options)
                .child(label(self.tr("Stop anytime with Ctrl + Alt + Q")).text_color(rgb(0xe4c18c)))
                .child(div().flex().items_center().gap_2()
                    .child(chip("assist-deny",self.tr("Decline"),false).flex_1().h(px(36.)).on_click(cx.listener(move|v,_,_,cx|{
                        v.assist_stop(&decline);cx.notify()
                    })))
                    .child(chip("assist-allow",self.tr("Allow once"),true).flex_1().h(px(36.)).bg(rgb(0x5865e8))
                    .on_click(cx.listener(move|v,_,_,cx|{v.accept_assist(&allow,&expected);cx.notify()}))));
            return layer
                .inset_0()
                .items_center()
                .p_4()
                .bg(rgba(0x08091299))
                .occlude()
                .child(card);
        }
        if let Some((text, _)) = &a.notice {
            layer = layer.pt_3().child(
                div()
                    .rounded_lg()
                    .bg(rgb(0x272b41))
                    .px_3()
                    .py_2()
                    .shadow_md()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon("shield", 16., 0xb3baff))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0xf2f4ff))
                            .child(text.clone()),
                    ),
            );
        }
        layer
    }
}
#[cfg(test)]
mod tests {
    use super::{Duration, Instant, Session, json};
    #[test]
    fn only_the_approved_viewer_and_share_may_send_input() {
        let event = json!({"id":"one","token":"session","userId":"viewer","rev":2,"kind":"click"});
        let mut s = Session {
            host: true,
            confirmed: Instant::now(),
            state: json!({"state":"active","id":"one","token":"session","userId":"viewer","rev":2,"keyboard":false}),
        };
        assert!(s.matches_input(&event));
        for field in ["token", "id", "userId", "rev"] {
            let mut other = event.clone();
            other[field] = json!("other");
            assert!(!s.matches_input(&other));
        }
        let mut key = event.clone();
        key["kind"] = json!("text");
        assert!(!s.matches_input(&key));
        s.state["keyboard"] = json!(true);
        assert!(s.matches_input(&key));
        s.state["state"] = json!("pending");
        assert!(!s.matches_input(&event));
        s.state["state"] = json!("active");
        s.confirmed -= Duration::from_secs(10);
        assert!(!s.matches_input(&event));
    }
}
