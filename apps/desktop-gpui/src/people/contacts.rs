use super::*;
use serde_json::Value;

pub(super) fn directory_users<'a>(
    snapshot: &'a Snapshot,
    online: &std::collections::HashSet<String>,
    tab: &str,
) -> Vec<&'a User> {
    let mut users = if tab == "blocked" {
        snapshot.blocked_users.iter().collect::<Vec<_>>()
    } else {
        snapshot
            .users
            .iter()
            .filter(|u| {
                u.id != snapshot.me.id
                    && !u.deleted
                    && !snapshot.blocked_users.iter().any(|b| b.id == u.id)
                    && (tab != "online" || online.contains(&u.id))
            })
            .collect()
    };
    users.sort_by_key(|u| (!online.contains(&u.id), u.display_name.to_lowercase()));
    users
}

fn prepare_message(previous: &Value, sender: &str, content: &str) -> Pending {
    serde_json::from_value::<Pending>(previous.clone())
        .ok()
        .filter(|p| p.sender == sender && p.text == content)
        .unwrap_or_else(|| Pending::new(sender, "", content))
}

impl Desktop {
    pub(super) fn activity_rooms(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let palette = self.palette();
        let card = if palette.light && !self.panel.active() {
            palette.main
        } else {
            0x25262c
        };
        let mut count = 0;
        for room in self.rooms.iter().filter(|r| r.voice) {
            let Some(presence) = self.directory(&room.channel) else {
                continue;
            };
            let users = items(&presence["members"]);
            if users.is_empty() {
                continue;
            }
            count += 1;
            let mut avatars = row().gap_1();
            for member in users.iter().take(3) {
                if let Ok(u) = serde_json::from_value::<User>(member["user"].clone()) {
                    avatars = avatars.child(self.portrait(&u, 22., false))
                }
            }
            let live = presence["shares"].as_u64().unwrap_or_default() > 0
                || !items(&presence["shares"]).is_empty();
            let target = room.clone();
            let title = self.tr(if self.rt.call.channel == room.channel {
                "Show call"
            } else {
                "Join voice"
            });
            d = d.child(
                column()
                    .id(format!("active-{}", room.channel))
                    .flex_none()
                    .rounded_md()
                    .bg(rgb(card))
                    .border_1()
                    .border_color(rgb(palette.border))
                    .p_3()
                    .child(avatars.child(div().flex_1()).when(live, |d| {
                        d.child(label(self.tr("LIVE")).text_color(rgb(0xff8894)))
                    }))
                    .child(
                        column()
                            .gap_0()
                            .child(div().truncate().child(room.group.clone()))
                            .child(
                                label(format!(
                                    "{} · {}",
                                    room.title,
                                    self.tr("{count} in voice")
                                        .replace("{count}", &users.len().to_string())
                                ))
                                .truncate(),
                            ),
                    )
                    .child(button("enter-voice", title, false).on_click(cx.listener(
                        move |v, _, w, cx| {
                            v.close_panel(w, cx);
                            v.enter_voice(&target, w, cx)
                        },
                    ))),
            )
        }
        if count == 0 {
            let hint = self
                .tr("When friends hop into a voice channel or start a game, you’ll see them here.");
            d = d.child(
                column()
                    .p_3()
                    .gap_3()
                    .rounded_lg()
                    .flex_none()
                    .border_1()
                    .border_color(rgb(palette.border))
                    .bg(rgb(card))
                    .child(
                        div()
                            .text_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.tr("It’s quiet for now…")),
                    )
                    .child(muted(hint).text_center().text_color(rgb(palette.muted)))
                    .child(link(
                        "create",
                        "user-plus",
                        self.tr("Got an invite?"),
                        json!({"join":true}),
                        cx,
                    )),
            )
        }
        d
    }
    pub(super) fn person_status(&self, u: &User) -> &'static str {
        self.tr(
            if !self.rt.online.contains(&u.id) && !(u.id == self.snapshot.me.id && self.rt.socket) {
                "Offline"
            } else {
                match u.status.as_str() {
                    "away" | "idle" => "Away",
                    "busy" => "Do not disturb",
                    _ => "Online",
                }
            },
        )
    }
    pub(super) fn people_list(&self) -> Vec<&User> {
        if self.panel.kind == "members" {
            return self.members.iter().map(|m| &m.user).collect();
        }
        directory_users(
            &self.snapshot,
            &self.rt.online,
            text(&self.panel.choices, "tab"),
        )
    }
    pub(super) fn callable_person(&self, u: &User) -> bool {
        self.snapshot.direct_calls
            && self.rt.socket
            && self.rt.online.contains(&u.id)
            && !self.snapshot.me.guest
            && !u.guest
            && !u.deleted
            && u.id != self.snapshot.me.id
            && !self.rt.call.active()
            && !self.rt.call.connecting
            && !self.rt.call.dm.is_object()
            && !self.snapshot.blocked_users.iter().any(|b| b.id == u.id)
            && !self
                .snapshot
                .dms
                .iter()
                .any(|d| d.user.id == u.id && d.blocked)
    }
    pub(super) fn call_person(&self, u: &User, cx: &Context<Self>) -> Stateful<Div> {
        let target = u.clone();
        control("call-person", "phone", self.tr("Start a call"), false).on_click(cx.listener(
            move |v, _, _, cx| {
                cx.stop_propagation();
                if v.panel.busy || !v.callable_person(&target) {
                    return;
                }
                v.panel.choices["contact"] = json!(target);
                v.panel_request(
                    "call-person",
                    "POST",
                    "/dms",
                    Some(json!({"userId":target.id})),
                    cx,
                )
            },
        ))
    }
    pub(super) fn quick_message(&mut self, cx: &mut Context<Self>) {
        let body = self.panel.value("quick", cx);
        if body.is_empty() {
            return;
        }
        if body.encode_utf16().count() > 4000 {
            self.panel.error = self
                .tr("Messages can contain up to 4,000 characters.")
                .into();
            cx.notify();
            return;
        }
        let pending = prepare_message(&self.panel.choices["pending"], &self.snapshot.me.id, &body);
        self.panel.choices["pending"] = json!(pending);
        self.panel_request(
            "quick-message",
            "POST",
            "/dms",
            Some(json!({"userId":self.panel.target["id"]})),
            cx,
        )
    }
    pub(crate) fn contact_response(
        &mut self,
        action: &str,
        value: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = text(&value, "id");
        if action != "quick-sent" && !safe_key(id) {
            self.panel.error = self.tr("Direct message unavailable").into();
            return;
        }
        if action == "call-person" {
            if let Ok(user) = serde_json::from_value::<User>(self.panel.choices["contact"].clone())
                && self.callable_person(&user)
            {
                self.rpc(
                    "direct",
                    "dm:call",
                    json!({"action":"start","conversationId":id}),
                );
                self.close_panel(w, cx);
                let _ = self.tx.send(Command::Reload);
            } else {
                self.panel.error = self.tr("Call unavailable").into()
            }
            return;
        }
        let Ok(mut pending) =
            serde_json::from_value::<Pending>(self.panel.choices["pending"].clone())
        else {
            return;
        };
        if pending.sender != self.snapshot.me.id {
            return;
        }
        if action == "quick-message" {
            if !pending.room.is_empty() && pending.room != id {
                self.panel.error = self.tr("Direct message unavailable").into();
                return;
            }
            pending.room = id.into();
            self.panel.choices["pending"] = json!(pending);
            self.panel_request(
                "quick-sent",
                "POST",
                format!("/messages?sender={}", encoded(&pending.sender)),
                Some(pending.body()),
                cx,
            )
        } else if let Err(message) = pending.confirm(value) {
            self.panel.error = message;
        } else {
            self.navigate_after = Some(json!({"dm":pending.room}));
            self.close_panel(w, cx);
            let _ = self.tx.send(Command::Reload);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Pending, Snapshot, directory_users, json, prepare_message};
    #[test]
    fn directory_filters_deleted_self_and_blocked_users() {
        let snapshot:Snapshot=serde_json::from_value(json!({"me":{"id":"a"},"users":[{"id":"a"},{"id":"b"},{"id":"c"},{"id":"d","deleted":true},{"id":"e"}],"blockedUsers":[{"id":"c"}]})).unwrap();
        let online = ["a".to_owned(), "c".to_owned(), "e".to_owned()]
            .into_iter()
            .collect();
        let ids = |tab: &str| {
            directory_users(&snapshot, &online, tab)
                .into_iter()
                .map(|u| u.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("all"), ["e", "b"]);
        assert_eq!(ids("online"), ["e"]);
        assert_eq!(ids("blocked"), ["c"]);
    }
    #[test]
    fn quick_message_reuses_request_only_for_same_sender_and_text() {
        let old = Pending::new("one", "room", "سلام");
        assert_eq!(prepare_message(&json!(old), "one", "سلام").id, old.id);
        assert_ne!(prepare_message(&json!(old), "two", "سلام").id, old.id);
        assert_ne!(prepare_message(&json!(old), "one", "different").id, old.id);
    }
}
