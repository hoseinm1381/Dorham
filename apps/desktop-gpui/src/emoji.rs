use super::*;
use serde::Deserialize;
use std::sync::{Arc, OnceLock};
include!(concat!(env!("OUT_DIR"), "/emojis.rs"));
#[derive(Deserialize)]
pub struct Emoji {
    pub id: String,
    pub label: String,
    pub category: String,
    pub tags: Vec<String>,
    src: String,
    #[serde(skip)]
    pub art: OnceLock<Arc<gpui::Image>>,
}
impl Emoji {
    pub fn render(&self, size: f32) -> AnyElement {
        let Some(data) = source(&self.src) else {
            return div().child(self.label.clone()).into_any_element();
        };
        let art = self.art.get_or_init(|| {
            Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Svg,
                data.to_vec(),
            ))
        });
        img(art.clone())
            .size(px(size))
            .flex_none()
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    }
    pub fn code(&self) -> String {
        format!(":{}:", self.id)
    }
    pub fn reaction(&self) -> String {
        match self.id.as_str() {
            "emoji-thumbs-up" => "👍",
            "emoji-heart" => "❤️",
            "emoji-laughing" => "😂",
            "emoji-party" => "🎉",
            "emoji-checkmark" => "✅",
            _ => return self.code(),
        }
        .into()
    }
}
pub fn all() -> &'static [Emoji] {
    static DATA: OnceLock<Vec<Emoji>> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../web/src/emoji-catalog.json"))
            .expect("Dorham emoji catalog")
    })
}
pub fn find(value: &str) -> Option<&'static Emoji> {
    let key = value.trim_matches(':');
    all()
        .iter()
        .find(|e| e.id == key || (!value.is_ascii() && e.reaction() == value))
}
pub fn spans(s: &str) -> Vec<(std::ops::Range<usize>, &'static Emoji)> {
    let mut parts = vec![];
    let mut pos = 0;
    while let Some(i) = s[pos..].find(':') {
        let from = pos + i;
        pos = from + 1;
        let Some(n) = s[pos..].find(':') else { break };
        if n > 60 {
            continue;
        }
        let id = &s[pos..pos + n];
        if (id.starts_with("emoji-") || id.starts_with("dorham-"))
            && let Some(e) = find(id)
        {
            pos += n + 1;
            parts.push((from..pos, e))
        }
    }
    parts
}
#[cfg(test)]
mod tests {
    #[test]
    fn every_reaction_uses_the_same_shipped_art_and_key() {
        let ids = serde_json::from_str::<Vec<String>>(include_str!(
            "../../../packages/contracts/src/emoji-ids.json"
        ))
        .unwrap();
        assert_eq!(super::all().len(), ids.len());
        for v in ids {
            let e = super::find(&v).unwrap();
            assert!(super::source(&e.src).is_some());
            assert_eq!(super::find(&e.reaction()).unwrap().id, v);
        }
        assert_eq!(super::spans("سلام:emoji-happy::emoji-heart:🧡").len(), 2)
    }
}

use serde_json::Value;

pub fn fits(text: &str, selection: std::ops::Range<usize>, code: &str) -> bool {
    text.get(selection).is_some_and(|selected| {
        text.encode_utf16().count() - selected.encode_utf16().count() + code.encode_utf16().count()
            <= 4000
    })
}

pub fn reacted(reactions: &[Value], code: &str, me: &str) -> bool {
    reactions.iter().any(|r| {
        let value = r["emoji"].as_str().unwrap_or_default();
        (value == code || find(code).is_some_and(|e| find(value).is_some_and(|v| e.id == v.id)))
            && panels::items(&r["userIds"]).iter().any(|id| id == me)
    })
}

pub fn custom_id(key: &str) -> Option<&str> {
    let id = key.strip_prefix(":dx-")?.strip_suffix(':')?;
    if id.len() != 36 || uuid::Uuid::try_parse(id).ok()?.to_string() != id {
        return None;
    }
    Some(id)
}
fn custom<'a>(catalog: &'a Value, key: &str) -> Option<&'a Value> {
    let id = custom_id(key)?;
    panels::items(&catalog["catalog"])
        .iter()
        .find(|r| r["id"] == id && matches!(r["kind"].as_str(), Some("emoji" | "sticker")))
}
fn offered(item: &Value, server: &str, react: bool) -> bool {
    item["active"] == true
        && (item["kind"] == "emoji"
            || !react && item["kind"] == "sticker" && item["usable"] == true)
        && item["serverId"]
            .as_str()
            .is_none_or(|s| s.is_empty() || s == server)
}
impl Desktop {
    pub fn custom_emoji(&self, code: &str, sz: f32) -> Option<AnyElement> {
        let row = custom(&self.catalog, code)?;
        let picture = self.art.get(row["url"].as_str());
        let Some(im) = picture else {
            return Some(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(0xb8b5fe))
                    .child(format!(":{}:", panels::text(row, "label")))
                    .into_any_element(),
            );
        };
        let edge = if row["kind"] == "sticker" && sz > 45. {
            144.
        } else {
            sz
        };
        Some(
            img(im)
                .size(px(edge))
                .object_fit(ObjectFit::Contain)
                .flex_none()
                .into_any_element(),
        )
    }
    pub fn emoji_runs(&self, s: &str) -> Vec<(std::ops::Range<usize>, Option<&'static Emoji>)> {
        let mut result = spans(s)
            .into_iter()
            .map(|(r, e)| (r, Some(e)))
            .collect::<Vec<_>>();
        if !s.contains(":dx-") {
            return result;
        }
        for (i, _) in s.match_indices(":dx-") {
            if let Some(key) = s.get(i..i + 41)
                && custom(&self.catalog, key).is_some()
            {
                result.push((i..i + 41, None))
            }
        }
        result.sort_by_key(|i| i.0.start);
        let mut end = 0;
        result.retain(|(range, _)| {
            if range.start < end {
                return false;
            }
            end = range.end;
            true
        });
        result
    }
    pub fn picker_items(&self, react: bool) -> impl Iterator<Item = &Value> {
        panels::items(&self.catalog["catalog"])
            .iter()
            .filter(move |r| offered(r, &self.server, react))
    }
}
#[cfg(test)]
mod custom_tests {
    use super::{custom_id, offered};
    use serde_json::json;
    #[test]
    fn picker_replaces_selection_within_utf16_budget() {
        let text = format!("{}💜", "ی".repeat(3998));
        assert!(!super::fits(&text, 0..0, ":emoji-heart:"));
        assert!(super::fits(&text, 0..26, ":emoji-heart:"));
        assert!(!super::fits(&text, 0..24, ":emoji-heart:"));
        assert!(!super::fits(&text, 0..25, ":emoji-heart:"));
    }

    #[test]
    fn picker_highlights_only_my_reactions_in_both_formats() {
        let reactions = [
            json!({"emoji":"👍","userIds":["me"]}),
            json!({"emoji":":emoji-heart:","userIds":["other"]}),
        ];
        assert!(super::reacted(&reactions, ":emoji-thumbs-up:", "me"));
        assert!(!super::reacted(&reactions, "❤️", "me"));
        assert!(super::reacted(&reactions, "❤️", "other"));
    }
    #[test]
    fn account_and_server_emoji_permissions() {
        assert_eq!(
            custom_id(":dx-00112233-0000-0000-1111-000000000000:"),
            Some("00112233-0000-0000-1111-000000000000")
        );
        assert!(custom_id(":dx-../avatar:").is_none());
        let mut row = json!({"kind":"sticker","serverId":"ab","active":true,"usable":true});
        assert!(offered(&row, "ab", false));
        assert!(!offered(&row, "ab", true));
        assert!(!offered(&row, "other", false));
        row["active"] = json!(false);
        assert!(!offered(&row, "ab", false))
    }
}
