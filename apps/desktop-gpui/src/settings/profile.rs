//! Keep only edited, non-secret profile fields while navigating the native
//! settings dialog. A refresh on another device can update untouched fields.
use super::*;

const EDITABLE: [&str; 3] = ["displayName", "bio", "status"];
fn stored(u: &User) -> Value {
    json!({"displayName":u.display_name,"bio":u.bio,"status":state(&u.status)})
}
fn changes(baseline: &Value, form: &Value) -> Value {
    let mut out = json!({});
    for key in EDITABLE {
        if form[key].is_string() && form[key] != baseline[key] {
            out[key] = form[key].clone()
        }
    }
    out
}
fn merged(u: &User, edits: &Value) -> Value {
    let mut out = stored(u);
    for key in EDITABLE {
        if edits[key].is_string() {
            out[key] = edits[key].clone()
        }
    }
    out
}
fn request_body(u: &User, edits: &Value, language: Option<&str>) -> Result<Value, &'static str> {
    let mut data = if let Some(language) = language {
        if !matches!(language, "en-US" | "fa-IR") {
            return Err("Choose a supported language.");
        }
        // The API wants the current profile when changing languages. Sending
        // unsaved form values here would silently publish an unfinished bio.
        let mut current = stored(u);
        current["language"] = json!(language);
        current
    } else {
        merged(u, edits)
    };
    let name = text(&data, "displayName").trim().to_owned();
    if !(1..=48).contains(&name.encode_utf16().count()) {
        return Err("Choose a display name between 1 and 48 characters.");
    }
    if text(&data, "bio").encode_utf16().count() > 500 {
        return Err("Use up to 500 characters for your introduction.");
    }
    data["displayName"] = json!(name);
    data["status"] = json!(state(text(&data, "status")));
    Ok(data)
}
fn accepted(u: &mut User, owner: &str, pending: &Value, reply: &Value) -> bool {
    if u.id != owner
        || owner.is_empty()
        || reply["success"] != true
        || pending["displayName"].as_str().is_none_or(str::is_empty)
    {
        return false;
    }
    u.display_name = text(pending, "displayName").to_owned();
    u.bio = text(pending, "bio").to_owned();
    u.status = state(text(pending, "status")).to_owned();
    if let Some(v) = pending["language"]
        .as_str()
        .filter(|v| matches!(*v, "fa-IR" | "en-US"))
    {
        u.language = Some(v.to_owned())
    }
    true
}
impl Desktop {
    pub(crate) fn profile_draft(&self, cx: &App) -> Value {
        let p = &self.panel;
        if !(p.kind.starts_with("settings") || p.kind == "windows")
            || p.choices["account"] != self.snapshot.me.id
        {
            return Value::Null;
        }
        if !matches!(p.kind.as_str(), "settings" | "settings-profile") {
            return p.choices["draft"].clone();
        }
        let Some(bio) = &p.multiline else {
            return Value::Null;
        };
        let next = json!({"displayName":p.text("name",cx),"bio":bio.read(cx).value().to_string(),"status":p.choices["status"]});
        changes(&p.choices["baseline"], &next)
    }
    pub(super) fn setup_profile(&self, p: &mut Panel, w: &mut Window, cx: &mut Context<Self>) {
        let me = &self.snapshot.me;
        p.choices["baseline"] = stored(me);
        let draft = merged(me, &p.choices["draft"]);
        p.add(
            "name",
            self.tr("Display name"),
            text(&draft, "displayName"),
            false,
            w,
            cx,
        );
        let hint = self.tr("A little about yourself…");
        let lines = if self.viewport.height < px(600.) {
            2
        } else {
            3
        };
        let bio = cx.new(|cx| {
            TextareaState::new(w, cx)
                .placeholder(hint)
                .auto_grow(lines, 6)
        });
        compose_text(&bio, text(&draft, "bio").to_owned(), w, cx);
        let id = p.id.clone();
        cx.subscribe_in(&bio, w, move |v, _, ev, _, cx| {
            if v.panel.id == id && matches!(ev, InputEvent::Change) {
                v.panel.notice.clear();
                cx.notify()
            }
        })
        .detach();
        if let Some(name) = p.fields.get("name") {
            let id = p.id.clone();
            cx.subscribe_in(name, w, move |v, _, ev, _, cx| {
                if v.panel.id == id && matches!(ev, InputEvent::Change) {
                    v.panel.notice.clear();
                    cx.notify()
                }
            })
            .detach();
        }
        p.multiline = Some(bio);
        p.choices["status"] = draft["status"].clone();
    }
    pub(super) fn save_profile(&mut self, cx: &mut Context<Self>) {
        let p = &self.panel;
        if p.choices["account"] != self.snapshot.me.id || p.busy {
            return;
        }
        let language = (p.kind == "settings-language").then(|| text(&p.choices, "language"));
        match request_body(&self.snapshot.me, &self.profile_draft(cx), language) {
            Ok(body) => {
                self.panel.choices["submitted"] = body.clone();
                self.panel_request("profile-saved", "PATCH", "/profile", Some(body), cx);
            }
            Err(reason) => self.settings_error(reason, cx),
        }
    }
    pub(super) fn saved_profile(&mut self, reply: &Value, _w: &mut Window, cx: &mut Context<Self>) {
        let owner = text(&self.panel.choices, "account");
        let submitted = &self.panel.choices["submitted"];
        if !accepted(&mut self.snapshot.me, owner, submitted, reply) {
            return self.settings_error("The server did not confirm the change.", cx);
        }
        if let Some(me) = &mut self.me {
            accepted(me, owner, submitted, reply);
        }
        if self.panel.kind == "settings-language" {
            self.panel.title = self.tr("Account settings").into();
        } else {
            self.panel.choices["baseline"] = stored(&self.snapshot.me);
        }
        self.panel.notice = self.tr("Saved").into();
        let _ = self.tx.send(Command::Reload);
    }
}
#[cfg(test)]
mod tests {
    use super::{User, accepted, changes, merged, request_body, stored};
    use serde_json::json;
    fn fixture() -> User {
        User {
            id: "local-test".into(),
            display_name: "Test account".into(),
            bio: "Public".into(),
            status: "idle".into(),
            ..Default::default()
        }
    }
    #[test]
    fn draft_excludes_secrets_and_keeps_remote_edits() {
        let mut u = fixture();
        let old = stored(&u);
        let edits = changes(
            &old,
            &json!({"bio":"Private draft","displayName":"Test account","password":"ignore","answer":"ignore","token":"ignore","codes":["ignore"]}),
        );
        assert_eq!(edits, json!({"bio":"Private draft"}));
        u.display_name = "Renamed on mobile".into();
        assert_eq!(merged(&u, &edits)["displayName"], "Renamed on mobile");
        let language = request_body(&u, &edits, Some("fa-IR")).unwrap();
        assert_eq!(language["bio"], "Public");
        assert_eq!(language["language"], "fa-IR");
        assert!(request_body(&u, &edits, Some("unknown")).is_err());
        let next = request_body(&u, &edits, None).unwrap();
        assert_eq!(next["bio"], "Private draft");
        assert_eq!(next["displayName"], "Renamed on mobile");
        assert!(next.get("language").is_none());
    }
    #[test]
    fn offline_or_cross_user_reply_cannot_mutate_profile() {
        let mut current = fixture();
        let pending = request_body(
            &current,
            &json!({"displayName":"  Selected name  ","status":"busy"}),
            None,
        )
        .unwrap();
        assert!(!accepted(
            &mut current,
            "other",
            &pending,
            &json!({"success":true})
        ));
        for reply in [
            json!({"success":false}),
            json!({"error":"offline"}),
            json!(null),
        ] {
            assert!(!accepted(&mut current, "local-test", &pending, &reply));
            assert_eq!(current.display_name, "Test account");
        }
        assert!(accepted(
            &mut current,
            "local-test",
            &pending,
            &json!({"success":true})
        ));
        assert_eq!(current.display_name, "Selected name");
        assert_eq!(current.status, "busy");
        assert_eq!(current.bio, "Public");
    }
    #[test]
    fn profile_uses_server_utf16_limits() {
        let u = fixture();
        assert!(request_body(&u, &json!({"displayName":"  "}), None).is_err());
        assert!(request_body(&u, &json!({"displayName":"🦊".repeat(25)}), None).is_err());
        assert!(request_body(&u, &json!({"bio":"✨".repeat(501)}), None).is_err());
        let data = request_body(
            &u,
            &json!({"bio":"🦊".repeat(250),"displayName":"اسم","status":"offline"}),
            None,
        )
        .unwrap();
        assert_eq!(data["status"], "online");
    }
}
