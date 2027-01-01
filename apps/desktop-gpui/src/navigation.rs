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

pub(crate) fn persian(key: &str) -> &str {
    match key {
        "When friends join a voice channel, you’ll see them here." => {
            "وقتی دوستانتان وارد کانال صوتی شوند، اینجا می‌بینیدشان."
        }
        "Could not mark as read. Try again." => "ثبت خوانده‌شدن ممکن نشد. دوباره تلاش کنید.",
        "Add a reaction" => "افزودن واکنش",
        "Could not read the results. Try again." => "دریافت نتایج ممکن نشد. دوباره تلاش کنید.",
        "Enter between 2 and 120 characters." => "بین ۲ تا ۱۲۰ نویسه وارد کنید.",
        "Entire server" => "تمام سرور",
        "Inbox · Ctrl+I" => "صندوق ورودی · Ctrl+I",
        "Jump to" => "رفتن به",
        "Message context" => "پیام‌های پیرامون",
        "Offline results from this saved conversation." => {
            "نتایج آفلاین از پیام‌های ذخیره‌شدهٔ این گفتگو"
        }
        "Play in default app" => "پخش در برنامهٔ پیش‌فرض",
        "Preview image" => "پیش‌نمایش تصویر",
        "Resume" => "ادامه",
        "Save attachment" => "ذخیرهٔ پیوست",
        "Saved file unavailable. Download it again." => {
            "فایل ذخیره‌شده در دسترس نیست. دوباره دانلود کنید."
        }
        "Saving…" => "در حال ذخیره…",
        "Search for a word or phrase" => "جستجوی واژه یا عبارت",
        "Search for a word or phrase to find a message." => {
            "برای یافتن پیام، واژه یا عبارتی را جستجو کنید."
        }
        "Search messages · Ctrl+F" => "جستجوی پیام‌ها · Ctrl+F",
        "This channel" => "این کانال",
        "Waiting to cancel on the server" => "در انتظار لغو در سرور",
        _ => key,
    }
}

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
    pub overlay_focus: Option<gpui::FocusHandle>,
    pub menu_position: Point<Pixels>,
    pub menu_selection: Option<messages::RowAction>,
    pub target: Option<Message>,
    pub query: Option<Entity<InputState>>,
    saved_search: Option<(Entity<InputState>, bool, bool)>,
    pub results: Vec<Message>,
    pub cursor: Value,
    pub wide: bool,
    pub pending: String,
    reaction_pending: String,
    retention: Option<(u64, u64)>,
    pub error: String,
    pub category: String,
    pub pin_ids: HashSet<String>,
    pub directory_pending: String,
    pin_pending: String,
    pub highlighted: Option<(String, Instant)>,
    pub flagged: HashMap<String, String>,
    pub reads: HashMap<String, u64>,
    pub read_pending: HashMap<String, u64>,
    pub last_read: Option<Instant>,
    pub filter: String,
}
impl Desktop {
    pub fn fetch_directory(&mut self) {
        if !self.chat.synced
            || !self.chat.browse.directory_pending.is_empty()
            || !(self.friends.is_some()
                || self.panel.kind == "people"
                || self.chat.browse.page == Some(View::Switch))
        {
            return;
        }
        let Some(after) = self
            .snapshot
            .users_cursor
            .as_deref()
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        let tag = format!("chat/users/{}", uuid::Uuid::new_v4());
        self.request(
            &tag,
            "GET",
            format!("/users?after={}", encoded(after)),
            None,
        );
        self.chat.browse.directory_pending = tag;
    }

    pub fn refresh_pins(&mut self) {
        self.chat.browse.pin_pending.clear();
        if self.chat.synced && safe_key(&self.current) {
            let tag = format!("chat/pins/{}", uuid::Uuid::new_v4());
            self.request(
                &tag,
                "GET",
                format!("/conversations/{}/pins", self.current),
                None,
            );
            self.chat.browse.pin_pending = tag;
        }
    }

    pub fn close_chat_view(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.chat.browse;
        s.page = None;
        s.overlay_focus = None;
        s.inbox = Default::default();
        s.target = None;
        s.error.clear();
        s.results.clear();
        s.cursor = Value::Null;
        s.query = None;
        s.saved_search = None;
        s.pending.clear();
        s.reaction_pending.clear();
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
        if matches!(page, View::Emoji | View::React)
            && !self
                .rooms
                .iter()
                .any(|r| r.id == self.current && r.writable)
        {
            return;
        }
        let s = &mut self.chat.browse;
        s.page = Some(page);
        s.menu_position = w.mouse_position();
        s.menu_selection = None;
        s.inbox = Default::default();
        s.target = target;
        s.error.clear();
        s.results.clear();
        s.cursor = Value::Null;
        s.pending.clear();
        s.reaction_pending.clear();
        s.category.clear();
        s.query = None;
        s.saved_search = None;
        s.wide = false;
        s.filter.clear();
        let hint = match page {
            View::Switch => Some("Search people, channels and servers"),
            View::Search => Some("Search for a word or phrase"),
            View::Emoji | View::React => Some("Find an emoji"),
            _ => None,
        };
        // Keep typing and Enter out of the composer behind a menu or confirmation.
        s.overlay_focus = hint.is_none().then(|| {
            let handle = cx.focus_handle();
            handle.focus(w, cx);
            handle
        });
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
                            if let Some(entry) =
                                this.switch_entries(cx).get(this.chat.browse.inbox.cursor)
                            {
                                this.visit_destination(&entry.target, w, cx)
                            }
                        }
                        _ => {}
                    }
                }
            })
            .detach();
            self.chat.browse.query = Some(input)
        }
        if page == View::Switch {
            self.fetch_directory();
        }
        if page == View::Inbox {
            self.load_inbox(10, cx)
        }
        if page == View::Pins {
            self.query_messages(format!("/conversations/{}/pins", self.current), false)
        }
        if matches!(page, View::Search | View::Pins)
            && self.chat.synced
            && self.chat.browse.retention.is_none()
        {
            self.request("chat/retention", "GET", "/messages/retention", None);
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
    pub(crate) fn nav_query(&self, cx: &App) -> String {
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
                .feed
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
        if tag.starts_with("chat/users/") {
            if tag == self.chat.browse.directory_pending {
                self.chat.browse.directory_pending.clear();
                if r.is_ok_and(|v| self.snapshot.append_directory(v)) {
                    self.fetch_directory();
                } else if self.panel.kind == "people" || self.friends.is_some() {
                    self.panel.error = self.tr("Could not read the results. Try again.").into();
                } else if self.chat.browse.page == Some(View::Switch) {
                    self.chat.browse.error =
                        self.tr("Could not read the results. Try again.").into();
                }
                cx.notify();
            }
            return;
        }
        if tag.starts_with("chat/pins/") {
            if tag == self.chat.browse.pin_pending {
                self.chat.browse.pin_pending.clear();
                if let Ok(v) = r
                    && let Some(messages) = v["messages"].as_array()
                {
                    self.chat.browse.pin_ids = messages
                        .iter()
                        .filter(|m| m["conversationId"] == self.current && m["deleted"] != true)
                        .filter_map(|m| m["id"].as_str().map(str::to_owned))
                        .collect();
                    self.feed.remeasure();
                    cx.notify();
                }
            }
            return;
        }
        if tag.starts_with("chat/inbox/") {
            self.inbox_response(tag, r, cx);
            return;
        }
        if tag == "chat/retention" {
            if let Ok(data) = r
                && let (Some(days), Some(limit)) =
                    (data["days"].as_u64(), data["messageLimit"].as_u64())
                && days > 0
                && limit > 0
            {
                self.chat.browse.retention = Some((days, limit));
                cx.notify();
            }
            return;
        }
        if tag == self.chat.browse.reaction_pending {
            self.chat.browse.reaction_pending.clear();
        }
        if let Some(code) = tag.strip_prefix("chat/card/") {
            if let Some((_, cached)) = self.chat.invites.get_mut(code) {
                *cached = r.unwrap_or_default();
                cx.notify()
            }
            return;
        }
        if let Some(id) = tag.strip_prefix("chat/read/") {
            if let Some(n) = self.chat.browse.read_pending.remove(id) {
                if r.is_err() {
                    let msg = self.tr("Could not mark as read. Try again.").to_owned();
                    if self.chat.browse.page.is_some() {
                        self.chat.browse.error = msg;
                    } else {
                        self.error = msg;
                    }
                    cx.notify();
                    return;
                }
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
                    list.pin_pending.clear();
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
        } else if tag.starts_with("chat/change/") || tag.starts_with("chat/react/") {
            if let Ok(m) = serde_json::from_value::<Message>(v["payload"].clone())
                && m.conversation_id == self.current
            {
                if m.deleted {
                    self.chat.browse.pin_ids.remove(&m.id);
                }
                let has_room = self.has_current_room();
                self.feed.merge_rows(
                    &self.current,
                    vec![m],
                    false,
                    has_room,
                    !self.error.is_empty(),
                );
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
        let has_room = self.has_current_room();
        if self.feed.jump_to(id, has_room, !self.error.is_empty()) {
            self.close_chat_view(w, cx);
            self.chat.browse.highlighted = Some((id.to_string(), Instant::now()));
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
        if !self.chat.browse.reaction_pending.is_empty() || !safe_key(&m.id) {
            return;
        }
        let Some(current) = self.message_for_action(&m.id, true) else {
            return;
        };
        let remove = emoji::reacted(&current.reactions, &emoji, &self.snapshot.me.id);
        let body = json!({"emoji":emoji,"removeReaction":remove});
        if self.chat.browse.page == Some(View::React) && self.preferences.keep_picker_open {
            let tag = format!("chat/react/{}", uuid::Uuid::new_v4());
            self.chat.browse.reaction_pending = tag.clone();
            self.chat.browse.error.clear();
            self.request(&tag, "PATCH", format!("/messages/{}", m.id), Some(body));
            cx.notify();
        } else {
            self.change_message(&m.id, body);
            self.close_chat_view(w, cx)
        }
    }

    fn pick_emoji(&mut self, code: String, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.chat.browse.target.clone() {
            self.react(&m, code, w, cx);
            return;
        }
        if self.chat.browse.page != Some(View::Emoji)
            || !self
                .rooms
                .iter()
                .any(|r| r.id == self.current && r.writable)
        {
            return;
        }
        let editor = self.composer.read(cx);
        if !emoji::fits(&editor.value(), editor.selected_range(), &code) {
            self.chat.browse.error = self.tr("Not enough room in this message.").into();
            cx.notify();
            return;
        }
        self.chat.browse.error.clear();
        self.composer.update(cx, |x, cx| x.replace(code, w, cx));
        self.composing(w, cx);
        if !self.preferences.keep_picker_open {
            self.close_chat_view(w, cx);
        }
        cx.notify();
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
            || self.feed.loading
            || self.current.is_empty()
            || self.rt.stage && !self.rt.chat
            || self.panel.active()
            || self.chat.browse.page.is_some()
            || self.rt.prompt.is_some()
            || self.files.open
            || self.files.viewer.is_some()
            || self.files.review_active()
            || self.files.video.as_ref().is_some_and(|v| v.expanded)
            || !self.feed.at_bottom()
            || self
                .chat
                .browse
                .last_read
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        let newest = self.snapshot.unread[&self.current]["sequence"]
            .as_u64()
            .unwrap_or_default();
        if self.unread(&self.current) > 0 && self.feed.covers_read_cursor(newest) {
            self.chat.browse.last_read = Some(Instant::now());
            self.mark_read(&self.current.clone());
        }
    }
    pub fn inbox_buttons(&self, cx: &Context<Self>, compact: bool) -> Div {
        let unread = self.rooms.iter().any(|r| self.inbox_pending(r));
        row()
            .gap_1()
            .child(
                control("inbox", "inbox", self.tr("Inbox · Ctrl+I"), false)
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
                    .on_click(
                        cx.listener(move |v, _, w, cx| v.chat_view(View::Inbox, None, w, cx)),
                    ),
            )
            .when(!self.current.is_empty(), |d| {
                d.child(
                    control("find", "search", self.tr("Search messages · Ctrl+F"), false).on_click(
                        cx.listener(|v, _, w, cx| v.chat_view(View::Search, None, w, cx)),
                    ),
                )
                .when(!compact, |d| {
                    d.child(
                        control("pins", "pin", self.tr("Pinned messages"), false).on_click(
                            cx.listener(|v, _, w, cx| v.chat_view(View::Pins, None, w, cx)),
                        ),
                    )
                })
            })
    }

    pub fn render_chat_view(&self, cx: &Context<Self>) -> Stateful<Div> {
        let s = &self.chat.browse;
        let page = s.page.unwrap();
        use crate::navigation::View::*;
        let (title, glyph, width) = match page {
            Search => ("Search messages", "search", 610.),
            Pins => ("Pinned messages", "pin", 560.),
            Switch => ("Jump to", "search", 520.),
            Inbox => ("Inbox", "inbox", 540.),
            Emoji => ("Emoji", "face-grinning", 480.),
            React => ("Add a reaction", "face-slightly-smiling-plus", 480.),
            Actions => return self.message_menu(cx),
            Delete => ("Delete message", "trash", 390.),
            Around => ("Message context", "messages-square", 640.),
            Reactions => ("Reactions", "face-grinning", 420.),
        };
        let mut d = sheet(self.tr(title), glyph, width, cx, |v, w, cx| {
            v.close_chat_view(w, cx)
        });
        if let Some(handle) = &s.overlay_focus {
            d = d.track_focus(handle);
        }
        if matches!(page, Search | Pins) {
            d = d.child(
                row()
                    .flex_wrap()
                    .child(
                        chip("search-tab", self.tr("Search messages"), page == Search)
                            .on_click(cx.listener(|v, _, w, cx| v.finder_tab(View::Search, w, cx))),
                    )
                    .child(
                        chip("pins-tab", self.tr("Pinned messages"), page == Pins)
                            .on_click(cx.listener(|v, _, w, cx| v.finder_tab(View::Pins, w, cx))),
                    ),
            );
        }
        if let Some(q) = &s.query {
            d = d.child(
                row()
                    .flex_none()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(Input::new(q).aria_label(self.tr(title))),
                    )
                    .when(page == Search, |d| {
                        d.child(
                            button("submit", self.tr("Search"), true)
                                .on_click(cx.listener(|v, _, _, cx| v.search(false, cx))),
                        )
                    }),
            );
        }
        if !s.error.is_empty() {
            d = d.child(muted(self.tr_diagnostic(&s.error)).text_color(rgb(0xffc68a)))
        }
        if let Some(m) = s
            .target
            .as_ref()
            .filter(|_| matches!(page, Delete | Reactions))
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
                            .child(chip("here", self.tr("This channel"), !s.wide).on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.chat.browse.wide = false;
                                    v.reset_search(cx)
                                }),
                            ))
                            .child(
                                chip("everywhere", self.tr("Entire server"), s.wide).on_click(
                                    cx.listener(|v, _, _, cx| {
                                        v.chat.browse.wide = true;
                                        v.reset_search(cx)
                                    }),
                                ),
                            ),
                    );
                }
                if !s.pending.is_empty() {
                    d = d.child(muted(self.tr("Loading…")))
                } else if s.results.is_empty() && s.error.is_empty() {
                    d = d.child(
                        muted(self.tr(if page == Pins {
                            "No pinned messages yet."
                        } else if s.filter.is_empty() {
                            "Search for a word or phrase to find a message."
                        } else if !s.cursor.is_null() {
                            "No matches in this part of the history."
                        } else {
                            "No messages found."
                        }))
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
                                    .when(
                                        !around
                                            || !m.content.is_empty()
                                            || m.attachments.is_empty()
                                            || m.deleted,
                                        |d| {
                                            d.child(div().min_w_0().child(if m.deleted {
                                                self.tr("Message deleted").to_owned()
                                            } else if around {
                                                m.content.clone()
                                            } else {
                                                summary(m).chars().take(240).collect()
                                            }))
                                        },
                                    )
                                    .when(around && !m.deleted, |d| {
                                        d.children(m.attachments.iter().enumerate().map(
                                            |(i, f)| {
                                                div()
                                                    .id(("context-file", i))
                                                    .child(self.attachment(f, cx))
                                            },
                                        ))
                                    }),
                            )
                            .when(
                                page == Pins && (self.moderate_here() || self.server.is_empty()),
                                |d| {
                                    d.child(
                                        control("remove-pin", "pin-off", self.tr("Unpin"), false)
                                            .on_click(cx.listener(move |v, _, _, cx| {
                                                cx.stop_propagation();
                                                v.pin(&unpin, false)
                                            })),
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
                        button("more-results", self.tr("Search older messages"), false)
                            .on_click(cx.listener(|v, _, _, cx| v.search(true, cx))),
                    )
                }
                if page != Around
                    && let Some((days, count)) = s.retention
                {
                    d=d.child(muted(self.tr("Messages are kept for up to {days} days. The server can also remove older messages when it reaches {count} stored messages.")
                        .replace("{days}",&days.to_string()).replace("{count}",&count.to_string())));
                }
            }
            Emoji | React => {
                let keep = self.preferences.keep_picker_open;
                let message = s
                    .target
                    .as_ref()
                    .and_then(|target| self.message_for_action(&target.id, true));
                let selected = |code: &str| {
                    message
                        .is_some_and(|m| emoji::reacted(&m.reactions, code, &self.snapshot.me.id))
                };
                let mut categories = row().flex_wrap();
                for (key, name) in [
                    ("", "All emojis"),
                    ("expressions", "Expressions"),
                    ("reactions", "Reactions"),
                    ("gaming", "Gaming"),
                    ("dorham-exclusive", "Only Dorham"),
                ] {
                    categories = categories.child(
                        chip(format!("cat-{key}"), self.tr(name), s.category == key).on_click(
                            cx.listener(move |v, _, _, cx| {
                                v.chat.browse.category = key.into();
                                cx.notify()
                            }),
                        ),
                    );
                }
                if emoji::picker_items(&self.catalog, &self.server, page == React)
                    .next()
                    .is_some()
                {
                    categories = categories.child(
                        chip(
                            "cat-custom",
                            self.tr("Custom packs"),
                            s.category == "custom",
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.chat.browse.category = "custom".into();
                            cx.notify()
                        })),
                    );
                }
                d = d.child(categories).child(
                    row()
                        .flex_wrap()
                        .child(
                            chip("keep-open", self.tr("Keep picker open"), keep)
                                .when(keep, |d| d.child(" ✓"))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.preferences.keep_picker_open =
                                        !v.preferences.keep_picker_open;
                                    v.save_local(cx);
                                    cx.notify();
                                })),
                        )
                        .when(!s.reaction_pending.is_empty(), |d| {
                            d.child(muted(self.tr("Saving…")))
                        }),
                );
                let q = norm(&self.nav_query(cx));
                let mut grid = row().gap_1().flex_wrap().flex_none();
                let mut any = false;
                for (idx, e) in emoji::all().iter().enumerate() {
                    if !s.category.is_empty() && e.category != s.category {
                        continue;
                    }
                    let title = format!("{} · {}", self.tr(e.label.as_str()), e.code());
                    if !q.is_empty() {
                        let terms = norm(&format!("{} {} {}", e.label, title, e.tags.join(" ")));
                        if !q.split_whitespace().all(|word| terms.contains(word)) {
                            continue;
                        }
                    }
                    any = true;
                    grid = grid.child(
                        row()
                            .id(("emoji", idx))
                            .when(selected(&e.reaction()), |d| {
                                d.bg(rgb(0x444778)).border_1().border_color(rgb(0x8e92ff))
                            })
                            .size(px(44.))
                            .rounded_md()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|d| d.bg(rgb(0x3e4151)))
                            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                            .child(e.render(32.))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.pick_emoji(
                                    if page == React {
                                        e.reaction()
                                    } else {
                                        e.code()
                                    },
                                    w,
                                    cx,
                                )
                            })),
                    )
                }
                if s.category.is_empty() || s.category == "custom" {
                    for (idx, item) in
                        emoji::picker_items(&self.catalog, &self.server, page == React).enumerate()
                    {
                        let terms = norm(&format!(
                            "{} {}",
                            panels::text(item, "label"),
                            panels::text(item, "pack")
                        ));
                        if !q.split_whitespace().all(|word| terms.contains(word)) {
                            continue;
                        }
                        let code = format!(":dx-{}:", panels::text(item, "id"));
                        let Some(picture) =
                            emoji::custom_emoji(&self.catalog, &self.art, &code, 32.)
                        else {
                            continue;
                        };
                        let usable = item["usable"] == true;
                        let mut title = panels::text(item, "label").to_owned();
                        if !usable {
                            title.push_str(" · ");
                            title.push_str(self.tr("Locked"));
                        }
                        any = true;
                        grid = grid.child(
                            row()
                                .id(("custom-emoji", idx))
                                .when(selected(&code), |d| {
                                    d.bg(rgb(0x444778)).border_1().border_color(rgb(0x8e92ff))
                                })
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
                                            v.pick_emoji(code.clone(), w, cx)
                                        }),
                                    )
                                }),
                        );
                    }
                }
                if any {
                    d = d.child(grid)
                } else {
                    d = d.child(muted(self.tr("No emojis found.")))
                }
            }
            Actions => unreachable!(),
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
                        .child(muted(self.tr(
                            "The message and its attachments will be removed for everyone.",
                        )))
                        .child(
                            row()
                                .justify_end()
                                .child(
                                    button("keep", self.tr("Cancel"), false).on_click(
                                        cx.listener(|v, _, w, cx| v.close_chat_view(w, cx)),
                                    ),
                                )
                                .child(danger("delete", self.tr("Delete message")).on_click(
                                    cx.listener(move |v, _, w, cx| {
                                        if v.can_delete_message(&id) {
                                            v.change_message(&id, json!({"delete":true}));
                                        }
                                        v.close_chat_view(w, cx)
                                    }),
                                )),
                        );
                }
            }
        }
        overlay("chat-overlay").child(d)
    }
    fn finder_tab(&mut self, page: View, w: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.chat.browse;
        if s.page == Some(page) {
            return;
        }
        if page == View::Pins {
            let saved = s.query.take().map(|q| (q, s.wide, !s.filter.is_empty()));
            self.chat_view(page, None, w, cx);
            self.chat.browse.saved_search = saved;
        } else if let Some((q, wide, searched)) = s.saved_search.take() {
            s.page = Some(View::Search);
            s.wide = wide;
            s.pending.clear();
            s.results.clear();
            s.error.clear();
            s.cursor = Value::Null;
            s.overlay_focus = None;
            q.update(cx, |v, cx| v.focus(w, cx));
            s.query = Some(q);
            if searched {
                self.search(false, cx);
            }
            cx.notify();
        } else {
            self.chat_view(page, None, w, cx);
        }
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
        } else if let Some(pic) = emoji::custom_emoji(&self.catalog, &self.art, code, sz) {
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
        if self.files.review_active() {
            if key.key == "escape" {
                self.files.cancel_review();
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        if self.assist_focused_key(ev, w, cx) {
            cx.stop_propagation();
            return;
        }
        if self.video_key(&key.key, cx)
            || self.activity_shortcut(ev, cx)
            || self.message_menu_key(ev, w, cx)
            || self.mention_shortcut(ev, w, cx)
        {
            cx.stop_propagation();
            return;
        }
        if self.chat.browse.page == Some(View::Switch) && matches!(key.key.as_str(), "up" | "down")
        {
            let n = self.switch_entries(cx).len();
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
                self.panel_back(w, cx)
            } else if self.chat.browse.page.is_some() {
                self.close_chat_view(w, cx)
            } else if self.screens.expanded {
                self.expand_screen(w, self.screens.full)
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
                "u" if !self.current.is_empty() && !self.snapshot.me.guest => self.choose_files(cx),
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
        let Some(m) = self.feed.rows.last().cloned() else {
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
