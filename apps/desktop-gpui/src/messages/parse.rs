//! Pure message text parsing: URL spans, internal links, mentions, and RTL detection.
use crate::widgets::{encoded, norm, safe_key};
use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Message(String, String),
    Channel(String, String),
    Invite(String),
    Url(String),
}

// Byte ranges let us protect entire URLs before emoji substitution and preserve
// the original content for the clipboard and server-issued mention identities.
pub(super) fn url_spans(s: &str) -> Vec<Range<usize>> {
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

pub(super) fn split_links(s: &str, origin: &str) -> Vec<(Range<usize>, Link)> {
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
        if raw.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '\\' | '\u{202a}'..='\u{202e}'
                        | '\u{2066}'..='\u{2069}'
                        | '\u{200e}'
                        | '\u{200f}'
                )
        }) {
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

pub(super) fn protected_ranges(text: &str) -> Vec<Range<usize>> {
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

pub(super) fn username_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

pub(super) fn mention(s: &str, at: usize) -> Option<(&str, usize)> {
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

pub(super) fn mention_ranges(text: &str, protected: &[Range<usize>]) -> Vec<Range<usize>> {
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

pub(super) fn search_name(s: &str) -> String {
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

pub(super) fn replace_mention(
    mut text: String,
    at: usize,
    name: &str,
) -> Option<(String, u32, u32)> {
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

pub(super) fn overlaps(range: &Range<usize>, protected: &[Range<usize>]) -> bool {
    protected
        .iter()
        .any(|r| r.start < range.end && range.start < r.end)
}

pub(super) fn shared_message_link(origin: &str, room: &str, id: &str) -> Option<String> {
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

pub(super) fn paragraph_rtl(line: &str, offset: usize, skip: &[Range<usize>]) -> bool {
    line.char_indices()
        .find(|(i, c)| c.is_alphabetic() && !skip.iter().any(|r| r.contains(&(offset + *i))))
        .is_some_and(|(_, c)| {
            matches!(
                c,
                '\u{0590}'..='\u{08ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'
            )
        })
}
