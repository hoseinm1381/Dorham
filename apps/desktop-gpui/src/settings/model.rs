//! Pure settings preferences model, section search, and layout sizing rules.
use super::{alerts, style};
use crate::{
    panels::items,
    vault,
    widgets::{norm, safe_key},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub messages: bool,
    pub speech_notice_seen: bool,
    pub desktop_alerts: bool,
    pub message_previews: bool,
    pub keep_picker_open: bool,
    #[serde(skip)]
    pub(crate) notice_revision: u64,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub(super) alerts: HashMap<String, alerts::Rule>,
    pub voice: bool,
    pub volume: u8,
    pub theme: String,
    pub legacy_palette: String,
    pub large_text: bool,
    pub data_saver: bool,
    pub cache_mib: u64,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            messages: true,
            speech_notice_seen: false,
            desktop_alerts: true,
            message_previews: true,
            keep_picker_open: true,
            notice_revision: 0,
            alerts: HashMap::new(),
            voice: true,
            volume: 75,
            theme: "dark".into(),
            legacy_palette: "default".into(),
            large_text: false,
            data_saver: false,
            cache_mib: vault::DEFAULT_CACHE_MIB,
        }
    }
}

pub(super) type Section = (&'static str, &'static str, &'static str, &'static str);

pub(super) const PAGES: &[Section] = &[
    ("Account", "settings-profile", "user-round", "Profile"),
    (
        "Account",
        "settings-security",
        "lock-keyhole",
        "Account & security",
    ),
    ("Account", "settings-privacy", "shield-check", "Privacy"),
    ("Account", "settings-advanced", "users", "Administration"),
    (
        "Voice & calls",
        "settings-audio",
        "headphones",
        "Voice & audio",
    ),
    ("Voice & calls", "settings-speech", "mic", "Speech voices"),
    ("Voice & calls", "keys", "keyboard", "Shortcuts"),
    ("Voice & calls", "overlay", "monitor", "Voice overlay"),
    (
        "Preferences",
        "settings-notifications",
        "bell",
        "Notifications",
    ),
    (
        "Preferences",
        "settings-appearance",
        "palette",
        "Appearance",
    ),
    ("Preferences", "settings-language", "globe", "Language"),
    ("Preferences", "desktop", "settings", "Startup & tray"),
    (
        "Preferences",
        "settings-storage",
        "hard-drive",
        "Storage & Downloads",
    ),
    ("About Dorham", "updates", "download", "Updates"),
    (
        "About Dorham",
        "settings-updates",
        "circle-question-mark",
        "What’s new",
    ),
];

/// A late response can belong to a different user, and an HTTP success
/// without an explicit confirmation is never reason to clear credentials.
pub fn confirmed_global_signout(action: &str, reply: &Value, owner: &str) -> bool {
    safe_key(owner)
        && reply["success"] == true
        && action.strip_prefix("settings-revoke-all:") == Some(owner)
}

/// Keep a delayed, one-time code response available even if the user
/// has already navigated away. Never show another account's codes.
pub fn issued_codes(action: &str, reply: &Value, owner: &str) -> Option<Vec<String>> {
    if !safe_key(owner) || action.strip_prefix("security-issued:") != Some(owner) {
        return None;
    }
    let list = items(&reply["codes"]);
    if !(1..=16).contains(&list.len()) {
        return None;
    }
    list.iter()
        .map(|value| value.as_str().filter(|s| safe_key(s)).map(str::to_owned))
        .collect()
}

pub(super) fn state(s: &str) -> &str {
    if matches!(s, "idle" | "busy") {
        s
    } else {
        "online"
    }
}

pub(super) fn search_text(s: &str) -> String {
    norm(s).replace(['\u{200c}', '\u{200d}', '-'], " ")
}

pub(super) fn matching_sections(query: &str, guest: bool) -> Vec<Section> {
    let query = search_text(query.trim());
    PAGES.iter().copied().filter(|(area,key,_,title)|{
        if *key=="settings-advanced"&&guest{return false}
        if query.is_empty(){return true}
        let aliases=match *key{
            "settings-profile"=>"name picture avatar banner badge status bio profile photo نمایه عکس تصویر آواتار بنر نشان درباره نام وضعیت",
            "settings-security"=>"password devices sign in recovery codes sessions registration رمز عبور گذرواژه دستگاه نشست ورود بازیابی کد امنیت ثبت نام",
            "settings-privacy"=>"unblock blocked users people حریم خصوصی مسدود کاربر",
            "settings-advanced"=>"administrator audit global community مدیریت مدیر فعالیت ظاهر سرور دعوت",
            "settings-appearance"=>"layout dark light legacy discord text theme چیدمان پوسته رنگ کلاسیک تاریک روشن تم متن اندازه دیسکورد",
            "settings-audio"=>"microphone input output volume speakers headphones noise suppression cancellation echo gain boost db amplification test playback recording clarity activation threshold audio devices sound صوت میکروفون ورودی خروجی بلندگو نویز صدا هدفون تقویت آزمایش تست ضبط وضوح",
            "settings-speech"=>"tts speech voice voices khadijah seyed mohamad fake female male persian english گفتار صدا صدای خدیجه سیدمحمد مرد زن",
            "keys"=>"keyboard shortcuts hotkeys global mute deafen open microphone mode push to talk toggle ptt games کلید میانبر میان بر بازی میکروفون فشار صحبت",
            "overlay"=>"game overlay scale opacity avatars monitor display position speakers بازی پوشش نمایشگر مقیاس شفافیت",
            "desktop"=>"windows startup tray launch close background minimize diagnostics connection ویندوز شروع اجرا بستن اتصال",
            "updates"=>"windows update automatic install restart check version download به روز رسانی بروزرسانی نصب خودکار نسخه ویندوز",
            "settings-notifications"=>"volume sounds alerts mute silent message mentions اعلان صدا بلندی هشدار پیام بی صدا",
            "settings-storage"=>"data saver cache folder files transfer دانلود حافظه موقت داده پوشه فایل انتقال",
            "settings-language"=>"english persian farsi فارسی انگلیسی زبان",
            "settings-updates"=>"release changes versions نسخه تغییرات جدید",
            _=>"",
        };
        let terms=search_text(&format!("{area} {title} {} {} {aliases}",style::persian(area),style::persian(title)));
        query.split_whitespace().all(|word|terms.contains(word))
    }).collect()
}

pub(crate) fn is_windows_section(key: &str) -> bool {
    matches!(key, "keys" | "overlay" | "desktop" | "updates")
}

pub(super) fn move_search(key: &str, index: usize, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let current = index.min(len - 1);
    Some(match key {
        "down" => (current + 1) % len,
        "up" => (current + len - 1) % len,
        _ => return None,
    })
}

pub(super) struct MenuDimensions {
    pub(super) row: f32,
    pub(super) labels: bool,
}

pub(super) fn compact_updates(height: f32, wide: bool, guest: bool) -> bool {
    wide && height < 88. + (PAGES.len() - usize::from(guest)) as f32 * 27.
}

pub(super) fn menu_dimensions(height: f32, wide: bool, guest: bool) -> MenuDimensions {
    let rows = (PAGES.len() - usize::from(guest)) as f32;
    let labels = !wide || height >= 195. + rows * 27.;
    // The pinned footer already opens Updates. Avoid a duplicate on short windows.
    let rows = rows
        - if compact_updates(height, wide, guest) {
            1.
        } else {
            0.
        };
    // Search, outer padding, group dividers and sign-out row.
    let inset = if labels { 195. } else { 88. };
    let row = ((height - inset) / rows)
        .floor()
        .clamp(if wide { 27. } else { 37. }, 38.);
    MenuDimensions { row, labels }
}
