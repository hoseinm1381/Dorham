//! Native account settings. Only local presentation preferences are exported
//! into Saved. Passwords, one-time codes, device records and admin results
//! belong to the transient, account-scoped panel.
use super::*;
use call_ui::control;
use panels::{Panel, items, text};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use visual::{icon, label};
use widgets::*;
mod admin;
mod alerts;
mod cues;
mod photo;
mod profile;
mod releases;
mod security;
mod style;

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
    alerts: HashMap<String, alerts::Rule>,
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
pub(crate) fn setting_switch(
    id: &'static str,
    title: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    row()
        .id(id)
        .w_full()
        .cursor_pointer()
        .py_2()
        .px_2()
        .rounded_md()
        .hover(|d| d.bg(rgb(0x292c36)))
        .child(div().min_w_0().flex_1().child(title.into()))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .p(px(3.))
                .w(px(34.))
                .h(px(20.))
                .rounded_full()
                .bg(rgb(if on { 0x6a66f0 } else { 0x535868 }))
                .when(on, |d| d.justify_end())
                .child(div().size(px(14.)).bg(rgb(0xfafafe)).rounded_full()),
        )
}
type Section = (&'static str, &'static str, &'static str, &'static str);
const PAGES: &[Section] = &[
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
fn state(s: &str) -> &str {
    if matches!(s, "idle" | "busy") {
        s
    } else {
        "online"
    }
}
fn search_text(s: &str) -> String {
    norm(s).replace(['\u{200c}', '\u{200d}', '-'], " ")
}
fn matching_sections(query: &str, guest: bool) -> Vec<Section> {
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
fn move_search(key: &str, index: usize, len: usize) -> Option<usize> {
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
struct MenuDimensions {
    row: f32,
    labels: bool,
}
fn compact_updates(height: f32, wide: bool, guest: bool) -> bool {
    wide && height < 88. + (PAGES.len() - usize::from(guest)) as f32 * 27.
}
fn menu_dimensions(height: f32, wide: bool, guest: bool) -> MenuDimensions {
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
impl Desktop {
    pub fn speech_prompt_visible(&self) -> bool {
        !self.preferences.speech_notice_seen
            && self.chat.synced
            && !self.snapshot.me.guest
            && !self.snapshot.me.must_change_password
            && !self.rt.stage
            && !self.panel.active()
            && self.rt.prompt.is_none()
            && !self.picker_open()
            && !self.files.open
            && self.files.viewer.is_none()
            && self.access.codes.is_empty()
            && !self.catalog["speechVoices"]
                .as_array()
                .is_none_or(Vec::is_empty)
    }
    pub fn speech_prompt_modal(&self, cx: &Context<Self>) -> Stateful<Div> {
        let fa = self.snapshot.me.language.as_deref() == Some("fa-IR");
        let title = if fa {
            "صدای گفتار خود را انتخاب کنید"
        } else {
            "Choose your speech voice"
        };
        let lead = if fa {
            "صدای همه کاربران به خدیجه برگردانده شد. به نمونه صداها گوش دهید و صدای دلخواهتان را انتخاب کنید؛ هر زمان می‌توانید از تنظیمات ← صداهای گفتار تغییرش دهید."
        } else {
            "Everyone was reset to Khadijah. Listen to a preview and pick the voice you prefer — you can change it anytime in Settings → Speech voices."
        };
        let done = if fa { "تأیید" } else { "Done" };
        let mut body =
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    row()
                        .items_center()
                        .gap_2()
                        .child(icon("mic", 20., 0xaeb9ff))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .child(title),
                        )
                        .child(control("dismiss-speech", "x", "Dismiss", false).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.preferences.speech_notice_seen = true;
                                v.save_local(cx);
                                cx.notify()
                            }),
                        )),
                )
                .child(muted(lead))
                .child(self.speech_voices_body(cx));
        if !self.panel.error.is_empty() {
            body = body.child(muted(self.panel.error.clone()).text_color(rgb(0xff9b9b)));
        } else if !self.panel.notice.is_empty() {
            body = body.child(muted(self.panel.notice.clone()).text_color(rgb(0x86e5bd)));
        }
        div()
            .id("speech-prompt")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x070810b0))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                div()
                    .w(px(520.))
                    .max_h_full()
                    .rounded_xl()
                    .bg(rgb(0x1c1e26))
                    .text_color(rgb(0xf1f2fa))
                    .border_1()
                    .border_color(rgb(0x393c47))
                    .flex()
                    .flex_col()
                    .p_5()
                    .gap_4()
                    .child(
                        div()
                            .id("speech-prompt-scroll")
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .child(div().flex().justify_end().gap_2().child(
                        chip("speech-prompt-done", done, true).on_click(cx.listener(
                            |v, _, _, cx| {
                                v.preferences.speech_notice_seen = true;
                                v.save_local(cx);
                                cx.notify()
                            },
                        )),
                    )),
            )
    }
    pub fn speech_notice(&self, cx: &Context<Self>) -> Div {
        let fa = self.snapshot.me.language.as_deref() == Some("fa-IR");
        row()
            .px_3()
            .py_2()
            .flex_wrap()
            .bg(rgb(0x282e46))
            .child(icon("mic", 16., 0xaeb9ff))
            .child(
                label(if fa {
                    "صدای گفتار را پیش‌نمایش و انتخاب کنید."
                } else {
                    "Preview the new voices for your TTS messages."
                })
                .flex_1()
                .min_w(px(140.)),
            )
            .child(
                chip("choose-speech", self.tr("Choose speech voice"), true)
                    .on_click(cx.listener(|v, _, w, cx| v.settings_to("settings-speech", w, cx))),
            )
            .child(
                control("dismiss-speech", "x", "Dismiss", false).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.preferences.speech_notice_seen = true;
                        v.save_local(cx);
                        cx.notify()
                    },
                )),
            )
    }
    fn settings_wide(&self) -> bool {
        self.viewport.width > px(680.)
    }
    fn settings_sections(&self, query: &str) -> Vec<Section> {
        let restricted = self.snapshot.me.guest || self.snapshot.me.must_change_password;
        let mut sections = matching_sections(query, restricted);
        if query.trim().is_empty()
            && compact_updates(
                f32::from(self.settings_height()),
                self.settings_wide(),
                restricted,
            )
        {
            sections.retain(|entry| entry.1 != "updates");
        }
        sections
    }
    fn section(key: &str) -> &str {
        match key {
            "settings" | "settings-avatar" | "settings-catalog" => "settings-profile",
            "settings-unblock" => "settings-privacy",
            "settings-alerts" => "settings-notifications",
            k if security::title(k).is_some() => "settings-security",
            k if admin::title(k).is_some() => "settings-advanced",
            _ => key,
        }
    }
    fn settings_to(&mut self, section: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        if is_windows_section(section) {
            self.open_panel("windows", json!({"tab":section}), w, cx);
        } else if self.windows_settings_dirty() {
            self.panel.error = self
                .tr("Save or discard your changes before switching sections.")
                .into();
            cx.notify();
        } else {
            self.open_panel(section, Value::Null, w, cx);
        }
    }
    fn active_settings_section(&self) -> &str {
        if self.panel.kind == "windows" {
            text(&self.panel.choices, "tab")
        } else {
            Self::section(&self.panel.kind)
        }
    }
    pub(crate) fn init_settings_shell(
        &mut self,
        p: &mut Panel,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        p.title = self.tr("Settings").into();
        p.icon = "settings";
        p.width = 1050.;
        self.settings_search(p, w, cx);
    }
    fn settings_search(&mut self, p: &mut Panel, w: &mut Window, cx: &mut Context<Self>) {
        let hint = self.tr("Search settings");
        let nav = cx.new(|cx| InputState::new(w, cx).placeholder(hint));
        let id = p.id.clone();
        cx.subscribe_in(&nav, w, move |v, input, event, w, cx| {
            if v.panel.id != id {
                return;
            }
            if matches!(event, InputEvent::Change) {
                v.panel.choices["search-index"] = if input.read(cx).value().trim().is_empty() {
                    Value::Null
                } else {
                    json!(0)
                };
                cx.notify()
            } else if matches!(event, InputEvent::PressEnter { .. }) {
                if let Some(index) = v.panel.choices["search-index"].as_u64()
                    && let Some((_, key, _, _)) = v
                        .settings_sections(input.read(cx).value().trim())
                        .get(index as usize)
                        .copied()
                {
                    v.settings_to(key, w, cx)
                }
            }
        })
        .detach();
        if (p.fields.is_empty() && self.settings_wide())
            || (p.kind == "settings" && !self.settings_wide())
        {
            nav.update(cx, |v, cx| v.focus(w, cx));
        }
        p.fields.insert("nav", nav);
    }
    fn settings_search_key(&mut self, ev: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &ev.keystroke;
        if key.modifiers.control
            || key.modifiers.alt
            || key.modifiers.shift
            || !matches!(key.key.as_str(), "up" | "down")
        {
            return;
        }
        let p = &self.panel;
        if !p
            .fields
            .get("nav")
            .is_some_and(|e| e.read(cx).focus_handle(cx).is_focused(w))
        {
            return;
        }
        let sections = self.settings_sections(&p.value("nav", cx));
        let current = p.choices["search-index"]
            .as_u64()
            .map(|n| n as usize)
            .or_else(|| {
                sections
                    .iter()
                    .position(|s| s.1 == self.active_settings_section())
            })
            .unwrap_or_default();
        if let Some(next) = move_search(&key.key, current, sections.len()) {
            self.panel.choices["search-index"] = json!(next);
            cx.stop_propagation();
            cx.notify()
        }
    }
    pub fn setup_settings(
        &mut self,
        p: &mut Panel,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let kind = p.kind.clone();
        let me = &self.snapshot.me;
        let mut load: Option<String> = None;
        p.choices["account"] = json!(me.id);
        p.choices["draft"] = self.profile_draft(cx);
        let valid = match kind.as_str() {
            "settings" | "settings-profile" => {
                self.setup_profile(p, w, cx);
                true
            }
            "settings-avatar" if !me.guest => true,
            "settings-catalog" if !me.guest => {
                p.add(
                    "accent",
                    "#86e5bd",
                    me.profile_accent.as_deref().unwrap_or("#86e5bd"),
                    false,
                    w,
                    cx,
                );
                true
            }
            "settings-speech" => {
                self.preferences.speech_notice_seen = true;
                self.save_local(cx);
                self.refresh_catalog();
                true
            }
            "settings-audio" => {
                self.rt.devices = sound::devices();
                true
            }
            "settings-privacy"
            | "settings-unblock"
            | "settings-appearance"
            | "settings-notifications" => true,
            "settings-alerts" => {
                p.add("alert-filter", self.tr("Search by name"), "", false, w, cx);
                true
            }
            "settings-storage" => {
                if self.local.vault.is_some() {
                    p.choices["checking"] = json!(true);
                    self.measure_cache(p.id.clone(), vault::CacheAction::Measure, cx);
                }
                true
            }
            "settings-updates" => {
                p.choices["platform"] = json!("Windows");
                true
            }
            "settings-language" => {
                p.choices["language"] = json!(me.language.as_deref().unwrap_or("en-US"));
                true
            }
            k if security::title(k).is_some() => self.setup_security(p, &mut load, w, cx),
            k if admin::title(k).is_some() => self.setup_admin(p, &mut load, w, cx),
            _ => false,
        };
        if !valid {
            return false;
        }
        self.init_settings_shell(p, w, cx);
        if let Some(url) = load.take() {
            p.busy = true;
            self.request(&format!("ui/{}/load", p.id), "GET", url, None)
        }
        true
    }
    fn settings_height(&self) -> Pixels {
        let inset = if self.viewport.height < px(600.) {
            116.
        } else {
            140.
        };
        let extra = if self.panel.back.is_some() { 48. } else { 0. };
        (self.viewport.height - px(inset + extra))
            .max(px(165.))
            .min(px(665.))
    }
    fn short_settings(&self) -> bool {
        self.settings_height() < px(465.)
    }
    fn settings_nav(&self, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let selected = self.active_settings_section();
        let short = self.short_settings();
        let wide = self.settings_wide();
        let dimensions = menu_dimensions(
            f32::from(self.settings_height()),
            wide,
            self.snapshot.me.guest,
        );
        let accent = self.palette();
        let mut nav_panel = column()
            .h_full()
            .gap_0()
            .px_2()
            .py(px(if short || !dimensions.labels { 5. } else { 10. }))
            .bg(rgb(if accent.light { 0x191b22 } else { accent.side }))
            .rounded_lg();
        if let Some(nav) = p.fields.get("nav") {
            nav_panel = nav_panel.child(
                div()
                    .flex_none()
                    .mb_1()
                    .child(Input::new(nav).aria_label(self.tr("Search settings"))),
            );
        }
        let visible = self.settings_sections(&p.value("nav", cx));
        let mut d = column()
            .gap_0()
            .id("settings-sections")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        if visible.is_empty() {
            d = d.child(muted(self.tr("No matching settings")).py_3());
        }
        let mut group = "";
        let highlight = p.choices["search-index"].as_u64();
        for (i, (area, key, glyph, title)) in visible.into_iter().enumerate() {
            if group != area {
                if dimensions.labels {
                    d = d.child(
                        label(self.tr(area))
                            .h(px(26.))
                            .px_2()
                            .flex_none()
                            .flex()
                            .items_center(),
                    );
                } else if !group.is_empty() {
                    d = d.child(div().flex_none().h(px(1.)).bg(rgb(0x323441)));
                }
                group = area;
            }
            let active = highlight.map_or(key == selected, |n| n as usize == i);
            let name = self.tr(title);
            d = d.child(
                row()
                    .id(key)
                    .h(px(dimensions.row))
                    .px_2()
                    .flex_none()
                    .cursor_pointer()
                    .rounded_md()
                    .text_size(px(if short && wide { 13. } else { 14. }))
                    .text_color(rgb(if active { 0xf6f7ff } else { 0xd6d9e7 }))
                    .when(active, |d| {
                        d.bg(rgb(if accent.light {
                            0x373a55
                        } else {
                            accent.active
                        }))
                    })
                    .hover(|d| d.bg(rgb(0x383c4c)))
                    .child(icon(
                        glyph,
                        if short && wide { 15. } else { 17. },
                        if active { 0xb3b6ff } else { 0xb0b6ca },
                    ))
                    .child(div().min_w_0().flex_1().truncate().child(name))
                    .when(!wide, |d| d.child(icon("chevron-right", 15., 0xa6aec3)))
                    .on_click(cx.listener(move |v, _, w, cx| v.settings_to(key, w, cx))),
            );
        }
        nav_panel
            .child(d)
            .child(div().flex_none().h(px(1.)).bg(rgb(0x323441)).mt_1())
            .child(
                row()
                    .flex_none()
                    .h(px(29.))
                    .child(
                        row()
                            .id("settings-sign-out")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_color(rgb(0xff939e))
                            .text_size(px(13.))
                            .hover(|d| d.bg(rgb(0x462e39)))
                            .child(icon("log-out", 15., 0xff939e))
                            .child(self.tr("Sign out"))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.rt.prompt = Some(account::Prompt::Logout);
                                cx.notify()
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        row()
                            .id("footer-updates")
                            .gap_1()
                            .px_1()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|d| d.bg(rgb(0x383c4c)))
                            .child(icon("download", 14., 0xb3b6ff))
                            .when(short, |d| d.child(label(self.tr("Updates"))))
                            .child(label(env!("CARGO_PKG_VERSION")))
                            .on_click(cx.listener(|v, _, w, cx| v.settings_to("updates", w, cx))),
                    ),
            )
    }
    fn settings_title(&self) -> &'static str {
        match self.panel.kind.as_str() {
            "settings-avatar" => "Choose your profile picture",
            "settings-catalog" => "Profile catalog",
            "settings-unblock" => "Unblock",
            "settings-alerts" => "Chat notifications",
            key if security::title(key).is_some() => security::title(key).unwrap_or_default(),
            key if admin::title(key).is_some() => admin::title(key).unwrap_or_default(),
            _ => PAGES
                .iter()
                .find(|(_, id, _, _)| *id == self.active_settings_section())
                .map(|(_, _, _, label)| *label)
                .unwrap_or("Account settings"),
        }
    }
    pub fn settings_view(&self, d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let wide = self.settings_wide();
        let h = self.settings_height();
        let mut layout = row()
            .gap_2()
            .h(h)
            .w_full()
            .min_w_0()
            .flex_none()
            .items_start()
            .text_color(rgb(0xeceefa));
        if wide || p.kind == "settings" {
            layout = layout.child(
                div()
                    .id("settings-navigation")
                    .capture_key_down(
                        cx.listener(|v, ev: &KeyDownEvent, w, cx| v.settings_search_key(ev, w, cx)),
                    )
                    .h_full()
                    .min_h_0()
                    .when(wide, |d| d.w(px(229.)).flex_none())
                    .when(!wide, |d| d.flex_1())
                    .child(self.settings_nav(cx)),
            );
            if !wide {
                return d.child(layout);
            }
        }
        let title = self.tr(self.settings_title());
        let mut page = column()
            .gap_3()
            .px_2()
            .pb_4()
            .pt_1()
            .when(self.short_settings(), |d| d.gap_2().pb_1().pt_0());
        if !wide && p.back.is_none() {
            page = page.child(
                row()
                    .child(
                        control("back-settings", "arrow-left", self.tr("Back"), false)
                            .on_click(cx.listener(|v, _, w, cx| v.settings_to("settings", w, cx))),
                    )
                    .child(label(self.tr("Back to settings"))),
            )
        }
        page = page.child(row().child(heading(title).flex_1()).when(
            p.kind == "settings-audio",
            |d| {
                d.child(
                    chip("refresh-audio-devices", self.tr("Refresh devices"), false).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.rt.devices = sound::devices();
                            cx.notify()
                        }),
                    ),
                )
            },
        ));
        let body = match p.kind.as_str() {
            "settings" | "settings-profile" => self.profile_body(cx),
            "settings-avatar" => self.avatar_body(cx),
            "settings-catalog" => self.catalog_body(cx),
            "settings-appearance" => self.appearance_body(cx),
            "windows" => self.windows_settings_body(cx),
            "settings-audio" => column()
                .gap_3()
                .child(muted(self.tr(
                    "Select a device or use your Windows defaults. Changes apply immediately.",
                )))
                .child(self.audio_form(cx)),
            "settings-speech" => self.speech_voices_body(cx),
            "settings-notifications" => self.notifications_body(cx),
            "settings-alerts" => self.alerts_body(cx),
            "settings-language" => column()
                .gap_3()
                .child(p.select("language", &[("en-US", "English"), ("fa-IR", "فارسی")], cx))
                .child(muted(
                    self.tr("Language changes apply to your account on all devices."),
                ))
                .child(row().child(p.submit(self.tr("Save"), cx))),
            "settings-privacy" | "settings-unblock" => self.privacy_body(cx),
            "settings-storage" => self.storage_body(cx),
            "settings-updates" => self.updates_body(cx),
            k if security::title(k).is_some() => self.security_body(cx),
            k if admin::title(k).is_some() => self.admin_body(cx),
            _ => column(),
        };
        page = page.child(body);
        let content = column()
            .h_full()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .id(format!("settings-page-{}", p.id))
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .px_2()
                    .child(page),
            )
            .when(p.kind == "windows", |d| {
                d.child(self.windows_settings_footer(cx))
            });
        d.child(layout.child(content))
    }
    fn profile_body(&self, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let u = &self.snapshot.me;
        let mut card = column().rounded_lg().bg(rgb(0x272a35)).overflow_hidden();
        if let Some(image) = self.art.get(u.profile_banner.as_deref()) {
            card = card.child(img(image).w_full().h(px(83.)).object_fit(ObjectFit::Cover))
        } else if let Some(hex) = u
            .profile_accent
            .as_ref()
            .and_then(|s| s.strip_prefix('#'))
            .filter(|s| s.len() == 6)
            .and_then(|s| u32::from_str_radix(s, 16).ok())
        {
            card = card.child(div().bg(rgb(hex)).h(px(5.)).w_full())
        }
        card = card.child(
            row()
                .p_3()
                .gap_3()
                .when(self.short_settings(), |d| d.p_2())
                .child(self.portrait(
                    u,
                    if self.short_settings() { 40. } else { 53. },
                    self.rt.socket,
                ))
                .child(
                    column()
                        .flex_1()
                        .gap_1()
                        .child(heading(u.display_name.clone()))
                        .child(
                            label(if u.guest {
                                self.tr("Guest").to_owned()
                            } else {
                                format!("@{}", u.username)
                            })
                            .truncate(),
                        ),
                )
                .when(!u.guest, |d| {
                    d.child(button("avatar", self.tr("Change avatar"), false).on_click(
                        cx.listener(|v, _, w, cx| {
                            v.panel_go("settings-avatar", Value::Null, w, cx)
                        }),
                    ))
                }),
        );
        let mut body = column()
            .gap_3()
            .when(self.short_settings(), |d| d.gap_2())
            .child(card)
            .child(p.input("name", self.tr("Display name")));
        if let Some(bio) = &p.multiline {
            let n = bio.read(cx).value().encode_utf16().count();
            body = body.child(
                column()
                    .gap_1()
                    .child(row().child(label(self.tr("About you")).flex_1()).child(
                        label(format!("{n}/500")).when(n > 500, |d| d.text_color(rgb(0xff9499))),
                    ))
                    .child(Textarea::new(bio).aria_label(self.tr("About you"))),
            )
        }
        let mut choices = row().gap_1().flex_wrap();
        for (key, title, color) in [
            ("online", "Online", 0x68d69d),
            ("idle", "Idle", 0xf4c26d),
            ("busy", "Do not disturb", 0xf5818b),
        ] {
            let active = p.choices["status"] == key;
            choices = choices.child(
                row()
                    .id(key)
                    .flex_none()
                    .cursor_pointer()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .text_size(px(12.))
                    .rounded_md()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(if active { 0xffffff } else { 0xcbd1df }))
                    .bg(rgb(if active { 0x4a4b83 } else { 0x2d303c }))
                    .hover(|d| d.bg(rgb(0x474964)))
                    .child(div().size(px(7.)).flex_none().bg(rgb(color)).rounded_full())
                    .child(self.tr(title))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.panel.notice.clear();
                        v.panel.choices["status"] = json!(key);
                        cx.notify()
                    })),
            );
        }
        let status = column()
            .gap_1()
            .child(label(self.tr("Status")))
            .child(choices);
        let save = p.submit(self.tr("Save your profile"), cx);
        body = if self.short_settings() {
            body.child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .items_end()
                    .child(status)
                    .child(save),
            )
        } else {
            body.child(status).child(row().child(save))
        };
        if !u.guest
            && (self.catalog["grants"].get("profilePlus").is_some()
                || !items(&self.catalog["voices"]).is_empty()
                || items(&self.catalog["catalog"]).iter().any(|i| {
                    matches!(text(i, "kind"), "frame" | "banner" | "badge")
                        && i["active"] == true
                        && i["usable"] == true
                }))
        {
            body = body.child(separator()).child(panels::link(
                "settings-catalog",
                "sparkles",
                self.tr("Profile catalog"),
                Value::Null,
                cx,
            ))
        }
        body
    }
    fn privacy_body(&self, cx: &Context<Self>) -> Div {
        let mut d = column();
        if self.panel.kind == "settings-unblock" {
            let username = text(&self.panel.target, "name");
            return d
                .child(muted(format!(
                    "{}\n{username}",
                    self.tr("Allow direct messages again?")
                )))
                .child(row().child(self.panel.submit(self.tr("Unblock"), cx)));
        }
        d = d.child(label(self.tr("Blocked people")));
        if self.snapshot.blocked_users.is_empty() {
            return d.child(row().rounded_lg().bg(rgb(0x262a34)).p_4().gap_3()
                .child(div().size(px(44.)).rounded_full().bg(rgb(0x1d3b39)).flex_none().flex().items_center().justify_center()
                    .child(icon("shield-check",24.,0x80e0bd)))
                .child(column().flex_1().gap_1()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(self.tr("No blocked people.")))
                    .child(muted(self.tr("To stop direct messages from someone, open their profile and choose Block direct messages.")))));
        }
        for (i, u) in self.snapshot.blocked_users.iter().enumerate() {
            let dest = json!({"id":u.id,"name":u.display_name});
            d = d.child(
                row()
                    .id(("blocked-account", i))
                    .p_2()
                    .rounded_lg()
                    .bg(rgb(0x272a35))
                    .child(self.portrait(u, 34., false))
                    .child(
                        column()
                            .gap_0()
                            .flex_1()
                            .child(div().truncate().child(u.display_name.clone()))
                            .child(label(format!("@{}", u.username))),
                    )
                    .child(
                        button("unblock", self.tr("Unblock"), false).on_click(cx.listener(
                            move |v, _, w, cx| v.panel_go("settings-unblock", dest.clone(), w, cx),
                        )),
                    ),
            )
        }
        d
    }
    fn measure_cache(&self, panel: String, action: vault::CacheAction, cx: &mut Context<Self>) {
        use vault::CacheAction::*;
        let Some(vault) = self.local.vault.clone() else {
            return;
        };
        let owner = self.snapshot.me.id.clone();
        let server = self.origin.clone();
        let rooms: Vec<_> = self.rooms.iter().map(|r| r.id.clone()).collect();
        cx.spawn(async move |this, cx| {
            let (who, origin) = (owner.clone(), server.clone());
            let result = cx
                .background_spawn(async move { vault.cache_usage(&origin, &who, &rooms, action) })
                .await;
            let _ = this.update(cx, |v, cx| {
                if v.snapshot.me.id != owner || v.origin != server {
                    return;
                }
                if action == ClearImages {
                    v.files.images.clear();
                }
                if v.panel.id == panel {
                    v.panel.choices["checking"] = json!(false);
                    match result {
                        Err(_) => {
                            v.panel.error = v.tr("Could not access this account’s cache.").into()
                        }
                        Ok(usage) => {
                            v.panel.choices["size"] = json!(usage.images);
                            v.panel.choices["messages"] = json!(usage.messages);
                            v.panel.choices["partial"] = json!(usage.incomplete);
                            let note = match action {
                                ClearMessages if usage.messages != 0 || usage.incomplete => {
                                    "Some cached messages were left untouched."
                                }
                                ClearMessages => "Message cache cleared.",
                                ClearImages if usage.images != 0 => {
                                    "Some previews are still in use."
                                }
                                ClearImages => "Image previews cleared.",
                                SetLimit(_) => "Storage settings saved.",
                                Measure => "",
                            };
                            v.panel.notice = v.tr(note).into();
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn change_cache(&mut self, action: vault::CacheAction, cx: &mut Context<Self>) {
        if self.panel.choices["checking"] == true
            || self.panel.kind != "settings-storage"
            || self.panel.choices["account"] != self.snapshot.me.id
            || self.local.vault.is_none()
        {
            return;
        }
        if let vault::CacheAction::SetLimit(value) = action {
            let previous = self.preferences.cache_mib;
            self.preferences.cache_mib = vault::cache_limit(value);
            if !self.persist_local(cx) {
                self.preferences.cache_mib = previous;
                self.panel.error = self.tr("Could not save your storage settings.").into();
                cx.notify();
                return;
            }
        }
        self.panel.notice.clear();
        self.panel.error.clear();
        self.panel.choices["checking"] = json!(true);
        self.measure_cache(self.panel.id.clone(), action, cx);
        cx.notify()
    }
    fn storage_body(&self, cx: &Context<Self>) -> Div {
        let working = self.panel.choices["checking"] == true;
        let size = self.panel.choices["size"].as_u64().unwrap_or_default();
        let messages = self.panel.choices["messages"].as_u64().unwrap_or_default();
        let mib = vault::cache_limit(self.preferences.cache_mib);
        let limit = mib as f32 * 1024. * 1024.;
        let fraction = ((size as f32) / limit).clamp(0., 1.);
        let usage = if working {
            "…".to_owned()
        } else {
            format!("{} / {mib} MiB", transfer::pretty(size))
        };
        let path = self
            .files
            .folder
            .as_ref()
            .map(|d| d.display().to_string())
            .unwrap_or_else(|| self.tr("Ask where to save").into());
        let clearable = !working && self.local.vault.is_some();
        let mut limits = row().flex_wrap().child(label(self.tr("Media cache limit")));
        for (i, value) in [25, 50, vault::DEFAULT_CACHE_MIB, 100, 250, 500]
            .into_iter()
            .enumerate()
        {
            limits = limits.child(
                chip(
                    ("cache-limit", i),
                    if value == vault::DEFAULT_CACHE_MIB {
                        self.tr("Default").to_owned()
                    } else {
                        format!("{value} MiB")
                    },
                    value == mib,
                )
                .when(!clearable, |d| d.opacity(0.5).cursor_default())
                .when(clearable && value != mib, |d| {
                    d.on_click(cx.listener(move |v, _, _, cx| {
                        v.change_cache(vault::CacheAction::SetLimit(value), cx);
                    }))
                }),
            );
        }
        let history = column().gap_2().rounded_lg().bg(rgb(0x272a35)).p_3()
            .child(row().child(label(self.tr("Messages")).flex_1())
                .child(label(if working { "…".to_owned() } else { transfer::pretty(messages) })))
            .child(muted(self.tr("Only offline copies in listed conversations are cleared. Drafts and queued messages stay on this device.")))
            .when(self.panel.choices["partial"] == true, |d| {
                d.child(muted(self.tr("Some cached messages were left untouched.")))
            })
            .child(row().child(button("clear-history", self.tr("Clear message cache"), false)
                .when(!clearable || messages == 0, |d| d.opacity(0.5).cursor_default())
                .when(clearable && messages > 0, |d| d.on_click(cx.listener(|v, _, _, cx| {
                    v.change_cache(vault::CacheAction::ClearMessages, cx);
                })))));
        let cache = column()
            .gap_2()
            .bg(rgb(0x272a35))
            .rounded_lg()
            .p_3()
            .child(
                row()
                    .child(icon("hard-drive", 18., 0x9ca5fc))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.tr("Image cache")),
                    )
                    .child(label(usage)),
            )
            .child(
                div()
                    .h(px(5.))
                    .rounded_full()
                    .bg(rgb(0x414459))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .w(relative(fraction))
                            .bg(rgb(0x929bff)),
                    ),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(
                        button("clear-images", self.tr("Clear image previews"), false)
                            .when(!clearable, |d| d.opacity(0.5))
                            .when(clearable, |d| {
                                d.on_click(cx.listener(|v, _, _, cx| {
                                    v.change_cache(vault::CacheAction::ClearImages, cx);
                                }))
                            }),
                    )
                    .child(
                        muted(self.tr(
                            "Your account, chats, drafts and pending messages stay on this device.",
                        ))
                        .min_w(px(170.))
                        .flex_1()
                        .text_size(px(12.)),
                    ),
            );
        let options = column()
            .gap_0()
            .child(
                setting_switch(
                    "data-saver",
                    self.tr("Data Saver"),
                    self.preferences.data_saver,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.preferences.data_saver = !v.preferences.data_saver;
                    if !v.preferences.data_saver {
                        v.fetch_thumbs()
                    }
                    v.save_local(cx);
                    cx.notify()
                })),
            )
            .child(
                muted(self.tr("Open a chat image to load it. Dorham skips automatic previews."))
                    .px_2()
                    .text_size(px(12.)),
            );
        let destination = column()
            .gap_1()
            .child(label(self.tr("Download folder")))
            .child(
                row()
                    .flex_wrap()
                    .child(div().min_w_0().flex_1().truncate().text_sm().child(path))
                    .child(
                        button("choose-folder", self.tr("Choose folder"), false)
                            .on_click(cx.listener(|v, _, _, cx| v.choose_folder(cx))),
                    )
                    .when(self.files.folder.is_some(), |d| {
                        d.child(
                            button("use-default", self.tr("Ask where to save"), false).on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.files.folder = None;
                                    v.save_local(cx);
                                    cx.notify()
                                }),
                            ),
                        )
                    }),
            )
            .child(
                option(
                    "transfers",
                    "arrow-down-up",
                    self.tr("View transfers"),
                    false,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.files.open = true;
                    cx.notify()
                })),
            );
        column()
            .gap_2()
            .child(cache.child(limits))
            .child(history)
            .child(options)
            .child(separator())
            .child(destination)
    }
    pub fn settings_submit(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        let p = &self.panel;
        if p.busy || p.choices["account"] != self.snapshot.me.id || self.me.is_none() {
            return;
        }
        match p.kind.as_str() {
            "settings" | "settings-profile" | "settings-language" => self.save_profile(cx),
            "settings-unblock" if safe_key(text(&p.target, "id")) => self.panel_request(
                "unblocked",
                "POST",
                format!("/users/{}/block", text(&p.target, "id")),
                Some(json!({"blocked":false})),
                cx,
            ),
            k if security::title(k).is_some() => self.security_submit(cx),
            k if admin::title(k).is_some() => self.admin_submit(cx),
            _ => {}
        }
    }
    pub fn settings_result(
        &mut self,
        action: &str,
        value: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel.choices["account"] != self.snapshot.me.id || self.me.is_none() {
            return;
        }
        match action {
            "profile-saved" => self.saved_profile(&value, w, cx),
            "asset-saved" | "photo-saved" | "speech-saved" => {
                if self.panel.kind == "settings-avatar" {
                    self.panel.choices["chosen"] = if action == "photo-saved" {
                        self.panel.choices["pending-picture"].clone()
                    } else {
                        Value::Null
                    };
                }
                if action == "speech-saved" {
                    let voice = self.panel.choices["proposed-voice"].clone();
                    self.panel.choices["voice"] = voice.clone();
                    self.catalog["plusSelected"] = json!(voice == "plus");
                    self.catalog["selectedSpeechVoice"] = voice;
                    self.refresh_catalog();
                }
                self.panel.notice = self
                    .tr(if action == "photo-saved" {
                        "Profile picture saved."
                    } else {
                        "Saved"
                    })
                    .into();
                let _ = self.tx.send(Command::Reload);
            }
            "unblocked" => {
                self.open_panel("settings-privacy", Value::Null, w, cx);
                let _ = self.tx.send(Command::Reload);
            }
            k if k.starts_with("security-") || k.starts_with("settings-revoke-all:") => {
                self.security_result(action, value, w, cx)
            }
            k if k.starts_with("admin-") => self.admin_result(action, value, w, cx),
            _ => self.panel.data = value,
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{PAGES, Preferences, confirmed_global_signout, issued_codes, menu_dimensions};
    use serde_json::json;
    #[test]
    fn signout_requires_an_explicit_action_a_success_receipt_and_the_same_user() {
        let tag = "settings-revoke-all:test-01";
        let ok = json!({"success":true});
        assert!(confirmed_global_signout(tag, &ok, "test-01"));
        for reply in [
            json!({"success":false}),
            json!({"success":"true"}),
            json!(null),
            json!({"error":"Offline"}),
            json!({}),
        ] {
            assert!(!confirmed_global_signout(tag, &reply, "test-01"));
        }
        for owner in ["", "test-02", "test", "test-010"] {
            assert!(!confirmed_global_signout(tag, &ok, owner))
        }
        for action in [
            "security-password",
            "security-revoked",
            "security-issued:test-01",
            "settings-revoke-all",
            "security-registered",
            "load",
            "profile-saved",
        ] {
            assert!(!confirmed_global_signout(action, &ok, "test-01"))
        }
        assert!(!confirmed_global_signout("settings-revoke-all:", &ok, ""));
    }
    #[test]
    fn late_recovery_codes_are_scoped_and_malformed_replies_rejected() {
        let reply = json!({"codes":["fake-code","abc_123"]});
        let action = "security-issued:test-01";
        assert_eq!(issued_codes(action, &reply, "test-01").unwrap().len(), 2);
        assert!(issued_codes(action, &reply, "test-02").is_none());
        assert!(issued_codes("load", &reply, "test-01").is_none());
        for v in [
            json!({"codes":[]}),
            json!({"codes":[null]}),
            json!({"codes":["fake",""]}),
            json!({"codes":["bad\r\nmessage"]}),
            json!({"codes":["a","../b"]}),
            json!({"codes":vec!["test";17]}),
        ] {
            assert!(issued_codes(action, &v, "test-01").is_none())
        }
    }
    #[test]
    fn local_preferences_are_backward_compatible_and_never_serialize_auth_secrets() {
        let payload = json!({"password":"secret","secret":"secret","codes":["secret"],"access":"secret","refresh":"secret","voice":false,"volume":40});
        let prefs = serde_json::from_value::<Preferences>(payload).unwrap();
        assert!(!prefs.voice);
        assert!(!prefs.speech_notice_seen);
        assert!(prefs.messages);
        assert_eq!(prefs.volume, 40);
        assert_eq!(prefs.cache_mib, 96);
        assert_eq!(prefs.theme, "dark");
        assert_eq!(prefs.legacy_palette, "default");
        assert!(!serde_json::to_string(&prefs).unwrap().contains("secret"));
    }
    #[test]
    fn search_works_in_either_language_and_hides_admin_from_guests() {
        for (q, key) in [
            ("avatar", "settings-profile"),
            ("خدیجه", "settings-speech"),
            ("tts", "settings-speech"),
            ("میكروفون", "settings-audio"),
            ("گذرواژه", "settings-security"),
            ("data saver", "settings-storage"),
            ("حافظه‌ موقت", "settings-storage"),
            ("farsi", "settings-language"),
            ("نسخه", "settings-updates"),
        ] {
            assert!(
                super::matching_sections(q, false)
                    .iter()
                    .any(|entry| entry.1 == key),
                "{q}"
            );
        }
        assert!(super::matching_sections("administrator", true).is_empty());
        assert_eq!(super::matching_sections("  ", false).len(), PAGES.len());
        for &(_, _, _, title) in PAGES {
            assert_ne!(super::style::persian(title), title, "{title}")
        }
    }
    #[test]
    fn settings_search_opens_the_control_instead_of_release_notes_or_overlay() {
        for (query, expected) in [
            ("update", "updates"),
            ("automatic install", "updates"),
            ("به روز رسانی", "updates"),
            ("push to talk", "keys"),
            ("میانبر", "keys"),
            ("tray", "desktop"),
            ("opacity", "overlay"),
            ("noise suppression", "settings-audio"),
            ("release changes", "settings-updates"),
        ] {
            let hits = super::matching_sections(query, false);
            assert_eq!(hits.first().map(|s| s.1), Some(expected), "{query}");
        }
        let mut sections = std::collections::BTreeSet::new();
        for &(group, key, _, _) in PAGES {
            assert!(sections.insert(key));
            assert_ne!(super::style::persian(group), group);
            assert!(key.starts_with("settings-") || super::is_windows_section(key));
        }
    }
    #[test]
    fn arrow_navigation_wraps_and_ignores_no_matches() {
        assert_eq!(super::move_search("down", 2, 3), Some(0));
        assert_eq!(super::move_search("up", 0, 3), Some(2));
        assert_eq!(super::move_search("up", 8, 0), None);
        assert_eq!(super::move_search("left", 0, 3), None);
        assert_eq!(super::move_search("down", 20, 1), Some(0));
    }
    #[test]
    fn navigation_fits_both_reference_sizes() {
        for guest in [false, true] {
            let rows = (PAGES.len() - usize::from(guest)) as f32;
            for h in [365., 465., 471., 560., 665.] {
                let menu = menu_dimensions(h, true, guest);
                let visible = rows
                    - if super::compact_updates(h, true, guest) {
                        1.
                    } else {
                        0.
                    };
                let used = menu.row * visible + if menu.labels { 195. } else { 88. };
                // On short windows the middle list scrolls. Search and sign out stay pinned.
                assert!(used <= h || (h < 471. && menu.row == 27.));
                assert!(menu.row >= 27.);
            }
            assert!(menu_dimensions(340., false, guest).row >= 37.);
        }
    }
}

/// Runs only in the isolated GPUI window fixture against verify.mjs's
/// disposable Go instance. Never opens a device, sends a password or logs out.
#[cfg(feature = "loopback-test")]
impl Desktop {
    pub fn fixture_settings_tick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if std::env::var("DORHAM_SETTINGS_TEST").as_deref() != Ok("1")
            || self.route != "Local test"
            || self.origin != "http://127.0.0.1:38473"
            || self.snapshot.me.username != "preview_test"
            || self.snapshot.me.guest
            || self.me.is_none()
            || !self.exercised
            || !self.chat.synced
            || self.panel.busy
            || std::env::var_os("DORHAM_FIXTURE_OFFLINE").is_some()
            || std::env::var_os("DORHAM_FIXTURE_REPLAY").is_some()
        {
            return;
        }
        let Some(dir) = std::env::var_os("DORHAM_FIXTURE_PROFILE").map(std::path::PathBuf::from)
        else {
            return;
        };
        if !dir.is_absolute() || !dir.is_dir() {
            return;
        }
        let done = dir.join("settings-ok");
        if done.exists() {
            return;
        }
        let step = self.panel.choices["fixture"].as_u64().unwrap_or_default();
        let uid = self.snapshot.me.id.clone();
        let original = self.panel.choices["original"].clone();
        let original = if step == 0 {
            if self.panel.active() {
                return;
            }
            json!({"uid":uid,"name":self.snapshot.me.display_name,"bio":self.snapshot.me.bio,
              "status":state(&self.snapshot.me.status),"language":self.snapshot.me.language.as_deref().unwrap_or("en-US"),
              "preferences":self.preferences,"audio":self.rt.settings})
        } else {
            original
        };
        assert_eq!(original["uid"], uid, "Settings fixture changed identity");
        assert!(
            self.panel.error.is_empty(),
            "Settings fixture request failed at stage {step}"
        );
        const BIO: &str = "Native profile · دورهم";
        match step {
            0 => {
                self.open_panel("settings-profile", Value::Null, w, cx);
                field(&self.panel.fields["name"], "  ".to_owned(), w, cx);
                self.submit_panel(w, cx);
                assert!(!self.panel.error.is_empty() && !self.panel.busy);
                field(
                    &self.panel.fields["name"],
                    "Native QA Profile".to_owned(),
                    w,
                    cx,
                );
                compose_text(
                    self.panel.multiline.as_ref().unwrap(),
                    BIO.to_owned(),
                    w,
                    cx,
                );
                self.panel.choices["status"] = json!("idle");
                self.panel_go("settings-avatar", Value::Null, w, cx);
                assert_eq!(self.panel.kind, "settings-avatar");
                self.open_panel("settings-profile", Value::Null, w, cx);
                assert_eq!(self.panel.value("name", cx), "Native QA Profile");
                assert_eq!(
                    self.panel
                        .multiline
                        .as_ref()
                        .unwrap()
                        .read(cx)
                        .value()
                        .as_ref(),
                    BIO
                );
                assert_eq!(self.panel.choices["status"], "idle");
                self.submit_panel(w, cx);
                assert!(self.panel.busy);
            }
            1 => {
                assert_eq!(self.snapshot.me.bio, BIO);
                self.open_panel("settings-language", Value::Null, w, cx);
                self.panel.choices["language"] = json!("fa-IR");
                self.submit_panel(w, cx);
            }
            2 => {
                assert_eq!(self.snapshot.me.language.as_deref(), Some("fa-IR"));
                assert_ne!(self.tr("Account settings"), "Account settings");
                self.open_panel("settings-appearance", Value::Null, w, cx);
                let theme = if self.legacy { "ocean" } else { "onyx" };
                self.set_look(self.legacy, Some(theme), cx);
                self.open_panel("settings-notifications", Value::Null, w, cx);
                self.preferences.large_text = true;
                self.preferences.messages = false;
                self.preferences.volume = 40;
                self.preferences.data_saver = true;
                self.preferences.cache_mib = 250;
                self.rt.settings.mic_boost = true;
                self.rt.settings.gain = 500;
                self.rt.settings.playback_boost = true;
                self.rt.settings.volume = 220;
                self.rt.settings.strong = true;
                self.rt.settings.clarity = true;
                self.rt.settings.levels.insert("fixture-peer".into(), 330);
                self.rt
                    .settings
                    .levels
                    .insert("stream:fixture-peer".into(), 370);
                assert!(self.persist_local(cx));
                let saved: Value = self
                    .local
                    .vault
                    .as_ref()
                    .unwrap()
                    .load_scoped(&self.origin, &uid, "account")
                    .unwrap()
                    .unwrap();
                assert_eq!(saved["preferences"], json!(self.preferences));
                assert_eq!(saved["audio"], json!(self.rt.settings));
                self.rt.settings = serde_json::from_value(original["audio"].clone()).unwrap();
                self.preferences = serde_json::from_value(original["preferences"].clone()).unwrap();
                assert!(self.persist_local(cx));
                self.panel_request("load", "GET", "/bootstrap", None, cx);
            }
            3 => {
                let me = &self.panel.data["me"];
                assert_eq!(me["id"], uid);
                assert_eq!(me["displayName"], "Native QA Profile");
                assert_eq!(me["bio"], BIO);
                assert_eq!(me["status"], "idle");
                assert_eq!(me["language"], "fa-IR");
                self.open_panel("settings-security", Value::Null, w, cx);
            }
            4 => {
                let sessions = items(&self.panel.data["sessions"]);
                assert_eq!(sessions.iter().filter(|s| s["current"] == true).count(), 1);
                let peer = sessions
                    .iter()
                    .find(|s| s["current"] == false)
                    .cloned()
                    .expect("Synthetic setup session");
                self.panel_go("settings-revoke", peer, w, cx);
                assert_eq!(self.panel.kind, "settings-revoke");
                assert!(!self.panel.busy);
                self.open_panel("settings-recovery", Value::Null, w, cx);
            }
            5 => {
                assert!(
                    self.panel.data["codesRemaining"]
                        .as_u64()
                        .is_some_and(|count| count > 0)
                );
                self.panel_go("settings-codes", Value::Null, w, cx);
                self.submit_panel(w, cx);
                assert!(!self.panel.error.is_empty() && !self.panel.busy);
                self.open_panel("settings-language", Value::Null, w, cx);
                self.panel.choices["language"] = original["language"].clone();
                self.submit_panel(w, cx);
            }
            6 => {
                self.open_panel("settings-profile", Value::Null, w, cx);
                field(
                    &self.panel.fields["name"],
                    text(&original, "name").to_owned(),
                    w,
                    cx,
                );
                compose_text(
                    self.panel.multiline.as_ref().unwrap(),
                    text(&original, "bio").to_owned(),
                    w,
                    cx,
                );
                self.panel.choices["status"] = original["status"].clone();
                self.submit_panel(w, cx);
            }
            7 => self.open_panel("settings-security", Value::Null, w, cx),
            8 => {
                let sessions = items(&self.panel.data["sessions"]);
                assert!(
                    sessions.iter().any(|s| s["current"] == true)
                        && sessions.iter().any(|s| s["current"] == false)
                );
                let me = &self.snapshot.me;
                assert_eq!(me.display_name, text(&original, "name"));
                assert_eq!(me.bio, text(&original, "bio"));
                assert_eq!(me.status, text(&original, "status"));
                assert_eq!(
                    me.language.as_deref().unwrap_or("en-US"),
                    text(&original, "language")
                );
                self.close_panel(w, cx);
                std::fs::write(done, b"passed").expect("Settings result marker");
                return;
            }
            _ => return,
        }
        self.panel.choices["original"] = original;
        self.panel.choices["fixture"] = json!(step + 1);
        cx.notify();
    }
}
