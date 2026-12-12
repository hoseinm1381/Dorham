//! Search, inbox, message actions and read cursors share the active account.
//! Every paginated response carries a request key. Stale results never replace
//! a newer search or appear in another conversation.
use super::*;
use call_ui::control;
use gpui_component::tooltip::Tooltip;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use visual::label;
use widgets::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Search,
    Pins,
    Inbox,
    Switch,
    Actions,
    Delete,
    React,
    Emoji,
    Around,
    Reactions,
}
#[derive(Default)]
pub struct Browse {
    pub inbox: inbox::Inbox,
    pub recent: Vec<String>,
    pub page: Option<View>,
    pub target: Option<Message>,
    pub query: Option<Entity<InputState>>,
    pub results: Vec<Message>,
    pub cursor: Value,
    pub wide: bool,
    pub pending: String,
    pub error: String,
    pub category: String,
    pub pin_ids: HashSet<String>,
    pub highlighted: Option<(String, Instant)>,
    pub flagged: HashMap<String, String>,
    pub reads: HashMap<String, u64>,
    pub read_pending: HashMap<String, u64>,
    pub last_read: Option<Instant>,
    pub filter: String,
}
impl Desktop {
    pub fn close_chat_view(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.chat.browse;
        s.page = None;
        s.inbox = Default::default();
        s.target = None;
        s.error.clear();
        s.results.clear();
        s.cursor = Value::Null;
        s.query = None;
        s.pending.clear();
        if self
            .rooms
            .iter()
            .any(|r| r.id == self.current && r.writable)
            && (!self.rt.stage || self.rt.chat)
        {
            self.composer.update(cx, |v, cx| v.focus(w, cx));
        }
        cx.notify();
    }
    pub fn chat_view(
        &mut self,
        page: View,
        target: Option<Message>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let s = &mut self.chat.browse;
        s.page = Some(page);
        s.inbox = Default::default();
        s.target = target;
        s.error.clear();
        s.results.clear();
        s.cursor = Value::Null;
        s.pending.clear();
        s.category.clear();
        s.query = None;
        s.wide = false;
        s.filter.clear();
        let hint = match page {
            View::Switch => Some("Go to a channel, server or direct message"),
            View::Search => Some("Search for a word or phrase"),
            View::Emoji | View::React => Some("Find an emoji"),
            _ => None,
        };
        if let Some(hint) = hint {
            let hint = self.tr(hint);
            let input = cx.new(|cx| InputState::new(w, cx).placeholder(hint));
            input.update(cx, |v, cx| v.focus(w, cx));
            cx.subscribe_in(&input, w, |this, source, event, w, cx| {
                if this.chat.browse.query.as_ref() != Some(&source) {
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    this.chat.browse.inbox.cursor = 0;
                    this.chat.browse.inbox.scroll.scroll_to_item(0);
                    cx.notify()
                }
                if matches!(event, InputEvent::PressEnter { .. }) {
                    match this.chat.browse.page {
                        Some(View::Search) => this.search(false, cx),
                        Some(View::Switch) => {
                            if let Some(r) = this.match_rooms(cx).get(this.chat.browse.inbox.cursor)
                            {
                                this.nav_open(r.id.clone(), w, cx)
                            }
                        }
                        _ => {}
                    }
                }
            })
            .detach();
            self.chat.browse.query = Some(input)
        }
        if page == View::Inbox {
            self.load_inbox(10, cx)
        }
        if page == View::Pins {
            self.query_messages(format!("/conversations/{}/pins", self.current), false)
        }
        cx.notify()
    }
    pub fn chat_dismiss(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.cancel_context(w, cx) {
            return;
        }
        self.save_local(cx);
        cx.notify();
    }
    fn cancel_context(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(old) = self.chat.edits.remove(&self.current) {
            compose_text(&self.composer, old.draft, w, cx);
            true
        } else {
            self.chat.replies.remove(&self.current).is_some()
        }
    }
    pub fn message_context(
        &mut self,
        m: &Message,
        edit: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if m.conversation_id != self.current
            || m.deleted
            || !self
                .rooms
                .iter()
                .any(|r| r.id == self.current && r.writable)
        {
            return;
        }
        if edit {
            if m.author.id != self.snapshot.me.id {
                return;
            }
            let draft = self
                .chat
                .edits
                .remove(&self.current)
                .map(|e| e.draft)
                .unwrap_or_else(|| self.composer.read(cx).value().to_string());
            self.chat.edits.insert(
                self.current.clone(),
                chat::Edit {
                    id: m.id.clone(),
                    draft,
                },
            );
            compose_text(&self.composer, m.content.clone(), w, cx)
        } else {
            if self.chat.edits.contains_key(&self.current) {
                self.cancel_context(w, cx);
            }
            self.chat.replies.insert(self.current.clone(), m.id.clone());
        }
        self.close_chat_view(w, cx);
        self.save_local(cx)
    }
    pub fn nav_open(&mut self, room: String, w: &mut Window, cx: &mut Context<Self>) {
        self.close_chat_view(w, cx);
        self.open(room, w, cx)
    }
    fn query_messages(&mut self, url: String, append: bool) {
        let id = format!(
            "chat/list/{}/{}",
            if append { "more" } else { "new" },
            uuid::Uuid::new_v4()
        );
        self.chat.browse.pending = id.clone();
        self.chat.browse.error.clear();
        self.request(&id, "GET", url, None)
    }
    fn nav_query(&self, cx: &App) -> String {
        self.chat
            .browse
            .query
            .as_ref()
            .map(|q| q.read(cx).value().trim().to_owned())
            .unwrap_or_default()
    }
    pub fn search(&mut self, more: bool, cx: &mut Context<Self>) {
        let q = self.nav_query(cx);
        let s = &mut self.chat.browse;
        let more = more && s.filter == q;
        if !(2..=120).contains(&q.chars().count()) {
            s.error = "Enter between 2 and 120 characters.".into();
            cx.notify();
            return;
        }
        s.filter = q.clone();
        if !more {
            s.results.clear();
            s.cursor = Value::Null
        }
        if !self.chat.synced {
            s.error = "Offline results from this saved conversation.".into();
            let q = norm(&q);
            s.results = self
                .rows
                .iter()
                .rev()
                .filter(|m| !m.deleted && norm(&m.content).contains(&q))
                .cloned()
                .collect();
            cx.notify();
            return;
        }
        let mut path = format!(
            "/messages/search?q={}&{}",
            encoded(&q),
            if s.wide && !self.server.is_empty() {
                format!("server={}", self.server)
            } else {
                format!("conversation={}", self.current)
            }
        );
        if more
            && let (Some(before), Some(id)) =
                (s.cursor["before"].as_i64(), s.cursor["beforeId"].as_str())
        {
            path.push_str(&format!("&before={before}&beforeId={}", encoded(id)))
        }
        self.query_messages(path, more);
        cx.notify()
    }
    pub fn chat_response(
        &mut self,
        tag: &str,
        r: wire::Reply,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if tag.starts_with("chat/inbox/") {
            self.inbox_response(tag, r, cx);
            return;
        }
        if let Some(code) = tag.strip_prefix("chat/card/") {
            if let Some((_, cached)) = self.chat.invites.get_mut(code) {
                *cached = r.unwrap_or_default();
                cx.notify()
            }
            return;
        }
        if let Some(id) = tag.strip_prefix("chat/read/") {
            if let Some(n) = self.chat.browse.read_pending.remove(id)
                && r.is_ok()
            {
                let mark = self.chat.browse.reads.entry(id.to_owned()).or_default();
                *mark = (*mark).max(n);
                if let Some(status) = self.snapshot.unread.get_mut(id) {
                    status["readSequence"] =
                        json!((*mark).max(status["readSequence"].as_u64().unwrap_or_default()))
                }
            }
            return;
        }
        if tag.starts_with("chat/list/") && tag != self.chat.browse.pending {
            return;
        }
        if tag == self.chat.browse.pending {
            self.chat.browse.pending.clear()
        }
        let v = match r {
            Ok(data) => data,
            Err(e) => {
                if self.chat.browse.page.is_some() {
                    self.chat.browse.error = e
                } else {
                    self.error = e
                }
                cx.notify();
                return;
            }
        };
        if tag.starts_with("chat/list/") {
            if let Ok(rows) = serde_json::from_value::<Vec<Message>>(v["messages"].clone()) {
                let list = &mut self.chat.browse;
                let rows = rows
                    .into_iter()
                    .filter(|m| {
                        self.rooms.iter().any(|r| r.id == m.conversation_id)
                            && (m.conversation_id == self.current || list.wide)
                    })
                    .collect::<Vec<_>>();
                if list.page == Some(View::Pins) {
                    list.pin_ids = rows.iter().map(|m| m.id.clone()).collect()
                }
                list.cursor = v["cursor"].clone();
                if tag.starts_with("chat/list/more") {
                    list.results.extend(rows)
                } else {
                    list.results = rows
                }
            } else {
                self.chat.browse.error = "Could not read the results. Try again.".into()
            }
        } else if tag.starts_with("chat/change/") {
            if let Ok(m) = serde_json::from_value::<Message>(v["payload"].clone())
                && m.conversation_id == self.current
            {
                if m.deleted {
                    self.chat.browse.pin_ids.remove(&m.id);
                }
                merge(&mut self.rows, &self.current, vec![m]);
                let _ = self.tx.send(Command::Poll);
            }
        } else if let Some(key) = tag.strip_prefix("chat/pin/")
            && let Some((room, id)) = key.split_once('/')
            && room == self.current
        {
            if self.chat.browse.page == Some(View::Pins) {
                self.chat.browse.results.retain(|m| m.id != id);
                self.chat.browse.pin_ids.remove(id);
            } else {
                self.chat_view(View::Pins, None, w, cx)
            }
        }
        #[cfg(feature = "loopback-test")]
        if tag.starts_with("chat/list/") {
            self.fixture_page(w, cx);
        }
        cx.notify();
    }
    pub fn jump_to(&mut self, m: &Message, w: &mut Window, cx: &mut Context<Self>) {
        if !self.rooms.iter().any(|r| r.id == m.conversation_id) {
            return;
        }
        if self.current != m.conversation_id {
            self.nav_open(m.conversation_id.clone(), w, cx)
        }
        self.jump_message(&m.id, w, cx)
    }
    pub fn jump_message(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !safe_key(id) {
            return;
        }
        if let Some(index) = self.rows.iter().position(|m| m.id == id) {
            self.close_chat_view(w, cx);
            self.chat.browse.highlighted = Some((id.to_string(), Instant::now()));
            self.scroll.scroll_to_top_of_item(
                index + usize::from(self.more || (!self.loading && self.error.is_empty())),
            );
        } else {
            self.chat_view(View::Around, None, w, cx);
            self.chat.browse.filter = id.to_owned();
            self.query_messages(
                format!("/conversations/{}/messages?around={id}", self.current),
                false,
            );
        }
        cx.notify()
    }
    pub fn moderate_here(&self) -> bool {
        self.snapshot.channels.iter().any(|r| {
            r.conversation_id.as_ref() == Some(&self.current) && r.permissions["moderate"] == true
        })
    }
    pub fn change_message(&self, id: &str, body: Value) {
        if safe_key(id) {
            self.request(
                &format!("chat/change/{id}"),
                "PATCH",
                format!("/messages/{id}"),
                Some(body),
            )
        }
    }
    pub fn react(&mut self, m: &Message, emoji: String, w: &mut Window, cx: &mut Context<Self>) {
        let remove = m.reactions.iter().any(|r| {
            r["emoji"] == emoji
                && r["userIds"]
                    .as_array()
                    .is_some_and(|v| v.iter().any(|id| id == &self.snapshot.me.id))
        });
        self.change_message(&m.id, json!({"emoji":emoji,"removeReaction":remove}));
        self.close_chat_view(w, cx)
    }
    pub fn pin(&self, m: &Message, state: bool) {
        if m.conversation_id == self.current && safe_key(&m.id) {
            self.request(
                &format!("chat/pin/{}/{}", self.current, m.id),
                "PATCH",
                format!("/conversations/{}/pins/{}", self.current, m.id),
                Some(json!({"pinned":state})),
            )
        }
    }
    pub fn unread(&self, id: &str) -> u64 {
        let item = &self.snapshot.unread[id];
        item["sequence"]
            .as_u64()
            .unwrap_or_default()
            .saturating_sub(
                self.chat
                    .browse
                    .reads
                    .get(id)
                    .copied()
                    .unwrap_or_default()
                    .max(item["readSequence"].as_u64().unwrap_or_default()),
            )
    }
    pub fn mark_read(&mut self, id: &str) {
        let seq = self.snapshot.unread[id]["sequence"]
            .as_u64()
            .unwrap_or_default();
        if self.chat.synced
            && self.unread(id) > 0
            && !self.chat.browse.read_pending.contains_key(id)
        {
            self.chat.browse.read_pending.insert(id.into(), seq);
            self.request(
                &format!("chat/read/{id}"),
                "POST",
                format!("/conversations/{id}/read"),
                Some(json!({"sequence":seq})),
            )
        }
    }
    pub fn read_tick(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self
            .chat
            .browse
            .highlighted
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() >= Duration::from_secs(3))
        {
            self.chat.browse.highlighted = None;
            cx.notify()
        }
        if !self.chat.synced
            || !w.is_window_active()
            || self.loading
            || self.current.is_empty()
            || self.rt.stage && !self.rt.chat
            || self.panel.active()
            || self.chat.browse.page.is_some()
            || self.rt.prompt.is_some()
            || self.files.open
            || self.files.viewer.is_some()
            || self.scroll.max_offset().y + self.scroll.offset().y > px(32.)
            || self
                .chat
                .browse
                .last_read
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        if self.unread(&self.current) > 0 && !self.rows.is_empty() {
            self.chat.browse.last_read = Some(Instant::now());
            self.mark_read(&self.current.clone());
        }
    }
    pub fn match_rooms(&self, cx: &App) -> Vec<&Room> {
        let q = norm(&self.nav_query(cx));
        let mut list: Vec<_> = self
            .rooms
            .iter()
            .filter(|r| {
                let keywords = norm(&format!("{} {}", r.group, r.title));
                q.split_whitespace().all(|word| keywords.contains(word))
            })
            .collect();
        list.sort_by_key(|r| {
            self.chat
                .browse
                .recent
                .iter()
                .position(|k| k == &r.id)
                .unwrap_or(usize::MAX)
        });
        list
    }
    pub fn inbox_buttons(&self, cx: &Context<Self>, compact: bool) -> Div {
        let unread = self
            .rooms
            .iter()
            .any(|r| self.unread(&r.id) > 0 || self.chat.browse.flagged.contains_key(&r.id));
        row()
            .gap_1()
            .child(
                control("inbox", "inbox", "Inbox · Ctrl+I", false)
                    .relative()
                    .when(unread, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top_1()
                                .right_1()
                                .size(px(7.))
                                .bg(rgb(0xff6174))
                                .rounded_full(),
                        )
                    })
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.chat_view(if unread { View::Inbox } else { View::Switch }, None, w, cx)
                    })),
            )
            .when(!self.current.is_empty(), |d| {
                d.child(
                    control("find", "search", "Search messages · Ctrl+F", false).on_click(
                        cx.listener(|v, _, w, cx| v.chat_view(View::Search, None, w, cx)),
                    ),
                )
                .when(!compact, |d| {
                    d.child(
                        control("pins", "pin", "Pinned messages", false).on_click(
                            cx.listener(|v, _, w, cx| v.chat_view(View::Pins, None, w, cx)),
                        ),
                    )
                })
            })
    }

    pub fn render_chat_view(&self, cx: &Context<Self>) -> Stateful<Div> {
        let s = &self.chat.browse;
        let page = s.page.unwrap();
        use self::View::*;
        let (title, glyph, width) = match page {
            Search => ("Search messages", "search", 610.),
            Pins => ("Pinned messages", "pin", 560.),
            Switch => ("Jump to", "search", 520.),
            Inbox => ("Inbox", "inbox", 540.),
            Emoji => ("Emoji", "face-grinning", 480.),
            React => ("Add a reaction", "face-slightly-smiling-plus", 480.),
            Actions => ("Message", "message-square", 372.),
            Delete => ("Delete this message?", "trash", 390.),
            Around => ("Message context", "messages-square", 640.),
            Reactions => ("Reactions", "face-grinning", 420.),
        };
        let mut d = sheet(self.tr(title), glyph, width, cx, |v, w, cx| {
            v.close_chat_view(w, cx)
        });
        if let Some(q) = &s.query {
            d = d.child(
                row()
                    .flex_none()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(Input::new(q).aria_label(title)),
                    )
                    .when(page == Search, |d| {
                        d.child(
                            button("submit", "Search", true)
                                .on_click(cx.listener(|v, _, _, cx| v.search(false, cx))),
                        )
                    }),
            );
        }
        if !s.error.is_empty() {
            d = d.child(muted(s.error.clone()).text_color(rgb(0xffc68a)))
        }
        if let Some(m) = s
            .target
            .as_ref()
            .filter(|_| matches!(page, Actions | Delete | Reactions))
        {
            d = d.child(
                column()
                    .bg(rgb(0x282b35))
                    .p_3()
                    .rounded_md()
                    .child(label(m.author.display_name.clone()))
                    .child(div().truncate().child(summary(m))),
            );
        }
        match page {
            Switch => d = self.switch_overview(d, cx),
            Inbox => d = self.inbox_overview(d, cx),
            Search | Pins | Around => {
                if page == Search && !self.server.is_empty() && self.chat.synced {
                    d = d.child(
                        row()
                            .child(chip("here", "This channel", !s.wide).on_click(cx.listener(
                                |v, _, _, cx| {
                                    v.chat.browse.wide = false;
                                    v.reset_search(cx)
                                },
                            )))
                            .child(chip("everywhere", "Entire server", s.wide).on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.chat.browse.wide = true;
                                    v.reset_search(cx)
                                }),
                            )),
                    );
                }
                if !s.pending.is_empty() {
                    d = d.child(muted("Loading…"))
                } else if s.results.is_empty() && s.error.is_empty() {
                    d = d.child(
                        muted(if page == Pins {
                            "No pinned messages yet."
                        } else if s.filter.is_empty() {
                            "Search for a word or phrase to find a message."
                        } else {
                            "No matching messages."
                        })
                        .py_3(),
                    )
                }
                for (ix, m) in s.results.iter().enumerate() {
                    let target = m.clone();
                    let unpin = m.clone();
                    let around = page == Around;
                    let room = self
                        .rooms
                        .iter()
                        .find(|r| r.id == m.conversation_id)
                        .map(|r| r.title.clone())
                        .unwrap_or_default();
                    let anchor = around && m.id == s.filter;
                    if around
                        && !anchor
                        && ix.abs_diff(
                            s.results
                                .iter()
                                .position(|m| m.id == s.filter)
                                .unwrap_or_default(),
                        ) > 5
                    {
                        continue;
                    }
                    d = d.child(
                        row()
                            .id(("result", ix))
                            .flex_none()
                            .items_start()
                            .bg(rgb(if anchor { 0x36395b } else { 0x252731 }))
                            .p_3()
                            .rounded_md()
                            .child(self.portrait(&m.author, 32., false))
                            .child(
                                column()
                                    .flex_1()
                                    .gap_1()
                                    .child(
                                        row()
                                            .child(
                                                div()
                                                    .truncate()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(m.author.display_name.clone()),
                                            )
                                            .child(label(time_label(m.created_at)))
                                            .child(label(room).truncate()),
                                    )
                                    .child(div().min_w_0().child(if m.content.is_empty() {
                                        summary(m)
                                    } else {
                                        m.content.clone()
                                    })),
                            )
                            .when(
                                page == Pins && (self.moderate_here() || self.server.is_empty()),
                                |d| {
                                    d.child(
                                        control("remove-pin", "pin-off", "Unpin", false).on_click(
                                            cx.listener(move |v, _, _, cx| {
                                                cx.stop_propagation();
                                                v.pin(&unpin, false)
                                            }),
                                        ),
                                    )
                                },
                            )
                            .when(!around, |d| {
                                d.cursor_pointer().hover(|d| d.bg(rgb(0x333743))).on_click(
                                    cx.listener(move |v, _, w, cx| v.jump_to(&target, w, cx)),
                                )
                            }),
                    );
                }
                if page == Search && !s.cursor.is_null() && s.pending.is_empty() {
                    d = d.child(
                        button("more-results", "More results", false)
                            .on_click(cx.listener(|v, _, _, cx| v.search(true, cx))),
                    )
                }
            }
            Emoji | React => {
                let mut categories = row().flex_wrap();
                for (key, name) in [
                    ("", "All"),
                    ("expressions", "Faces"),
                    ("reactions", "Reactions"),
                    ("gaming", "Gaming"),
                    ("dorham-exclusive", "Dorham"),
                ] {
                    categories = categories.child(
                        chip(format!("cat-{key}"), name, s.category == key).on_click(cx.listener(
                            move |v, _, _, cx| {
                                v.chat.browse.category = key.into();
                                cx.notify()
                            },
                        )),
                    );
                }
                if self.picker_items(page == React).next().is_some() {
                    categories = categories.child(
                        chip("cat-custom", "Custom", s.category == "custom").on_click(cx.listener(
                            |v, _, _, cx| {
                                v.chat.browse.category = "custom".into();
                                cx.notify()
                            },
                        )),
                    );
                }
                d = d.child(categories);
                let q = norm(&self.nav_query(cx));
                let mut grid = row().gap_1().flex_wrap().flex_none();
                let mut any = false;
                for (idx, e) in emoji::all().iter().enumerate() {
                    if !s.category.is_empty() && e.category != s.category {
                        continue;
                    }
                    if !q.is_empty() {
                        let terms = norm(&format!("{} {} {}", e.label, e.id, e.tags.join(" ")));
                        if !q.split_whitespace().all(|word| terms.contains(word)) {
                            continue;
                        }
                    }
                    any = true;
                    grid = grid.child(
                        row()
                            .id(("emoji", idx))
                            .size(px(44.))
                            .rounded_md()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|d| d.bg(rgb(0x3e4151)))
                            .tooltip(move |w, cx| Tooltip::new(e.label.clone()).build(w, cx))
                            .child(e.render(32.))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                if let Some(m) = v.chat.browse.target.clone() {
                                    v.react(&m, e.reaction(), w, cx)
                                } else {
                                    v.close_chat_view(w, cx);
                                    v.composer.update(cx, |x, cx| x.insert(e.code(), w, cx));
                                }
                            })),
                    )
                }
                if s.category.is_empty() || s.category == "custom" {
                    for (idx, item) in self.picker_items(page == React).enumerate() {
                        let terms = norm(&format!(
                            "{} {}",
                            panels::text(item, "label"),
                            panels::text(item, "pack")
                        ));
                        if !q.split_whitespace().all(|word| terms.contains(word)) {
                            continue;
                        }
                        let code = format!(":dx-{}:", panels::text(item, "id"));
                        let Some(picture) = self.custom_emoji(&code, 32.) else {
                            continue;
                        };
                        let usable = item["usable"] == true;
                        let mut title = panels::text(item, "label").to_owned();
                        if !usable {
                            title.push_str(" · Locked")
                        }
                        any = true;
                        grid = grid.child(
                            row()
                                .id(("custom-emoji", idx))
                                .size(px(44.))
                                .rounded_md()
                                .justify_center()
                                .relative()
                                .overflow_hidden()
                                .child(picture)
                                .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                                .when(!usable, |d| {
                                    d.opacity(0.6).child(
                                        visual::icon("lock", 13., 0xffde9a)
                                            .absolute()
                                            .bottom_0()
                                            .right_0(),
                                    )
                                })
                                .when(usable, |d| {
                                    d.cursor_pointer().hover(|d| d.bg(rgb(0x3e4151))).on_click(
                                        cx.listener(move |v, _, w, cx| {
                                            if let Some(m) = v.chat.browse.target.clone() {
                                                v.react(&m, code.clone(), w, cx)
                                            } else {
                                                v.close_chat_view(w, cx);
                                                v.composer.update(cx, |x, cx| {
                                                    x.insert(code.clone(), w, cx)
                                                });
                                            }
                                        }),
                                    )
                                }),
                        );
                    }
                }
                if any {
                    d = d.child(grid)
                } else {
                    d = d.child(muted("No emojis match your search."))
                }
            }
            Actions => {
                if let Some(m) = &s.target {
                    let item = m.clone();
                    let writable = self
                        .rooms
                        .iter()
                        .any(|r| r.id == self.current && r.writable);
                    let own = self.snapshot.me.id == m.author.id;
                    let moderate = self.moderate_here();
                    if writable && !m.deleted {
                        let target = m.clone();
                        let editing = m.clone();
                        d = d
                            .child(
                                option("reply", "reply", "Reply", false).on_click(cx.listener(
                                    move |v, _, w, cx| v.message_context(&item, false, w, cx),
                                )),
                            )
                            .child(
                                option(
                                    "reaction",
                                    "face-slightly-smiling-plus",
                                    "Add reaction",
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |v, _, w, cx| {
                                        v.chat_view(React, Some(target.clone()), w, cx)
                                    },
                                )),
                            );
                        if own && !m.content.is_empty() {
                            d = d.child(option("edit", "pencil", "Edit message", false).on_click(
                                cx.listener(move |v, _, w, cx| {
                                    v.message_context(&editing, true, w, cx)
                                }),
                            ))
                        }
                        if self.server.is_empty() || moderate {
                            let target = m.clone();
                            let can_pin = !s.pin_ids.contains(&m.id);
                            d = d.child(
                                option(
                                    "pin",
                                    if can_pin { "pin" } else { "pin-off" },
                                    if can_pin {
                                        "Pin message"
                                    } else {
                                        "Unpin message"
                                    },
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |v, _, w, cx| {
                                        v.close_chat_view(w, cx);
                                        v.pin(&target, can_pin)
                                    },
                                )),
                            )
                        }
                    }
                    if !m.deleted {
                        let key = m.id.clone();
                        let channel = m.conversation_id.clone();
                        let marked = s.flagged.get(&channel) == Some(&key);
                        let href = format!(
                            "{}/?conversation={}&message={}",
                            self.origin,
                            encoded(&channel),
                            encoded(&key)
                        );
                        d = d
                            .child(
                                option(
                                    "flag",
                                    "bookmark",
                                    if marked {
                                        "Clear unread marker"
                                    } else {
                                        "Mark unread in Inbox"
                                    },
                                    marked,
                                )
                                .on_click(cx.listener(
                                    move |v, _, w, cx| {
                                        if marked {
                                            v.chat.browse.flagged.remove(&channel);
                                        } else {
                                            v.chat
                                                .browse
                                                .flagged
                                                .insert(channel.clone(), key.clone());
                                        }
                                        v.save_local(cx);
                                        v.close_chat_view(w, cx)
                                    },
                                )),
                            )
                            .child(
                                option("copy-link", "link", "Copy message link", false).on_click(
                                    cx.listener(move |v, _, w, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            href.clone(),
                                        ));
                                        v.close_chat_view(w, cx)
                                    }),
                                ),
                            );
                    }
                    if !m.reactions.is_empty() {
                        let item = m.clone();
                        d = d.child(
                            option("reactors", "users", "View reactions", false).on_click(
                                cx.listener(move |v, _, w, cx| {
                                    v.chat_view(Reactions, Some(item.clone()), w, cx)
                                }),
                            ),
                        )
                    }
                    if !m.content.is_empty() {
                        let text = m.content.clone();
                        d = d.child(option("copy", "copy", "Copy text", false).on_click(
                            cx.listener(move |v, _, w, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                                v.close_chat_view(w, cx)
                            }),
                        ))
                    }
                    if writable && !m.deleted && (own || moderate) {
                        let item = m.clone();
                        d = d.child(separator()).child(
                            option("remove", "trash", "Delete message", false)
                                .text_color(rgb(0xff818d))
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.chat_view(Delete, Some(item.clone()), w, cx)
                                })),
                        )
                    }
                }
            }
            Reactions => {
                if let Some(m) = &s.target {
                    for group in &m.reactions {
                        let reaction = group["emoji"].as_str().unwrap_or_default();
                        let people = self.reactors(group);
                        d = d.child(
                            row()
                                .child(self.reaction_image(reaction, 24.))
                                .child(div().flex_1().child(people.join(", "))),
                        );
                    }
                }
            }
            Delete => {
                if let Some(m) = &s.target {
                    let id = m.id.clone();
                    d = d
                        .child(muted(
                            "The message and its attachments will be removed for everyone.",
                        ))
                        .child(
                            row()
                                .justify_end()
                                .child(
                                    button("keep", "Cancel", false).on_click(
                                        cx.listener(|v, _, w, cx| v.close_chat_view(w, cx)),
                                    ),
                                )
                                .child(danger("delete", "Delete message").on_click(cx.listener(
                                    move |v, _, w, cx| {
                                        v.change_message(&id, json!({"delete":true}));
                                        v.close_chat_view(w, cx)
                                    },
                                ))),
                        );
                }
            }
        }
        overlay("chat-overlay").child(d)
    }
    fn reset_search(&mut self, cx: &mut Context<Self>) {
        self.chat.browse.results.clear();
        self.chat.browse.pending.clear();
        self.chat.browse.filter.clear();
        self.chat.browse.cursor = Value::Null;
        if !self.nav_query(cx).is_empty() {
            self.search(false, cx)
        }
        cx.notify();
    }
    pub fn name_of(&self, id: &str) -> String {
        self.members
            .iter()
            .map(|m| &m.user)
            .chain(self.snapshot.users.iter())
            .chain(self.snapshot.dms.iter().map(|d| &d.user))
            .chain(std::iter::once(&self.snapshot.me))
            .find(|u| u.id == id)
            .map(|u| u.display_name.clone())
            .unwrap_or_else(|| "Someone".into())
    }
    pub fn reactors(&self, val: &Value) -> Vec<String> {
        val["userIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|u| u.as_str())
            .map(|id| self.name_of(id))
            .collect()
    }
    pub fn reaction_image(&self, code: &str, sz: f32) -> AnyElement {
        if let Some(em) = emoji::find(code) {
            em.render(sz)
        } else if let Some(pic) = self.custom_emoji(code, sz) {
            pic
        } else {
            div()
                .text_size(px(sz))
                .child(code.to_owned())
                .into_any_element()
        }
    }
}

impl Desktop {
    pub fn shortcuts(&mut self, ev: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.windows_record_key(ev, cx) {
            cx.stop_propagation();
            return;
        }
        let key = &ev.keystroke;
        if self.me.is_none() {
            return;
        }
        if self.mention_shortcut(ev, w, cx) {
            cx.stop_propagation();
            return;
        }
        if self.chat.browse.page == Some(View::Switch) && matches!(key.key.as_str(), "up" | "down")
        {
            let n = self.match_rooms(cx).len();
            if n > 0 {
                let b = &mut self.chat.browse.inbox;
                b.cursor = if key.key == "up" {
                    (b.cursor + n - 1) % n
                } else {
                    (b.cursor + 1) % n
                };
                b.scroll.scroll_to_item(b.cursor);
                cx.notify()
            }
            cx.stop_propagation();
            return;
        }
        if key.key == "escape" {
            if self.rt.prompt.is_some() {
                self.rt.prompt = None
            } else if self.picker_open() {
                self.close_picker(w, cx)
            } else if self.files.viewer.is_some() {
                self.files.viewer = None
            } else if self.files.open {
                self.files.open = false
            } else if self.panel.active() {
                self.close_panel(w, cx)
            } else if self.chat.browse.page.is_some() {
                self.close_chat_view(w, cx)
            } else if self.screens.expanded {
                self.expand_screen(w, false)
            } else if self.chat.edits.contains_key(&self.current)
                || self.chat.replies.contains_key(&self.current)
            {
                self.chat_dismiss(w, cx)
            } else {
                return;
            }
        } else if self.panel.active()
            || self.picker_open()
            || self.rt.prompt.is_some()
            || self.files.open
            || self.files.viewer.is_some()
        {
            return;
        } else if key.modifiers.control && !key.modifiers.alt {
            match key.key.as_str() {
                "k" => self.chat_view(View::Switch, None, w, cx),
                "i" => self.chat_view(View::Inbox, None, w, cx),
                "f" if !self.current.is_empty() => self.chat_view(View::Search, None, w, cx),
                "e" if !self.current.is_empty() => self.chat_view(View::Emoji, None, w, cx),
                "u" if !self.snapshot.me.guest => self.choose_files(cx),
                _ => return,
            }
        } else {
            return;
        }
        cx.stop_propagation();
        cx.notify()
    }
}

#[cfg(feature = "loopback-test")]
impl Desktop {
    pub fn fixture_chat(&mut self, p: &Pending, w: &mut Window, cx: &mut Context<Self>) {
        if self.route != "Local test" {
            return;
        }
        let Some(m) = self.rows.last().cloned() else {
            return;
        };
        if p.text == "سلام از دورهم" {
            self.message_context(&m, false, w, cx);
            compose_text(&self.composer, "Simple reply".into(), w, cx);
            self.send(w, cx);
        } else if p.text == "Simple reply" {
            self.message_context(&m, true, w, cx);
            compose_text(
                &self.composer,
                "Edited :emoji-happy: @preview_test".into(),
                w,
                cx,
            );
            self.send(w, cx)
        } else if p.edit.is_some() {
            self.react(&m, "👍".into(), w, cx);
            self.pin(&m, true);
        }
    }
    fn fixture_page(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.exercised
            || self.route != "Local test"
            || std::env::var_os("DORHAM_FIXTURE_CHAT").is_none()
        {
            return;
        }
        match self.chat.browse.page {
            Some(View::Pins) if self.chat.browse.results.len() == 1 => {
                self.chat_view(View::Search, None, w, cx);
                field(
                    self.chat.browse.query.as_ref().unwrap(),
                    "Edited".into(),
                    w,
                    cx,
                );
                self.search(false, cx)
            }
            Some(View::Search) if self.chat.browse.results.len() == 1 => {
                if let Some(root) = std::env::var_os("DORHAM_FIXTURE_PROFILE") {
                    let _ =
                        std::fs::write(std::path::PathBuf::from(root).join("search-ok"), b"found");
                }
                self.close_chat_view(w, cx)
            }
            _ => {}
        }
    }
}
