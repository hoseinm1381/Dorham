use super::*;
use call_ui::control;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;
use visual::label;

#[derive(Clone, Serialize, Deserialize)]
pub struct Edit {
    pub id: String,
    pub draft: String,
}

#[derive(Default)]
pub struct Chat {
    pub mention: messages::MentionPicker,
    pub browse: navigation::Browse,
    pub invites: HashMap<String, (std::time::Instant, serde_json::Value)>,
    pub queue: Vec<Pending>,
    pub replies: HashMap<String, String>,
    pub edits: HashMap<String, Edit>,
    pub synced: bool,
    sending: Option<String>,
    backoff: HashMap<String, (i64, u32)>,
    pub speak: bool,
}
fn expired(p: &Pending, now: i64) -> bool {
    p.created <= now - 86_400_000 || p.created > now + 5 * 60_000
}

impl Chat {
    pub fn has_file(&self, id: &str) -> bool {
        !id.is_empty() && self.queue.iter().any(|q| q.files.iter().any(|f| f == id))
    }
    // Never pass a blocked send in the same room. Other rooms stay usable.
    fn next(&self, now: i64) -> Option<usize> {
        if self.sending.is_some() || !self.synced {
            return None;
        }
        let mut rooms = HashSet::new();
        self.queue.iter().position(|p| {
            rooms.insert(&p.room)
                && p.failure.is_empty()
                && self.backoff.get(&p.id).is_none_or(|(t, _)| *t <= now)
        })
    }
}
impl Desktop {
    pub fn drive_outbox(&mut self, cx: &mut Context<Self>) {
        if self.me.is_none() || self.busy || self.chat.queue.is_empty() || self.route == "Offline" {
            return;
        }
        let now = vault::now();
        while let Some(ix) = self.chat.next(now) {
            let p = &mut self.chat.queue[ix];
            if expired(p, now) {
                p.failure = "Retry expired. Check the conversation before resending.".into();
            } else if p.sender != self.snapshot.me.id
                || !self.rooms.iter().any(|r| r.id == p.room && r.writable)
            {
                p.failure = "No longer able to send in this conversation.".into();
            } else if self.tx.send(Command::Send(p.clone())).is_ok() {
                self.chat.sending = Some(p.id.clone());
                cx.notify();
                return;
            } else {
                p.failure = "Could not start the delivery. Reopen Dorham.".into()
            }
            self.save_local(cx);
            cx.notify();
        }
    }
    pub fn send(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy
            || !self
                .rooms
                .iter()
                .any(|r| r.id == self.current && r.writable)
        {
            return;
        }
        let text = self.composer.read(cx).value();
        let editing = self.chat.edits.get(&self.current).cloned();
        if self.files.pending(&self.current) && editing.is_none() {
            self.error = "Finish or remove the attached files before sending.".into();
            cx.notify();
            return;
        }
        let files = if editing.is_none() {
            self.files
                .attachments(&self.current)
                .into_iter()
                .filter(|id| !self.chat.has_file(id))
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
        let call = &self.rt.call;
        let active = editing.is_none()
            && call.connected
            && !call.epoch.is_empty()
            && self
                .rooms
                .iter()
                .any(|r| r.id == self.current && !r.server.is_empty());
        let mut content = text.trim();
        let speak = editing.is_none()
            && !self.server.is_empty()
            && content
                .split_whitespace()
                .next()
                .is_some_and(|s| s.eq_ignore_ascii_case("/tts"));
        if speak {
            content = content[4..].trim()
        }
        if content.is_empty() && files.is_empty() {
            return;
        }
        if content.encode_utf16().count() > 4000 {
            self.error = "Messages can contain up to 4,000 characters.".into();
            cx.notify();
            return;
        }
        let Some(me) = &self.me else { return };
        let mut p = Pending::new(&me.id, &self.current, content);
        p.files = files;
        if let Some(e) = &editing {
            p.edit = Some(e.id.clone())
        } else {
            p.reply = self.chat.replies.remove(&self.current)
        }
        if active && (speak || self.chat.speak) {
            p.speech =
                Some(json!({"channelId":call.channel,"epoch":call.epoch,"sentAt":p.created}));
        }
        self.chat.edits.remove(&self.current);
        self.chat.queue.push(p);
        compose_text(
            &self.composer,
            editing
                .as_ref()
                .map(|e| e.draft.clone())
                .unwrap_or_default(),
            w,
            cx,
        );
        self.error.clear();
        // Keep the text in the editor unless the *whole* change is durable.
        if !self.persist_local(cx) {
            let p = self.chat.queue.pop().unwrap();
            if let Some(reply) = p.reply {
                self.chat.replies.insert(self.current.clone(), reply);
            }
            if let Some(old) = editing {
                self.chat.edits.insert(self.current.clone(), old);
            }
            compose_text(&self.composer, text.to_string(), w, cx);
        } else {
            self.drive_outbox(cx);
            self.feed_scroll_to_bottom()
        }
        cx.notify()
    }
    pub fn receipt(
        &mut self,
        p: Pending,
        response: Result<Message, String>,
        status: u16,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot.me.id != p.sender || self.chat.sending.as_ref() != Some(&p.id) {
            return;
        }
        self.chat.sending = None;
        let Some(ix) = self.chat.queue.iter().position(|q| q.id == p.id) else {
            return;
        };
        match response {
            Ok(m) => {
                if p.edit.is_none() && self.snapshot.dms.iter().any(|d| d.id == p.room) {
                    self.snapshot
                        .record_dm(&mut self.rooms, &p.room, m.created_at);
                    self.sound_cue("sent")
                }
                self.chat
                    .browse
                    .reads
                    .entry(p.room.clone())
                    .and_modify(|n| *n = (*n).max(m.sequence))
                    .or_insert(m.sequence);
                self.chat.queue.remove(ix);
                self.chat.backoff.remove(&p.id);
                self.files
                    .queue
                    .retain(|f| f.download || !p.files.contains(&f.remote));
                if self.current == p.room {
                    let prev_rows = self.rows.len();
                    let prev_header = self.feed_header_count();
                    merge(&mut self.rows, &p.room, vec![m]);
                    self.feed_sync_after_merge(prev_rows, prev_header, false);
                    self.fetch_invites();
                    self.fetch_thumbs();
                    if p.edit.is_none() {
                        self.feed_scroll_to_bottom()
                    }
                }
                #[cfg(feature = "loopback-test")]
                if self.exercised && self.current == p.room {
                    if std::env::var_os("DORHAM_FIXTURE_CHAT").is_some() {
                        self.fixture_chat(&p, _w, cx);
                    } else if p.text == "سلام از دورهم"
                        && let Some(path) = std::env::var_os("DORHAM_FIXTURE_FILE")
                    {
                        self.stage_files(&[path.into()], cx)
                    } else {
                        compose_text(&self.composer, "saved offline draft".into(), _w, cx)
                    }
                }
            }
            Err(e) => {
                let (_, tries) = *self.chat.backoff.get(&p.id).unwrap_or(&(0, 0));
                if matches!(status, 0 | 401 | 408 | 425 | 429 | 500..=599)
                    || (200..300).contains(&status) && tries < 3
                {
                    self.chat.backoff.insert(
                        p.id,
                        (
                            vault::now()
                                + ((2000i64 << tries.min(5)).max(if status == 429 {
                                    15000
                                } else {
                                    0
                                })),
                            tries + 1,
                        ),
                    );
                } else {
                    self.chat.queue[ix].failure = e
                }
            }
        }
        self.save_local(cx);
        self.drive_outbox(cx);
        cx.notify()
    }
    pub fn outbox(&self, cx: &Context<Self>) -> AnyElement {
        let mut d = div()
            .id("outbox")
            .max_h(px(100.))
            .flex_none()
            .overflow_y_scroll();
        for p in &self.chat.queue {
            if p.room != self.current && p.failure.is_empty() {
                continue;
            }
            let here = p.room == self.current;
            let sending = self.chat.sending.as_ref() == Some(&p.id);
            let retry = self.chat.backoff.contains_key(&p.id);
            let error = !p.failure.is_empty();
            let text = if error {
                p.failure.as_str()
            } else if sending {
                "Sending…"
            } else if retry {
                "Will retry"
            } else if !self.chat.synced {
                "Queued offline"
            } else {
                "Queued"
            };
            let summary = if p.text.is_empty() {
                format!("{} attached", p.files.len())
            } else {
                p.text.clone()
            };
            let room = self
                .rooms
                .iter()
                .find(|r| r.id == p.room)
                .map_or("Conversation", |r| r.title.as_str());
            let rid = p.room.clone();
            let id = p.id.clone();
            let id2 = id.clone();
            let q = p.text.clone();
            d =
                d.child(
                    div()
                        .id(format!("q-{}", p.id))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_4()
                        .py_1()
                        .child(label(text.to_string()).truncate().text_color(rgb(if error {
                            0xff8888
                        } else {
                            0x9ca6c8
                        })))
                        .child(
                            div()
                                .id("where")
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .child(if here {
                                    summary
                                } else {
                                    format!("{room}  ·  {summary}")
                                })
                                .when(!here && self.rooms.iter().any(|r| r.id == p.room), |x| {
                                    x.cursor_pointer().on_click(
                                        cx.listener(move |v, _, w, cx| v.open(rid.clone(), w, cx)),
                                    )
                                }),
                        )
                        .when(!sending, |x| {
                            x.when((error || retry) && !expired(p, vault::now()), |x| {
                                x.child(
                                    control("retry", "refresh-cw", "Retry delivery", false)
                                        .on_click(cx.listener(move |v, _, _, cx| {
                                            v.chat.backoff.remove(&id);
                                            if let Some(q) =
                                                v.chat.queue.iter_mut().find(|p| p.id == id)
                                            {
                                                q.failure.clear()
                                            }
                                            v.save_local(cx);
                                            v.drive_outbox(cx);
                                            cx.notify()
                                        })),
                                )
                            })
                            .when(!q.is_empty(), |x| {
                                x.child(control("copy", "copy", "Copy message", false).on_click(
                                    move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(q.clone()))
                                    },
                                ))
                            })
                            .child(
                                control("discard", "x", "Stop retrying this message", false)
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        if v.chat.sending.as_ref() != Some(&id2) {
                                            v.chat.backoff.remove(&id2);
                                            v.chat.queue.retain(|q| q.id != id2);
                                            v.save_local(cx);
                                            v.drive_outbox(cx);
                                            cx.notify();
                                        }
                                    })),
                            )
                        }),
                );
        }
        d.into_any_element()
    }
}
#[cfg(feature = "loopback-test")]
impl Desktop {
    pub fn fixture_file(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.route == "Local test"
            && self.exercised
            && !self.files.attachments(&self.current).is_empty()
            && self.chat.queue.is_empty()
            && std::env::var_os("DORHAM_FIXTURE_FILE").is_some()
        {
            compose_text(&self.composer, "Image fixture".into(), w, cx);
            self.send(w, cx);
        }
    }
    pub fn test_restart(
        &mut self,
        root: std::ffi::OsString,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dir = std::path::PathBuf::from(root);
        if dir.join("offline-ok").exists() {
            return;
        }
        for msg in ["Queued while offline", "Second\nline"] {
            compose_text(&self.composer, msg.into(), w, cx);
            self.send(w, cx);
        }
        compose_text(&self.composer, "saved offline draft".into(), w, cx);
        if self.chat.queue.len() == 2 && self.persist_local(cx) {
            let _ = std::fs::write(dir.join("offline-ok"), b"restored");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{Chat, Pending, expired};
    #[test]
    fn offline_replay_boundaries_and_room_order() {
        let mut a = Pending::new("one", "room", "one");
        assert!(!expired(&a, a.created + 86399999));
        assert!(expired(&a, a.created + 86400000));
        a.failure = "Attachment expired".into();
        let mut q = Chat {
            queue: vec![
                a,
                Pending::new("one", "room", "two"),
                Pending::new("one", "other", "three"),
            ],
            ..Default::default()
        };
        assert_eq!(q.next(0), None);
        q.synced = true;
        assert_eq!(q.next(0), Some(2));
        q.queue[0].failure.clear();
        assert_eq!(q.next(0), Some(0));
        q.sending = Some(q.queue[0].id.clone());
        assert_eq!(q.next(0), None);
    }
}
