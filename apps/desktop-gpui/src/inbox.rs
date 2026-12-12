//! Catch-up is bounded and demand-driven. Keep at most one queued HTTP read
//! so closing the dialog cannot strand a conversation behind a long batch.
use super::*;
use call_ui::control;
use navigation::View;
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use visual::{icon, label};
use widgets::*;

#[derive(Default)]
pub struct Inbox {
    pending: VecDeque<Page>,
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
            && self.count < 500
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
    match filter {
        "Mentions" => m.mentions.iter().any(|x| x["userId"] == me),
        "Replies" => m.reply_to.is_some(),
        "Direct messages" => direct,
        _ => true,
    }
}
impl Desktop {
    pub fn load_inbox(&mut self, limit: usize, cx: &mut Context<Self>) {
        let mut inbox = Inbox {
            limit,
            filter: self.chat.browse.inbox.filter,
            ..Default::default()
        };
        if inbox.filter.is_empty() {
            inbox.filter = "Unread"
        }
        for r in &self.rooms {
            if inbox.pending.len() >= limit {
                break;
            }
            let flagged = self
                .chat
                .browse
                .flagged
                .get(&r.id)
                .filter(|s| safe_key(s))
                .cloned();
            if !safe_key(&r.id) || (self.unread(&r.id) == 0 && flagged.is_none()) {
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
            inbox.pending.push_back(Page {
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
            let block = &self.snapshot.blocked_users;
            state.messages.extend(
                page.messages
                    .iter()
                    .filter(|m| {
                        m.conversation_id == p.id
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
                state.pending.push_back(p)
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
        for name in ["Unread", "Mentions", "Replies", "Direct messages"] {
            filters = filters.child(chip(name, self.tr(name), inbox.filter == name).on_click(
                cx.listener(move |v, _, _, cx| {
                    v.chat.browse.inbox.filter = name;
                    cx.notify()
                }),
            ))
        }
        d = d.child(filters);
        let mut count = 0;
        let pending = self
            .rooms
            .iter()
            .filter(|r| self.unread(&r.id) > 0 || s.flagged.contains_key(&r.id))
            .count();
        for m in &inbox.messages {
            let Some(r) = self.rooms.iter().find(|r| r.id == m.conversation_id) else {
                continue;
            };
            let marked = s.flagged.get(&r.id) == Some(&m.id);
            let seen = self.snapshot.unread[&r.id]["readSequence"]
                .as_u64()
                .unwrap_or_default()
                .max(s.reads.get(&r.id).copied().unwrap_or_default());
            if (!marked && m.sequence <= seen)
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
            let room = r.id.clone();
            let seen = room.clone();
            let key = m.id.clone();
            let group = if r.server.is_empty() {
                self.tr("Direct messages")
            } else {
                r.group.as_str()
            };
            let from = format!("{} · {} · {}", group, r.title, time_label(m.created_at));
            let snippet = summary(m);
            d =
                d.child(
                    row()
                        .id(format!("inbox-{}", m.id))
                        .p_2()
                        .rounded_md()
                        .flex_none()
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(0x2d303c)))
                        .child(self.portrait(&m.author, 34., false))
                        .child(
                            column()
                                .flex_1()
                                .gap_1()
                                .child(label(from).truncate())
                                .child(
                                    row()
                                        .gap_1()
                                        .when(marked, |d| d.child(icon("bookmark", 13., 0xffca7c)))
                                        .child(div().truncate().child(format!(
                                            "{}   {}",
                                            m.author.display_name, snippet
                                        ))),
                                ),
                        )
                        .child(
                            control("seen", "check-check", self.tr("Mark as read"), false)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cx.stop_propagation();
                                    v.clear_marker(&seen, cx);
                                    v.mark_read(&seen);
                                    cx.notify()
                                })),
                        )
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if v.chat.browse.flagged.get(&room) == Some(&key) {
                                v.clear_marker(&room, cx)
                            }
                            v.close_chat_view(w, cx);
                            v.open_message_link(&room, &key, w, cx)
                        })),
                );
            if count >= 120 {
                break;
            }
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
        if pending > inbox.limit {
            d = d.child(button("inbox-more", self.tr("Load more"), false).on_click(
                cx.listener(|v, _, _, cx| v.load_inbox(v.chat.browse.inbox.limit + 10, cx)),
            ))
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
    pub fn switch_overview(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let rooms = self.match_rooms(cx);
        if rooms.is_empty() {
            d = d.child(muted(self.tr("No matching conversations.")))
        }
        let mut list = column()
            .id("switch-scroller")
            .min_h_0()
            .gap_1()
            .overflow_y_scroll()
            .track_scroll(&self.chat.browse.inbox.scroll);
        for (i, r) in rooms.iter().enumerate() {
            let id = r.id.clone();
            let draft = if id == self.current {
                !self.composer.read(cx).value().trim().is_empty()
            } else {
                self.drafts.get(&id).is_some_and(|s| !s.trim().is_empty())
            };
            let marked = self.chat.browse.flagged.contains_key(&r.id);
            let has = self.unread(&r.id) > 0;
            list = list.child(
                option(
                    ("destination", i),
                    if r.server.is_empty() {
                        "message-circle"
                    } else if r.voice {
                        "radio"
                    } else {
                        "hash"
                    },
                    format!(
                        "{} · {}",
                        r.title.trim_start_matches(['#', '◖', ' ']),
                        r.group
                    ),
                    self.chat.browse.inbox.cursor == i,
                )
                .when_some(self.art.get(r.icon.as_deref()), |x, image| {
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
                .on_click(cx.listener(move |v, _, w, cx| v.nav_open(id.clone(), w, cx))),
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
        assert!(!matches_filter(&m, "Replies", "me", true));
        assert!(!matches_filter(&m, "Direct messages", "me", false));
    }
}
