//! Filter once for both the Windows tray and sound cue. User text is only
//! rendered in an enabled preview, after checking the recipient and room.
//! The Windows layer handles UTF-16 limits, lock state and screen sharing.
use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    #[default]
    Important,
    All,
    #[serde(other)]
    Silent,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Rule {
    mode: Mode,
    until: i64,
}

impl Rule {
    fn allows(self, important: bool, now: i64) -> bool {
        self.until <= now && (self.mode == Mode::All || (self.mode == Mode::Important && important))
    }
}
impl Preferences {
    fn alert_rule(&self, id: &str, server: Option<&str>) -> Rule {
        self.alerts
            .get(id)
            .or_else(|| server.and_then(|scope| self.alerts.get(scope)))
            .copied()
            .unwrap_or_default()
    }

    fn should_notify(&self, snapshot: &Snapshot, data: &Value, visible: bool, now: i64) -> bool {
        let me = &snapshot.me;
        if visible
            || me.id.is_empty()
            || me.status == "busy"
            || data["kind"] != "message"
            || !(self.desktop_alerts || (self.messages && self.volume > 0))
        {
            return false;
        }
        let message = &data["payload"];
        let id = text(data, "conversationId");
        let author = text(&message["author"], "id");
        let Some(seq) = data["sequence"].as_u64() else {
            return false;
        };
        if id.is_empty()
            || author.is_empty()
            || author == me.id
            || message.get("conversationId").is_some_and(|room| room != id)
            || message["editedAt"].as_i64().is_some_and(|time| time > 0)
            || message["deleted"] == true
            || message["author"]["deleted"] == true
            || message["sequence"].as_u64() != Some(seq)
            || seq <= snapshot.unread[id]["sequence"].as_u64().unwrap_or_default()
            || snapshot.blocked_users.iter().any(|u| u.id == author)
        {
            return false;
        }
        let channel = snapshot
            .channels
            .iter()
            .find(|c| c.conversation_id.as_deref() == Some(id));
        let dm = snapshot.dms.iter().find(|dm| dm.id == id);
        if channel.is_some_and(|c| c.permissions["view"] == false)
            || dm.is_some_and(|d| {
                d.blocked
                    || d.blocked_by_me
                    || d.user.deleted
                    || (!d.user.id.is_empty() && d.user.id != author)
            })
        {
            return false;
        }
        // A very first direct message can arrive before bootstrap knows the DM.
        let direct = channel.is_none() && (data["direct"] == true || dm.is_some());
        if !direct && channel.is_none() {
            return false;
        }
        let mention = channel.is_some()
            && items(&message["mentions"])
                .iter()
                .any(|u| u["userId"] == me.id);
        self.alert_rule(id, channel.map(|c| c.server_id.as_str()))
            .allows(direct || mention, now)
    }
}

fn notification_copy(
    message: &Value,
    previews: bool,
    generic: &str,
    attachment: &str,
) -> (String, String) {
    if !previews {
        return ("Dorham".into(), generic.to_owned());
    }
    let sender = &message["author"];
    let display = text(sender, "displayName").trim();
    let name = if display.is_empty() {
        text(sender, "username").trim()
    } else {
        display
    };
    let title = if name.is_empty() {
        "Dorham".to_owned()
    } else {
        format!("Dorham · {name}")
    };
    let content = text(message, "content").trim();
    // Attachment URLs and filenames may disclose private information.
    let body = if !content.is_empty() {
        content
    } else if !items(&message["attachments"]).is_empty() {
        attachment
    } else {
        generic
    };
    (title, body.to_owned())
}

impl Desktop {
    pub fn settings_alert(&self, data: &Value, w: &Window) -> Option<(String, String)> {
        let visible = data["conversationId"] == self.current
            && w.is_window_active()
            && !self.panel.active()
            && self.chat.browse.page.is_none()
            && !self.files.open
            && self.files.viewer.is_none()
            && self.rt.prompt.is_none()
            && !self.picker_open()
            && (!self.rt.stage || (self.rt.chat && !self.screens.expanded));
        self.preferences
            .should_notify(&self.snapshot, data, visible, vault::now())
            .then(|| {
                notification_copy(
                    &data["payload"],
                    self.preferences.desktop_alerts && self.preferences.message_previews,
                    self.tr("You have a new message."),
                    self.tr("Sent an attachment."),
                )
            })
    }
}

#[derive(Clone, Copy)]
enum Change {
    Delivery(Mode),
    Mute(i64),
    Reset,
}

impl Change {
    fn apply(self, mut rule: Rule, now: i64) -> Option<Rule> {
        match self {
            Self::Delivery(mode) => rule.mode = mode,
            Self::Mute(minutes) => {
                rule.until = if minutes > 0 {
                    now.saturating_add(minutes.saturating_mul(60_000))
                } else {
                    0
                }
            }
            Self::Reset => return None,
        }
        Some(rule)
    }
}

struct Scope<'a> {
    id: &'a str,
    server: Option<&'a str>,
    title: &'a str,
    detail: &'a str,
    glyph: &'static str,
}

impl Desktop {
    fn alert_choice(
        &self,
        scope: &Scope<'_>,
        name: &'static str,
        action: Change,
        active: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = scope.id.to_owned();
        let server = scope.server.map(str::to_owned);
        chip(format!("alert-{id}-{name}"), self.tr(name), active).on_click(cx.listener(
            move |v, _, _, cx| {
                if v.panel.kind != "settings-alerts"
                    || v.panel.choices["account"] != v.snapshot.me.id
                {
                    return;
                }
                let rule = v.preferences.alert_rule(&id, server.as_deref());
                if let Some(new) = action.apply(rule, vault::now()) {
                    v.preferences.alerts.insert(id.clone(), new);
                } else {
                    v.preferences.alerts.remove(&id);
                }
                v.preferences.notice_revision = v.preferences.notice_revision.wrapping_add(1);
                v.save_local(cx);
                cx.notify()
            },
        ))
    }

    fn alert_card(&self, scope: Scope<'_>, now: i64, cx: &Context<Self>) -> Div {
        let custom = self.preferences.alerts.contains_key(scope.id);
        let rule = self.preferences.alert_rule(scope.id, scope.server);
        let mut header = row()
            .min_w_0()
            .child(icon(scope.glyph, 17., 0xb2b7ff))
            .child(
                column()
                    .flex_1()
                    .gap_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(scope.title.to_owned()),
                    )
                    .child(muted(scope.detail.to_owned()).truncate()),
            );
        if custom {
            header = header.child(self.alert_choice(&scope, "Reset", Change::Reset, false, cx));
        }
        let mut delivery = row().flex_wrap().gap_1();
        for (mode, title) in [
            (Mode::Important, "Mentions and direct messages"),
            (Mode::All, "All messages"),
            (Mode::Silent, "Silent"),
        ] {
            delivery = delivery.child(self.alert_choice(
                &scope,
                title,
                Change::Delivery(mode),
                rule.mode == mode,
                cx,
            ));
        }
        let mut timing = row().flex_wrap().gap_1();
        if rule.until > now {
            timing = timing
                .child(muted(format!(
                    "{} {}",
                    self.tr("Muted until"),
                    time_label(rule.until)
                )))
                .child(self.alert_choice(&scope, "Resume alerts", Change::Mute(0), true, cx));
        } else {
            timing = timing.child(muted(self.tr("Mute for")));
            for (minutes, title) in [(15, "15 min"), (60, "1 hour"), (480, "8 hours")] {
                timing = timing.child(self.alert_choice(
                    &scope,
                    title,
                    Change::Mute(minutes),
                    false,
                    cx,
                ));
            }
        }
        column()
            .w_full()
            .flex_none()
            .rounded_lg()
            .bg(rgb(0x252731))
            .p_3()
            .child(header)
            .child(delivery)
            .when(rule.mode != Mode::Silent, |d| d.child(timing))
    }

    pub(super) fn alerts_body<'a>(&'a self, cx: &Context<Self>) -> Div {
        let query = search_text(&self.panel.value("alert-filter", cx));
        let current = self.rooms.iter().find(|room| room.id == self.current);
        let room_scope = |room: &'a Room| Scope {
            id: &room.id,
            server: (!room.server.is_empty()).then_some(room.server.as_str()),
            title: &room.title,
            detail: if room.server.is_empty() {
                self.tr("Direct messages")
            } else {
                &room.group
            },
            glyph: if room.server.is_empty() {
                "user-round"
            } else if room.voice {
                "headphones"
            } else {
                "hash"
            },
        };
        let mut scopes = vec![];
        if let Some(room) = current {
            scopes.push(room_scope(room));
        }
        for server in &self.snapshot.servers {
            scopes.push(Scope {
                id: &server.id,
                server: None,
                title: &server.name,
                detail: self.tr("All channels in this server"),
                glyph: "server",
            });
        }
        for room in &self.rooms {
            if room.id != self.current
                && (!query.is_empty() || self.preferences.alerts.contains_key(&room.id))
            {
                scopes.push(room_scope(room));
            }
        }
        if !query.is_empty() {
            scopes.retain(|scope| {
                let name = search_text(&format!("{} {}", scope.title, scope.detail));
                query.split_whitespace().all(|word| name.contains(word))
            });
        }
        let mut body = column()
            .child(self.panel.input("alert-filter",self.tr("Find a server or chat")))
            .child(muted(self.tr("Chats follow the server setting unless you change them. Reset restores the default.")));
        if scopes.is_empty() {
            return body.child(muted(self.tr(if query.is_empty() {
                "Open a chat to customize alerts."
            } else {
                "No results"
            })));
        }
        let now = vault::now();
        let limit = self.panel.choices["alert-limit"].as_u64().unwrap_or(12) as usize;
        let more = scopes.len() > limit;
        for scope in scopes.into_iter().take(limit) {
            body = body.child(self.alert_card(scope, now, cx));
        }
        if more {
            body = body.child(row().child(
                chip("more-alerts", self.tr("Show more"), false).on_click(cx.listener(
                    move |v, _, _, cx| {
                        v.panel.choices["alert-limit"] = json!(limit + 12);
                        cx.notify();
                    },
                )),
            ));
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::{Change, Mode, Preferences, Rule, Snapshot, Value, json};

    fn fixture() -> (Snapshot, Value) {
        let snapshot = serde_json::from_value(json!({
            "me":{"id":"me","status":"online"},
            "servers":[{"id":"space"}],
            "channels":[{"id":"channel","conversationId":"room","serverId":"space"}],
            "dms":[{"id":"dm","user":{"id":"sender"}}],
            "blockedUsers":[{"id":"blocked"}],
            "unread":{"room":{"sequence":9}}
        }))
        .unwrap();
        let event = json!({
            "kind":"message","conversationId":"room","sequence":10,
            "payload":{"author":{"id":"sender"},"sequence":10,"text":"private body"}
        });
        (snapshot, event)
    }

    #[test]
    fn windows_previews_use_the_sender_and_message_unless_hidden() {
        let msg =
            json!({"author":{"displayName":"  پارسا  ","username":"other"},"content":"  سلام 💬 "});
        let show = super::notification_copy(&msg, true, "New message", "Attachment");
        assert_eq!(show.0, "Dorham · پارسا");
        assert_eq!(show.1, "سلام 💬");
        let hidden = super::notification_copy(&msg, false, "New message", "Attachment");
        assert_eq!(hidden.0, "Dorham");
        assert_eq!(hidden.1, "New message");
        let file = json!({"author":{"username":"Max"},"attachments":[{"name":"private.png"}]});
        let shown = super::notification_copy(&file, true, "New message", "Attachment");
        assert_eq!(shown.0, "Dorham · Max");
        assert_eq!(shown.1, "Attachment");
    }
    #[test]
    fn existing_users_get_previews_without_overriding_disabled_notifications() {
        let current: Preferences = serde_json::from_value(json!({"desktop_alerts":true})).unwrap();
        assert!(current.message_previews && current.desktop_alerts);
        let disabled: Preferences =
            serde_json::from_value(json!({"desktop_alerts":false})).unwrap();
        assert!(!disabled.desktop_alerts);
        let restored: Preferences =
            serde_json::from_value(json!({"desktop_alerts":true,"message_previews":false}))
                .unwrap();
        assert!(!restored.message_previews);
        let saved = serde_json::to_value(restored).unwrap();
        assert_eq!(saved["message_previews"], false);
        assert!(saved.get("notice_revision").is_none());
    }
    #[test]
    fn mismatched_room_author_or_edited_message_cannot_open_a_preview() {
        let (snapshot, mut event) = fixture();
        let prefs = Preferences::default();
        event["conversationId"] = json!("dm");
        event["payload"]["conversationId"] = json!("wrong");
        assert!(!prefs.should_notify(&snapshot, &event, false, 0));
        event["payload"]["conversationId"] = json!("dm");
        event["payload"]["editedAt"] = json!(123);
        assert!(!prefs.should_notify(&snapshot, &event, false, 0));
        event["payload"]["editedAt"] = Value::Null;
        event["payload"]["author"]["id"] = json!("different");
        assert!(!prefs.should_notify(&snapshot, &event, false, 0));
    }
    #[test]
    fn only_dm_and_personal_mentions_are_important_by_default() {
        let (snapshot, mut event) = fixture();
        let prefs = Preferences::default();
        assert!(!prefs.should_notify(&snapshot, &event, false, 0));
        event["payload"]["mentions"] = json!([{"userId":"different"}]);
        assert!(!prefs.should_notify(&snapshot, &event, false, 0));
        event["payload"]["mentions"] = json!([{"userId":"me"}]);
        assert!(prefs.should_notify(&snapshot, &event, false, 0));
        assert!(!prefs.should_notify(&snapshot, &event, true, 0));
        event["payload"]["mentions"] = json!([]);
        event["conversationId"] = json!("dm");
        assert!(prefs.should_notify(&snapshot, &event, false, 0));
        event["conversationId"] = json!("first-dm");
        assert!(!prefs.should_notify(&snapshot, &event, false, 0));
        event["direct"] = json!(true);
        assert!(prefs.should_notify(&snapshot, &event, false, 0));
    }

    #[test]
    fn server_defaults_can_be_overridden_temporarily_and_survive_a_restart() {
        let (snapshot, event) = fixture();
        let mut prefs = Preferences::default();
        let all = Change::Delivery(Mode::All)
            .apply(Rule::default(), 0)
            .unwrap();
        prefs.alerts.insert("space".into(), all);
        assert!(prefs.should_notify(&snapshot, &event, false, 0));
        for n in [15, 60, 480] {
            let rule = Change::Mute(n).apply(all, 1000).unwrap();
            prefs.alerts.insert("room".to_owned(), rule);
            let restored: Preferences =
                serde_json::from_value(serde_json::to_value(&prefs).unwrap()).unwrap();
            assert!(!restored.should_notify(&snapshot, &event, false, 1000 + n * 60_000 - 1));
            assert!(restored.should_notify(&snapshot, &event, false, 1000 + n * 60_000));
            assert!(
                Change::Mute(0)
                    .apply(rule, 1001)
                    .unwrap()
                    .allows(false, 1001)
            );
        }
        let silent = Change::Delivery(Mode::Silent).apply(all, 0).unwrap();
        prefs.alerts.insert("room".to_owned(), silent);
        assert!(!prefs.should_notify(&snapshot, &event, false, i64::MAX));
        assert!(Change::Reset.apply(silent, 0).is_none());
        prefs.alerts.remove("room");
        assert!(prefs.should_notify(&snapshot, &event, false, 0));
    }

    #[test]
    fn all_messages_never_includes_edits_blocked_deleted_or_stale_events() {
        let (mut snapshot, event) = fixture();
        let mut prefs = Preferences::default();
        prefs.alerts.insert(
            "space".to_owned(),
            Rule {
                mode: Mode::All,
                until: 0,
            },
        );
        assert!(prefs.should_notify(&snapshot, &event, false, 0));
        for author in ["me", "blocked", ""] {
            let mut bad = event.clone();
            bad["payload"]["author"]["id"] = json!(author);
            assert!(!prefs.should_notify(&snapshot, &bad, false, 0));
        }
        for (path, value) in [
            ("/payload/sequence", json!(6)),
            ("/kind", json!("pin")),
            ("/sequence", json!(null)),
        ] {
            let mut bad = event.clone();
            *bad.pointer_mut(path).unwrap() = value;
            assert!(!prefs.should_notify(&snapshot, &bad, false, 0));
        }
        let mut deleted = event.clone();
        deleted["payload"]["deleted"] = json!(true);
        assert!(!prefs.should_notify(&snapshot, &deleted, false, 0));
        snapshot.unread["room"]["sequence"] = json!(10);
        assert!(!prefs.should_notify(&snapshot, &event, false, 0));
    }

    #[test]
    fn blocked_dms_do_not_disturb_and_independent_output_switches() {
        let (mut snapshot, mut event) = fixture();
        event["conversationId"] = json!("dm");
        let mut prefs = Preferences::default();
        prefs.desktop_alerts = false;
        assert!(prefs.should_notify(&snapshot, &event, false, 0));
        prefs.messages = false;
        assert!(!prefs.should_notify(&snapshot, &event, false, 0));
        prefs.desktop_alerts = true;
        assert!(prefs.should_notify(&snapshot, &event, false, 0));
        snapshot.me.status = "busy".into();
        assert!(!prefs.should_notify(&snapshot, &event, false, 0));
        snapshot.me.status = "online".into();
        snapshot.dms[0].blocked = true;
        assert!(!prefs.should_notify(&snapshot, &event, false, 0));
    }
}
