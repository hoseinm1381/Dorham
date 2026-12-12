//! Voice games appear beside people without inventing account IDs, counting
//! them as human participants or handing them any voice permissions.
use super::*;

#[derive(Default)]
pub(super) struct LobbyState {
    pub request: String,
    pub requested: Option<Instant>,
    notice: Option<(String, Instant)>,
    pub join: Option<(String, String, Instant)>,
}

struct Entry<'a> {
    id: &'a str,
    meta: &'static arcade::Game,
    host: &'a str,
    players: i64,
    limit: i64,
    own: bool,
    open: bool,
    paused: bool,
    challenge: bool,
}

fn entries<'a>(directory: &'a Value, channel: &str, me: &str, blocked: &[User]) -> Vec<Entry<'a>> {
    if me.is_empty() || channel.is_empty() {
        return vec![];
    }
    let mut list = Vec::new();
    let mut busy = false;
    for (m, chess) in items(&directory["games"])
        .iter()
        .map(|m| (m, false))
        .chain(items(&directory["chess"]).iter().map(|m| (m, true)))
    {
        if m["channelId"] != channel || m["status"] == "finished" {
            continue;
        }
        let own = if chess {
            m["whiteId"] == me || m["blackId"] == me
        } else {
            m["seated"] == true || m["hostId"] == me
        };
        busy |= own;
        let key = if chess { "chess" } else { text(m, "kind") };
        let Some(meta) = arcade::game_info(key) else {
            continue;
        };
        let id = text(m, "id");
        let host_id = text(m, if chess { "whiteId" } else { "hostId" });
        if !safe_key(id)
            || m["legacy"] == true
            || ((!own || (chess && m["status"] == "pending"))
                && blocked.iter().any(|u| u.id == host_id))
        {
            continue;
        }
        let paused = m["paused"] == true;
        let challenge = chess && m["status"] == "pending" && m["blackId"] == me;
        let (players, limit, available) = if chess {
            let available =
                m["status"] == "pending" && m["openSeat"] == true && m["blackId"].is_null();
            (if available { 1 } else { 2 }, 2, available)
        } else {
            let players = number(m, "players");
            let limit = number(m, "maxPlayers");
            (
                players,
                limit,
                m["status"] == "waiting" && players > 0 && players < limit,
            )
        };
        list.push(Entry {
            id,
            meta,
            players,
            limit,
            host: text(m, "hostName"),
            own,
            paused,
            challenge,
            open: available && !paused && !own,
        });
    }
    if busy {
        for m in &mut list {
            m.open = false
        }
    }
    list.sort_by_key(|m| (!m.challenge, !m.open, !m.own, m.paused));
    list
}

pub(super) fn confirmed_seat(game: &Value, id: &str, channel: &str, kind: &str) -> bool {
    safe_key(id)
        && game["id"] == id
        && game["channelId"] == channel
        && game["canPlay"] == true
        && number(game, "pausedUntil") == 0
        && game["revision"].is_i64()
        && if kind == "chess" {
            game["status"] == "pending" && game["openSeat"] == true && game["blackId"].is_null()
        } else {
            game["kind"] == kind && game["status"] == "waiting" && game["self"] == -1
        }
}

impl Desktop {
    fn lobby_entries(&self) -> Vec<Entry<'_>> {
        if !self.activity_ready() || self.activity.channel != self.rt.call.channel {
            return vec![];
        }
        entries(
            &self.activity.directory,
            &self.rt.call.channel,
            &self.snapshot.me.id,
            &self.snapshot.blocked_users,
        )
    }

    pub(super) fn set_game_directory(&mut self, data: Value) {
        if !self.activity_ready() || self.rt.call.channel != self.activity.channel {
            return;
        }
        let next = entries(
            &data,
            &self.rt.call.channel,
            &self.snapshot.me.id,
            &self.snapshot.blocked_users,
        );
        let previous = self.lobby_entries();
        let fresh = next.iter().find(|m| {
            (m.open || m.challenge)
                && !previous
                    .iter()
                    .any(|old| old.id == m.id && (old.open || old.challenge))
        });
        let notice = if self.snapshot.me.status == "busy" {
            None
        } else if let Some(m) = fresh {
            Some((m.id.to_string(), Instant::now()))
        } else {
            self.activity
                .lobbies
                .notice
                .clone()
                .filter(|(id, _)| next.iter().any(|m| m.id == id && (m.open || m.challenge)))
        };
        self.activity.lobbies.notice = notice;
        self.activity.directory = data;
    }
    pub(super) fn lobby_tick(&mut self, cx: &mut Context<Self>) {
        if self
            .activity
            .lobbies
            .notice
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(14))
        {
            self.activity.lobbies.notice = None;
            cx.notify()
        }
        // A missed socket event should not leave a closed lobby in the roster.
        if self.activity_ready()
            && self.panel.kind != "activity-games"
            && self
                .activity
                .lobbies
                .requested
                .is_some_and(|at| at.elapsed() >= Duration::from_secs(60))
        {
            self.refresh_directory()
        }
    }

    fn open_lobby(
        &mut self,
        channel: &str,
        id: &str,
        join: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.rt.call.channel != channel || self.panel.active() {
            return;
        }
        let Some((kind, open)) = self
            .lobby_entries()
            .into_iter()
            .find(|e| e.id == id)
            .map(|e| (e.meta.key, e.open))
        else {
            return;
        };
        if self
            .activity
            .lobbies
            .notice
            .as_ref()
            .is_some_and(|(key, _)| key == id)
        {
            self.activity.lobbies.notice = None
        }
        self.open_panel(
            "activity-game",
            json!({"game":kind,"id":id,"channelId":channel}),
            w,
            cx,
        );
        if join && open && self.panel.kind == "activity-game" && self.panel.busy {
            // The directory has no revision. Only a fresh game view can
            // authorize the explicit Join click, and only for this panel.
            self.activity.lobbies.join = Some((
                self.panel.id.clone(),
                self.rt.call.epoch.clone(),
                Instant::now(),
            ));
        }
    }

    pub(super) fn complete_lobby_join(&mut self, cx: &mut Context<Self>) {
        let Some((panel, epoch, at)) = self.activity.lobbies.join.take() else {
            return;
        };
        if panel != self.panel.id
            || self.panel.kind != "activity-game"
            || self.rt.call.epoch != epoch
            || !self.activity_in_room()
        {
            return;
        }
        let id = text(&self.panel.target, "id");
        let kind = text(&self.panel.target, "game");
        if at.elapsed() < Duration::from_secs(8)
            && self.lobby_entries().iter().any(|m| m.id == id && m.open)
            && confirmed_seat(&self.panel.data, id, &self.rt.call.channel, kind)
        {
            self.game_command("join", None, cx)
        } else {
            self.refresh_directory()
        }
    }

    pub fn lobby_notice(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let (id, at) = self.activity.lobbies.notice.as_ref()?;
        if at.elapsed() >= Duration::from_secs(14)
            || self.snapshot.me.status == "busy"
            || self.panel.active()
        {
            return None;
        }
        let entry = self
            .lobby_entries()
            .into_iter()
            .find(|e| e.id == id && (e.open || e.challenge))?;
        let palette = self.palette();
        let accent = if palette.light { 0x076143 } else { MINT };
        let detail = self.tr("Join {name}'s game").replace("{name}", entry.host);
        let channel = self.rt.call.channel.clone();
        let key = id.clone();
        Some(
            row()
                .id("new-lobby")
                .min_w_0()
                .max_w_full()
                .gap_1()
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .bg(rgba((accent << 8) | 0x1b))
                .hover(move |d| d.bg(rgba((accent << 8) | 0x32)))
                .child(icon(entry.meta.glyph, 15., accent))
                .child(
                    label(format!("{} · {}", self.tr(entry.meta.name), detail))
                        .text_color(rgb(accent))
                        .truncate()
                        .min_w_0(),
                )
                .tooltip(move |w, cx| Tooltip::new(detail.clone()).build(w, cx))
                .on_click(
                    cx.listener(move |v, _, w, cx| v.open_lobby(&channel, &key, false, w, cx)),
                ),
        )
    }

    pub fn lobby_members(&self, compact: bool, cx: &Context<Self>) -> Option<Div> {
        if self.activity_server() != self.server {
            return None;
        }
        let games = self.lobby_entries();
        if games.is_empty() {
            return None;
        }
        let palette = self.palette();
        let mut d = column().gap_1().flex_none();
        if !compact {
            d = d.mt_4().child(
                label(self.tr("Games in this voice channel"))
                    .text_color(rgb(palette.muted))
                    .truncate(),
            );
        }
        let max = if compact { 3 } else { 5 };
        for entry in games.iter().take(max) {
            let green = entry.open || entry.challenge;
            let accent = match (green, palette.light) {
                (true, true) => 0x006a48,
                (false, true) => 0x414aa4,
                (true, false) => MINT,
                (false, false) => VIOLET,
            };
            let caption = if self.snapshot.me.language.as_deref() == Some("fa-IR") {
                if entry.open {
                    "پیوستن"
                } else if entry.challenge {
                    "بررسی"
                } else if entry.own {
                    "ادامه"
                } else {
                    "تماشا"
                }
            } else if entry.open {
                "Join"
            } else if entry.challenge {
                "Review"
            } else if entry.own {
                "Resume"
            } else {
                "Watch"
            };
            let detail = if entry.open || entry.challenge {
                self.tr("Join {name}'s game").replace("{name}", entry.host)
            } else if entry.own {
                self.tr("Resume your game").to_owned()
            } else {
                self.tr("Watch game").to_owned()
            };
            let channel = self.rt.call.channel.clone();
            let key = entry.id.to_owned();
            let join = entry.open;
            let play_key = key.clone();
            let play_channel = channel.clone();
            let name = self.tr(entry.meta.name);
            let host = if entry.paused {
                self.tr("Paused")
            } else {
                entry.host
            };
            let subtitle = format!("{}/{}  ·  {}", entry.players, entry.limit, host);
            let full = format!("{name}  ·  {subtitle}");
            let scope = if compact { "voice" } else { "roster" };
            let body = row()
                .id(format!("lobby-{scope}-{key}"))
                .min_w_0()
                .flex_1()
                .gap_2()
                .cursor_pointer()
                .child(
                    row()
                        .size(px(if compact { 23. } else { 32. }))
                        .flex_none()
                        .rounded_full()
                        .justify_center()
                        .bg(rgba((accent << 8) | 0x25))
                        .child(icon(
                            entry.meta.glyph,
                            if compact { 15. } else { 19. },
                            accent,
                        )),
                )
                .child(
                    column()
                        .flex_1()
                        .gap_0()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(if compact { 12. } else { 13. }))
                                .text_color(rgb(palette.text))
                                .child(name),
                        )
                        .child(
                            label(subtitle)
                                .truncate()
                                .text_size(px(if compact { 10. } else { 11. }))
                                .text_color(rgb(palette.muted)),
                        ),
                )
                .tooltip(move |w, cx| Tooltip::new(full.clone()).build(w, cx))
                .on_click(
                    cx.listener(move |v, _, w, cx| v.open_lobby(&channel, &key, false, w, cx)),
                );
            let action = div()
                .id(format!("lobby-action-{scope}-{play_key}"))
                .flex_none()
                .rounded_md()
                .cursor_pointer()
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .px_1()
                .py_1()
                .bg(rgb(if green {
                    0x187852
                } else if palette.light {
                    0xe0e4ff
                } else {
                    0x313650
                }))
                .text_color(rgb(if green { 0xffffff } else { accent }))
                .hover(move |d| {
                    d.bg(rgb(if green { 0x126441 } else { 0x4c54b0 }))
                        .text_color(rgb(0xffffff))
                })
                .child(caption)
                .tooltip(move |w, cx| Tooltip::new(detail.clone()).build(w, cx))
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.open_lobby(&play_channel, &play_key, join, w, cx)
                }));
            d = d.child(
                row()
                    .min_w_0()
                    .gap_1()
                    .px_1()
                    .py_1()
                    .rounded_md()
                    .when(green, |d| d.bg(rgba((accent << 8) | 0x10)))
                    .child(body)
                    .child(action),
            );
        }
        if games.len() > max {
            d = d.child(
                row()
                    .id(if compact {
                        "lobby-more-voice"
                    } else {
                        "lobby-more-roster"
                    })
                    .cursor_pointer()
                    .px_1()
                    .child(icon("gamepad-2", 15., palette.muted))
                    .child(
                        label(format!("{}  +{}", self.tr("Games"), games.len() - max))
                            .text_color(rgb(palette.muted)),
                    )
                    .on_click(
                        cx.listener(|v, _, w, cx| v.open_panel("activity-games", json!({}), w, cx)),
                    ),
            );
        }
        Some(d)
    }
}

#[cfg(test)]
pub(super) fn offers_join(directory: &Value, me: &str, channel: &str, id: &str) -> bool {
    entries(directory, channel, me, &[])
        .iter()
        .any(|entry| entry.id == id && entry.open)
}

#[cfg(test)]
mod tests {
    use super::{confirmed_seat, entries, offers_join};
    use crate::model::User;
    use serde_json::json;

    #[test]
    fn only_a_free_local_seat_is_joinable() {
        let mut d = json!({"games":[{"id":"table","kind":"four","hostId":"host","channelId":"room","status":"waiting","players":1,"maxPlayers":2}]});
        assert!(offers_join(&d, "guest", "room", "table"));
        assert!(!offers_join(&d, "guest", "other", "table"));
        assert!(!offers_join(&d, "host", "room", "table"));
        let blocked = User {
            id: "host".into(),
            ..Default::default()
        };
        assert!(entries(&d, "room", "guest", &[blocked]).is_empty());
        d["games"][0]["paused"] = json!(true);
        assert!(!offers_join(&d, "guest", "room", "table"));
        d["games"][0]["paused"] = json!(false);
        d["games"][0]["players"] = json!(2);
        assert!(!offers_join(&d, "guest", "room", "table"));
        d["games"][0]["status"] = json!("finished");
        assert!(entries(&d, "room", "guest", &[]).is_empty());
    }

    #[test]
    fn chess_challenges_preview_only_and_existing_players_cannot_take_another_seat() {
        let mut d = json!({"chess":[{"id":"board","channelId":"room","status":"pending","whiteId":"owner","openSeat":true}],
            "games":[{"id":"other","kind":"ludo","hostId":"you","channelId":"room","status":"waiting","players":1,"maxPlayers":4}]});
        assert!(offers_join(&d, "guest", "room", "board"));
        assert!(!offers_join(&d, "you", "room", "board"));
        assert!(!offers_join(&d, "owner", "room", "other"));
        d["chess"][0]["blackId"] = json!("guest");
        d["chess"][0]["openSeat"] = json!(false);
        let rows = entries(&d, "room", "guest", &[]);
        assert!(rows[0].challenge);
        assert!(rows.iter().all(|m| !m.open));
    }

    #[test]
    fn stale_or_cross_channel_views_never_submit_a_join() {
        let mut game = json!({"kind":"four","channelId":"room","id":"table","canPlay":true,"self":-1,"revision":1,"status":"waiting"});
        assert!(confirmed_seat(&game, "table", "room", "four"));
        assert!(!confirmed_seat(&game, "table", "other", "four"));
        assert!(!confirmed_seat(&game, "different", "room", "four"));
        assert!(!confirmed_seat(&game, "table", "room", "chess"));
        game["canPlay"] = json!(false);
        assert!(!confirmed_seat(&game, "table", "room", "four"));
        game["canPlay"] = json!(true);
        game["status"] = json!("playing");
        assert!(!confirmed_seat(&game, "table", "room", "four"));
    }
}
