use super::*;

struct VoiceDrag {
    user: String,
    source: String,
    server: String,
}
struct DragLabel(String);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_md()
            .py_1()
            .px_3()
            .bg(rgb(0x454dab))
            .text_color(rgb(0xffffff))
            .child(self.0.clone())
    }
}

// Peers may be moved by moderators and administrators. Punitive actions
// always use the stricter powers returned by the moderation endpoint.
fn may_move(actor: &str, target: &str) -> bool {
    target != "owner"
        && (community::options_for(actor)
            .iter()
            .any(|(role, _)| *role == target)
            || (actor == target && matches!(actor, "administrator" | "moderator")))
}
pub(super) fn destination(channel: &Channel, server: &str, source: &str) -> bool {
    channel.server_id == server
        && channel.id != source
        && channel.kind == "voice"
        && channel.permissions["moderate"] == true
        && channel.permissions["view"] != false
}

impl Desktop {
    pub(super) fn moderated_voice(&self, uid: &str) -> Option<&Channel> {
        self.snapshot.channels.iter().find(|c| {
            destination(c, &self.server, "")
                && self.directory(&c.id).is_some_and(|room| {
                    items(&room["members"])
                        .iter()
                        .any(|m| m["user"]["id"] == uid)
                })
        })
    }
    fn voice_drag(&self, uid: &str) -> Option<VoiceDrag> {
        let me = &self.snapshot.me;
        if uid == me.id || self.server.is_empty() {
            return None;
        }
        let target = self.members.iter().find(|m| m.user.id == uid)?;
        let actor = self
            .members
            .iter()
            .find(|m| m.user.id == me.id)
            .and_then(|m| m.authority.as_deref())
            .unwrap_or_else(|| self.server_role());
        if (target.user.instance_admin && !me.instance_admin)
            || !may_move(actor, target.authority.as_deref().unwrap_or(&target.role))
        {
            return None;
        }
        let source = self.moderated_voice(uid)?;
        Some(VoiceDrag {
            user: uid.to_owned(),
            source: source.id.clone(),
            server: self.server.clone(),
        })
    }
    pub(crate) fn draggable_member(&self, row: Stateful<Div>, user: &User) -> Stateful<Div> {
        let Some(payload) = self.voice_drag(&user.id) else {
            return row;
        };
        let name = user.display_name.clone();
        row.on_drag(payload, move |_, _, _, cx| {
            cx.new(|_| DragLabel(name.clone()))
        })
    }
    pub(crate) fn voice_drop_target(
        &self,
        row: Stateful<Div>,
        channel: &Channel,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        if !destination(channel, &self.server, "") {
            return row;
        }
        let server = self.server.clone();
        let id = channel.id.clone();
        let target = id.clone();
        row.drag_over::<VoiceDrag>(move |style, drag, _, _| {
            if drag.server == server && drag.source != id {
                style.bg(rgb(0x316252))
            } else {
                style
            }
        })
        .on_drop(cx.listener(move |v, drag: &VoiceDrag, _, cx| {
            if v.server != drag.server
                || !v
                    .channel(&target)
                    .is_some_and(|c| destination(c, &v.server, &drag.source))
                || !v
                    .voice_drag(&drag.user)
                    .is_some_and(|d| d.source == drag.source)
            {
                return;
            }
            v.request(
                "refresh",
                "POST",
                format!("/voice/{}/move", drag.source),
                Some(json!({"userId":drag.user,"channelId":target})),
            );
            cx.stop_propagation();
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Channel, destination, json, may_move};
    #[test]
    fn moves_respect_authority_and_channel_permissions() {
        assert!(!may_move("administrator", "owner"));
        assert!(!may_move("moderator", "administrator"));
        assert!(may_move("moderator", "moderator"));
        assert!(!may_move("member", "member"));
        assert!(may_move("owner", "administrator"));
        let mut c = Channel {
            id: "b".into(),
            kind: "voice".into(),
            server_id: "s".into(),
            permissions: json!({"moderate":true}),
            ..Default::default()
        };
        assert!(destination(&c, "s", "a"));
        assert!(!destination(&c, "s", "b"));
        assert!(!destination(&c, "other", "a"));
        c.permissions["moderate"] = json!(false);
        assert!(!destination(&c, "s", "a"));
    }
}
