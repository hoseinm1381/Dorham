//! Session actions and secrets live only in the open settings panel. Remote
//! sign-out requires both explicit confirmation and a successful server reply.
use super::*;
use panels::link;
use std::{
    fs::OpenOptions,
    io::Write as _,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

const SCHOOL: &str = "What was your favorite school subject?";
const PREFERENCE: &str = "What is a memorable personal preference?";
pub(super) fn title(key: &str) -> Option<&'static str> {
    Some(match key {
        "settings-security" => "Account & security",
        "settings-register" => "Register this guest account",
        "settings-password" => "Change password",
        "settings-recovery" => "Account recovery",
        "settings-codes" => "New recovery codes",
        "settings-question" => "Optional supporting question",
        "settings-revoke" => "Sign out device",
        _ => return None,
    })
}
fn valid_username(name: &str) -> bool {
    (3..=32).contains(&name.len()) && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
fn valid_password(password: &str, repeat: &str) -> Result<(), &'static str> {
    if !(8..=128).contains(&password.encode_utf16().count()) {
        return Err("Use between 8 and 128 characters.");
    }
    if password != repeat {
        return Err("Passwords do not match.");
    }
    Ok(())
}
fn revoke_body(t: &Value) -> Option<Value> {
    if t["all"] == true {
        return Some(json!({"all":true}));
    }
    let id = text(t, "id");
    (t["current"] == false && id.len() <= 80 && safe_key(id)).then(|| json!({"sessionId":id}))
}
fn recovery_file(path: &Path) -> std::io::Result<PathBuf> {
    let mut path = path.to_owned();
    if path.extension().is_none() {
        path.set_extension("txt");
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        || !path
            .file_name()
            .is_some_and(|v| !v.to_string_lossy().contains(':'))
    {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok(path)
}
fn save_to(path: &Path, codes: &str) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(recovery_file(path)?)?;
    file.write_all(codes.as_bytes())?;
    file.sync_data()
}
impl Desktop {
    pub fn save_codes(&mut self, cx: &mut Context<Self>) {
        if self.access.codes.is_empty() {
            return;
        }
        let dir = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join("Downloads");
        let save = cx.prompt_for_new_path(&dir, Some("dorham-recovery-codes.txt"));
        let owner = self.snapshot.me.id.clone();
        let initial = Zeroizing::new(self.access.codes.clone());
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = save.await else {
                return;
            };
            let Ok(true) = this.read_with(cx, |v, _| {
                v.snapshot.me.id == owner && v.access.codes.as_slice() == initial.as_slice()
            }) else {
                return;
            };
            let saved = cx
                .background_spawn(async move {
                    let contents = Zeroizing::new(initial.join("\r\n"));
                    save_to(&path, &contents)
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                if v.snapshot.me.id != owner {
                    return;
                }
                if let Err(e) = saved {
                    v.error = v
                        .tr(match e.kind() {
                            std::io::ErrorKind::AlreadyExists => {
                                "Choose a new filename to save your recovery codes."
                            }
                            std::io::ErrorKind::InvalidInput => {
                                "Use a .txt file to save your recovery codes."
                            }
                            _ => "Could not save your recovery codes. Try a different folder.",
                        })
                        .into();
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn setup_security(
        &self,
        p: &mut Panel,
        load: &mut Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let guest = self.snapshot.me.guest;
        match p.kind.as_str() {
            "settings-security" => *load = Some("/auth/sessions".into()),
            "settings-password" if guest => return false,
            "settings-register" if !guest => return false,
            "settings-password" | "settings-register" => {
                if guest {
                    p.add("username", self.tr("Username"), "", false, w, cx);
                }
                p.add(
                    "password",
                    self.tr("At least 8 characters"),
                    "",
                    true,
                    w,
                    cx,
                );
                p.add("repeat", self.tr("Confirm new password"), "", true, w, cx);
            }
            "settings-recovery" if !guest => *load = Some("/auth/recovery".into()),
            "settings-codes" | "settings-question" if !guest => {
                p.add("password", self.tr("Current password"), "", true, w, cx);
                if p.kind == "settings-question" {
                    let q = text(&p.target, "question").to_owned();
                    let custom = !q.is_empty() && q != SCHOOL && q != PREFERENCE;
                    p.choices["question"] = json!(if custom {
                        "custom"
                    } else if q.is_empty() {
                        SCHOOL
                    } else {
                        &q
                    });
                    p.add(
                        "custom",
                        self.tr("Custom question"),
                        if custom { &q } else { "" },
                        false,
                        w,
                        cx,
                    );
                    p.add("answer", self.tr("Answer"), "", true, w, cx);
                }
            }
            "settings-revoke" => return revoke_body(&p.target).is_some(),
            _ => return false,
        }
        true
    }
    fn security_home(&self, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let me = &self.snapshot.me;
        let mut d = column().gap_1().when(self.short_settings(), |d| d.gap_0());
        if me.guest {
            d = d
                .child(muted(self.tr(
                    "Your messages, memberships and settings stay with the same account.",
                )))
                .child(link(
                    "settings-register",
                    "user-round-plus",
                    self.tr("Register this guest account"),
                    Value::Null,
                    cx,
                ))
        } else {
            d = d
                .child(
                    row()
                        .rounded_lg()
                        .p_3()
                        .bg(rgb(0x282b36))
                        .child(icon("shield-check", 24., 0x7de3bd))
                        .child(
                            column()
                                .gap_0()
                                .flex_1()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(me.display_name.clone())
                                        .truncate(),
                                )
                                .child(label(format!("@{}", me.username)).truncate()),
                        ),
                )
                .child(link(
                    "settings-password",
                    "lock-keyhole",
                    self.tr("Change password"),
                    Value::Null,
                    cx,
                ))
                .child(link(
                    "settings-recovery",
                    "key-round",
                    self.tr("Account recovery"),
                    Value::Null,
                    cx,
                ))
        }
        d = d.child(separator()).child(
            row()
                .child(label(self.tr("Signed-in devices")).flex_1())
                .child(
                    control("refresh-devices", "refresh-cw", self.tr("Refresh"), false).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.panel_request("load", "GET", "/auth/sessions", None, cx)
                        }),
                    ),
                ),
        );
        let sessions = items(&p.data["sessions"]);
        for (i, s) in sessions.iter().enumerate() {
            let id = text(s, "id");
            if !safe_key(id) {
                continue;
            }
            let current = s["current"] == true;
            let glyph = if s["native"] == true {
                "monitor"
            } else {
                "globe"
            };
            let name = text(s, "device");
            let name = if name.is_empty() {
                self.tr(if current {
                    "This device"
                } else {
                    "Other device"
                })
            } else {
                name
            };
            let mut facts = vec![];
            if current {
                facts.push(self.tr("This device").to_owned());
            }
            for (key, title) in [("lastSeen", "Last active"), ("expiresAt", "Expires")] {
                if current && key == "lastSeen" {
                    continue;
                }
                if let Some(ts) = s[key].as_i64().filter(|v| *v > 0) {
                    facts.push(format!("{} {}", self.tr(title), time_label(ts)))
                }
            }
            let target = json!({"id":id,"current":current,"device":name});
            d =
                d.child(
                    row()
                        .rounded_md()
                        .py_2()
                        .px_2()
                        .flex_none()
                        .child(icon(glyph, 20., if current { 0x7de3bd } else { 0xadb5d1 }))
                        .child(
                            column()
                                .gap_1()
                                .flex_1()
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(name.to_owned())
                                        .truncate(),
                                )
                                .child(muted(facts.join("  ·  ")).text_size(px(12.))),
                        )
                        .child(chip(("revoke", i), self.tr("Sign out"), false).on_click(
                            cx.listener(move |v, _, w, cx| {
                                if current {
                                    v.close_panel(w, cx);
                                    v.rt.prompt = Some(account::Prompt::Logout);
                                    cx.notify();
                                } else {
                                    v.panel_go("settings-revoke", target.clone(), w, cx)
                                }
                            }),
                        )),
                )
        }
        if !sessions.is_empty() {
            d = d.child(separator()).child(
                row().child(
                    button("revoke-all", self.tr("Sign out everywhere"), false)
                        .text_color(rgb(0xff9fa9))
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.panel_go("settings-revoke", json!({"all":true}), w, cx)
                        })),
                ),
            )
        } else if !p.busy && p.error.is_empty() {
            d = d.child(muted(self.tr("No other devices")))
        }
        d
    }
    pub(super) fn security_body(&self, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let mut d = column().gap_3();
        match p.kind.as_str() {
            "settings-security" => return self.security_home(cx),
            "settings-register" | "settings-password" => {
                let register = p.kind == "settings-register";
                if register && (p.choices["registered"] == true || !self.snapshot.me.guest) {
                    return d.child(muted(self.tr("Account registered."))).child(link(
                        "settings-security",
                        "shield-check",
                        self.tr("Account & security"),
                        Value::Null,
                        cx,
                    ));
                }
                if register {
                    d = d
                        .child(muted(self.tr(
                            "Your messages, memberships and settings stay with the same account.",
                        )))
                        .child(p.input("username", self.tr("Username")))
                        .child(muted(self.tr("Use 3–32 letters, numbers or underscores.")));
                } else {
                    d=d.child(muted(self.tr("You’ll stay signed in here. Changing your password signs out your other devices.")));
                }
                d = d
                    .child(p.input("password", self.tr("New password")))
                    .child(p.input("repeat", self.tr("Confirm new password")))
                    .child(row().child(p.submit(
                        self.tr(if register {
                            "Register this account"
                        } else {
                            "Update password"
                        }),
                        cx,
                    )));
            }
            "settings-recovery" => {
                d=d.child(muted(self.tr("Save one-time codes somewhere safe. Generating a new set invalidates the previous set. Codes are shown only once.")));
                if let Some(count) = p.data["codesRemaining"].as_u64() {
                    d = d
                        .child(
                            row()
                                .rounded_lg()
                                .bg(rgb(0x272a35))
                                .p_3()
                                .child(icon("key-round", 18., 0x99a8ff))
                                .child(label(self.tr("Recovery codes remaining")).flex_1())
                                .child(heading(count.to_string()).text_color(rgb(if count > 0 {
                                    0x7de3bd
                                } else {
                                    0xffb789
                                }))),
                        )
                        .child(link(
                            "settings-codes",
                            "refresh-cw",
                            self.tr("Generate recovery codes"),
                            json!({"remaining":count}),
                            cx,
                        ))
                        .child(separator())
                        .child(label(self.tr("Optional supporting question")));
                    let q = text(&p.data, "question");
                    if !q.is_empty() {
                        d = d.child(muted(q.to_string()));
                    }
                    d = d.child(link(
                        "settings-question",
                        "circle-question-mark",
                        self.tr(if q.is_empty() {
                            "Set a question"
                        } else {
                            "Change question"
                        }),
                        json!({"question":q}),
                        cx,
                    ));
                } else if !p.busy {
                    d = d.child(row().child(
                        button("recovery-refresh", self.tr("Retry"), false).on_click(cx.listener(
                            |v, _, _, cx| {
                                v.panel_request("load", "GET", "/auth/recovery", None, cx)
                            },
                        )),
                    ));
                }
            }
            "settings-codes" => {
                d=d.child(muted(self.tr("Save one-time codes somewhere safe. Generating a new set invalidates the previous set. Codes are shown only once.")))
                    .child(p.input("password",self.tr("Password to confirm recovery setup")))
                    .child(p.toggle("confirmed",self.tr("I’m ready to replace any existing recovery codes."),cx))
                    .child(row().child(p.submit(self.tr("Generate recovery codes"),cx)));
            }
            "settings-question" => {
                d = d
                    .child(muted(
                        self.tr("This question cannot reset your password alone."),
                    ))
                    .child(p.input("password", self.tr("Password to confirm recovery setup")))
                    .child(label(self.tr("Question")));
                for (id, key, name) in [
                    ("q-school", SCHOOL, SCHOOL),
                    ("q-preference", PREFERENCE, PREFERENCE),
                    ("q-other", "custom", "Custom question"),
                ] {
                    let active = p.choices["question"] == key;
                    d = d.child(
                        option(
                            id,
                            if active { "circle-check" } else { "circle" },
                            self.tr(name),
                            active,
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.panel.choices["question"] = json!(key);
                            cx.notify()
                        })),
                    );
                }
                if p.choices["question"] == "custom" {
                    d = d.child(p.input("custom", self.tr("Custom question")));
                }
                d = d
                    .child(p.input("answer", self.tr("Answer")))
                    .child(row().child(p.submit(self.tr("Save supporting question"), cx)));
            }
            "settings-revoke" => {
                let all = p.target["all"] == true;
                let warning = if all {
                    self.tr("This will sign you out everywhere, including this device.")
                        .to_owned()
                } else {
                    format!(
                        "{} · {}",
                        self.tr("Sign out device"),
                        text(&p.target, "device")
                    )
                };
                d = d
                    .child(label(warning))
                    .child(muted(self.tr(if all && self.snapshot.me.guest {
                        "Register your guest account before signing out to avoid losing access."
                    } else if all {
                        "You will need your password to sign back in."
                    } else {
                        "You’ll stay signed in on this device."
                    })))
                    .child(
                        row()
                            .flex_wrap()
                            .child(button("revoke-cancel", self.tr("Cancel"), false).on_click(
                                cx.listener(|v, _, w, cx| {
                                    v.open_panel("settings-security", Value::Null, w, cx)
                                }),
                            ))
                            .child(
                                danger(
                                    "confirm-revoke",
                                    self.tr(if all {
                                        "Sign out everywhere"
                                    } else {
                                        "Sign out device"
                                    }),
                                )
                                .on_click(cx.listener(|v, _, w, cx| v.submit_panel(w, cx))),
                            ),
                    );
            }
            _ => {}
        }
        d
    }

    pub(super) fn settings_error(&mut self, reason: &'static str, cx: &mut Context<Self>) {
        self.panel.error = self.tr(reason).to_string();
        self.panel.notice.clear();
        cx.notify();
    }
    pub(super) fn security_submit(&mut self, cx: &mut Context<Self>) {
        let p = &self.panel;
        if p.busy {
            return;
        }
        let me = &self.snapshot.me;
        match p.kind.as_str() {
            "settings-password" | "settings-register" => {
                let register = p.kind == "settings-register";
                if register != me.guest || p.choices["registered"] == true {
                    return;
                }
                let name = p.value("username", cx);
                if register && !valid_username(&name) {
                    return self.settings_error("Use 3–32 letters, numbers or underscores.", cx);
                }
                let pass = Zeroizing::new(p.text("password", cx));
                if let Err(message) = valid_password(&pass, &Zeroizing::new(p.text("repeat", cx))) {
                    return self.settings_error(message, cx);
                }
                if register {
                    let body = json!({"username":name,"password":pass.as_str(),"displayName":me.display_name,"language":me.language.as_deref().unwrap_or("en-US")});
                    self.panel_request(
                        "security-registered",
                        "POST",
                        "/auth/upgrade",
                        Some(body),
                        cx,
                    );
                } else {
                    self.panel_request(
                        "security-password",
                        "POST",
                        "/auth/password",
                        Some(json!({"password":pass.as_str()})),
                        cx,
                    );
                }
            }
            "settings-codes" | "settings-question" if !me.guest => {
                let pass = Zeroizing::new(p.text("password", cx));
                if pass.is_empty() {
                    return self.settings_error("Enter your current password.", cx);
                }
                if p.kind == "settings-codes" {
                    if p.choices["confirmed"] != true {
                        return self.settings_error(
                            "Confirm that you want to replace your recovery codes.",
                            cx,
                        );
                    }
                    self.panel_request(
                        &format!("security-issued:{}", self.snapshot.me.id),
                        "POST",
                        "/auth/recovery-codes",
                        Some(json!({"password":pass.as_str()})),
                        cx,
                    );
                } else {
                    let q = match text(&p.choices, "question") {
                        SCHOOL => SCHOOL.to_owned(),
                        PREFERENCE => PREFERENCE.to_owned(),
                        _ => p.value("custom", cx),
                    };
                    let answer = Zeroizing::new(p.value("answer", cx));
                    if !(5..=200).contains(&q.encode_utf16().count()) {
                        return self
                            .settings_error("Use a question between 5 and 200 characters.", cx);
                    }
                    if !(1..=200).contains(&answer.encode_utf16().count()) {
                        return self.settings_error("Enter an answer up to 200 characters.", cx);
                    }
                    self.panel_request(
                        "security-question",
                        "POST",
                        "/auth/recovery-question",
                        Some(
                            json!({"password":pass.as_str(),"question":q,"answer":answer.as_str()}),
                        ),
                        cx,
                    );
                }
            }
            "settings-revoke" => {
                let Some(body) = revoke_body(&p.target) else {
                    return;
                };
                let tag = if body["all"] == true {
                    format!("settings-revoke-all:{}", me.id)
                } else {
                    "security-revoked".to_string()
                };
                self.panel_request(&tag, "POST", "/auth/sessions/revoke", Some(body), cx)
            }
            _ => {}
        }
    }
    pub(super) fn security_result(
        &mut self,
        action: &str,
        value: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            "security-registered" if value["success"] == true => {
                self.panel.choices["registered"] = json!(true);
                let pass = Zeroizing::new(self.panel.text("password", cx));
                self.panel.fields.remove("password");
                self.panel.fields.remove("repeat");
                let _ = self.tx.send(Command::Reload);
                self.panel_request(
                    &format!("security-issued:{}", self.snapshot.me.id),
                    "POST",
                    "/auth/recovery-codes",
                    Some(json!({"password":pass.as_str()})),
                    cx,
                );
            }
            t if t.starts_with("security-issued:") => {
                let Some(codes) = issued_codes(t, &value, &self.snapshot.me.id) else {
                    return self.settings_error(
                        "Could not read the new codes. Generate a new set before signing out.",
                        cx,
                    );
                };
                self.close_panel(w, cx);
                self.access.codes = codes;
            }
            "security-password" | "security-question" | "security-revoked"
                if value["success"] == true =>
            {
                self.open_panel(
                    if action == "security-question" {
                        "settings-recovery"
                    } else {
                        "settings-security"
                    },
                    Value::Null,
                    w,
                    cx,
                );
                self.panel.notice = self
                    .tr(match action {
                        "security-password" => {
                            "Password changed. Your other devices have been signed out."
                        }
                        "security-revoked" => "Device signed out.",
                        _ => "Saved",
                    })
                    .into();
                if action == "security-password" {
                    let _ = self.tx.send(Command::Reload);
                }
            }
            t if confirmed_global_signout(t, &value, &self.snapshot.me.id)
                && self.panel.kind == "settings-revoke"
                && self.panel.target["all"] == true =>
            {
                self.close_panel(w, cx);
                self.busy = true;
                let _ = self.tx.send(Command::Logout);
            }
            _ => self.settings_error("The server did not confirm the change.", cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{revoke_body, valid_password, valid_username};
    use serde_json::json;
    #[test]
    fn recovery_export_only_accepts_a_new_plain_text_file() {
        use std::path::Path;
        assert_eq!(
            super::recovery_file(Path::new("recovery")).unwrap(),
            Path::new("recovery.txt")
        );
        assert_eq!(
            super::recovery_file(Path::new("Dorham.TXT")).unwrap(),
            Path::new("Dorham.TXT")
        );
        for name in [
            "notes.html",
            "existing.exe",
            "folder:stream.txt",
            "archive.zip",
        ] {
            assert!(super::recovery_file(Path::new(name)).is_err())
        }
    }
    #[test]
    fn registration_matches_server_limits() {
        for n in ["Abc", "2_d", "name_100"] {
            assert!(valid_username(n))
        }
        for n in [
            "",
            "12",
            "1-9",
            "name.surname",
            " spaced",
            "test@domain",
            "نام",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            assert!(!valid_username(n))
        }
        let p = "🦊".repeat(4);
        assert!(valid_password(&p, &p).is_ok());
        let p = "🦊".repeat(65);
        assert!(valid_password(&p, &p).is_err());
        assert!(valid_password("    pass", "    pass").is_ok());
        assert!(valid_password("    pass", "pass").is_err());
    }
    #[test]
    fn wrong_or_missing_session_never_becomes_sign_out_all() {
        for t in [
            json!({"id":"local","current":true}),
            json!({"id":"remote"}),
            json!({"id":"../path","current":false}),
            json!({}),
            json!({"all":"true"}),
        ] {
            assert!(revoke_body(&t).is_none());
        }
        assert_eq!(
            revoke_body(&json!({"id":"remote-id","current":false})),
            Some(json!({"sessionId":"remote-id"}))
        );
        assert_eq!(revoke_body(&json!({"all":true})), Some(json!({"all":true})));
    }
}
