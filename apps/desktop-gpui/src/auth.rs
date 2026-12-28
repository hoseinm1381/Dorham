use super::visual::{icon, label};
use super::*;
use serde_json::json;
use std::time::{Duration, Instant};
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Login,
    Register,
    Guest,
    Recover,
    Password,
    Server,
}
pub struct Access {
    pub recovery: Reminder,
    language: &'static str,
    pub user: Entity<InputState>,
    pub password: Entity<InputState>,
    pub display: Entity<InputState>,
    pub invite: Entity<InputState>,
    pub code: Entity<InputState>,
    pub host: Entity<InputState>,
    pub page: Page,
    pub codes: Vec<String>,
    pub started: Option<Instant>,
    pub phase_started: Instant,
    pub route_requested: Option<bool>,
    pub fallback: Option<bool>,
    pub relay: bool,
    pub collapsed: bool,
    pub offline: bool,
    pub message: String,
}
impl Access {
    pub fn new(w: &mut Window, cx: &mut Context<Desktop>) -> Self {
        Self {
            recovery: Reminder::Unchecked,
            language: system_language(),
            user: cx.new(|cx| InputState::new(w, cx).placeholder("Your username")),
            password: cx.new(|cx| {
                InputState::new(w, cx)
                    .placeholder("At least 8 characters")
                    .masked(true)
            }),
            display: cx.new(|cx| InputState::new(w, cx).placeholder("What should we call you?")),
            invite: cx.new(|cx| InputState::new(w, cx).placeholder("Invite link or code")),
            code: cx.new(|cx| {
                InputState::new(w, cx)
                    .masked(true)
                    .placeholder("One-time recovery code")
            }),
            host: cx.new(|cx| InputState::new(w, cx).placeholder("https://dorhamapp.ir")),
            page: Page::Login,
            codes: vec![],
            started: Some(Instant::now()),
            phase_started: Instant::now(),
            route_requested: None,
            fallback: None,
            relay: false,
            collapsed: false,
            offline: false,
            message: String::new(),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reminder {
    Unchecked,
    Requested,
    Visible,
    Dismissed,
}
impl Reminder {
    pub fn request(&mut self, eligible: bool) -> bool {
        if eligible && *self == Self::Unchecked {
            *self = Self::Requested;
            true
        } else {
            false
        }
    }
    pub fn receive(&mut self, prompt: bool) {
        if *self == Self::Requested {
            *self = if prompt {
                Self::Visible
            } else {
                Self::Dismissed
            };
        }
    }
}
fn system_language() -> &'static str {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // The primary LANGID occupies the low ten bits. LANG_PERSIAN is 0x29.
    if unsafe { GetUserDefaultUILanguage() } & 0x03ff == 0x29 {
        "fa-IR"
    } else {
        "en-US"
    }
}
pub fn invite_code(raw: &str) -> String {
    let s = raw.trim();
    if let Ok(url) = url::Url::parse(s) {
        if let Some((_, v)) = url.query_pairs().find(|(k, _)| k == "invite") {
            return v.into_owned();
        }
        if let Some(path) = url.path().strip_prefix("/invite/") {
            return path.trim_end_matches('/').to_owned();
        }
        return String::new();
    }
    s.to_owned()
}
pub fn entry(label: &str, input: &Entity<InputState>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(label.to_owned()),
        )
        .child(
            div()
                .bg(rgb(0x171820))
                .border_1()
                .border_color(rgb(0x343743))
                .rounded_md()
                .py_1()
                .px_2()
                .child(Input::new(input).appearance(false)),
        )
}
fn should_notify_tick(
    typing_changed: bool,
    connecting: bool,
    window_hidden: bool,
    whole_second: bool,
    connection_panel: bool,
    in_call: bool,
    visible_voice_timer: bool,
) -> bool {
    if typing_changed || connecting {
        return true;
    }
    if window_hidden || !whole_second {
        return false;
    }
    connection_panel || in_call || visible_voice_timer
}

impl Desktop {
    fn has_visible_voice_timer(&self) -> bool {
        if self.server.is_empty() || self.rt.directory.is_empty() {
            return false;
        }
        self.rt.directory.iter().any(|r| {
            r["startedAt"].as_i64().is_some_and(|n| n > 0)
                && r["channelId"].as_str().is_some_and(|cid| {
                    self.snapshot
                        .channels
                        .iter()
                        .any(|c| c.id == cid && c.server_id == self.server)
                })
        })
    }
    pub(crate) fn clear_access_inputs(&self, w: &mut Window, cx: &mut Context<Self>) {
        for input in [
            &self.access.invite,
            &self.access.display,
            &self.access.code,
            &self.access.password,
            &self.access.user,
        ] {
            field(input, String::new(), w, cx);
        }
    }
    pub fn timer(w: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(w, async move |this, cx| {
            let mut tick: u64 = 0;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                tick = tick.wrapping_add(1);
                let whole_second = tick.is_multiple_of(2);
                if this
                    .update_in(cx, |v, w, cx| {
                        v.drive_outbox(cx);
                        v.read_tick(w, cx);
                        v.update_connection();
                        v.activity_tick(w, cx);
                        #[cfg(feature = "loopback-test")]
                        {
                            v.fixture_panel(w, cx);
                            v.fixture_settings_tick(w, cx);
                        }
                        let typing = v.rt.typing.len();
                        v.rt.typing
                            .retain(|_, t| t.elapsed() < Duration::from_secs(5));
                        if should_notify_tick(
                            typing != v.rt.typing.len(),
                            v.access.started.is_some(),
                            v.windows.window_hidden(),
                            whole_second,
                            v.panel.kind == "connection",
                            v.rt.call.active(),
                            v.has_visible_voice_timer(),
                        ) {
                            cx.notify()
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }
    pub fn login(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let page = self.access.page;
        if self.busy || self.me.is_some() {
            return;
        }
        self.error.clear();
        self.access.message.clear();
        let name = self.access.user.read(cx).value().trim().to_owned();
        let password = self.access.password.read(cx).value().to_string();
        let display = self.access.display.read(cx).value().trim().to_owned();
        let code = self.access.code.read(cx).value().trim().to_owned();
        let invite = invite_code(&self.access.invite.read(cx).value());
        let id = uuid::Uuid::new_v4().to_string();
        use Page::*;
        if page == Server {
            let value = self.access.host.read(cx).value().trim().to_owned();
            match vault::origin(&value) {
                Ok(origin) if !self.local.restoring => {
                    self.clear_access_inputs(w, cx);
                    self.access.page = Login;
                    self.busy = true;
                    self.access.started = Some(Instant::now());
                    let _ = self.tx.send(Command::Server(origin));
                }
                _ => self.error = "Enter an HTTPS server address.".into(),
            }
        } else if self.route == "Offline"
            || self.local.vault.is_none()
            || self.local.restoring && page != Password
        {
            self.access.started = Some(Instant::now());
            self.access.offline = false;
            self.busy = true;
            self.route = "Connecting…";
            let _ = self.tx.send(Command::Connect);
        } else if matches!(page, Login | Register | Recover) && name.is_empty() {
            self.error = "Enter your username.".into()
        } else if page != Guest && !(8..=128).contains(&password.chars().count()) {
            self.error = "Use a password of 8 to 128 characters.".into()
        } else if matches!(page, Register | Guest) && !(1..=48).contains(&display.chars().count()) {
            self.error = "Use a display name of 1 to 48 characters.".into()
        } else if page == Guest && !(10..=100).contains(&invite.len()) {
            self.error = "Enter a valid invitation.".into()
        } else if page == Recover && code.is_empty() {
            self.error = "Enter a one-time recovery code.".into()
        } else {
            let (action, body) = match page {
                Login => (
                    "login",
                    json!({"username":name,"password":password,"requestId":id}),
                ),
                Register => (
                    "register",
                    json!({"displayName":display,"username":name,"password":password,"language":self.access.language,"requestId":id}),
                ),
                Guest => (
                    "guest",
                    json!({"displayName":display,"code":invite,"language":self.access.language,"requestId":id}),
                ),
                Recover => (
                    "recover",
                    json!({"username":name,"password":password,"code":code,"requestId":id}),
                ),
                Password => ("password", json!({"password":password,"requestId":id})),
                _ => return,
            };
            self.busy = true;
            field(&self.access.password, String::new(), w, cx);
            field(&self.access.code, String::new(), w, cx);
            let _ = self.tx.send(Command::Authenticate(action, body));
        }
        cx.notify()
    }
    fn switch_auth(
        &self,
        page: Page,
        id: &'static str,
        text: &'static str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .text_color(rgb(0xaba9ff))
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(13.))
            .hover(|d| d.underline())
            .child(text)
            .on_click(cx.listener(move |v, _, w, cx| {
                if v.busy {
                    return;
                }
                v.access.page = page;
                v.error.clear();
                v.access.message.clear();
                field(&v.access.code, String::new(), w, cx);
                field(&v.access.password, String::new(), w, cx);
                if page == Page::Server {
                    field(&v.access.host, v.origin.clone(), w, cx)
                }
                cx.notify()
            }))
    }
    pub fn auth_form(&self, mut form: Div, cx: &Context<Self>) -> Div {
        use Page::*;
        let page = self.access.page;
        let restoring = self.local.restoring && page != Password;
        let (title, details, primary) = if restoring {
            (
                "Welcome back.",
                "Your account is saved on this device. Dorham will reconnect automatically.",
                "Retry now",
            )
        } else {
            match page {
                Login => (
                    "Welcome back.",
                    "Good to see you. Pick up where you left off.",
                    "Let’s get you in",
                ),
                Register => (
                    "Make yourself at home.",
                    "Create an account and find your people.",
                    "Create account",
                ),
                Guest => (
                    "Join as a guest.",
                    "Use an invitation to join your friends.",
                    "Join invitation",
                ),
                Recover => (
                    "Recover your account.",
                    "Enter a one-time recovery code and choose a new password. This signs out all devices.",
                    "Reset password",
                ),
                Server => (
                    "Server address",
                    "Connect to Dorham or your own secure server.",
                    "Connect",
                ),
                Password => (
                    "Choose a new password",
                    "Replace your temporary password to continue.",
                    "Update password",
                ),
            }
        };
        form = form
            .child(
                div()
                    .text_size(px(29.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(muted(details));
        if !restoring {
            if matches!(page, Register | Guest) {
                let mut language = widgets::row().child(label("Language").flex_1());
                for (id, name) in [("en-US", "English"), ("fa-IR", "فارسی")] {
                    language = language.child(
                        widgets::chip(id, name, self.access.language == id).on_click(cx.listener(
                            move |v, _, _, cx| {
                                if !v.busy {
                                    v.access.language = id;
                                    cx.notify();
                                }
                            },
                        )),
                    );
                }
                form = form
                    .child(language)
                    .child(entry("Display name", &self.access.display))
            }
            if matches!(page, Login | Register | Recover) {
                form = form.child(entry("Username", &self.access.user))
            }
            if page == Recover {
                form = form.child(entry("Recovery code", &self.access.code))
            }
            form = match page {
                Guest => form.child(entry("Invitation", &self.access.invite)),
                Server => form.child(entry("Server URL", &self.access.host)),
                _ => form.child(entry(
                    if matches!(page, Recover | Password) {
                        "New password"
                    } else {
                        "Password"
                    },
                    &self.access.password,
                )),
            };
        }
        form = form.child(
            button(
                "login",
                if self.busy {
                    "Connecting…"
                } else if self.route == "Offline" && page != Server {
                    "Retry now"
                } else {
                    primary
                },
                true,
            )
            .justify_between()
            .bg(rgb(0x5865f2))
            .h(px(45.))
            .child(icon("arrow-right", 18., 0xffffff))
            .on_click(cx.listener(|v, _, w, cx| v.login(w, cx))),
        );
        if !self.error.is_empty() {
            form = form.child(muted(self.error.clone()).text_color(rgb(0xffa49b)))
        }
        if !self.access.message.is_empty() {
            form = form.child(muted(self.access.message.clone()).text_color(rgb(0x77ddba)))
        }
        if !restoring && page != Password {
            form = form.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_1()
                    .child(muted(if page == Login {
                        "New around here?"
                    } else {
                        "Already part of the conversation?"
                    }))
                    .child(if page == Login {
                        self.switch_auth(Register, "to-register", "Create an account", cx)
                    } else {
                        self.switch_auth(Login, "to-login", "Sign in", cx)
                    }),
            );
            if page == Login {
                form = form.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(self.switch_auth(Guest, "to-guest", "Join as a guest", cx))
                        .child(self.switch_auth(Recover, "to-recover", "Forgot password?", cx)),
                );
            }
            if page != Server {
                form = form.child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(label(format!(
                            "{}    ·    {}",
                            self.tr(self.route),
                            env!("CARGO_PKG_VERSION")
                        )))
                        .child(self.switch_auth(Server, "to-host", "Change server", cx)),
                );
            }
        } else {
            form = form.child(
                button("reset-auth", "Sign out of this device", false).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.rt.prompt = Some(account::Prompt::Logout);
                        cx.notify()
                    },
                )),
            );
        }
        form
    }
    pub fn access_overlay(&self, cx: &Context<Self>) -> Div {
        let mut d = div().absolute().bottom_3().right_3();
        let Some(start) = self.access.started else {
            return d;
        };
        if start.elapsed() < Duration::from_millis(2500) {
            return d;
        }
        let secs = self.access.phase_started.elapsed().as_secs_f32();
        let name = if self.access.relay {
            crate::connection::BACKUP
        } else if self.origin == api::ORIGIN {
            crate::connection::DIRECT
        } else {
            "Dorham"
        };
        let face = if self.access.relay {
            "😤"
        } else if secs >= 7. {
            "😅"
        } else {
            "🙂"
        };
        let mut chip = div()
            .id("status-progress")
            .text_color(rgb(0xebeefa))
            .occlude()
            .bg(rgb(0x282938))
            .rounded_xl()
            .border_1()
            .border_color(rgb(0x444863))
            .p_2()
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .shadow_md();
        let mut wheel = div()
            .size(px(44.))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(22.))
            .child(face);
        for i in 0..18 {
            let t = std::f32::consts::TAU * (i as f32 / 18. - 0.25);
            wheel = wheel.child(
                div()
                    .absolute()
                    .left(px(20.5 + 20. * t.cos()))
                    .top(px(20.5 + 20. * t.sin()))
                    .size(px(3.))
                    .rounded_full()
                    .bg(rgb(
                        if i as f32 <= secs / api::ROUTE_WINDOW.as_secs_f32() * 18. {
                            0x959cff
                        } else {
                            0x4d5270
                        },
                    )),
            );
        }
        chip = chip.child(wheel).when(!self.access.collapsed, |d| {
            d.child(
                div()
                    .w(px(150.))
                    .child(label(self.tr("Connecting…")))
                    .child(self.tr(name)),
            )
            .child(icon("minus", 16., 0xa8adc4))
        });
        d = d.child(chip.on_click(cx.listener(|v, _, _, cx| {
            v.access.collapsed = !v.access.collapsed;
            cx.notify()
        })));
        d
    }
    pub fn recovery_bar(&self, cx: &Context<Self>) -> Div {
        widgets::row()
            .px_3()
            .py_2()
            .flex_wrap()
            .bg(rgb(0x282e46))
            .child(icon("key-round", 16., 0xaeb9ff))
            .child(
                label(self.tr("Save recovery codes so you can reset a forgotten password."))
                    .flex_1()
                    .min_w(px(140.))
                    .text_color(rgb(0xe6e8fa)),
            )
            .child(
                widgets::chip("review-recovery", self.tr("Account recovery"), true).on_click(
                    cx.listener(|v, _, w, cx| {
                        v.access.recovery = Reminder::Dismissed;
                        v.open_panel("settings-recovery", serde_json::Value::Null, w, cx);
                        cx.notify()
                    }),
                ),
            )
            .child(
                widgets::chip("later-recovery", self.tr("Set up later"), false).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.access.recovery = Reminder::Dismissed;
                        v.request("ack", "POST", "/auth/recovery-acknowledge", Some(json!({})));
                        cx.notify()
                    }),
                ),
            )
    }
    pub fn codes_view(&self, cx: &Context<Self>) -> Stateful<Div> {
        let mut sheet = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(21.))
                    .child(self.tr("Save your recovery codes")),
            )
            .child(muted(self.tr(
                "Keep these codes somewhere safe. Each works once and is shown only now.",
            )));
        for code in &self.access.codes {
            sheet = sheet.child(
                div()
                    .text_size(px(15.))
                    .font_family("Consolas")
                    .text_color(rgb(0xd2d4ff))
                    .child(code.clone()),
            );
        }
        div()
            .id("codes-view")
            .occlude()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x060609cb))
            .p_5()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_6()
                    .rounded_xl()
                    .max_h_full()
                    .w(px(496.))
                    .max_w_full()
                    .bg(rgb(0x1d1f29))
                    .child(div().id("codes").min_h_0().overflow_y_scroll().child(sheet))
                    .when(!self.error.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(13.))
                                .text_color(rgb(0xff939b))
                                .child(self.error.clone()),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                button("save-codes", self.tr("Save as…"), false)
                                    .on_click(cx.listener(|v, _, _, cx| v.save_codes(cx))),
                            )
                            .child(button("copy-codes", self.tr("Copy codes"), false).on_click(
                                cx.listener(|v, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        v.access.codes.join("\n"),
                                    ));
                                }),
                            ))
                            .child(button("ack", self.tr("I saved my codes"), true).on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.request(
                                        "ack",
                                        "POST",
                                        "/auth/recovery-acknowledge",
                                        Some(json!({})),
                                    );
                                    v.access.codes.clear();
                                    cx.notify()
                                }),
                            )),
                    ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{Reminder, invite_code, should_notify_tick};
    #[test]
    fn recovery_asks_once_after_guest_or_offline_gate_and_ignores_stale_status() {
        let mut r = Reminder::Unchecked;
        assert!(!r.request(false));
        assert!(r.request(true));
        assert!(!r.request(true));
        r.receive(true);
        assert!(r == Reminder::Visible);
        r = Reminder::Dismissed;
        r.receive(true);
        assert!(r == Reminder::Dismissed && !r.request(true));
        r = Reminder::Unchecked;
        r.receive(true);
        assert!(r.request(true));
        r.receive(false);
        assert!(r == Reminder::Dismissed);
    }
    #[test]
    fn accepts_full_invites() {
        assert_eq!(invite_code("https://example.test/?invite=abcd"), "abcd");
        assert_eq!(invite_code("abc"), "abc")
    }
    #[test]
    fn timer_skips_hidden_and_half_second_clock_redraws() {
        // Immediate notifications for typing expiry or active connection progress.
        assert!(should_notify_tick(
            true, false, true, false, false, false, false
        ));
        assert!(should_notify_tick(
            false, true, true, false, false, false, false
        ));
        // Hidden/minimized window suppresses periodic clock redraws.
        assert!(!should_notify_tick(
            false, false, true, true, true, true, true
        ));
        // Half-second ticks skip 1-second clocks.
        assert!(!should_notify_tick(
            false, false, false, false, true, true, true
        ));
        // Whole-second visible ticks notify only when a clock is visible.
        assert!(!should_notify_tick(
            false, false, false, true, false, false, false
        ));
        assert!(should_notify_tick(
            false, false, false, true, true, false, false
        ));
        assert!(should_notify_tick(
            false, false, false, true, false, true, false
        ));
        assert!(should_notify_tick(
            false, false, false, true, false, false, true
        ));
    }
}
