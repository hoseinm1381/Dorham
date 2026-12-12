use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    #[serde(default)]
    pub status: String,
    pub id: String,
    pub display_name: String,
}
#[derive(Deserialize)]
pub struct Server {
    pub id: String,
    pub name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub server_id: String,
    pub name: String,
    pub conversation_id: Option<String>,
    pub kind: String,
    pub permissions: Value,
}
#[derive(Deserialize)]
pub struct Dm {
    pub id: String,
    pub user: User,
    #[serde(default)]
    pub blocked: bool,
}
#[derive(Deserialize)]
pub struct Snapshot {
    pub me: User,
    pub servers: Vec<Server>,
    pub channels: Vec<Channel>,
    pub dms: Vec<Dm>,
}
#[derive(Clone)]
pub struct Room {
    pub server: String,
    pub voice: bool,
    pub group: String,
    pub title: String,
    pub id: String,
    pub writable: bool,
}
impl Snapshot {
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
        for dm in &self.dms {
            out.push(Room {
                server: String::new(),
                voice: false,
                group: "Direct messages".into(),
                title: dm.user.display_name.clone(),
                id: dm.id.clone(),
                writable: !dm.blocked,
            });
        }
        out
    }
}
#[derive(Deserialize)]
pub struct Member {
    pub user: User,
    pub role: String,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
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
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub sequence: u64,
    pub messages: Vec<Message>,
    pub has_more: bool,
}
#[derive(Deserialize)]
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
#[derive(Clone)]
pub struct Pending {
    pub id: String,
    pub room: String,
    pub text: String,
    pub sender: String,
}
impl Pending {
    pub fn new(sender: &str, room: &str, text: &str) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            room: room.into(),
            text: text.trim().into(),
            sender: sender.into(),
        }
    }
    pub fn body(&self) -> Value {
        json!({"requestId":self.id,"conversationId":self.room,"content":self.text})
    }
    pub fn confirm(&self, event: Value) -> Result<Message, String> {
        let invalid = || "Delivery unconfirmed. Retry safely.".to_string();
        let m: Message = serde_json::from_value(event["payload"].clone()).map_err(|_| invalid())?;
        if event["kind"] != "message"
            || event["conversationId"] != self.room
            || event.get("requestId").is_some_and(|id| id != &self.id)
            || event["sequence"] != m.sequence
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
