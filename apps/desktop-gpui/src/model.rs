use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct User {
    pub username: String,
    pub bio: String,
    pub tags: Vec<Value>,
    pub deleted: bool,
    pub avatar: Option<String>,
    pub profile_frame: Option<String>,
    pub profile_badge: Option<String>,
    pub profile_banner: Option<String>,
    pub profile_accent: Option<String>,
    pub rank_badge: Option<String>,
    pub guest: bool,
    pub instance_admin: bool,
    pub must_change_password: bool,
    pub language: Option<String>,
    pub kind: Option<String>,
    #[serde(default)]
    pub status: String,
    pub id: String,
    pub display_name: String,
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Server {
    pub icon: Option<String>,
    pub owner_id: String,
    pub role: String,
    pub permissions: Value,
    pub banner: Option<String>,
    pub allow_guests: bool,
    pub allow_member_invites: bool,
    pub id: String,
    pub name: String,
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Channel {
    pub id: String,
    pub category_id: Option<String>,
    pub position: i64,
    pub public_id: Option<String>,
    pub user_limit: Option<u32>,
    pub locked: bool,
    pub tag_mode: String,
    pub required_tags: Vec<String>,
    pub timeout_until: Option<i64>,
    pub server_id: String,
    pub name: String,
    pub conversation_id: Option<String>,
    pub kind: String,
    pub permissions: Value,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dm {
    #[serde(default)]
    pub blocked_by_me: bool,
    pub last_message_at: Option<i64>,
    pub id: String,
    pub user: User,
    #[serde(default)]
    pub blocked: bool,
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Snapshot {
    pub users: Vec<User>,
    pub users_cursor: Option<String>,
    pub categories: Vec<Value>,
    pub voice_presence: Vec<Value>,
    pub unread: Value,
    pub blocked_users: Vec<User>,
    pub media_transport: String,
    pub direct_calls: bool,
    pub screen_policy: Value,
    pub limits: Value,
    pub me: User,
    pub servers: Vec<Server>,
    pub channels: Vec<Channel>,
    pub dms: Vec<Dm>,
}
#[derive(Clone)]
pub struct Room {
    pub channel: String,
    pub icon: Option<String>,
    pub server: String,
    pub voice: bool,
    pub group: String,
    pub title: String,
    pub id: String,
    pub writable: bool,
}
impl Snapshot {
    pub fn append_directory(&mut self, value: Value) -> bool {
        let Some(cursor) = self.users_cursor.as_deref() else {
            return false;
        };
        let Ok(users) = serde_json::from_value::<Vec<User>>(value["users"].clone()) else {
            return false;
        };
        let next = value["usersCursor"].as_str().filter(|v| !v.is_empty());
        if next.is_some_and(|v| v <= cursor || users.last().is_none_or(|u| u.username != v)) {
            return false;
        }
        let mut known = self
            .users
            .iter()
            .map(|u| u.id.clone())
            .collect::<std::collections::HashSet<_>>();
        self.users.extend(
            users
                .into_iter()
                .filter(|u| !u.id.is_empty() && known.insert(u.id.clone())),
        );
        self.users_cursor = next.map(str::to_owned);
        true
    }

    pub fn record_dm(&mut self, rooms: &mut [Room], id: &str, at: i64) {
        let Some(dm) = self.dms.iter_mut().find(|d| d.id == id) else {
            return;
        };
        if dm.last_message_at.is_some_and(|last| last >= at) {
            return;
        }
        dm.last_message_at = Some(at);
        let Some(index) = rooms.iter().position(|r| r.id == id) else {
            return;
        };
        // Move only this conversation, preserving channel order and equal timestamps.
        let first = rooms[..index]
            .iter()
            .rposition(|r| {
                !r.server.is_empty()
                    || self
                        .dms
                        .iter()
                        .any(|d| d.id == r.id && d.last_message_at >= Some(at))
            })
            .map_or(0, |i| i + 1);
        rooms[first..=index].rotate_right(1);
    }
    pub fn rooms(&self) -> Vec<Room> {
        let mut out = vec![];
        for server in &self.servers {
            for ch in &self.channels {
                if ch.server_id != server.id || ch.permissions["view"] == false {
                    continue;
                }
                if let Some(id) = &ch.conversation_id {
                    let icon = if ch.kind == "voice" { "◖" } else { "#" };
                    out.push(Room {
                        channel: ch.id.clone(),
                        icon: server.icon.clone(),
                        server: server.id.clone(),
                        voice: ch.kind == "voice",
                        group: server.name.clone(),
                        title: format!("{icon}  {}", ch.name),
                        id: id.clone(),
                        writable: ch.permissions["write"] == true,
                    });
                }
            }
        }
        let mut direct = self.dms.iter().collect::<Vec<_>>();
        direct.sort_by_key(|d| std::cmp::Reverse(d.last_message_at));
        for dm in direct {
            out.push(Room {
                channel: String::new(),
                icon: dm.user.avatar.clone(),
                server: String::new(),
                voice: false,
                group: "Direct messages".into(),
                title: dm.user.display_name.clone(),
                id: dm.id.clone(),
                writable: !dm.blocked && !dm.user.deleted,
            });
        }
        out
    }
}
#[derive(Clone, Deserialize, Serialize)]
pub struct Member {
    pub authority: Option<String>,
    #[serde(flatten)]
    pub details: Value,
    pub user: User,
    pub role: String,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub reply_to: Option<String>,
    pub edited_at: Option<i64>,
    #[serde(default)]
    pub mentions: Vec<Value>,
    pub id: String,
    pub conversation_id: String,
    pub sequence: u64,
    pub author: User,
    pub content: String,
    pub deleted: bool,
    pub created_at: i64,
    pub reactions: Vec<Value>,
    #[serde(default)]
    pub attachments: Vec<Value>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub sequence: u64,
    pub messages: Vec<Message>,
    pub has_more: bool,
}
#[derive(Deserialize, Serialize)]
pub struct Delta {
    pub reset: bool,
    pub sequence: u64,
    pub events: Vec<Value>,
}
impl Delta {
    pub fn parse(self, room: &str, mut after: u64) -> Option<History> {
        if self.reset || self.sequence < after || self.events.is_empty() && self.sequence != after {
            return None;
        }
        let mut messages = vec![];
        for event in self.events {
            if event["conversationId"] != room
                || event["sequence"] != after + 1
                || event["kind"] != "message"
            {
                return None;
            }
            let m: Message = serde_json::from_value(event["payload"].clone()).ok()?;
            if m.conversation_id != room {
                return None;
            }
            messages.push(m);
            after += 1;
        }
        Some(History {
            messages,
            sequence: after,
            has_more: false,
        })
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Pending {
    #[serde(default)]
    pub created: i64,
    #[serde(default)]
    pub failure: String,
    #[serde(default)]
    pub edit: Option<String>,
    pub id: String,
    pub room: String,
    pub text: String,
    pub sender: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub reply: Option<String>,
    #[serde(default)]
    pub speech: Option<Value>,
}
impl Pending {
    pub fn new(sender: &str, room: &str, text: &str) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            created: crate::vault::now(),
            failure: String::new(),
            edit: None,
            room: room.into(),
            text: text.trim().into(),
            sender: sender.into(),
            files: vec![],
            reply: None,
            speech: None,
        }
    }
    pub fn body(&self) -> Value {
        let mut v = json!({"requestId":self.id,"conversationId":self.room,"content":self.text});
        if !self.files.is_empty() {
            v["attachmentIds"] = json!(self.files)
        }
        if let Some(id) = &self.reply {
            v["replyTo"] = json!(id)
        }
        if let Some(t) = &self.speech {
            v["tts"] = json!(true);
            v["speech"] = t.clone()
        }
        v
    }
    pub fn confirm(&self, event: Value) -> Result<Message, String> {
        let invalid = || "Delivery unconfirmed. Retry safely.".to_string();
        let m: Message = serde_json::from_value(event["payload"].clone()).map_err(|_| invalid())?;
        if event["kind"] != "message"
            || event["conversationId"] != self.room
            || event.get("requestId").is_some_and(|id| id != &self.id)
            || self.edit.as_ref().map_or_else(
                || event["sequence"] != m.sequence,
                |id| {
                    id != &m.id
                        || m.edited_at.is_none()
                        || event["sequence"].as_u64().unwrap_or_default() < m.sequence
                },
            )
            || m.sequence == 0
            || m.conversation_id != self.room
            || m.author.id != self.sender
            || m.id.is_empty()
            || m.deleted
        {
            return Err(invalid());
        }
        Ok(m)
    }
}

#[derive(Default)]
struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 {
            0xcbf2_9ce4_8422_2325
        } else {
            self.0
        };
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.0 = h;
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

// Updates outside the loaded window must not move the paging cursor.
pub fn merge_updates(rows: &mut Vec<Message>, room: &str, mut incoming: Vec<Message>, more: bool) {
    if more && let Some(first) = rows.first() {
        incoming.retain(|m| m.sequence >= first.sequence);
    }
    merge(rows, room, incoming)
}

pub fn merge(rows: &mut Vec<Message>, room: &str, incoming: Vec<Message>) {
    let mut filtered = incoming
        .into_iter()
        .filter(|m| m.conversation_id == room)
        .peekable();
    let Some(first) = filtered.next() else {
        return;
    };

    // Fast path for a single incoming message (live message or single edit):
    // avoids allocating a map while keeping a single linear pass.
    if filtered.peek().is_none() {
        let mut slot = Some(first);
        let mut rows_sorted = true;
        let mut prev_seq = 0u64;
        let mut has_prev = false;
        for existing in rows.iter_mut() {
            if let Some(ref candidate) = slot
                && existing.id == candidate.id
            {
                *existing = slot.take().expect("checked Some");
            }
            if has_prev && existing.sequence < prev_seq {
                rows_sorted = false;
            }
            prev_seq = existing.sequence;
            has_prev = true;
        }
        if let Some(fresh) = slot {
            if !rows_sorted {
                rows.push(fresh);
                rows.sort_by_key(|m| m.sequence);
            } else if rows
                .last()
                .is_none_or(|last| fresh.sequence >= last.sequence)
            {
                rows.push(fresh);
            } else {
                let pos = rows.partition_point(|m| m.sequence <= fresh.sequence);
                rows.insert(pos, fresh);
            }
        } else if !rows_sorted {
            rows.sort_by_key(|m| m.sequence);
        }
        return;
    }

    // Collect filtered incoming messages once without cloning any IDs.
    let mut raw: Vec<Message> = Vec::with_capacity(filtered.size_hint().0 + 1);
    raw.push(first);
    raw.extend(filtered);

    // Map each incoming ID to (first_index, last_index) in `raw`:
    // first_index preserves original insertion order on equal-sequence ties,
    // while last_index provides the final payload and sequence.
    let mut positions: std::collections::HashMap<
        &str,
        (usize, usize),
        std::hash::BuildHasherDefault<IdHasher>,
    > = std::collections::HashMap::with_capacity_and_hasher(raw.len(), Default::default());
    let mut target_idx: Vec<usize> = Vec::with_capacity(raw.len());
    for (idx, row) in raw.iter().enumerate() {
        let entry = positions.entry(row.id.as_str()).or_insert((idx, idx));
        entry.1 = idx;
        target_idx.push(entry.0);
    }

    // Single read-only scan over `rows` to find matching IDs and check sortedness.
    let mut updates: Vec<(usize, usize)> = Vec::new();
    let mut rows_sorted = true;
    let mut prev_seq = 0u64;
    let mut has_prev = false;
    for (row_idx, existing) in rows.iter().enumerate() {
        let mut seq = existing.sequence;
        if let Some(&(first_idx, last_idx)) = positions.get(existing.id.as_str()) {
            updates.push((row_idx, first_idx));
            seq = raw[last_idx].sequence;
        }
        if has_prev && seq < prev_seq {
            rows_sorted = false;
        }
        prev_seq = seq;
        has_prev = true;
    }
    drop(positions);

    // Collapse duplicates into their first-appearance slot (last payload wins).
    let mut slots: Vec<Option<Message>> = (0..raw.len()).map(|_| None).collect();
    for (msg, slot_idx) in raw.into_iter().zip(target_idx) {
        slots[slot_idx] = Some(msg);
    }
    for (row_idx, first_idx) in updates {
        if let Some(replacement) = slots[first_idx].take() {
            rows[row_idx] = replacement;
        }
    }
    let mut fresh: Vec<Message> = slots.into_iter().flatten().collect();

    if fresh.is_empty() {
        if !rows_sorted {
            rows.sort_by_key(|m| m.sequence);
        }
        return;
    }

    if !rows_sorted {
        rows.extend(fresh);
        rows.sort_by_key(|m| m.sequence);
        return;
    }

    fresh.sort_by_key(|m| m.sequence);

    if rows.is_empty() {
        *rows = fresh;
        return;
    }

    let first_existing = rows[0].sequence;
    let last_existing = rows[rows.len() - 1].sequence;
    let first_fresh = fresh[0].sequence;
    let last_fresh = fresh[fresh.len() - 1].sequence;

    if first_fresh >= last_existing {
        rows.extend(fresh);
    } else if last_fresh < first_existing {
        fresh.reserve(rows.len());
        fresh.append(rows);
        *rows = fresh;
    } else {
        let existing = std::mem::take(rows);
        let mut merged = Vec::with_capacity(existing.len() + fresh.len());
        let mut a = existing.into_iter().peekable();
        let mut b = fresh.into_iter().peekable();
        while let (Some(left), Some(right)) = (a.peek(), b.peek()) {
            if left.sequence <= right.sequence {
                merged.push(a.next().expect("peeked existing row"));
            } else {
                merged.push(b.next().expect("peeked fresh row"));
            }
        }
        merged.extend(a);
        merged.extend(b);
        *rows = merged;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ack(p: &Pending) -> Value {
        json!({"requestId":p.id,"conversationId":"c","kind":"message","sequence":4,"payload":{"id":"m","author":{"id":"u","displayName":"Mary"},"conversationId":"c","sequence":4,"content":"سلام","deleted":false,"createdAt":1,"reactions":[]}})
    }
    #[test]
    fn retry_is_bound_to_sender_request_and_conversation() {
        let p = Pending::new("u", "c", " سلام ");
        assert_eq!(p.clone().body(), p.body());
        assert_ne!(Pending::new("u", "c", "سلام").id, p.id);
        assert_eq!(p.confirm(ack(&p)).unwrap().content, p.text);
        for ptr in [
            "/requestId",
            "/conversationId",
            "/payload/conversationId",
            "/payload/author/id",
            "/payload/id",
            "/kind",
            "/payload/sequence",
            "/payload/deleted",
            "/sequence",
            "/payload/reactions",
        ] {
            let mut bad = ack(&p);
            *bad.pointer_mut(ptr).unwrap() = json!("");
            assert!(p.confirm(bad).is_err(), "{ptr}");
        }
    }
    #[test]
    fn directory_pages_deduplicate_and_stop_at_end_or_stale_cursor() {
        let mut s: Snapshot =
            serde_json::from_value(json!({"users":[{"id":"a"}],"usersCursor":"a"})).unwrap();
        assert!(
            !s.append_directory(json!({"users":[{"id":"a","username":"a"}],"usersCursor":"a"}))
        );
        assert!(s.append_directory(
            json!({"users":[{"id":"a"},{"id":"b","username":"b"}],"usersCursor":"b"})
        ));
        assert!(s.append_directory(json!({"users":[{"id":"c"}]})));
        assert_eq!(s.users.len(), 3);
        assert!(s.users_cursor.is_none());
    }

    #[test]
    fn incremental_sync_requires_an_unbroken_sequence() {
        let p = Pending::new("u", "c", "سلام");
        let delta = || Delta {
            reset: false,
            sequence: 4,
            events: vec![ack(&p)],
        };
        assert_eq!(delta().parse("c", 3).unwrap().sequence, 4);
        assert!(delta().parse("c", 2).is_none());
        assert!(delta().parse("x", 3).is_none());
        assert!(
            Delta {
                reset: true,
                ..delta()
            }
            .parse("c", 3)
            .is_none()
        );
        assert!(
            Delta {
                events: vec![],
                ..delta()
            }
            .parse("c", 3)
            .is_none()
        );
        assert!(
            Delta {
                events: vec![],
                ..delta()
            }
            .parse("c", 4)
            .unwrap()
            .messages
            .is_empty()
        );
    }
    #[test]
    fn private_and_read_only_rooms() {
        let snapshot:Snapshot=serde_json::from_value(json!({
            "me":{"id":"a","displayName":"QA"},"servers":[{"id":"s","name":"Server"}],
            "channels":[
                {"serverId":"s","name":"private","kind":"text","conversationId":"p","permissions":{"view":false}},
                {"serverId":"s","name":"news","kind":"text","conversationId":"n","permissions":{"view":true,"write":false}},
                {"serverId":"s","name":"voice","kind":"voice","conversationId":null,"permissions":{}}
            ],
            "dms":[{"id":"d","blocked":true,"user":{"id":"b","displayName":"Friend"}}]
        })).unwrap();
        let rooms = snapshot.rooms();
        assert_eq!(rooms.len(), 2);
        assert!(rooms.iter().all(|r| !r.writable));
        assert_eq!(rooms[0].id, "n");
        assert_eq!(rooms[1].id, "d");
    }
    #[test]
    fn recent_dms_follow_messages_and_ignore_late_replays() {
        let mut s: Snapshot = serde_json::from_value(json!({"dms":[
            {"id":"a","user":{}},{"id":"b","user":{},"lastMessageAt":3},{"id":"c","user":{},"lastMessageAt":5}
        ]})).unwrap();
        let mut rooms = s.rooms();
        assert_eq!(rooms[0].id, "c");
        s.record_dm(&mut rooms, "a", 4);
        assert_eq!(rooms[1].id, "a");
        s.record_dm(&mut rooms, "b", 6);
        s.record_dm(&mut rooms, "a", 2);
        assert_eq!(rooms[0].id, "b");
        assert_eq!(rooms[2].id, "a");
    }
    #[test]
    fn merge_orders_edits_deduplicates_and_isolates() {
        let p = Pending::new("u", "c", "سلام");
        let m = p.confirm(ack(&p)).unwrap();
        let mut rows = vec![m.clone()];
        let mut early = m.clone();
        early.sequence = 2;
        early.id = "early".into();
        let mut other = m.clone();
        other.conversation_id = "other".into();
        other.id = "other".into();
        let mut edit = m.clone();
        edit.content = "edited".into();
        merge(&mut rows, "c", vec![m, early, other, edit]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "early");
        assert_eq!(rows[1].content, "edited");
    }

    #[test]
    fn merge_matches_reference_across_prepend_append_interleave_and_edits() {
        fn naive_merge(rows: &mut Vec<Message>, room: &str, incoming: Vec<Message>) {
            for row in incoming.into_iter().filter(|m| m.conversation_id == room) {
                if let Some(old) = rows.iter_mut().find(|m| m.id == row.id) {
                    *old = row;
                } else {
                    rows.push(row);
                }
            }
            rows.sort_by_key(|m| m.sequence);
        }
        let make = |id: &str, room: &str, seq: u64, content: &str| Message {
            id: id.into(),
            conversation_id: room.into(),
            sequence: seq,
            content: content.into(),
            author: User::default(),
            created_at: seq as i64,
            deleted: false,
            reply_to: None,
            edited_at: None,
            mentions: vec![],
            attachments: vec![],
            reactions: vec![],
        };
        let scenarios: Vec<(Vec<Message>, Vec<Message>)> = vec![
            // Empty existing + unsorted incoming with duplicates
            (
                vec![],
                vec![
                    make("b", "c", 20, "v1"),
                    make("a", "c", 10, "a1"),
                    make("b", "c", 20, "v2"),
                    make("x", "other", 5, "ignored"),
                ],
            ),
            // Pagination prepend (all strictly earlier)
            (
                (100..150)
                    .map(|i| make(&format!("m{i}"), "c", i, "old"))
                    .collect(),
                (50..100)
                    .rev()
                    .map(|i| make(&format!("m{i}"), "c", i, "older"))
                    .collect(),
            ),
            // Live append (single message)
            (
                (1..20)
                    .map(|i| make(&format!("m{i}"), "c", i, "old"))
                    .collect(),
                vec![make("m20", "c", 20, "new")],
            ),
            // Single out-of-order insert + single in-place edit
            (
                vec![make("m1", "c", 10, "a"), make("m3", "c", 30, "c")],
                vec![make("m2", "c", 20, "b")],
            ),
            (
                vec![make("m1", "c", 10, "a"), make("m2", "c", 20, "b")],
                vec![make("m1", "c", 10, "a-edited")],
            ),
            // Interleaved batch with equal sequences (verifies stability) and edits
            (
                vec![
                    make("e1", "c", 10, "existing-10"),
                    make("e2", "c", 20, "existing-20"),
                    make("e3", "c", 30, "existing-30"),
                ],
                vec![
                    make("f1", "c", 10, "fresh-10"),
                    make("e2", "c", 20, "edited-20"),
                    make("f2", "c", 25, "fresh-25"),
                    make("f0", "c", 5, "fresh-5"),
                    make("f3", "c", 30, "fresh-30"),
                ],
            ),
            // Equal-sequence duplicate tie ordering (A, B, A must keep A first with latest payload)
            (
                vec![],
                vec![
                    make("a", "c", 1, "a-v1"),
                    make("b", "c", 1, "b-v1"),
                    make("a", "c", 1, "a-v2"),
                ],
            ),
            // Edge case: edit moves sequence out of order
            (
                vec![
                    make("a", "c", 10, "a"),
                    make("b", "c", 20, "b"),
                    make("c", "c", 30, "c"),
                ],
                vec![make("a", "c", 25, "a-moved"), make("d", "c", 15, "d")],
            ),
        ];

        for (i, (initial, incoming)) in scenarios.into_iter().enumerate() {
            let mut got = initial.clone();
            let mut expected = initial;
            merge(&mut got, "c", incoming.clone());
            naive_merge(&mut expected, "c", incoming);
            let got_view: Vec<_> = got
                .iter()
                .map(|m| (m.id.as_str(), m.sequence, m.content.as_str()))
                .collect();
            let expected_view: Vec<_> = expected
                .iter()
                .map(|m| (m.id.as_str(), m.sequence, m.content.as_str()))
                .collect();
            assert_eq!(got_view, expected_view, "scenario {i} mismatch");
        }
    }
}
