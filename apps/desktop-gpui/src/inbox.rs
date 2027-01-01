//! Catch-up is bounded and demand-driven. Keep at most one queued HTTP read
//! so closing the dialog cannot strand a conversation behind a long batch.
use super::*;
use call_ui::control;
use navigation::View;
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use visual::{icon, label};
use widgets::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Room(String),
    Server(String),
    Person(String),
    Settings,
    Diagnostics,
}

pub(crate) struct Entry {
    pub target: Destination,
    title: String,
    glyph: &'static str,
    image: Option<String>,
}

fn switch_matches(query: &str, text: &str) -> bool {
    let text = norm(text);
    query.split_whitespace().all(|word| text.contains(word))
}

fn switch_people<'a>(snapshot: &'a Snapshot, query: &str) -> impl Iterator<Item = Entry> + 'a {
    let excluded: HashSet<_> = snapshot
        .blocked_users
        .iter()
        .map(|u| u.id.as_str())
        .chain(snapshot.dms.iter().map(|d| d.user.id.as_str()))
        .chain([snapshot.me.id.as_str()])
        .collect();
    let query = query.to_string();
    snapshot.users.iter().filter_map(move |u| {
        if u.deleted || u.id.is_empty() || excluded.contains(u.id.as_str()) {
            return None;
        }
        let title = format!("{} · @{}", u.display_name, u.username);
        switch_matches(&query, &title).then(|| Entry {
            target: Destination::Person(u.id.clone()),
            title,
            glyph: "user-round",
            image: u.avatar.clone(),
        })
    })
}

#[derive(Default)]
pub struct Inbox {
    pending: VecDeque<Page>,
    deferred: VecDeque<Page>,
    visible: usize,
    active: Option<(String, Page)>,
    pub messages: Vec<Message>,
    pub filter: &'static str,
    pub limit: usize,
    errors: usize,
    pub cursor: usize,
    pub scroll: ScrollHandle,
}
struct Page {
    id: String,
    read: u64,
    count: usize,
    before: Option<u64>,
    flagged: Option<String>,
    around: bool,
}
impl Page {
    fn suffix(&self) -> String {
        if self.around {
            format!(
                "?around={}",
                encoded(self.flagged.as_deref().unwrap_or_default())
            )
        } else if let Some(b) = self.before {
            format!("?before={b}")
        } else {
            String::new()
        }
    }
    fn advance(&mut self, rows: &[Message], more: bool) -> bool {
        if self.around {
            return false;
        }
        if self
            .flagged
            .as_ref()
            .is_some_and(|id| rows.iter().any(|m| &m.id == id))
        {
            self.flagged = None
        }
        self.count += rows.len();
        if more
            && let Some(first) = rows.first()
            && first.sequence > self.read.saturating_add(1)
            && self.before.is_none_or(|s| first.sequence < s)
        {
            self.before = Some(first.sequence);
            true
        } else if self.flagged.is_some() {
            self.around = true;
            true
        } else {
            false
        }
    }
}
fn matches_filter(m: &Message, filter: &str, me: &str, direct: bool) -> bool {
    let ping = !direct && m.mentions.iter().any(|x| x["userId"] == me);
    match filter {
        "Mentions" => ping,
        "Direct messages" => direct,
        "Unread" => direct || ping,
        _ => false,
    }
}
fn latest_inbox_sequence(item: &Value, direct: bool) -> u64 {
    if direct {
        item["incomingSequence"]
            .as_u64()
            .or_else(|| item["sequence"].as_u64())
    } else {
        item["mentionSequence"].as_u64()
    }
    .unwrap_or_default()
}

impl Inbox {
    fn continue_page(&mut self, mut p: Page) {
        if p.count >= 500 {
            p.count = 0;
            self.deferred.push_back(p);
        } else {
            self.pending.push_back(p);
        }
    }
    fn more(&mut self) {
        self.visible += 120;
        let n = self.limit.min(self.deferred.len());
        self.pending.extend(self.deferred.drain(..n));
    }
}

impl Desktop {
    pub fn inbox_pending(&self, room: &Room) -> bool {
        let item = &self.snapshot.unread[&room.id];
        let direct = room.server.is_empty();
        if direct
            && self
                .snapshot
                .dms
                .iter()
                .any(|d| d.id == room.id && d.blocked)
        {
            return false;
        }
        let read = item["readSequence"].as_u64().unwrap_or_default().max(
            self.chat
                .browse
                .reads
                .get(&room.id)
                .copied()
                .unwrap_or_default(),
        );
        self.chat.browse.flagged.contains_key(&room.id)
            || latest_inbox_sequence(item, direct) > read
    }
    pub fn load_inbox(&mut self, limit: usize, cx: &mut Context<Self>) {
        let mut inbox = Inbox {
            visible: 120,
            limit,
            filter: self.chat.browse.inbox.filter,
            ..Default::default()
        };
        if inbox.filter.is_empty() {
            inbox.filter = "Unread"
        }
        let mut ordered: Vec<_> = self.rooms.iter().collect();
        // Prioritize DM conversations first so busy channels without mentions never starve DMs.
        ordered.sort_by_key(|r| !r.server.is_empty());
        for r in ordered {
            let flagged = self
                .chat
                .browse
                .flagged
                .get(&r.id)
                .filter(|s| safe_key(s))
                .cloned();
            if !safe_key(&r.id) || (!self.inbox_pending(r) && self.unread(&r.id) == 0) {
                continue;
            }
            let read = self.snapshot.unread[&r.id]["readSequence"]
                .as_u64()
                .unwrap_or_default()
                .max(
                    self.chat
                        .browse
                        .reads
                        .get(&r.id)
                        .copied()
                        .unwrap_or_default(),
                );
            let queue = if inbox.pending.len() < limit {
                &mut inbox.pending
            } else {
                &mut inbox.deferred
            };
            queue.push_back(Page {
                id: r.id.clone(),
                flagged,
                read,
                count: 0,
                around: false,
                before: None,
            });
        }
        self.chat.browse.inbox = inbox;
        self.next_inbox();
        cx.notify()
    }
    fn next_inbox(&mut self) {
        if self.chat.browse.page != Some(View::Inbox) || !self.chat.synced {
            return;
        }
        let state = &mut self.chat.browse.inbox;
        if state.active.is_some() {
            return;
        }
        let Some(page) = state.pending.pop_front() else {
            return;
        };
        let tag = format!("chat/inbox/{}", uuid::Uuid::new_v4());
        let url = format!("/conversations/{}/messages{}", page.id, page.suffix());
        state.active = Some((tag.clone(), page));
        self.request(&tag, "GET", url, None)
    }
    pub fn inbox_response(&mut self, tag: &str, r: wire::Reply, cx: &mut Context<Self>) {
        if self.chat.browse.page != Some(View::Inbox) {
            return;
        }
        let state = &mut self.chat.browse.inbox;
        if !state.active.as_ref().is_some_and(|(key, _)| key == tag) {
            return;
        }
        let (_, mut p) = state.active.take().unwrap();
        let data = r
            .ok()
            .and_then(|v| serde_json::from_value::<History>(v).ok());
        if let Some(page) = data
            && self.rooms.iter().any(|r| r.id == p.id)
        {
            let existing = state
                .messages
                .iter()
                .map(|m| m.id.clone())
                .collect::<HashSet<_>>();
            let me = &self.snapshot.me.id;
            let direct = self.snapshot.dms.iter().any(|d| d.id == p.id);
            let block = &self.snapshot.blocked_users;
            state.messages.extend(
                page.messages
                    .iter()
                    .filter(|m| {
                        m.conversation_id == p.id
                            && matches_filter(m, "Unread", me, direct)
                            && !m.deleted
                            && !existing.contains(&m.id)
                            && (Some(&m.id) == p.flagged.as_ref()
                                || (!p.around && m.sequence > p.read && &m.author.id != me))
                            && !block.iter().any(|u| u.id == m.author.id)
                    })
                    .cloned(),
            );
            state
                .messages
                .sort_by_key(|m| std::cmp::Reverse(m.created_at));
            if p.advance(&page.messages, page.has_more) {
                state.continue_page(p)
            }
        } else {
            state.errors += 1
        }
        #[cfg(feature = "loopback-test")]
        if self.route == "Local test"
            && std::env::var_os("DORHAM_FIXTURE_INBOX").is_some()
            && let Some(root) = std::env::var_os("DORHAM_FIXTURE_PROFILE")
            && state.messages.iter().any(|m| {
                m.author.username == "preview_peer"
                    && m.content == "سلام، آماده‌ای؟"
                    && self.snapshot.dms.iter().any(|d| d.id == m.conversation_id)
            })
        {
            std::fs::write(std::path::PathBuf::from(root).join("inbox-ok"), b"matched").unwrap();
        }
        self.next_inbox();
        cx.notify()
    }
    pub fn inbox_overview(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let s = &self.chat.browse;
        let inbox = &s.inbox;
        let mut filters = row().gap_1().flex_wrap();
        for name in ["Unread", "Mentions", "Direct messages"] {
            filters = filters.child(chip(name, self.tr(name), inbox.filter == name).on_click(
                cx.listener(move |v, _, _, cx| {
                    v.chat.browse.inbox.filter = name;
                    cx.notify()
                }),
            ))
        }
        d = d.child(filters);
        let mut count = 0;
        let pending = self.rooms.iter().filter(|r| self.inbox_pending(r)).count();
        // Group matching messages by conversation into clean Discord-style cards
        let mut order: Vec<String> = Vec::new();
        let mut grouped: HashMap<String, Vec<&Message>> = HashMap::new();
        for m in &inbox.messages {
            let Some(r) = self.rooms.iter().find(|r| r.id == m.conversation_id) else {
                continue;
            };
            let marked = s.flagged.get(&r.id) == Some(&m.id);
            let seen = self.snapshot.unread[&r.id]["readSequence"]
                .as_u64()
                .unwrap_or_default()
                .max(s.reads.get(&r.id).copied().unwrap_or_default());
            if m.author.id == self.snapshot.me.id
                || (!marked && m.sequence <= seen)
                || !matches_filter(m, inbox.filter, &self.snapshot.me.id, r.server.is_empty())
                || self
                    .snapshot
                    .blocked_users
                    .iter()
                    .any(|u| u.id == m.author.id)
            {
                continue;
            }
            count += 1;
            if count > inbox.visible {
                break;
            }
            if !grouped.contains_key(&r.id) {
                order.push(r.id.clone());
            }
            grouped.entry(r.id.clone()).or_default().push(m);
        }
        for rid in order {
            let Some(r) = self.rooms.iter().find(|r| r.id == rid) else {
                continue;
            };
            let Some(msgs) = grouped.get(&rid) else {
                continue;
            };
            let is_dm = r.server.is_empty();
            let seen_room = r.id.clone();
            let title_text = if is_dm {
                r.title.clone()
            } else {
                format!("{} · #{}", r.group, r.title)
            };
            let mut card = column()
                .gap_1()
                .p_2()
                .rounded_lg()
                .bg(rgb(0x1f222d))
                .border_1()
                .border_color(rgb(0x2f3447))
                .flex_none()
                .child(
                    row()
                        .items_center()
                        .gap_2()
                        .px_1()
                        .pb_1()
                        .child(
                            div()
                                .px_2()
                                .py(px(1.))
                                .rounded_full()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .bg(rgb(if is_dm { 0x2d355a } else { 0x4b3818 }))
                                .text_color(rgb(if is_dm { 0xaeb9ff } else { 0xfde68a }))
                                .child(if is_dm { "DM" } else { "@" }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xdbe0f2))
                                .child(title_text),
                        )
                        .child(
                            div()
                                .px_2()
                                .py(px(1.))
                                .rounded_full()
                                .text_xs()
                                .bg(rgb(0x2b3040))
                                .text_color(rgb(0x9ca4bf))
                                .child(msgs.len().to_string()),
                        )
                        .child(
                            control("seen", "check-check", self.tr("Mark as read"), false)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cx.stop_propagation();
                                    v.clear_marker(&seen_room, cx);
                                    v.mark_read(&seen_room);
                                    cx.notify()
                                })),
                        ),
                );
            for m in msgs {
                let marked = s.flagged.get(&r.id) == Some(&m.id);
                let room = r.id.clone();
                let key = m.id.clone();
                let snippet = summary(m);
                card = card.child(
                    row()
                        .id(format!("inbox-{}", m.id))
                        .p_2()
                        .rounded_md()
                        .bg(rgb(0x262a37))
                        .border_l_2()
                        .border_color(rgb(if is_dm { 0x7287ef } else { 0xf59e0b }))
                        .flex_none()
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(0x313647)))
                        .child(self.portrait(&m.author, 32., false))
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    row()
                                        .items_center()
                                        .gap_2()
                                        .when(marked, |d| d.child(icon("bookmark", 12., 0xffca7c)))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(m.author.display_name.clone()),
                                        )
                                        .child(muted(time_label(m.created_at))),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(0xc8cede))
                                        .truncate()
                                        .child(snippet),
                                ),
                        )
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if v.chat.browse.flagged.get(&room) == Some(&key) {
                                v.clear_marker(&room, cx)
                            }
                            v.close_chat_view(w, cx);
                            v.open_message_link(&room, &key, w, cx)
                        })),
                );
            }
            d = d.child(card);
        }
        if inbox.active.is_some() {
            d = d.child(muted(self.tr("Loading…")))
        } else if !self.chat.synced && pending > 0 {
            d = d.child(muted(self.tr("Reconnect to see new messages.")))
        } else if count == 0 {
            d = d.child(
                muted(self.tr(if pending == 0 {
                    "You’re all caught up."
                } else {
                    "No matching messages."
                }))
                .py_3(),
            )
        }
        if inbox.errors > 0 {
            d =
                d.child(button("retry", self.tr("Retry"), false).on_click(
                    cx.listener(|v, _, _, cx| v.load_inbox(v.chat.browse.inbox.limit, cx)),
                ))
        }
        if count > inbox.visible || !inbox.deferred.is_empty() {
            d = d.child(
                button("inbox-more", self.tr("Load more"), false).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.chat.browse.inbox.more();
                        v.next_inbox();
                        cx.notify();
                    },
                )),
            )
        }
        if pending > 0 {
            d = d.child(
                row()
                    .flex_wrap()
                    .child(label(format!("{pending} {}", self.tr("conversations"))))
                    .child(div().flex_1())
                    .child(
                        button("mark-all", self.tr("Mark all as read"), false).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.chat.browse.flagged.clear();
                                v.save_local(cx);
                                for id in v.rooms.iter().map(|r| r.id.clone()).collect::<Vec<_>>() {
                                    v.mark_read(&id)
                                }
                                cx.notify()
                            }),
                        ),
                    ),
            )
        }
        d.child(separator()).child(self.center_links(cx))
    }
    pub fn clear_marker(&mut self, room: &str, cx: &mut Context<Self>) {
        if self.chat.browse.flagged.remove(room).is_some() {
            self.save_local(cx)
        }
    }
    pub fn center_links(&self, cx: &Context<Self>) -> Div {
        let switch = self.chat.browse.page == Some(View::Switch);
        row()
            .flex_wrap()
            .gap_1()
            .child(
                chip(
                    "center-toggle",
                    self.tr(if switch { "Inbox" } else { "Switch" }),
                    false,
                )
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.chat_view(if switch { View::Inbox } else { View::Switch }, None, w, cx)
                })),
            )
            .child(
                chip("center-files", self.tr("Transfers"), false).on_click(cx.listener(
                    |v, _, w, cx| {
                        v.close_chat_view(w, cx);
                        v.files.open = true;
                        cx.notify()
                    },
                )),
            )
            .child(
                chip("center-notify", self.tr("Alerts"), false).on_click(cx.listener(
                    |v, _, w, cx| v.open_panel("settings-notifications", Value::Null, w, cx),
                )),
            )
            .child(
                chip("center-connection", self.tr("Voice & connection"), false).on_click(
                    cx.listener(|v, _, w, cx| v.open_panel("connection", Value::Null, w, cx)),
                ),
            )
    }
    pub(crate) fn switch_entries(&self, cx: &App) -> Vec<Entry> {
        let query = norm(&self.nav_query(cx));
        let direct: HashMap<_, _> = self
            .snapshot
            .dms
            .iter()
            .map(|dm| (&dm.id, &dm.user.username))
            .collect();
        let mut entries = Vec::new();
        for r in &self.rooms {
            let group = if r.server.is_empty() {
                self.tr("Direct messages")
            } else {
                &r.group
            };
            let title = format!(
                "{} · {}",
                r.title.trim_start_matches(['#', '◖', ' ']),
                group
            );
            let username = direct
                .get(&r.id)
                .map(|name| format!("@{name}"))
                .unwrap_or_default();
            if switch_matches(&query, &format!("{} {} {username}", r.title, group)) {
                entries.push(Entry {
                    target: Destination::Room(r.id.clone()),
                    title,
                    glyph: if r.server.is_empty() {
                        "message-circle"
                    } else if r.voice {
                        "radio"
                    } else {
                        "hash"
                    },
                    image: r.icon.clone(),
                });
            }
        }
        entries.sort_by_key(|e| match &e.target {
            Destination::Room(id) => self
                .chat
                .browse
                .recent
                .iter()
                .position(|k| k == id)
                .unwrap_or(usize::MAX),
            _ => usize::MAX,
        });
        for s in &self.snapshot.servers {
            let title = format!("{} · {}", s.name, self.tr("Server"));
            if switch_matches(&query, &title) {
                entries.push(Entry {
                    target: Destination::Server(s.id.clone()),
                    title,
                    glyph: "server",
                    image: s.icon.clone(),
                });
            }
        }
        entries.extend(switch_people(&self.snapshot, &query));
        for (target, glyph, name, subtitle) in [
            (
                Destination::Settings,
                "settings",
                "Account settings",
                "Search settings",
            ),
            (
                Destination::Diagnostics,
                "radio",
                "Voice & connection",
                "Connection diagnostics",
            ),
        ] {
            let title = format!("{} · {}", self.tr(name), self.tr(subtitle));
            if switch_matches(&query, &title) {
                entries.push(Entry {
                    target,
                    title,
                    glyph,
                    image: None,
                });
            }
        }
        entries
    }

    pub(crate) fn visit_destination(
        &mut self,
        target: &Destination,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_chat_view(w, cx);
        match target {
            Destination::Room(id) if self.rooms.iter().any(|r| r.id == *id) => {
                self.open(id.clone(), w, cx)
            }
            Destination::Server(id) if self.snapshot.servers.iter().any(|s| s.id == *id) => {
                self.select_space(id, w, cx)
            }
            Destination::Person(id) => {
                if let Some(user) = self
                    .snapshot
                    .users
                    .iter()
                    .find(|u| {
                        u.id == *id
                            && !u.deleted
                            && u.id != self.snapshot.me.id
                            && !self.snapshot.blocked_users.iter().any(|b| b.id == *id)
                    })
                    .cloned()
                {
                    self.profile(&user, w, cx);
                }
            }
            Destination::Settings => self.open_panel("settings-profile", Value::Null, w, cx),
            Destination::Diagnostics => self.open_panel("connection", Value::Null, w, cx),
            _ => {}
        }
    }

    pub fn switch_overview(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let entries = self.switch_entries(cx);
        if entries.is_empty() {
            d = d.child(muted(self.tr("No results")))
        }
        let mut list = column()
            .id("switch-scroller")
            .min_h_0()
            .gap_1()
            .overflow_y_scroll()
            .track_scroll(&self.chat.browse.inbox.scroll);
        for (i, entry) in entries.into_iter().enumerate() {
            let (draft, marked, has) = if let Destination::Room(id) = &entry.target {
                let draft = if *id == self.current {
                    !self.composer.read(cx).value().trim().is_empty()
                } else {
                    self.drafts.get(id).is_some_and(|s| !s.trim().is_empty())
                };
                (
                    draft,
                    self.chat.browse.flagged.contains_key(id),
                    self.unread(id) > 0,
                )
            } else {
                (false, false, false)
            };
            list = list.child(
                option(
                    ("destination", i),
                    entry.glyph,
                    entry.title,
                    self.chat.browse.inbox.cursor == i,
                )
                .when_some(self.art.get(entry.image.as_deref()), |x, image| {
                    x.child(
                        img(image)
                            .size(px(23.))
                            .rounded_md()
                            .object_fit(ObjectFit::Cover),
                    )
                })
                .when(marked, |x| x.child(icon("bookmark", 15., 0xffc276)))
                .when(has, |x| {
                    x.child(label(self.tr("NEW")).text_color(rgb(0xb1b5ff)))
                })
                .when(draft, |x| {
                    x.child(label(self.tr("Draft")).text_color(rgb(0x71d9b8)))
                })
                .on_click(
                    cx.listener(move |v, _, w, cx| v.visit_destination(&entry.target, w, cx)),
                ),
            )
        }
        d.child(list)
            .child(separator())
            .child(self.center_links(cx).flex_none())
    }
}
#[cfg(test)]
mod tests {
    use super::{Page, matches_filter};
    use crate::model::Message;
    use serde_json::json;
    #[test]
    fn badge_excludes_ordinary_channel_posts_and_own_dms() {
        let v = json!({"sequence":8,"incomingSequence":6,"mentionSequence":3});
        assert_eq!(super::latest_inbox_sequence(&v, true), 6);
        assert_eq!(super::latest_inbox_sequence(&v, false), 3);
        assert_eq!(
            super::latest_inbox_sequence(&json!({"sequence":8}), false),
            0
        );
    }
    #[test]
    fn inbox_can_resume_after_500_and_render_beyond_120() {
        let mut state = super::Inbox {
            visible: 120,
            limit: 10,
            ..Default::default()
        };
        state.continue_page(Page {
            id: "c".into(),
            read: 0,
            count: 500,
            before: Some(51),
            flagged: None,
            around: false,
        });
        assert!(state.pending.is_empty());
        state.more();
        assert_eq!(state.pending.front().unwrap().suffix(), "?before=51");
        assert_eq!(state.visible, 240);
    }
    #[test]
    fn switch_finds_new_contacts_once_and_respects_blocks_and_deletion() {
        let snapshot: crate::Snapshot = serde_json::from_value(json!({
            "me":{"id":"me"}, "users":[
                {"id":"me"}, {"id":"blocked"}, {"id":"old","deleted":true},
                {"id":"existing"}, {"id":"new","username":"sara","displayName":"سارا کیان"}
            ],"blockedUsers":[{"id":"blocked"}],
            "dms":[{"id":"dm","user":{"id":"existing"}}]
        }))
        .unwrap();
        for query in ["", "@sara", "كيان @sa"] {
            let entries =
                super::switch_people(&snapshot, &crate::widgets::norm(query)).collect::<Vec<_>>();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].target, super::Destination::Person("new".into()));
        }
    }
    #[test]
    fn inbox_cursor_stops_on_stale_results_and_honors_saved_markers() {
        let mut p = Page {
            id: "c".into(),
            read: 10,
            count: 0,
            before: None,
            flagged: Some("other".into()),
            around: false,
        };
        let m:Message=serde_json::from_value(json!({"id":"m","author":{"id":"a"},"mentions":[{"userId":"me"}],"createdAt":0,"content":"hi","sequence":33,"deleted":false,"reactions":[],"conversationId":"c"})).unwrap();
        assert!(p.advance(std::slice::from_ref(&m), true));
        assert_eq!(p.suffix(), "?before=33");
        assert!(p.advance(std::slice::from_ref(&m), true));
        assert_eq!(p.suffix(), "?around=other");
        assert!(!p.advance(&[], true));
        assert!(matches_filter(&m, "Mentions", "me", false));
        assert!(matches_filter(&m, "Unread", "me", true));
        assert!(!matches_filter(&m, "Unread", "other", false));
        assert!(!matches_filter(&m, "Direct messages", "me", false));
    }
}
