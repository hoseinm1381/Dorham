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
    pub desktop_alerts: bool,
    pub message_previews: bool,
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
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            messages: true,
            desktop_alerts: true,
            message_previews: true,
            notice_revision: 0,
            alerts: HashMap::new(),
            voice: true,
            volume: 75,
            theme: "dark".into(),
            legacy_palette: "default".into(),
            large_text: false,
            data_saver: false,
        }
    }
}
fn setting_switch(id: &'static str, title: impl Into<SharedString>, on: bool) -> Stateful<Div> {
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
    (
        "Preferences",
        "settings-appearance",
        "palette",
        "Appearance",
    ),
    ("Preferences", "settings-audio", "headphones", "Audio"),
    ("Preferences", "windows", "monitor", "Windows & overlay"),
    (
        "Preferences",
        "settings-notifications",
        "bell",
        "Notifications",
    ),
    ("Preferences", "settings-language", "globe", "Language"),
    (
        "Preferences",
        "settings-storage",
        "hard-drive",
        "Storage & Downloads",
    ),
    (
        "About Dorham",
        "settings-updates",
        "circle-question-mark",
        "What’s new",
    ),
    (
        "About Dorham",
        "settings-advanced",
        "shield-check",
        "Advanced",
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
            "settings-audio"=>"microphone input output volume suppression صوت میکروفون ورودی خروجی بلندگو نویز",
            "windows"=>"game overlay hotkey startup tray update بازی میانبر شروع ویندوز به روزرسانی",
            "settings-notifications"=>"volume sounds alerts mute silent message mentions اعلان صدا بلندی هشدار پیام بی صدا",
            "settings-storage"=>"data saver cache folder files transfer دانلود حافظه موقت داده پوشه فایل انتقال",
            "settings-language"=>"english persian farsi فارسی انگلیسی زبان",
            "settings-updates"=>"release changes versions نسخه تغییرات جدید",
            _=>"",
        };
        let terms=search_text(&format!("{key} {area} {title} {} {} {aliases}",style::persian(area),style::persian(title)));
        query.split_whitespace().all(|word|terms.contains(word))
    }).collect()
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
fn menu_dimensions(height: f32, wide: bool, guest: bool) -> MenuDimensions {
    let rows = (PAGES.len() - usize::from(guest)) as f32;
    let labels = !wide || height >= 465.;
    // Search, outer padding, group dividers and sign-out row.
    let inset = if labels { 169. } else { 84. };
    let row = ((height - inset) / rows)
        .floor()
        .clamp(if wide { 24. } else { 37. }, 38.);
    MenuDimensions { row, labels }
}
impl Desktop {
    fn settings_wide(&self) -> bool {
        self.viewport.width > px(680.)
    }
    fn settings_sections(&self, query: &str) -> Vec<Section> {
        matching_sections(query, self.snapshot.me.guest)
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
        match section {
            "settings-audio" => {
                self.audio_preferences();
                cx.notify()
            }
            "windows" => self.panel_go("windows", Value::Null, w, cx),
            _ => self.open_panel(section, Value::Null, w, cx),
        }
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
                if let Some((_, key, _, _)) = v
                    .settings_sections(input.read(cx).value().trim())
                    .get(v.panel.choices["search-index"].as_u64().unwrap_or_default() as usize)
                    .copied()
                {
                    v.settings_to(key, w, cx)
                }
            }
        })
        .detach();
        if p.fields.is_empty() || (p.kind == "settings" && !self.settings_wide()) {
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
            .or_else(|| sections.iter().position(|s| s.1 == Self::section(&p.kind)))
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
                    self.measure_cache(p.id.clone(), false, cx);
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
        p.title = self.tr("Account settings").into();
        p.icon = "settings";
        p.width = 1050.;
        if let Some(url) = load.take() {
            p.busy = true;
            self.request(&format!("ui/{}/load", p.id), "GET", url, None)
        }
        self.settings_search(p, w, cx);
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
        let selected = Self::section(&p.kind);
        let short = self.short_settings();
        let wide = self.settings_wide();
        let dimensions = menu_dimensions(
            f32::from(self.settings_height()),
            wide,
            self.snapshot.me.guest,
        );
        let accent = self.palette();
        let mut d = column()
            .gap_0()
            .px_2()
            .py(px(if short { 5. } else { 10. }))
            .bg(rgb(if accent.light { 0x191b22 } else { accent.side }))
            .rounded_lg();
        if let Some(nav) = p.fields.get("nav") {
            d = d.child(
                div()
                    .flex_none()
                    .mb_1()
                    .child(Input::new(nav).aria_label(self.tr("Search settings"))),
            );
        }
        let visible = self.settings_sections(&p.value("nav", cx));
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
        d.child(div().flex_none().h(px(1.)).bg(rgb(0x323441)).mt_1())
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
                    .child(label(env!("CARGO_PKG_VERSION")).pr_1().truncate()),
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
            key => PAGES
                .iter()
                .find(|(_, id, _, _)| *id == Self::section(key))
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
                    .overflow_y_scroll()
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
                        control("back-settings", "arrow-left", self.tr("Back"), false).on_click(
                            cx.listener(|v, _, w, cx| v.open_panel("settings", Value::Null, w, cx)),
                        ),
                    )
                    .child(label(self.tr("Back to settings"))),
            )
        }
        page = page.child(heading(title));
        let body = match p.kind.as_str() {
            "settings" | "settings-profile" => self.profile_body(cx),
            "settings-avatar" => self.avatar_body(cx),
            "settings-catalog" => self.catalog_body(cx),
            "settings-appearance" => self.appearance_body(cx),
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
        d.child(
            layout.child(
                div()
                    .id(format!("settings-page-{}", p.id))
                    .h_full()
                    .overflow_y_scroll()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .child(page),
            ),
        )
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
    fn measure_cache(&self, panel: String, clear: bool, cx: &mut Context<Self>) {
        let Some(vault) = self.local.vault.clone() else {
            return;
        };
        let owner = self.snapshot.me.id.clone();
        cx.spawn(async move |this, cx| {
            // A large gallery can contain thousands of files. Keep directory
            // enumeration off the UI thread, even if the device is offline.
            let bytes = cx
                .background_spawn(async move {
                    if clear {
                        vault.clear_images();
                    }
                    vault.cache_size()
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                if v.snapshot.me.id != owner {
                    return;
                }
                if clear {
                    v.files.images.clear();
                    v.art.clear();
                }
                if v.panel.id == panel {
                    v.panel.choices["checking"] = json!(false);
                    v.panel.choices["size"] = json!(bytes);
                    if clear {
                        v.panel.notice = v
                            .tr(if bytes == 0 {
                                "Image previews cleared."
                            } else {
                                "Some previews are still in use."
                            })
                            .into();
                    }
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn storage_body(&self, cx: &Context<Self>) -> Div {
        let working = self.panel.choices["checking"] == true;
        let size = self.panel.choices["size"].as_u64().unwrap_or_default();
        let limit = 96. * 1024. * 1024.;
        let fraction = ((size as f32) / limit).clamp(0., 1.);
        let usage = if working {
            "…".to_owned()
        } else {
            format!("{} / 96 MiB", transfer::pretty(size))
        };
        let path = self
            .files
            .folder
            .as_ref()
            .map(|d| d.display().to_string())
            .unwrap_or_else(|| self.tr("Ask where to save").into());
        let clearable = !working && self.local.vault.is_some();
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
                                    if v.panel.choices["checking"] == true {
                                        return;
                                    }
                                    v.panel.notice.clear();
                                    v.panel.choices["checking"] = json!(true);
                                    v.measure_cache(v.panel.id.clone(), true, cx);
                                    cx.notify()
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
            .child(cache)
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
                    self.panel.choices["voice"] = self.panel.choices["proposed-voice"].clone()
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
        assert!(prefs.messages);
        assert_eq!(prefs.volume, 40);
        assert_eq!(prefs.theme, "dark");
        assert_eq!(prefs.legacy_palette, "default");
        assert!(!serde_json::to_string(&prefs).unwrap().contains("secret"));
    }
    #[test]
    fn search_works_in_either_language_and_hides_admin_from_guests() {
        for (q, key) in [
            ("avatar", "settings-profile"),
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
            for h in [365., 465., 560., 665.] {
                let menu = menu_dimensions(h, true, guest);
                let used = menu.row * rows + if menu.labels { 169. } else { 84. };
                assert!(used <= h);
                assert!(menu.row >= 24.);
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
              "preferences":self.preferences})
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
