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

pub fn merge(rows: &mut Vec<Message>, room: &str, incoming: Vec<Message>) {
    for row in incoming.into_iter().filter(|m| m.conversation_id == room) {
        if let Some(old) = rows.iter_mut().find(|m| m.id == row.id) {
            *old = row
        } else {
            rows.push(row)
        }
    }
    rows.sort_by_key(|m| m.sequence);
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
}
