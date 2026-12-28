//! Pure community permission, role-hierarchy, validation, and color rules.
use crate::panels::Panel;
use serde_json::{Value, json};

pub(super) const PERMISSIONS: [(&str, &str); 8] = [
    ("view", "View channels"),
    ("write", "Send messages"),
    ("speak", "Speak"),
    ("share", "Share screen"),
    ("createInvites", "Create invitations"),
    ("moderate", "Moderate"),
    ("manageChannels", "Manage channels"),
    ("manageMembers", "Manage members"),
];

const ROLES: [(&str, &str); 3] = [
    ("member", "Member"),
    ("moderator", "Moderator"),
    ("administrator", "Administrator"),
];

pub fn permission_keys() -> impl Iterator<Item = &'static str> {
    PERMISSIONS.into_iter().map(|(k, _)| k)
}

pub(super) fn named(p: &mut Panel, title: &str, glyph: &'static str) {
    p.title = title.into();
    p.icon = glyph;
}

pub(super) fn role_access(role: &str, key: &str, choice: &Value) -> bool {
    choice.as_bool().unwrap_or_else(|| match key {
        "manageChannels" => role == "administrator",
        "manageMembers" | "moderate" => matches!(role, "administrator" | "moderator"),
        _ => true,
    })
}

pub(super) fn valid_public_id(value: &str) -> bool {
    value.is_empty()
        || ((3..=32).contains(&value.len())
            && !value.starts_with('-')
            && value
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'))
}

pub(super) fn parse_count(value: &str) -> Option<u64> {
    value
        .chars()
        .map(|c| match c {
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            _ => c,
        })
        .collect::<String>()
        .parse()
        .ok()
}

pub(super) fn permissions(p: &Panel) -> Value {
    let mut out = json!({});
    for key in permission_keys() {
        if p.choices[key].is_boolean() {
            out[key] = p.choices[key].clone();
        }
    }
    out
}

pub fn color(value: &str) -> u32 {
    u32::from_str_radix(value.trim_start_matches('#'), 16)
        .ok()
        .filter(|v| *v <= 0xffffff)
        .unwrap_or(0xa6aec3)
}

pub fn options_for(role: &str) -> &'static [(&'static str, &'static str)] {
    &ROLES[..match role {
        "owner" => 3,
        "administrator" => 2,
        "moderator" => 1,
        _ => 0,
    }]
}
