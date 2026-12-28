use super::*;
use call_ui::control;
use gpui_component::tooltip::Tooltip;
use navigation::View;
use std::ops::Range;
use visual::{icon, label};
use widgets::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowAction {
    Reply,
    React,
    Edit,
    Reactions,
    Copy,
    Link,
    Flag,
    ClearFlag,
    Pin,
    Unpin,
    Delete,
}
impl RowAction {
    fn label(self) -> (&'static str, &'static str, &'static str) {
        use RowAction::*;
        match self {
            Reply => ("reply", "reply", "Reply to message"),
            React => ("reaction", "face-slightly-smiling-plus", "Add reaction"),
            Edit => ("edit", "pencil", "Edit message"),
            Reactions => ("reactors", "users", "Reactions"),
            Copy => ("copy", "copy", "Copy message text"),
            Link => ("copy-link", "link", "Copy message link"),
            Flag => ("flag", "bookmark", "Mark unread"),
            ClearFlag => ("flag", "bookmark", "Clear unread marker"),
            Pin => ("pin", "pin", "Pin message"),
            Unpin => ("pin", "pin-off", "Unpin"),
            Delete => ("remove", "trash", "Delete message"),
        }
    }
    fn group(self) -> u8 {
        match self {
            Self::Reply | Self::React | Self::Edit | Self::Reactions => 0,
            Self::Delete => 2,
            _ => 1,
        }
    }
}
#[derive(Default)]
struct RowOptions {
    writable: bool,
    own: bool,
    moderate: bool,
    direct: bool,
    text: bool,
    linked: bool,
    reactions: bool,
    flagged: bool,
    pinned: bool,
}
impl RowOptions {
    fn actions(&self) -> Vec<RowAction> {
        use RowAction::*;
        let mut rows = Vec::new();
        if self.writable {
            rows.extend([Reply, React]);
            if self.own && self.text {
                rows.push(Edit);
            }
        }
        if self.reactions {
            rows.push(Reactions);
        }
        if self.text {
            rows.push(Copy);
        }
        if self.linked {
            rows.push(Link);
        }
        rows.push(if self.flagged { ClearFlag } else { Flag });
        if self.writable {
            if self.direct || self.moderate {
                rows.push(if self.pinned { Unpin } else { Pin });
            }
            if self.own || self.moderate {
                rows.push(Delete);
            }
        }
        rows
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Message(String, String),
    Channel(String, String),
    Invite(String),
    Url(String),
}
// Byte ranges let us protect entire URLs before emoji substitution and preserve
// the original content for the clipboard and server-issued mention identities.
fn url_spans(s: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    if !s.as_bytes().iter().any(|b| matches!(b, b'h' | b'H')) {
        return spans;
    }
    let lower = s.to_ascii_lowercase();
    let mut pos = 0;
    while let Some(n) = lower[pos..].find("http") {
        let start = pos + n;
        pos = start + 4;
        if !lower[start..].starts_with("https://") && !lower[start..].starts_with("http://") {
            continue;
        }
        let length = s[start..]
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '\x60'))
            .unwrap_or(s.len() - start);
        pos = start + length;
        spans.push(start..pos);
    }
    spans
}
fn trimmed_url(mut raw: &str) -> &str {
    // Drop unmatched closing punctuation without damaging balanced paths,
    // bracketed IPv6 addresses, or Persian and Arabic prose after a link.
    let mut parens = 0i32;
    let mut brackets = 0i32;
    let mut braces = 0i32;
    for c in raw.bytes() {
        match c {
            b'(' => parens += 1,
            b')' => parens -= 1,
            b'[' => brackets += 1,
            b']' => brackets -= 1,
            b'{' => braces += 1,
            b'}' => braces -= 1,
            _ => {}
        }
    }
    while let Some(c) = raw.chars().next_back() {
        match c {
            '.' | ',' | '!' | '?' | ';' | ':' | '،' | '؛' | '؟' | '۔' | '…' | '»' | '”' | '’' =>
                {}
            ')' if parens < 0 => parens += 1,
            ']' if brackets < 0 => brackets += 1,
            '}' if braces < 0 => braces += 1,
            _ => break,
        }
        raw = &raw[..raw.len() - c.len_utf8()];
    }
    raw
}
fn split_links(s: &str, origin: &str) -> Vec<(Range<usize>, Link)> {
    let mut out = vec![];
    let spans = url_spans(s);
    if spans.is_empty() {
        return out;
    }
    let app_origin = url::Url::parse(origin).ok().map(|u| u.origin());
    for candidate in spans {
        let start = candidate.start;
        let raw = trimmed_url(&s[candidate]);
        let pos = start + raw.len();
        if raw.chars().any(|c| c.is_control() || matches!(c,'\\'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200e}'|'\u{200f}')) {
            continue;
        }
        let Ok(url) = url::Url::parse(raw) else {
            continue;
        };
        if !url.has_host() || url.password().is_some() || !url.username().is_empty() {
            continue;
        }
        if app_origin.as_ref() == Some(&url.origin()) && url.path() == "/" {
            let mut query = HashMap::new();
            let unique = url.query_pairs().all(|(k, v)| {
                !matches!(
                    k.as_ref(),
                    "invite" | "conversation" | "message" | "server" | "channel"
                ) || query.insert(k, v).is_none()
            });
            if unique {
                if let Some(code) = query.get("invite")
                    && safe_key(code)
                    && code.len() >= 10
                {
                    out.push((start..pos, Link::Invite(code.to_string())));
                    continue;
                }
                if let (Some(a), Some(b)) = (query.get("conversation"), query.get("message"))
                    && safe_key(a)
                    && safe_key(b)
                {
                    out.push((start..pos, Link::Message(a.to_string(), b.to_string())));
                    continue;
                }
                if let (Some(a), Some(b)) = (query.get("server"), query.get("channel"))
                    && safe_key(a)
                    && safe_key(b)
                    && a.len() <= 80
                    && b.len() <= 80
                {
                    out.push((start..pos, Link::Channel(a.to_string(), b.to_string())));
                    continue;
                }
            }
        }
        if url.scheme() == "https" {
            out.push((start..pos, Link::Url(url.into())))
        }
    }
    out
}
fn protected_ranges(text: &str) -> Vec<Range<usize>> {
    let mut protected = url_spans(text);
    let mut ticks = text.match_indices('\x60').map(|(pos, _)| pos);
    while let Some(start) = ticks.next() {
        let end = ticks.next().map_or(text.len(), |i| i + 1);
        protected.push(start..end)
    }
    protected
}
fn mention_start(s: &str, at: usize, protected: &[Range<usize>]) -> bool {
    !s[..at]
        .chars()
        .next_back()
        .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '/' | '@' | '\\'))
        && !protected.iter().any(|range| range.contains(&at))
}
fn query_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '\u{200c}')
}
fn username_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}
fn mention(s: &str, at: usize) -> Option<(&str, usize)> {
    let before = s.get(..at)?;
    let (left, name) = before.rsplit_once('@')?;
    if name.chars().count() > 48
        || !name.chars().all(query_char)
        || !mention_start(s, left.len(), &protected_ranges(s))
    {
        return None;
    }
    Some((name, left.len()))
}
fn mention_ranges(text: &str, protected: &[Range<usize>]) -> Vec<Range<usize>> {
    text.match_indices('@')
        .filter_map(|(start, _)| {
            if !mention_start(text, start, protected) {
                return None;
            }
            let n = text[start + 1..]
                .bytes()
                .take_while(|c| username_char(*c))
                .count();
            let end = start + 1 + n;
            ((3..=32).contains(&n)
                && !text[end..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric))
            .then_some(start..end)
        })
        .collect()
}
fn search_name(s: &str) -> String {
    norm(s)
        .chars()
        .filter_map(|c| match c {
            '\u{064b}'..='\u{065f}' | '\u{0670}' | '\u{0640}' | '\u{200c}' | '\u{200d}' => None,
            '۰'..='۹' | '٠'..='٩' => char::from_digit(c as u32 & 0xf, 10),
            _ if c.is_whitespace() => None,
            _ => Some(c),
        })
        .collect()
}
fn replace_mention(mut text: String, at: usize, name: &str) -> Option<(String, u32, u32)> {
    let (_, start) = mention(&text, at)?;
    let tail = text[at..]
        .chars()
        .take_while(|c| query_char(*c))
        .map(char::len_utf8)
        .sum::<usize>();
    let token = format!("@{name} ");
    text.replace_range(start..at + tail, &token);
    if text.encode_utf16().count() > 4000 {
        return None;
    }
    let left = &text[..start + token.len()];
    let line = left.matches('\n').count();
    // GPUI positions count characters, whereas the transport limit counts UTF-16.
    let col = left.rsplit('\n').next().unwrap_or_default().chars().count();
    Some((text, line as u32, col as u32))
}

fn overlaps(range: &Range<usize>, protected: &[Range<usize>]) -> bool {
    protected
        .iter()
        .any(|r| r.start < range.end && range.start < r.end)
}
fn shared_message_link(origin: &str, room: &str, id: &str) -> Option<String> {
    if !safe_key(room) || !safe_key(id) {
        return None;
    }
    let app = url::Url::parse(origin).ok()?;
    if !matches!(app.scheme(), "https" | "http")
        || app.host().is_none()
        || !app.username().is_empty()
        || app.password().is_some()
    {
        return None;
    }
    Some(format!(
        "{}/?conversation={}&message={}",
        app.origin().ascii_serialization(),
        encoded(room),
        encoded(id)
    ))
}

fn paragraph_rtl(line: &str, offset: usize, skip: &[Range<usize>]) -> bool {
    line.char_indices().find(|(i,c)|c.is_alphabetic() && !skip.iter().any(|r|r.contains(&(offset+*i))))
        .is_some_and(|(_,c)|matches!(c,'\u{0590}'..='\u{08ff}'|'\u{fb1d}'..='\u{fdff}'|'\u{fe70}'..='\u{feff}'))
}
#[derive(Default)]
pub struct MentionPicker {
    key: Option<u64>,
    index: usize,
    dismissed: bool,
}
struct Suggestions<'a> {
    choices: Vec<&'a User>,
    selected: usize,
    key: u64,
}
impl Desktop {
    fn mentions_for_input(&self, cx: &Context<Self>) -> Option<Suggestions<'_>> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let ed = self.composer.read(cx);
        if self.server.is_empty() || ed.is_composing() || !ed.selected_range().is_empty() {
            return None;
        }
        let text = ed.value();
        let at = ed.cursor();
        let (prefix, _) = mention(&text, at)?;
        if !self
            .rooms
            .iter()
            .any(|r| r.id == self.current && r.server == self.server && r.writable)
        {
            return None;
        }
        let mut hash = DefaultHasher::new();
        (&self.current, &*text, at).hash(&mut hash);
        let key = hash.finish();
        let state = &self.chat.mention;
        if state.key == Some(key) && state.dismissed {
            return None;
        }
        let term = search_name(prefix);
        let mut choices = self
            .members
            .iter()
            .filter(|m| !m.user.deleted && m.details["banned"] != true)
            .map(|m| &m.user)
            .filter(|u| {
                (3..=32).contains(&u.username.len())
                    && u.username.bytes().all(username_char)
                    && !self.snapshot.blocked_users.iter().any(|b| b.id == u.id)
                    && (term.is_empty()
                        || search_name(&u.username).contains(&term)
                        || search_name(&u.display_name).contains(&term))
            })
            .collect::<Vec<_>>();
        choices.sort_by_cached_key(|u| u.username.to_ascii_lowercase());
        choices.truncate(8);
        if choices.is_empty() {
            return None;
        }
        let selected = if state.key == Some(key) {
            state.index.min(choices.len() - 1)
        } else {
            0
        };
        Some(Suggestions {
            choices,
            selected,
            key,
        })
    }
    fn choose_member(&mut self, key: u64, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self
            .mentions_for_input(cx)
            .is_some_and(|s| s.key == key && s.choices.iter().any(|u| u.username == name))
        {
            return;
        }
        let ed = self.composer.read(cx);
        let Some((text, row, col)) = replace_mention(ed.value().to_string(), ed.cursor(), name)
        else {
            self.error = self
                .tr("Messages must be 4,000 characters or fewer.")
                .into();
            cx.notify();
            return;
        };
        self.chat.mention = MentionPicker::default();
        compose_text(&self.composer, text, w, cx);
        self.composer.update(cx, |e, cx| {
            e.set_cursor_position(gpui_component::input::Position::new(row, col), w, cx);
            e.focus(w, cx)
        });
        self.composing(w, cx);
        cx.notify();
    }
    pub fn mention_shortcut(
        &mut self,
        ev: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = &ev.keystroke;
        if !self.composer.read(cx).focus_handle(cx).is_focused(w)
            || self.rt.prompt.is_some()
            || self.picker_open()
            || self.files.viewer.is_some()
            || self.files.open
            || self.panel.active()
            || self.chat.browse.page.is_some()
            || key.modifiers.control
            || key.modifiers.alt
            || key.modifiers.platform
            || key.modifiers.shift
        {
            return false;
        }
        if !matches!(key.key.as_str(), "enter" | "tab" | "up" | "down" | "escape") {
            self.chat.mention = MentionPicker::default();
            return false;
        }
        let Some(s) = self.mentions_for_input(cx) else {
            return false;
        };
        let count = s.choices.len();
        if matches!(key.key.as_str(), "enter" | "tab") {
            let name = s.choices[s.selected].username.clone();
            self.choose_member(s.key, &name, w, cx);
        } else {
            let index = match key.key.as_str() {
                "up" => (s.selected + count - 1) % count,
                "down" => (s.selected + 1) % count,
                _ => 0,
            };
            self.chat.mention = MentionPicker {
                key: Some(s.key),
                index,
                dismissed: key.key == "escape",
            };
            cx.notify()
        }
        true
    }
    fn follow_link(&mut self, link: &Link, w: &mut Window, cx: &mut Context<Self>) {
        match link {
            Link::Url(url) => cx.open_url(url),
            Link::Channel(server, channel) => {
                if let Some(room) = self
                    .rooms
                    .iter()
                    .find(|r| &r.channel == channel && &r.server == server)
                {
                    self.open(room.id.clone(), w, cx)
                } else {
                    self.error = self.tr("You don’t have access to that channel.").into();
                    cx.notify()
                }
            }
            Link::Message(room, id) => self.open_message_link(room, id, w, cx),
            Link::Invite(code) => {
                self.show_invite(code, w, cx);
            }
        }
    }
    fn rich_fragment(
        &self,
        m: &Message,
        part: Range<usize>,
        links: &[(Range<usize>, Link)],
        tags: &[Range<usize>],
        cx: &Context<Self>,
    ) -> AnyElement {
        let text = &m.content[part.clone()];
        if links.is_empty() && tags.is_empty() {
            return text.to_owned().into_any_element();
        }
        let light = self.palette().light;
        let idx = part.start;
        let mut styles = vec![];
        let mut ranges = vec![];
        let mut targets = vec![];
        for (r, link) in links {
            if r.start < idx || r.end > part.end {
                continue;
            }
            let r = r.start - idx..r.end - idx;
            styles.push((
                r.clone(),
                HighlightStyle {
                    color: Some(rgb(if light { 0x005cab } else { 0x75baff }).into()),
                    ..Default::default()
                },
            ));
            ranges.push(r);
            targets.push(link.clone());
        }
        for r in tags {
            if r.start < idx || r.end > part.end {
                continue;
            }
            let pos = r.start - idx;
            let end = r.end - idx;
            if let Some(user) = m.mentions.iter().find(|val| {
                val["username"]
                    .as_str()
                    .is_some_and(|u| u.eq_ignore_ascii_case(&text[pos + 1..end]))
            }) {
                let me = user["userId"] == self.snapshot.me.id;
                styles.push((
                    pos..end,
                    HighlightStyle {
                        color: Some(
                            rgb(if light {
                                0x32368b
                            } else if me {
                                0xd7d8ff
                            } else {
                                0xb3b4ff
                            })
                            .into(),
                        ),
                        background_color: Some(rgb(if light { 0xe3e4ff } else { 0x393865 }).into()),
                        ..Default::default()
                    },
                ))
            }
        }
        if styles.is_empty() {
            return text.to_string().into_any_element();
        }
        styles.sort_by_key(|(r, _)| r.start);
        let styled = StyledText::new(text.to_string()).with_highlights(styles);
        if ranges.is_empty() {
            return styled.into_any_element();
        }
        let weak = cx.entity().downgrade();
        InteractiveText::new(("rich", idx), styled)
            .on_click(ranges, move |n, w, cx| {
                let _ = weak.update(cx, |v, cx| v.follow_link(&targets[n], w, cx));
            })
            .into_any_element()
    }
    fn rich(&self, m: &Message, cx: &Context<Self>) -> Div {
        let text = &m.content;
        let links = split_links(text, &self.origin);
        let mut spans = self.emoji_runs(text);
        let protected = if spans.is_empty() && m.mentions.is_empty() {
            vec![]
        } else {
            protected_ranges(text)
        };
        let tags = if m.mentions.is_empty() {
            vec![]
        } else {
            mention_ranges(text, &protected)
        };
        spans.retain(|(range, _)| !overlaps(range, &protected));
        let single = spans.len() == 1 && text.trim() == &text[spans[0].0.clone()];
        let size = if single { 66. } else { 22. };
        let mut inline = Vec::new();
        for (r, e) in spans {
            let tile = e
                .map(|e| e.render(size))
                .or_else(|| self.custom_emoji(&text[r.clone()], size));
            if let Some(tile) = tile {
                if single {
                    return row().child(tile);
                }
                inline.push((r, tile));
            }
        }
        // Replace a recognized invitation only once its preview is ready. A
        // missing or expired preview still leaves the original link available.
        let mut cards = 0;
        for (r, link) in &links {
            if let Link::Invite(code) = link
                && cards < 4
                && let Some(card) = self.invite_card(code, cx)
            {
                inline.push((
                    r.clone(),
                    div()
                        .id(("invite", r.start))
                        .min_w_0()
                        .child(card)
                        .into_any_element(),
                ));
                cards += 1;
            }
        }
        inline.sort_by_key(|(r, _)| r.start);
        let mut skip = inline.iter().map(|(r, _)| r.clone()).collect::<Vec<_>>();
        skip.extend(tags.iter().cloned());
        skip.extend(links.iter().map(|(r, _)| r.clone()));
        let mut inline = inline.into_iter().peekable();
        let fragment = |range| self.rich_fragment(m, range, &links, &tags, cx);
        let mut block = column().gap_0().w_full();
        let mut start = 0;
        // Choose direction per paragraph. Bound the number of layout elements
        // on pasted logs while keeping every remaining newline in the last run.
        for line in text.splitn(128, '\n') {
            let end = start + line.len();
            let rtl = paragraph_rtl(line, start, &skip);
            let d = div().w_full().min_w_0().when(rtl, |d| d.text_right());
            if line.is_empty() {
                block = block.child(d.h(px(20.)));
            } else if inline.peek().is_none_or(|(r, _)| r.start >= end) {
                block = block.child(d.child(fragment(start..end)));
            } else {
                let mut parts = row()
                    .gap(px(2.))
                    .min_w_0()
                    .flex_wrap()
                    .when(rtl, |x| x.flex_row_reverse());
                let mut pos = start;
                while inline.peek().is_some_and(|(r, _)| r.start < end) {
                    let Some((r, tile)) = inline.next() else {
                        break;
                    };
                    if pos < r.start {
                        parts = parts.child(div().min_w_0().child(fragment(pos..r.start)));
                    }
                    parts = parts.child(tile);
                    pos = r.end;
                }
                if pos < end {
                    parts = parts.child(div().min_w_0().child(fragment(pos..end)))
                }
                block = block.child(d.child(parts));
            }
            start = end + 1;
        }
        block
    }
    fn current_author<'a>(&'a self, m: &'a Message) -> &'a User {
        if m.author.deleted || m.author.id.is_empty() {
            return &m.author;
        }
        if self.snapshot.me.id == m.author.id {
            return &self.snapshot.me;
        }
        self.members
            .iter()
            .map(|member| &member.user)
            .chain(self.snapshot.users.iter())
            .chain(self.snapshot.dms.iter().map(|dm| &dm.user))
            .find(|u| u.id == m.author.id)
            .unwrap_or(&m.author)
    }
    pub(crate) fn message_for_action(&self, id: &str, write: bool) -> Option<&Message> {
        if !self
            .rooms
            .iter()
            .any(|r| r.id == self.current && (!write || r.writable))
        {
            return None;
        }
        self.feed
            .rows
            .iter()
            .find(|m| !m.deleted && m.id == id && m.conversation_id == self.current)
    }
    fn copy_from_row(&self, id: &str, link: bool, cx: &mut Context<Self>) {
        let Some(m) = self.message_for_action(id, false) else {
            return;
        };
        let text = if link {
            let Some(url) = shared_message_link(&self.origin, &m.conversation_id, &m.id) else {
                return;
            };
            url
        } else {
            m.content.clone()
        };
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text))
        }
    }
    pub fn message_row(&self, m: &Message, grouped: bool, cx: &Context<Self>) -> Stateful<Div> {
        let palette = self.palette();
        let legacy = self.legacy;
        let mine = self.snapshot.me.id == m.author.id;
        let author = self.current_author(m);
        let person = |id: &'static str| {
            if author.deleted {
                div().id(id)
            } else {
                self.person_button(author, id, cx)
            }
        };
        let highlighted = (self.chat.browse.page == Some(View::Actions)
            && self
                .chat
                .browse
                .target
                .as_ref()
                .is_some_and(|t| t.id == m.id))
            || self
                .chat
                .browse
                .highlighted
                .as_ref()
                .is_some_and(|(key, _)| key == &m.id);
        let mention = !m.deleted
            && m.mentions
                .iter()
                .any(|v| v["userId"] == self.snapshot.me.id);
        let writable = self
            .rooms
            .iter()
            .any(|r| r.id == self.current && r.id == m.conversation_id && r.writable);
        let mut msg = column()
            .gap_1()
            .flex_1()
            .when(grouped, |d| d.py(px(1.)))
            .when(!grouped, |d| d.pt_2().pb_1());
        if let Some(target) = m.reply_to.as_ref().filter(|_| !m.deleted) {
            let found = self.feed.rows.iter().find(|r| &r.id == target);
            let id = target.clone();
            msg = msg.child(
                row()
                    .id("reply-ref")
                    .min_w_0()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(rgb(palette.muted))
                    .child(icon("corner-up-left", 14., palette.muted))
                    .child(
                        div().min_w_0().flex_1().truncate().child(
                            found
                                .map(|v| {
                                    format!(
                                        "{}   {}",
                                        self.current_author(v).display_name,
                                        summary(v)
                                    )
                                })
                                .unwrap_or_else(|| self.tr("Earlier message").into()),
                        ),
                    )
                    .hover(move |d| d.text_color(rgb(palette.text)))
                    .on_click(cx.listener(move |v, _, w, cx| v.jump_message(&id, w, cx))),
            );
        }
        if !grouped {
            msg = msg.child(
                row()
                    .child(
                        person("author-name")
                            .min_w_0()
                            .truncate()
                            .when(!author.deleted, |d| d.hover(|d| d.underline()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(match (palette.light, mine) {
                                (true, true) => 0x5341b7,
                                (true, false) => 0x006a61,
                                (false, true) => 0x9c92ff,
                                (false, false) => 0x6adcc2,
                            }))
                            .child(author.display_name.clone()),
                    )
                    .when(!author.deleted, |d| d.child(self.ping_badge(&author.id)))
                    .child(
                        label(time_label(m.created_at))
                            .text_color(rgb(palette.muted))
                            .font_weight(FontWeight::NORMAL)
                            .text_size(px(12.)),
                    )
                    .when(m.edited_at.is_some() && !m.deleted, |d| {
                        d.child(
                            label(self.tr("(edited)"))
                                .text_color(rgb(palette.muted))
                                .font_weight(FontWeight::NORMAL),
                        )
                    })
                    .when(self.chat.browse.pin_ids.contains(&m.id), |d| {
                        d.child(icon("pin", 13., 0x98a0ba))
                    }),
            );
        }
        if m.deleted {
            msg = msg.child(muted(self.tr("Message deleted")).text_color(rgb(palette.muted)))
        } else {
            if grouped && self.chat.browse.pin_ids.contains(&m.id) {
                msg = msg.child(icon("pin", 13., 0x98a0ba));
            }
            if !m.content.is_empty() {
                msg = msg.child(self.rich(m, cx));
                if grouped && m.edited_at.is_some() {
                    msg = msg.child(
                        label(self.tr("(edited)"))
                            .text_color(rgb(palette.muted))
                            .font_weight(FontWeight::NORMAL),
                    )
                }
            }
            if let Some((until, n)) = self.speech.progress.get(&m.id)
                && *until > vault::now()
            {
                msg = msg.child(label(format!("Preparing speech · {n}%")))
            }
            for file in &m.attachments {
                msg = msg.child(
                    div()
                        .id(format!("attachment-{}", file["id"]))
                        .child(self.attachment(file, cx)),
                )
            }
            let mut reactions = row().flex_wrap().gap_1();
            for (ix, reaction) in m.reactions.iter().enumerate() {
                let key = reaction["emoji"].as_str().unwrap_or_default().to_owned();
                let people = self.reactors(reaction);
                let active = reaction["userIds"]
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|id| id == &self.snapshot.me.id));
                let id = m.id.clone();
                reactions = reactions.child(
                    row()
                        .id(("reaction", ix))
                        .gap_1()
                        .px_2()
                        .py_1()
                        .rounded_lg()
                        .text_size(px(12.))
                        .text_color(rgb(palette.text))
                        .bg(rgb(match (palette.light, active) {
                            (true, true) => 0xe3e4ff,
                            (true, false) => palette.panel,
                            (false, true) => 0x343760,
                            (false, false) => 0x292b33,
                        }))
                        .border_1()
                        .border_color(rgb(if active { 0x656ce4 } else { palette.border }))
                        .hover(|d| d.border_color(rgb(0x858ab8)))
                        .child(self.reaction_image(&key, 18.))
                        .child(people.len().to_string())
                        .tooltip(move |w, cx| Tooltip::new(people.join(", ")).build(w, cx))
                        .when(writable, |d| {
                            d.cursor_pointer().on_click(cx.listener(move |v, _, w, cx| {
                                if let Some(item) = v.message_for_action(&id, true).cloned() {
                                    v.react(&item, key.clone(), w, cx)
                                }
                            }))
                        }),
                );
            }
            if !m.reactions.is_empty() {
                msg = msg.child(reactions)
            }
        }
        let menu = m.id.clone();
        let more = menu.clone();
        let emoji = menu.clone();
        let reply = menu.clone();
        let edit = menu.clone();
        let copy = menu.clone();
        let copy_link = menu.clone();
        // Grouped lines have no author header. Keep the toolbar opposite
        // the start of the line, especially for short Persian replies.
        let rtl = grouped && paragraph_rtl(m.content.lines().next().unwrap_or(""), 0, &[]);
        let controls = row()
            .absolute()
            .top_0()
            .when(rtl, |d| d.left_1())
            .when(!rtl, |d| d.right_1())
            .gap_0()
            .rounded_md()
            .border_1()
            .border_color(rgb(0x40414b))
            .bg(rgb(0x252731))
            .shadow_sm()
            .invisible()
            .group_hover("message", |d| d.visible())
            .when(writable && !m.deleted, |d| {
                d.child(
                    control(
                        "react",
                        "face-slightly-smiling-plus",
                        self.tr("Add reaction"),
                        false,
                    )
                    .on_click(
                        cx.listener(move |v, _, w, cx| v.row_action(&emoji, View::React, w, cx)),
                    ),
                )
                .child(
                    control("reply", "reply", self.tr("Reply to message"), false).on_click(
                        cx.listener(move |v, _, w, cx| v.context_id(&reply, false, w, cx)),
                    ),
                )
                .when(mine && !m.content.is_empty(), |d| {
                    d.child(
                        control("edit", "pencil", self.tr("Edit message"), false).on_click(
                            cx.listener(move |v, _, w, cx| v.context_id(&edit, true, w, cx)),
                        ),
                    )
                })
            })
            .when(!m.deleted && !m.content.is_empty(), |d| {
                d.child(
                    control("copy-message", "copy", self.tr("Copy message text"), false).on_click(
                        cx.listener(move |v, _, _, cx| v.copy_from_row(&copy, false, cx)),
                    ),
                )
            })
            .when(
                !m.deleted
                    && self.viewport.width >= px(950.)
                    && safe_key(&m.id)
                    && safe_key(&m.conversation_id),
                |d| {
                    d.child(
                        control("copy-link", "link", self.tr("Copy message link"), false).on_click(
                            cx.listener(move |v, _, _, cx| v.copy_from_row(&copy_link, true, cx)),
                        ),
                    )
                },
            )
            .child(
                control("more", "ellipsis", self.tr("More"), false).on_click(
                    cx.listener(move |v, _, w, cx| v.row_action(&more, View::Actions, w, cx)),
                ),
            );
        row()
            .id(format!("message-{}", m.id))
            .group("message")
            .relative()
            .items_start()
            .gap_3()
            .px_2()
            .rounded_md()
            .when(highlighted || mention, |d| {
                d.bg(rgb(match (palette.light, highlighted) {
                    (true, true) => 0xe6e8ff,
                    (true, false) => 0xfff1d8,
                    (false, true) => 0x323753,
                    (false, false) => 0x39332e,
                }))
            })
            .hover(move |d| {
                d.bg(rgb(if palette.light {
                    0xf2f3f5
                } else if legacy {
                    palette.active
                } else {
                    0x252730
                }))
            })
            .when(grouped, |d| {
                d.child(
                    label(
                        time_label(m.created_at)
                            .split_whitespace()
                            .last()
                            .unwrap_or("")
                            .to_owned(),
                    )
                    .text_size(px(10.))
                    .text_color(rgb(palette.muted))
                    .font_weight(FontWeight::NORMAL)
                    .pt_1()
                    .w(px(40.))
                    .text_center()
                    .invisible()
                    .group_hover("message", |d| d.visible())
                    .flex_none(),
                )
            })
            .when(!grouped, |d| {
                d.child(
                    person("author")
                        .flex_none()
                        .child(self.portrait(author, 40., false).mt_2()),
                )
            })
            .child(msg)
            .when(!m.deleted, |d| {
                d.when(self.chat.browse.page.is_none(), |d| d.child(controls))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |v, _, w, cx| {
                            cx.stop_propagation();
                            v.row_action(&menu, View::Actions, w, cx)
                        }),
                    )
            })
    }
    fn row_options(&self, m: &Message) -> RowOptions {
        let browse = &self.chat.browse;
        RowOptions {
            writable: self
                .rooms
                .iter()
                .any(|r| r.id == m.conversation_id && r.writable),
            own: self.snapshot.me.id == m.author.id,
            moderate: self.moderate_here(),
            direct: self.server.is_empty(),
            text: !m.content.is_empty(),
            linked: shared_message_link(&self.origin, &m.conversation_id, &m.id).is_some(),
            reactions: !m.reactions.is_empty(),
            flagged: browse.flagged.get(&m.conversation_id) == Some(&m.id),
            pinned: browse.pin_ids.contains(&m.id),
        }
    }
    pub(super) fn can_delete_message(&self, id: &str) -> bool {
        self.message_for_action(id, true)
            .is_some_and(|m| m.author.id == self.snapshot.me.id || self.moderate_here())
    }
    // Read the current row on every render and dispatch. A deletion, edit,
    // permission change or pin event can arrive while the menu is open.
    fn menu_target(&self) -> Option<&Message> {
        let m = self.chat.browse.target.as_ref()?;
        if m.conversation_id != self.current {
            return None;
        }
        self.message_for_action(&m.id, false)
    }
    pub(super) fn message_menu(&self, cx: &Context<Self>) -> Stateful<Div> {
        let s = &self.chat.browse;
        let mut menu = column().id("message-menu");
        if let Some(handle) = &s.overlay_focus {
            menu = menu.track_focus(handle);
        }
        if !s.error.is_empty() {
            menu = menu.child(muted(s.error.clone()).text_color(rgb(0xffc68a)));
        }
        if let Some(m) = self.menu_target() {
            let mut last = None;
            for action in self.row_options(m).actions() {
                if last.is_some_and(|group| group != action.group()) {
                    menu = menu.child(separator());
                }
                last = Some(action.group());
                let (id, glyph, title) = action.label();
                menu = menu.child(
                    option(id, glyph, self.tr(title), s.menu_selection == Some(action))
                        .py_1()
                        .px_2()
                        .min_h(px(29.))
                        .when(action == RowAction::Delete, |d| d.text_color(rgb(0xff909c)))
                        .on_click(
                            cx.listener(move |v, _, w, cx| v.pick_message_action(action, w, cx)),
                        ),
                );
            }
        } else {
            menu = menu.child(muted(self.tr("Message deleted")).p_2());
        }
        quick_menu("message-actions", s.menu_position, menu, cx, |v, w, cx| {
            v.close_chat_view(w, cx)
        })
    }
    pub(super) fn message_menu_key(
        &mut self,
        ev: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.chat.browse.page != Some(View::Actions)
            || self.rt.prompt.is_some()
            || self.picker_open()
            || self.files.viewer.is_some()
            || self.files.open
            || self.panel.active()
        {
            return false;
        }
        let selected = self.chat.browse.menu_selection;
        match ev.keystroke.key.as_str() {
            "up" | "down" => {
                let Some(m) = self.menu_target() else {
                    return true;
                };
                let rows = self.row_options(m).actions();
                let index = rows.iter().position(|a| Some(*a) == selected);
                let next = if ev.keystroke.key == "up" {
                    (index.unwrap_or(0) + rows.len() - 1) % rows.len()
                } else {
                    index.map_or(0, |i| (i + 1) % rows.len())
                };
                self.chat.browse.menu_selection = Some(rows[next]);
                cx.notify();
            }
            "enter" => {
                if let Some(action) = selected {
                    self.pick_message_action(action, w, cx);
                }
            }
            "escape" => self.close_chat_view(w, cx),
            _ => return false,
        }
        true
    }
    fn pick_message_action(&mut self, action: RowAction, w: &mut Window, cx: &mut Context<Self>) {
        use RowAction::*;
        let Some(m) = self
            .menu_target()
            .filter(|m| self.row_options(m).actions().contains(&action))
            .cloned()
        else {
            return self.close_chat_view(w, cx);
        };
        match action {
            Reply | Edit => self.message_context(&m, action == Edit, w, cx),
            React => self.chat_view(View::React, Some(m), w, cx),
            Reactions => self.chat_view(View::Reactions, Some(m), w, cx),
            Delete => self.chat_view(View::Delete, Some(m), w, cx),
            Pin | Unpin => {
                self.pin(&m, action == Pin);
                self.close_chat_view(w, cx);
            }
            Flag | ClearFlag => {
                if action == ClearFlag {
                    self.chat.browse.flagged.remove(&m.conversation_id);
                } else {
                    self.chat.browse.flagged.insert(m.conversation_id, m.id);
                }
                self.save_local(cx);
                self.close_chat_view(w, cx);
            }
            Copy | Link => {
                self.copy_from_row(&m.id, action == Link, cx);
                self.close_chat_view(w, cx);
            }
        }
    }
    fn row_action(&mut self, id: &str, kind: View, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.message_for_action(id, kind == View::React).cloned() {
            self.chat_view(kind, Some(m), w, cx)
        }
    }
    fn context_id(&mut self, id: &str, edit: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.message_for_action(id, true).cloned() {
            self.message_context(&m, edit, w, cx)
        }
    }
    pub fn compose_status(&self, cx: &Context<Self>) -> Div {
        let palette = self.palette();
        let mut d = column().gap_1();
        let editing = self.chat.edits.contains_key(&self.current);
        let reply = self.chat.replies.get(&self.current);
        if editing || reply.is_some() {
            let status = if editing {
                self.tr("Editing your message").into()
            } else if let Some(m) = self.feed.rows.iter().find(|r| Some(&r.id) == reply) {
                format!(
                    "{}   ·   {}",
                    self.tr("Replying to {name}")
                        .replace("{name}", &self.current_author(m).display_name),
                    summary(m)
                )
            } else {
                self.tr("Replying to {name}")
                    .replace("{name}", self.tr("Earlier message"))
            };
            d = d.child(
                row()
                    .px_2()
                    .rounded_md()
                    .bg(rgb(palette.active))
                    .text_color(rgb(palette.text))
                    .child(icon(
                        if editing { "pencil" } else { "reply" },
                        16.,
                        if palette.light { 0x4336a5 } else { 0xbebaff },
                    ))
                    .child(div().min_w_0().flex_1().truncate().text_sm().child(status))
                    .child(
                        call_ui::surface_control(
                            "cancel-context",
                            "x",
                            self.tr("Cancel reply or edit"),
                            false,
                            palette.light,
                        )
                        .on_click(cx.listener(|v, _, w, cx| v.chat_dismiss(w, cx))),
                    ),
            );
        }
        if let Some(s) = self.mentions_for_input(cx) {
            let mut list = column()
                .gap_0()
                .p_1()
                .rounded_lg()
                .bg(rgb(palette.side))
                .text_color(rgb(palette.text))
                .border_1()
                .border_color(rgb(palette.border));
            let key = s.key;
            let visible = if self.viewport.height < px(630.) {
                3
            } else {
                4
            };
            let first = s.selected.saturating_sub(visible - 1);
            let count = s.choices.len();
            list = list.child(
                row()
                    .justify_between()
                    .px_2()
                    .py_1()
                    .child(label(self.tr("Tag a member")).text_color(rgb(palette.muted)))
                    .child(
                        label(format!("{} / {}", s.selected + 1, count))
                            .text_color(rgb(palette.muted)),
                    ),
            );
            for (ix, u) in s.choices.into_iter().enumerate().skip(first).take(visible) {
                let name = u.username.clone();
                list = list.child(
                    row()
                        .id(("mention", ix))
                        .cursor_pointer()
                        .rounded_md()
                        .py_1()
                        .px_2()
                        .when(ix == s.selected, |d| {
                            d.bg(rgb(if palette.light { 0xdde1ff } else { 0x393e66 }))
                        })
                        .hover(move |d| d.bg(rgb(palette.active)))
                        .child(self.portrait(u, 24., false))
                        .child(div().min_w_0().truncate().child(u.display_name.clone()))
                        .child(
                            label(format!("@{name}"))
                                .text_color(rgb(palette.muted))
                                .truncate(),
                        )
                        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                        .on_click(
                            cx.listener(move |v, _, w, cx| v.choose_member(key, &name, w, cx)),
                        ),
                )
            }
            list = list.child(
                label(self.tr("↑ ↓ to choose · Enter to select · Esc to close"))
                    .text_color(rgb(palette.muted))
                    .truncate()
                    .px_2()
                    .py_1(),
            );
            d = d.child(list);
        }
        d
    }
    pub fn type_hint(&self, cx: &Context<Self>) -> Div {
        let palette = self.palette();
        let mut typing = self
            .rt
            .typing
            .keys()
            .filter(|id| *id != &self.snapshot.me.id)
            .map(|id| self.name_of(id))
            .collect::<Vec<_>>();
        typing.sort();
        let hint = match typing.len() {
            0 => self
                .tr("Enter to send · Shift + Enter for a new line")
                .into(),
            1 => self.tr("{names} is typing…").replace("{names}", &typing[0]),
            2 | 3 => self
                .tr("{names} are typing…")
                .replace("{names}", &typing.join(", ")),
            _ => self.tr("Several people are typing…").into(),
        };
        let n = self.composer.read(cx).value().encode_utf16().count();
        row()
            .mt_1()
            .justify_between()
            .child(
                label(hint)
                    .text_color(rgb(palette.muted))
                    .min_w_0()
                    .truncate(),
            )
            .when(n > 3500, |d| {
                d.child(
                    label(format!("{n}/4000"))
                        .text_color(rgb(palette.muted))
                        .when(n > 4000, |d| {
                            d.text_color(rgb(if palette.light { 0xab1735 } else { 0xff9394 }))
                        }),
                )
            })
            .when(n <= 3500 && self.viewport.width >= px(910.), |d| {
                d.child(
                    row()
                        .gap_1()
                        .child(icon("shield-check", 12., palette.muted))
                        .child(
                            label(self.tr("Your conversation, your space"))
                                .text_color(rgb(palette.muted)),
                        ),
                )
            })
    }
}
#[cfg(test)]
mod tests {
    use super::{
        Link, invitations, mention, mention_ranges, overlaps, paragraph_rtl, protected_ranges,
        replace_mention, search_name, shared_message_link, split_links,
    };

    #[test]
    fn context_menu_keeps_moderation_separate_and_respects_read_only_rooms() {
        use super::{RowAction::*, RowOptions};
        let mut o = RowOptions {
            text: true,
            linked: true,
            own: true,
            moderate: true,
            ..Default::default()
        };
        assert_eq!(o.actions(), [Copy, Link, Flag]);
        o.writable = true;
        assert_eq!(
            o.actions(),
            [Reply, React, Edit, Copy, Link, Flag, Pin, Delete]
        );
        o.own = false;
        o.pinned = true;
        o.flagged = true;
        o.text = false;
        o.reactions = true;
        assert_eq!(
            o.actions(),
            [Reply, React, Reactions, Link, ClearFlag, Unpin, Delete]
        );
        o.moderate = false;
        assert_eq!(o.actions(), [Reply, React, Reactions, Link, ClearFlag]);
        o.direct = true;
        assert_eq!(
            o.actions(),
            [Reply, React, Reactions, Link, ClearFlag, Unpin]
        );
    }

    #[test]
    fn copied_channel_link_round_trips_to_the_native_channel_action() {
        for origin in ["https://chat.test/", "http://127.0.0.1:38473"] {
            let href = crate::spaces::channel_link(origin, "server_21", "voice-07");
            let message = format!("ببین ({href})،");
            let targets = split_links(&message, origin);
            assert_eq!(targets.len(), 1);
            assert_eq!(&message[targets[0].0.clone()], href);
            assert_eq!(
                targets[0].1,
                Link::Channel("server_21".into(), "voice-07".into())
            );
            assert!(
                !split_links(&message, "https://other.test")
                    .iter()
                    .any(|(_, link)| matches!(link, Link::Channel(..)))
            );
        }
    }

    #[test]
    fn copied_link_round_trips_without_reusing_a_path_or_query() {
        let href =
            shared_message_link("https://chat.test:443/ignored?a=1", "dm_32", "note-71").unwrap();
        assert_eq!(
            href,
            "https://chat.test/?conversation=dm_32&message=note-71"
        );
        let text = format!("ببین ({href})،");
        let parts = split_links(&text, "https://chat.test/");
        assert_eq!(parts.len(), 1);
        assert_eq!(&text[parts[0].0.clone()], href);
        assert_eq!(parts[0].1, Link::Message("dm_32".into(), "note-71".into()));
        assert!(shared_message_link("https://chat.test", "../", "msg").is_none());
        assert!(shared_message_link("https://name@chat.test", "dm", "msg").is_none());
    }
    #[test]
    fn links_keep_balanced_punctuation_and_exclude_disguised_destinations() {
        let text = "(HTTPS://site.test/a(b))، [https://[::1]/here]؛ https://site.test/\u{202e}docs https://name:pw@site.test/ https://site.test\\other";
        let links = split_links(text, "https://chat.test");
        assert_eq!(links.len(), 2);
        assert_eq!(&text[links[0].0.clone()], "HTTPS://site.test/a(b)");
        assert_eq!(&text[links[1].0.clone()], "https://[::1]/here");
    }
    #[test]
    fn native_invites_are_unique_same_origin_and_unambiguous() {
        let base = "https://chat.test";
        let text = "https://chat.test/?invite=first12345 https://chat.test/?invite=first12345 https://chat.test/?invite=second12345 https://chat.test/?invite=third12345&invite=fourth12345 https://else.test/?invite=other12345";
        assert_eq!(invitations(text, base), vec!["first12345", "second12345"]);
        let links = split_links("https://chat.test/?server=a&channel=b&channel=c", base);
        assert!(
            !links
                .iter()
                .any(|(_, link)| matches!(link, Link::Channel(..)))
        );
    }
    #[test]
    fn mention_boundaries_match_the_wire_format() {
        let s = "سلام،@sam! mail@sam @samای @ab /@sam \\@sam @@sam https://test.example/?name=@sam \x60@sam\x60 (@nina_25) \x60@sam";
        let tags = mention_ranges(s, &protected_ranges(s));
        assert_eq!(
            tags.into_iter().map(|r| &s[r]).collect::<Vec<_>>(),
            vec!["@sam", "@nina_25"]
        );
        for v in [
            "mail@sam",
            "تی@sam",
            "https://example.test/?q=@sam",
            "\x60hello @sam",
            "@bad!",
            "@@sam",
            "/@sam",
        ] {
            assert!(mention(v, v.len()).is_none(), "{v}")
        }
        let query = "رضا،@علی‌رضا۳";
        assert_eq!(mention(query, query.len()).unwrap().0, "علی‌رضا۳");
        assert_eq!(search_name("عـلِي ‌ك۴٢"), "علیک42");
    }
    #[test]
    fn completing_midword_replaces_the_suffix_and_positions_after_an_emoji() {
        let head = "اول\n🧩 @سه";
        let original = format!("{head}یل، بله");
        let (body, line, col) = replace_mention(original, head.len(), "soheil").unwrap();
        assert_eq!(body, "اول\n🧩 @soheil ، بله");
        assert_eq!((line, col), (1, 10));
        let long = format!("{} @s", "🌼".repeat(1998));
        assert!(replace_mention(long.clone(), long.len(), "soheil").is_none());
    }
    #[test]
    fn emoji_inside_links_and_code_stay_text_and_paragraphs_can_switch_direction() {
        let text = "https://example.test/:emoji-heart: \x60:emoji-heart:\x60 :emoji-heart:";
        let blocked = protected_ranges(text);
        let selected = text
            .match_indices(":emoji-heart:")
            .map(|(i, token)| !overlaps(&(i..i + token.len()), &blocked))
            .collect::<Vec<_>>();
        assert_eq!(selected, vec![false, false, true]);
        let line = "@sam :emoji-heart: سلام";
        let tag_end = line.find("سلام").unwrap();
        assert!(paragraph_rtl(line, 8, &[8..8 + tag_end]));
        assert!(!paragraph_rtl("English فارسی", 0, &[]));
    }

    #[test]
    fn safe_local_targets_and_rtl_mention() {
        let base = "https://chat.test";
        let links = split_links(
            "سلام https://chat.test/?invite=abcd123456. https://chat.test/?server=one&channel=two (https://example.test/a) https://chat.test@evil.example/ http://others.test/",
            base,
        );
        assert_eq!(links.len(), 3);
        assert!(matches!(links[0].1, Link::Invite(_)));
        assert!(matches!(links[1].1, Link::Channel(..)));
        assert_eq!(links[2].1, Link::Url("https://example.test/a".into()));
        assert!(mention("mail@name", 9).is_none());
        assert_eq!(mention("سلام @sam", "سلام @sam".len()).unwrap().0, "sam");
    }
}

pub fn group_messages(prev: &Message, cur: &Message) -> bool {
    prev.author.id == cur.author.id
        && !prev.deleted
        && !cur.deleted
        && cur.reply_to.is_none()
        && (0..300_000).contains(&cur.created_at.saturating_sub(prev.created_at))
}

fn invitations(content: &str, origin: &str) -> Vec<String> {
    if !content.contains('?') {
        return Vec::new();
    }
    let mut codes = vec![];
    for (_, link) in split_links(content, origin) {
        if let Link::Invite(code) = link
            && !codes.contains(&code)
        {
            codes.push(code);
            if codes.len() == 4 {
                break;
            }
        }
    }
    codes
}
impl Desktop {
    pub fn fetch_invites(&mut self) {
        if !self.rt.socket || !self.chat.synced || self.origin.is_empty() {
            return;
        }
        let mut budget = 4;
        self.chat
            .invites
            .retain(|_, (when, _)| when.elapsed().as_secs() < 180);
        for m in self.feed.rows.iter().rev().filter(|m| !m.deleted).take(100) {
            for code in invitations(&m.content, &self.origin) {
                if budget == 0 || self.chat.invites.len() >= 32 {
                    return;
                }
                if self.chat.invites.contains_key(&code) {
                    continue;
                }
                self.chat.invites.insert(
                    code.clone(),
                    (std::time::Instant::now(), serde_json::Value::Null),
                );
                self.request(
                    &format!("chat/card/{code}"),
                    "GET",
                    format!("/invites/{code}/preview"),
                    None,
                );
                budget -= 1;
            }
        }
    }
    fn invite_card(&self, code: &str, cx: &Context<Self>) -> Option<Div> {
        let (_, v) = self.chat.invites.get(code)?;
        let code = code.to_owned();
        if v["serverName"].as_str().is_none()
            || v["expiresAt"].as_i64().is_some_and(|t| t <= vault::now())
        {
            return None;
        }
        let preview = v.clone();
        let title = if v["joined"] == true {
            "Open channel"
        } else {
            "Join server"
        };
        Some(
            column()
                .bg(rgb(0x282b36))
                .text_color(rgb(0xf1f2fa))
                .rounded_lg()
                .max_w(px(360.))
                .gap_1()
                .p_3()
                .child(label(self.tr("SERVER INVITATION")).text_color(rgb(0xbabed3)))
                .child(self.invite_summary(v).p_0().py_2())
                .child(
                    button("join-inline", self.tr(title), true).on_click(cx.listener(
                        move |v, _, w, cx| {
                            // Opening a link and accepting an invitation are separate user actions.
                            v.chat.browse.page = None;
                            v.panel = panels::Panel {
                                id: uuid::Uuid::new_v4().to_string(),
                                kind: "invite-preview".into(),
                                title: v.tr("Server invitation").into(),
                                icon: "mail",
                                width: 450.,
                                data: preview.clone(),
                                target: serde_json::json!({"code":code}),
                                ..Default::default()
                            };
                            v.submit_panel(w, cx);
                        },
                    )),
                ),
        )
    }
    pub fn open_message_link(
        &mut self,
        room: &str,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !safe_key(id) || !self.rooms.iter().any(|r| r.id == room) {
            self.error = self
                .tr("You don’t have access to that conversation.")
                .into();
            cx.notify();
            return;
        }
        if self.current != room {
            self.open(room.to_owned(), w, cx)
        }
        self.rt.chat = true;
        self.jump_message(id, w, cx)
    }
}
