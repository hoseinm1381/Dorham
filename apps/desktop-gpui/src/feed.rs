//! Active conversation message history and virtualized GPUI list state.
use crate::model::{Message, merge};
use gpui::{ListAlignment, ListOffset, ListState, px};

pub struct Feed {
    pub rows: Vec<Message>,
    pub more: bool,
    pub loading: bool,
    pub list: ListState,
}

impl Feed {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            more: false,
            loading: false,
            list: ListState::new(0, ListAlignment::Bottom, px(400.)),
        }
    }

    pub fn header_count(&self, has_room: bool, has_error: bool) -> usize {
        usize::from(
            self.more
                || (!self.loading && !has_error && has_room)
                || (self.rows.is_empty() && (!has_room || self.loading)),
        )
    }

    pub fn item_count(&self, has_room: bool, has_error: bool) -> usize {
        self.header_count(has_room, has_error) + self.rows.len()
    }

    pub fn ensure_synced(&self, has_room: bool, has_error: bool) {
        let expected = self.item_count(has_room, has_error);
        if self.list.item_count() != expected {
            self.list.reset(expected);
        }
    }

    pub fn at_bottom(&self) -> bool {
        let count = self.list.item_count();
        if count == 0 {
            return true;
        }
        self.list.is_scrolled_to_end().unwrap_or_else(|| {
            self.list
                .item_is_below_viewport(count - 1)
                .map_or(true, |below| !below)
        })
    }

    pub fn scroll_to_bottom(&self) {
        self.list.scroll_to_end();
    }

    pub fn remeasure(&self) {
        self.list.remeasure();
    }

    pub fn reset(&mut self, has_room: bool, has_error: bool) {
        self.list = ListState::new(
            self.item_count(has_room, has_error),
            ListAlignment::Bottom,
            px(400.),
        );
        self.list.scroll_to_end();
    }

    pub fn clear(&mut self, loading: bool, has_room: bool, has_error: bool) {
        self.rows.clear();
        self.more = false;
        self.loading = loading;
        self.reset(has_room, has_error);
    }

    pub fn restore(&mut self, rows: Vec<Message>, has_more: bool, has_room: bool, has_error: bool) {
        self.rows = rows;
        self.more = has_more;
        self.loading = false;
        self.reset(has_room, has_error);
    }

    pub fn merge_rows(
        &mut self,
        room: &str,
        incoming: Vec<Message>,
        older: bool,
        has_room: bool,
        has_error: bool,
    ) {
        let prev_rows = self.rows.len();
        let prev_header = self.header_count(has_room, has_error);
        merge(&mut self.rows, room, incoming);
        self.sync_after_merge(prev_rows, prev_header, older, has_room, has_error);
    }

    pub fn sync_after_merge(
        &mut self,
        prev_rows: usize,
        prev_header: usize,
        older: bool,
        has_room: bool,
        has_error: bool,
    ) {
        let new_header = self.header_count(has_room, has_error);
        let new_total = new_header + self.rows.len();
        let old_total = self.list.item_count();
        if older {
            let added = self.rows.len().saturating_sub(prev_rows);
            if added > 0 && old_total == prev_header + prev_rows {
                self.list.splice(0..prev_header, new_header + added);
            } else {
                self.list.reset(new_total);
            }
        } else if prev_header == new_header && old_total == prev_header + prev_rows {
            if self.rows.len() > prev_rows {
                self.list
                    .splice(old_total..old_total, self.rows.len() - prev_rows);
            } else {
                self.list.remeasure();
            }
        } else {
            self.list.reset(new_total);
        }
    }

    pub fn jump_to(&self, id: &str, has_room: bool, has_error: bool) -> bool {
        let Some(index) = self.rows.iter().position(|m| m.id == id) else {
            return false;
        };
        self.list.scroll_to(ListOffset {
            item_ix: index + self.header_count(has_room, has_error),
            offset_in_item: px(0.),
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Feed;
    use crate::model::{Message, User};

    fn msg(id: &str, seq: u64, content: &str) -> Message {
        Message {
            id: id.into(),
            conversation_id: "c".into(),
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
        }
    }

    #[test]
    fn feed_tracks_header_and_item_counts_across_prepend_append_and_edit() {
        let mut feed = Feed::new();
        assert_eq!(feed.header_count(false, false), 1);
        feed.restore(
            vec![msg("m2", 2, "two"), msg("m3", 3, "three")],
            true,
            true,
            false,
        );
        assert_eq!(feed.list.item_count(), 3); // 1 header ("Earlier messages") + 2 rows

        // Prepend an older page and clear `more` -> header remains 1 (Room intro).
        let prev_rows = feed.rows.len();
        let prev_header = feed.header_count(true, false);
        feed.more = false;
        crate::model::merge(&mut feed.rows, "c", vec![msg("m1", 1, "one")]);
        feed.sync_after_merge(prev_rows, prev_header, true, true, false);
        assert_eq!(feed.rows.len(), 3);
        assert_eq!(feed.list.item_count(), 4);

        // Append a new live message.
        feed.merge_rows("c", vec![msg("m4", 4, "four")], false, true, false);
        assert_eq!(feed.rows.len(), 4);
        assert_eq!(feed.list.item_count(), 5);

        // Edit in-place keeps item count identical.
        feed.merge_rows("c", vec![msg("m2", 2, "two-edited")], false, true, false);
        assert_eq!(feed.rows.len(), 4);
        assert_eq!(feed.rows[1].content, "two-edited");
        assert_eq!(feed.list.item_count(), 5);

        assert!(feed.jump_to("m3", true, false));
        assert!(!feed.jump_to("missing", true, false));
    }
}
