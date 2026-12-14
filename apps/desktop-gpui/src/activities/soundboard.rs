//! Public catalogue audio is fetched anonymously. A valid room, listener
//! epoch, short expiry and content digest are all required at playback.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(super) fn catalog_digest(path: &str, id: &str) -> Option<String> {
    let (uid, hash) = path.strip_prefix("/catalog/")?.split_once('/')?;
    if uid != id
        || uid.len() != 36
        || uuid::Uuid::parse_str(uid).ok()?.to_string() != uid
        || hash.len() != 64
        || !hash
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
    {
        return None;
    }
    Some(hash.to_owned())
}
pub(super) async fn load_clip(
    endpoint: transfer::Endpoint,
    path: &str,
    hash: &str,
) -> Option<Vec<u8>> {
    let mut res = endpoint
        .asset_client()
        .get(format!("{}{path}", endpoint.origin))
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() || res.content_length().unwrap_or_default() > 65536 {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        if chunk.len() + bytes.len() > 65536 {
            return None;
        }
        bytes.extend_from_slice(&chunk)
    }
    (format!("{:x}", Sha256::digest(&bytes)) == hash).then_some(bytes)
}
pub(super) fn room_clip(clip: &Value, server: &str) -> bool {
    clip["kind"] == "sound"
        && clip["active"] == true
        && (text(clip, "serverId").is_empty() || clip["serverId"] == server)
}
impl Desktop {
    pub(super) fn setup_soundboard(&self, p: &mut Panel, w: &mut Window, cx: &mut Context<Self>) {
        p.title = self.tr("Soundboard").into();
        p.icon = "audio-lines";
        p.width = 580.;
        p.choices = json!({"muted":false,"upload":false});
        p.add("audio-name", self.tr("Sound name"), "", false, w, cx);
        p.add(
            "clip-filter",
            self.tr("Find a sound or category"),
            "",
            false,
            w,
            cx,
        );
        self.refresh_catalog();
    }
    fn can_play_clip(&self, data: &Value) -> bool {
        let now = vault::now();
        let expire = number(data, "expiresAt");
        let sender = text(data, "senderId");
        self.activity_ready()
            && !self.rt.call.deaf()
            && self.activity.preferences.sounds > 0
            && self.catalog["soundboard"] != false
            && expire > now
            && expire <= now + 10000
            && safe_key(sender)
            && !self.activity.preferences.muted_clips.contains(sender)
            && !self.rt.call.epoch.is_empty()
            && data["epoch"] == self.rt.call.epoch
            && data["channelId"] == self.rt.call.channel
    }
    pub(super) fn receive_clip(&mut self, data: &Value, _w: &mut Window, _cx: &mut Context<Self>) {
        if cfg!(any(test, feature = "loopback-test")) || !self.can_play_clip(data) {
            return;
        }
        let Some(endpoint) = self.files.endpoint.clone() else {
            return;
        };
        let path = text(data, "url").to_owned();
        let Some(hash) = catalog_digest(&path, text(data, "id")) else {
            return;
        };
        self.sound_tick();
        self.stop_clip();
        let key = uuid::Uuid::new_v4().simple().to_string();
        self.activity.player.nonce = key.clone();
        self.activity.active_clip = Some((
            text(data, "senderId").to_owned(),
            self.rt.call.epoch.clone(),
        ));
        let sender = self.event_sender.clone();
        let data = data.clone();
        transfer::run(async move {
            let reply = match load_clip(endpoint, &path, &hash).await {
                Some(bytes) => Ok(json!({"event":data,"sound":STANDARD.encode(bytes)})),
                None => Err("This sound was unavailable or expired.".into()),
            };
            let _ = sender.try_send(Event::Result(format!("activity/audio/{key}"), reply));
        })
    }
    pub(super) fn receive_audio(&mut self, key: &str, r: wire::Reply, cx: &mut Context<Self>) {
        if key.is_empty() || self.activity.player.nonce != key {
            return;
        }
        self.activity.player.nonce.clear();
        let Ok(payload) = r else {
            self.activity.active_clip = None;
            if self.panel.kind == "activity-soundboard" {
                self.panel.notice = "Couldn't load this sound in time.".into();
                cx.notify()
            }
            return;
        };
        let evt = &payload["event"];
        if self.can_play_clip(evt)
            && let Ok(bytes) = STANDARD.decode(text(&payload, "sound"))
        {
            self.play_clip(&bytes)
        }
    }
    fn send_clip(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.activity_in_room()
            || self.panel.kind != "activity-soundboard"
            || self.panel.busy
            || self.panel.choices["pending"] == true
            || self.panel.data["enabled"] != true
            || self.rt.call.restricted
            || !safe_key(id)
            || self.catalog["soundboard"] == false
        {
            return;
        }
        if !items(&self.catalog["catalog"]).iter().any(|clip| {
            room_clip(clip, self.activity_server()) && clip["id"] == id && clip["usable"] == true
        }) {
            return;
        }
        self.panel.error.clear();
        self.panel.notice.clear();
        self.panel.choices["pending"] = json!(true);
        self.panel.choices["last"] = json!(id);
        self.panel.choices["until"] = json!(vault::now() + 5000);
        self.rpc(
            &format!("activity/clip/{}", self.rt.call.channel),
            "soundboard:play",
            json!({"id":id,"requestId":uuid::Uuid::new_v4().to_string()}),
        );
        cx.notify()
    }
    pub(crate) fn sender_muted(&self, id: &str) -> bool {
        self.activity.preferences.muted_clips.contains(id)
    }
    pub(crate) fn mute_sender(&mut self, id: &str, cx: &mut Context<Self>) {
        if !safe_key(id) || id == self.snapshot.me.id {
            return;
        }
        let set = &mut self.activity.preferences.muted_clips;
        if !set.remove(id) {
            set.insert(id.into());
        }
        self.sound_tick();
        self.save_local(cx);
        cx.notify()
    }
    fn clip_mutes(&self, cx: &Context<Self>) -> Div {
        let mut d = column().gap_1().flex_none();
        let mut people = BTreeMap::new();
        for member in items(&self.rt.call.room["members"]) {
            let user = &member["user"];
            let id = text(user, "id");
            if safe_key(id) && id != self.snapshot.me.id && id != "dorham-music" {
                let name = text(user, "displayName");
                people.insert(
                    id.to_owned(),
                    if name.is_empty() {
                        text(user, "username").to_owned()
                    } else {
                        name.to_owned()
                    },
                );
            }
        }
        let muted = &self.activity.preferences.muted_clips;
        for id in muted {
            if !people.contains_key(id) {
                let name = self
                    .snapshot
                    .users
                    .iter()
                    .find(|u| u.id == *id)
                    .map_or_else(
                        || "Former participant".to_owned(),
                        |u| u.display_name.clone(),
                    );
                people.insert(id.clone(), name);
            }
        }
        if people.is_empty() {
            d = d.child(label("No other participants in voice."))
        }
        for (ix, (id, name)) in people.into_iter().enumerate() {
            let silent = muted.contains(&id);
            d = d.child(
                row()
                    .flex_none()
                    .child(div().truncate().min_w_0().flex_1().child(name))
                    .child(
                        chip(
                            ("mute-sound", ix),
                            if silent {
                                "Unmute sounds"
                            } else {
                                "Mute sounds"
                            },
                            silent,
                        )
                        .on_click(cx.listener(move |v, _, _, cx| v.mute_sender(&id, cx))),
                    ),
            );
        }
        d
    }
    pub(super) fn soundboard_view(
        &self,
        mut d: Stateful<Div>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = &self.panel;
        let enabled = p.data["enabled"] == true && self.catalog["soundboard"] != false;
        let channel = self
            .snapshot
            .channels
            .iter()
            .find(|c| c.id == self.rt.call.channel);
        let moderate = channel.is_some_and(|c| c.permissions["moderate"] == true);
        let speak =
            channel.is_some_and(|c| c.permissions["speak"] != false) && !self.rt.call.restricted;
        let pending = p.choices["pending"] == true;
        let wait = (number(&p.choices, "until") - vault::now() + 999).max(0) / 1000;
        let prefs = &self.activity.preferences;
        d=d.child(row().flex_wrap().flex_none().child(indicator(if enabled{"Share in voice"}else{"Disabled here"},if enabled{MINT}else{ROSE}))
            .when(!speak,|d|d.child(label("You need permission to speak.")))
            .when(wait>0,|d|d.child(indicator(format!("Ready in {wait}s"),GOLD)))
            .when(moderate&&self.catalog["soundboard"]!=false,|d|d.child(div().flex_1()).child(chip("soundboard-room",if enabled{self.tr("Disable in this room")}else{self.tr("Enable in this room")},false)
                .on_click(cx.listener(move|v,_,_,cx|{
                    if v.activity_in_room(){v.panel_request("act-soundboard","PUT",format!("/features/soundboard/{}",v.rt.call.channel),Some(json!({"enabled":!enabled,"requestId":uuid::Uuid::new_v4().to_string()})),cx)}
                })))));
        let server = self.activity_server();
        if p.data["manageSounds"] == true && p.data["serverId"] == server && !server.is_empty() {
            let custom: Vec<_> = items(&self.catalog["catalog"])
                .iter()
                .filter(|c| {
                    room_clip(c, server) && c["serverId"] == server && c["serverCustom"] == true
                })
                .collect();
            let count = custom.len();
            d = d.child(p.toggle(
                "manage-clips",
                format!("Server sounds   ·   {count}/16"),
                cx,
            ));
            if p.choices["manage-clips"] == true {
                for clip in custom {
                    let id = text(clip, "id").to_owned();
                    let confirm = p.choices["remove-clip"] == id;
                    let path = format!("/features/servers/{server}/sounds/{id}");
                    d = d.child(
                        row()
                            .child(
                                label(text(clip, "label").to_owned())
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                            )
                            .child(
                                chip(
                                    format!("remove-{id}"),
                                    if confirm { "Confirm removal" } else { "Remove" },
                                    confirm,
                                )
                                .on_click(cx.listener(
                                    move |v, _, _, cx| {
                                        if confirm && v.activity_in_room() {
                                            v.panel_request(
                                                "act-clip-remove",
                                                "DELETE",
                                                path.clone(),
                                                None,
                                                cx,
                                            )
                                        } else {
                                            v.panel.choices["remove-clip"] = json!(id);
                                            cx.notify()
                                        }
                                    },
                                )),
                            ),
                    );
                }
                if count < 16 {
                    d=d.child(muted("Members can play this sound. Only upload audio you may share publicly."))
                       .child(self.activity_file_form(true,cx));
                }
            }
        }
        d = d.child(p.input("clip-filter", self.tr("Find a sound or category")));
        let filter = p.value("clip-filter", cx).to_lowercase();
        let mut groups = BTreeMap::<&str, Vec<&Value>>::new();
        for clip in items(&self.catalog["catalog"])
            .iter()
            .filter(|c| room_clip(c, self.activity_server()))
        {
            let pack = text(clip, "pack");
            if !matches_filter(pack, text(clip, "label"), &filter) {
                continue;
            }
            groups
                .entry(if pack.is_empty() {
                    self.tr("Other sounds")
                } else {
                    pack
                })
                .or_default()
                .push(clip);
        }
        if groups.is_empty() {
            d = d.child(muted(if filter.is_empty() {
                "No sounds have been published here yet."
            } else {
                self.tr("No matching sounds")
            }))
        }
        for (pack, mut clips) in groups {
            clips.sort_by_key(|c| c["freeSlot"].as_i64().filter(|v| *v > 0).unwrap_or(99));
            let mut pads = row().flex_wrap().gap_1().flex_none();
            for clip in clips {
                let id = text(clip, "id").to_owned();
                let locked = clip["usable"] != true;
                let active = !locked && enabled && speak && !pending && wait == 0;
                let playing = p.choices["last"] == id && wait > 1;
                pads = pads.child(
                    row()
                        .id(format!("clip-{id}"))
                        .bg(rgb(if playing { 0x3c4774 } else { WELL }))
                        .rounded_lg()
                        .border_1()
                        .border_color(rgb(if playing { VIOLET } else { 0x393e51 }))
                        .px_3()
                        .py_2()
                        .max_w(px(216.))
                        .flex_none()
                        .child(icon(
                            if locked { "lock" } else { "audio-lines" },
                            17.,
                            if locked { GOLD } else { MINT },
                        ))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .min_w_0()
                                .truncate()
                                .child(text(clip, "label").to_owned()),
                        )
                        .when(!active && !playing, |d| d.opacity(0.6))
                        .when(active, |d| {
                            d.cursor_pointer()
                                .hover(|d| d.bg(rgb(0x424865)).border_color(rgb(VIOLET)))
                                .on_click(cx.listener(move |v, _, _, cx| v.send_clip(&id, cx)))
                        }),
                );
            }
            d = d.child(label(pack.to_owned())).child(pads);
        }
        d = d.child(separator()).child(self.volume_choices(
            self.tr("Soundboard"),
            prefs.sounds,
            "clips",
            cx,
        ));
        if self.rt.call.deaf() {
            d = d.child(muted(
                "You are deafened. Others can still hear sounds you send.",
            ))
        }
        d = d.child(p.toggle(
            "muted",
            format!(
                "Mute individual participants   ·   {} muted",
                prefs.muted_clips.len()
            ),
            cx,
        ));
        if p.choices["muted"] == true {
            d = d.child(self.clip_mutes(cx))
        }
        if self.catalog["grants"].get("soundboardPlus").is_some()
            && p.choices["manage-clips"] != true
        {
            d = d.child(p.toggle("upload", "Submit a sound", cx));
            if p.choices["upload"] == true {
                d = d.child(self.activity_file_form(true, cx))
            }
        }
        d
    }
}
fn matches_filter(pack: &str, label: &str, filter: &str) -> bool {
    filter.is_empty()
        || label.to_lowercase().contains(filter)
        || pack.to_lowercase().contains(filter)
}
#[cfg(test)]
mod tests {
    #[test]
    fn search_matches_clip_or_pack() {
        assert!(super::matches_filter("Team signals", "Over here", "signal"));
        assert!(super::matches_filter("Server sounds", "سلام", "سلام"));
        assert!(!super::matches_filter("Arcade", "Coin", "nope"));
    }
    #[test]
    fn mandatory_exact_public_digest_path() {
        let id = "e83187b9-7abf-45a8-9771-2683fc412ca2";
        let valid = format!("/catalog/{id}/{}", "c".repeat(64));
        assert!(super::catalog_digest(&valid, id).is_some());
        assert!(super::catalog_digest(&valid, "other").is_none());
        for v in [
            format!("{valid}?test"),
            format!("https://example.test{valid}"),
            valid.to_uppercase(),
            valid[..valid.len() - 1].to_owned(),
            format!("/{valid}"),
        ] {
            assert!(super::catalog_digest(&v, id).is_none());
        }
    }
    #[test]
    fn clips_are_room_scoped() {
        let item =
            serde_json::json!({"kind":"sound","active":true,"serverId":"one","usable":false});
        assert!(super::room_clip(&item, "one"));
        assert!(!super::room_clip(&item, "two"));
    }
}
