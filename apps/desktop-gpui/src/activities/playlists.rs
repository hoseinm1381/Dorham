//! Room playlists, community playlists and local-time listening sessions.
use super::music::{can_request, cmd, dj, small, submit_form, track_row};
use super::*;

pub(super) fn local_date(s: &str) -> Option<i64> {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{
        SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime,
    };
    if !s.is_ascii()
        || s.len() != 16
        || &s[4..5] != "-"
        || &s[7..8] != "-"
        || &s[10..11] != " "
        || &s[13..14] != ":"
    {
        return None;
    }
    let local = SYSTEMTIME {
        wYear: s[..4].parse().ok()?,
        wMonth: s[5..7].parse().ok()?,
        wDay: s[8..10].parse().ok()?,
        wHour: s[11..13].parse().ok()?,
        wMinute: s[14..].parse().ok()?,
        ..Default::default()
    };
    let mut utc = SYSTEMTIME::default();
    let mut check = SYSTEMTIME::default();
    let mut file = FILETIME::default();
    // Windows supplies the user's time zone. Reject a nonexistent local
    // time at the daylight saving transition instead of silently shifting.
    unsafe {
        if TzSpecificLocalTimeToSystemTime(std::ptr::null(), &local, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut check) == 0
            || SystemTimeToFileTime(&utc, &mut file) == 0
        {
            return None;
        }
    }
    let parts = |t: SYSTEMTIME| (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute);
    if parts(local) != parts(check) {
        return None;
    }
    let ticks = (u64::from(file.dwHighDateTime) << 32) | u64::from(file.dwLowDateTime);
    Some((ticks / 10000) as i64 - 11644473600000)
}
fn choose(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    selected: bool,
    key: &'static str,
    value: Value,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    chip(id, title, selected).on_click(cx.listener(move |v, _, _, cx| {
        v.panel.choices[key] = value.clone();
        cx.notify()
    }))
}
fn safe_remove(
    key: String,
    title: &'static str,
    body: Value,
    p: &Panel,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    if p.choices["confirm"] == key {
        cmd(format!("confirm-{key}"), "Confirm removal", body, cx).text_color(rgb(ROSE))
    } else {
        choose(
            format!("delete-{key}"),
            title,
            false,
            "confirm",
            json!(key),
            cx,
        )
    }
}
fn toggle_track(id: Value, v: &mut Desktop, cx: &mut Context<Desktop>) {
    let mut selected = items(&v.panel.choices["selected"]).to_vec();
    if selected.contains(&id) {
        selected.retain(|t| t != &id)
    } else if selected.len() < 100 {
        selected.push(id)
    } else {
        v.panel.error = "A playlist can include up to 100 tracks.".into();
        cx.notify();
        return;
    }
    v.panel.choices["selected"] = Value::Array(selected);
    cx.notify()
}
fn track_checkbox(
    ix: usize,
    id: &Value,
    track: Option<&Value>,
    p: &Panel,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    let active = items(&p.choices["selected"]).contains(id);
    let id = id.clone();
    let title = track.map_or("Unavailable track", |t| text(t, "title"));
    widgets::option(
        ("choose-song", ix),
        if active { "square-check" } else { "square" },
        title.to_string(),
        active,
    )
    .on_click(cx.listener(move |v, _, _, cx| toggle_track(id.clone(), v, cx)))
}
impl Desktop {
    pub(super) fn music_events(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let c = &p.choices;
        let s = &p.data["state"];
        let lists = items(&s["playlists"])
            .iter()
            .filter(|l| l["shared"] == true && !items(&l["tracks"]).is_empty())
            .collect::<Vec<_>>();
        let edit = c["schedule"] == true;
        d = d.child(separator()).child(
            row()
                .flex_wrap()
                .child(heading(self.tr("Listening parties")))
                .when(!lists.is_empty(), |r| {
                    r.child(choose(
                        "schedule-music",
                        if edit {
                            self.tr("Cancel")
                        } else {
                            self.tr("Schedule session")
                        },
                        edit,
                        "schedule",
                        json!(!edit),
                        cx,
                    ))
                }),
        );
        for (ix, e) in items(&s["events"]).iter().enumerate() {
            d = d.child(
                row()
                    .flex_none()
                    .child(
                        div()
                            .truncate()
                            .min_w_0()
                            .flex_1()
                            .child(text(e, "title").to_owned()),
                    )
                    .child(label(time_label(number(e, "at"))))
                    .child(cmd(
                        ("cancel-party", ix),
                        "Cancel session",
                        json!({"action":"cancelEvent","event":e["id"]}),
                        cx,
                    )),
            );
        }
        if lists.is_empty() {
            return d.child(muted(
                self.tr("Create a shared playlist to schedule music."),
            ));
        }
        if edit {
            let mut list = row().flex_wrap();
            for (ix, entry) in lists.into_iter().enumerate() {
                list = list.child(choose(
                    ("party-list", ix),
                    text(entry, "name").to_owned(),
                    c["event-list"] == entry["id"],
                    "event-list",
                    entry["id"].clone(),
                    cx,
                ));
            }
            d=d.child(pane().child(p.input("party",self.tr("Session name"))).child(label(self.tr("Shared playlist"))).child(list)
                .child(p.input("when","Local start time   ·   YYYY-MM-DD HH:MM"))
                .child(muted("Schedule up to 30 days ahead. The session waits up to 20 minutes for listeners."))
                .child(submit_form("event",self.tr("Save session"),cx)));
        }
        d
    }
    fn edit_music_list(&mut self, entry: &Value, w: &mut Window, cx: &mut Context<Self>) {
        let p = &mut self.panel;
        if let Some(e) = p.fields.get("name") {
            field(e, text(entry, "name").to_owned(), w, cx)
        }
        p.choices["editor"] = json!(if entry.is_object() { "edit" } else { "new" });
        p.choices["rename"] = json!(entry["manageable"] == true || entry.is_null());
        p.choices["playlist"] = entry["id"].clone();
        p.choices["selected"] = Value::Array(items(&entry["tracks"]).to_vec());
        p.choices["queue"] = json!(entry.is_null() && p.data["state"]["current"].is_object());
        p.choices["shared"] = json!(false);
        p.choices["collaborative"] = json!(false);
        cx.notify()
    }
    pub(super) fn music_lists(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let c = &p.choices;
        let data = &p.data;
        let s = &data["state"];
        let editing = c["editor"].is_string();
        let new = c["editor"] == "new";
        let library = items(&data["library"]);
        d = d.child(
            row()
                .flex_wrap()
                .flex_none()
                .child(heading("Room playlists"))
                .when((can_request(data) || dj(data)) && !editing, |d| {
                    d.child(
                        chip("create-playlist", self.tr("New playlist"), true).on_click(
                            cx.listener(|v, _, w, cx| v.edit_music_list(&Value::Null, w, cx)),
                        ),
                    )
                })
                .when(editing, |d| {
                    d.child(choose(
                        "cancel-edit",
                        self.tr("Cancel"),
                        false,
                        "editor",
                        Value::Null,
                        cx,
                    ))
                }),
        );
        if editing {
            if c["rename"] == true {
                d = d.child(p.input("name", self.tr("Playlist name")))
            }
            if new {
                d = d.child(p.toggle("queue", "Save current track and queue", cx));
                if dj(data) {
                    d = d.child(p.toggle("shared", "Share with this channel", cx));
                    if c["shared"] == true {
                        d = d.child(p.toggle("collaborative", "Let others add tracks", cx))
                    }
                }
            }
            if !new || c["queue"] != true {
                let selected = items(&c["selected"]);
                d = d.child(label(format!("{} of 100 tracks selected", selected.len())));
                let mut options = column()
                    .gap_1()
                    .id("edit-tracks")
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .flex_none();
                for (i, t) in library.iter().enumerate() {
                    options = options.child(track_checkbox(i, &t["id"], Some(t), p, cx))
                }
                for (i, id) in selected
                    .iter()
                    .enumerate()
                    .filter(|(_, id)| !library.iter().any(|t| t["id"] == **id))
                {
                    options = options.child(track_checkbox(i + library.len(), id, None, p, cx))
                }
                d = d.child(options)
            }
            return d.child(submit_form("playlist", self.tr("Save playlist"), cx));
        }
        if items(&s["playlists"]).is_empty() {
            d = d.child(muted("No room playlists yet."))
        }
        for (ix, list) in items(&s["playlists"]).iter().enumerate() {
            let id = list["id"].clone();
            let tracks = items(&list["tracks"]);
            let open = c["playlist"] == id;
            let entry = list.clone();
            let kind = if list["original"] == true {
                "Official"
            } else if list["collaborative"] == true {
                "Collaborative"
            } else if list["shared"] == true {
                self.tr("Shared")
            } else {
                self.tr("Private")
            };
            let mut strip = row().flex_none().child(
                row()
                    .id(("show-playlist", ix))
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .rounded_md()
                    .py_2()
                    .hover(|d| d.bg(rgb(0x35384c)))
                    .child(icon(
                        if open {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        17.,
                        VIOLET,
                    ))
                    .child(
                        column()
                            .gap_0()
                            .flex_1()
                            .child(div().truncate().child(text(list, "name").to_owned()))
                            .child(label(format!("{kind}   ·   {} tracks", tracks.len()))),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.panel.choices["playlist"] = if open { Value::Null } else { id.clone() };
                        v.panel.choices["selected"] = json!([]);
                        v.panel.choices["confirm"] = Value::Null;
                        cx.notify()
                    })),
            );
            if list["editable"] == true {
                strip = strip.child(
                    chip(("edit-playlist", ix), "Edit", false)
                        .on_click(cx.listener(move |v, _, w, cx| v.edit_music_list(&entry, w, cx))),
                )
            }
            if can_request(data) && !tracks.is_empty() {
                strip = strip.child(cmd(
                    ("play-list", ix),
                    "Queue all",
                    json!({"action":"import","playlist":list["id"]}),
                    cx,
                ))
            }
            d = d.child(strip);
            if open {
                let mut choices = column()
                    .gap_1()
                    .id("preview-list")
                    .max_h(px(245.))
                    .overflow_y_scroll()
                    .flex_none();
                for (i, track) in tracks.iter().enumerate() {
                    let song = library.iter().find(|t| t["id"] == *track);
                    choices = choices.child(track_checkbox(i, track, song, p, cx));
                }
                let mut actions = row().flex_wrap();
                if can_request(data) && !items(&c["selected"]).is_empty() {
                    actions = actions.child(cmd(
                        "queue-picked",
                        self.tr("Add selected tracks"),
                        json!({"action":"import","playlist":list["id"],"tracks":c["selected"]}),
                        cx,
                    ))
                }
                if list["manageable"] == true {
                    actions = actions.child(safe_remove(
                        format!("playlist-{ix}"),
                        self.tr("Delete playlist"),
                        json!({"action":"deletePlaylist","playlist":list["id"]}),
                        p,
                        cx,
                    ))
                }
                d = d.child(choices).child(actions)
            }
        }
        d
    }
    pub(super) fn load_community(&mut self, cx: &mut Context<Self>) {
        if !self.activity_in_room() || self.panel.kind != "activity-music" {
            return;
        }
        let search = widgets::encoded(&self.panel.value("search", cx));
        self.panel_request(
            "act-member-load",
            "GET",
            format!("{}/community?q={search}", music_path(&self.rt.call.channel)),
            None,
            cx,
        )
    }
    pub(super) fn community_music(
        &self,
        mut d: Stateful<Div>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = &self.panel;
        let c = &p.choices;
        let data = &p.data;
        let community = &c["community"];
        let allowed = can_request(data);
        let edit = community["canEdit"] == true;
        let mode = text(c, "member-mode");
        let storage = &community["allowance"];
        d = d.child(
            row()
                .flex_none()
                .child(p.input("search", "").flex_1())
                .child(submit_form("search", self.tr("Search"), cx)),
        );
        if community.is_null() {
            return d.child(label(if p.busy {
                "Loading playlists…"
            } else {
                "Search to see playlists."
            }));
        }
        d = d.child(
            row()
                .flex_wrap()
                .flex_none()
                .child(heading(self.tr("Community playlists")))
                .child(label(format!(
                    "{:.2} / {:.2} MB used",
                    number(storage, "usedBytes") as f64 / 1e6,
                    number(storage, "limitBytes") as f64 / 1e6
                )))
                .when(edit, |d| {
                    d.child(choose(
                        "new-community-list",
                        if mode == "create" {
                            self.tr("Cancel")
                        } else {
                            self.tr("New playlist")
                        },
                        mode == "create",
                        "member-mode",
                        if mode == "create" {
                            Value::Null
                        } else {
                            json!("create")
                        },
                        cx,
                    ))
                }),
        );
        if mode == "create" && edit {
            d = d.child(
                pane()
                    .child(p.input("member-name", self.tr("Playlist name")))
                    .child(p.toggle("public", self.tr("Public playlist"), cx))
                    .child(submit_form("member-name", self.tr("Create playlist"), cx)),
            )
        }
        for (ix, list) in items(&community["lists"]).iter().enumerate() {
            let id = list["id"].clone();
            let tracks = items(&list["tracks"]);
            let open = c["member"] == id;
            let share = list["public"] == true;
            let own = edit && list["owned"] == true;
            let subtitle = format!(
                "{}   ·   {}   ·   {} tracks",
                text(list, "owner"),
                if share { "Public" } else { self.tr("Private") },
                tracks.len()
            );
            d = d.child(
                row()
                    .flex_none()
                    .child(
                        row()
                            .id(("show-community", ix))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .rounded_md()
                            .py_2()
                            .hover(|d| d.bg(rgb(0x35384c)))
                            .child(icon(
                                if open {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                17.,
                                VIOLET,
                            ))
                            .child(
                                column()
                                    .gap_0()
                                    .flex_1()
                                    .child(div().truncate().child(text(list, "name").to_owned()))
                                    .child(label(subtitle).truncate()),
                            )
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.panel.choices["member"] =
                                    if open { Value::Null } else { id.clone() };
                                v.panel.choices["member-mode"] = Value::Null;
                                v.panel.choices["confirm"] = Value::Null;
                                v.clear_activity_upload(w, cx);
                                cx.notify()
                            })),
                    )
                    .when(allowed && !tracks.is_empty(), |r| {
                        r.child(cmd(
                            ("member-play", ix),
                            "Queue all",
                            json!({"action":"import","memberList":list["id"]}),
                            cx,
                        ))
                    }),
            );
            if !open {
                continue;
            }
            if own {
                let mut controls=row().flex_wrap().gap_1().flex_none()
                    .child(choose("rename-community","Rename",mode=="rename","member-mode",if mode=="rename"{Value::Null}else{json!("rename")},cx))
                    .child(cmd("share-community",if share{self.tr("Make private")}else{self.tr("Make public")},json!({"action":"visibility","member":true,"list":list["id"],"public":!share}),cx))
                    .child(choose("link-community",self.tr("Add link"),mode=="link","member-mode",if mode=="link"{Value::Null}else{json!("link")},cx));
                if share && community["canUpload"] == true {
                    controls = controls.child(choose(
                        "member-upload",
                        self.tr("Upload audio"),
                        mode == "upload",
                        "member-mode",
                        if mode == "upload" {
                            Value::Null
                        } else {
                            json!("upload")
                        },
                        cx,
                    ));
                }
                controls = controls.child(safe_remove(
                    format!("community-{ix}"),
                    self.tr("Delete playlist"),
                    json!({"action":"delete","member":true,"list":list["id"]}),
                    p,
                    cx,
                ));
                d = d.child(controls);
                if mode == "rename" {
                    d = d.child(
                        row()
                            .items_end()
                            .child(p.input("member-name", "New name").flex_1())
                            .child(submit_form("member-name", "Save name", cx)),
                    )
                }
                if mode == "link" {
                    d = d.child(
                        row()
                            .items_end()
                            .child(p.input("member-url", "Audio or playlist link").flex_1())
                            .child(submit_form("member-url", self.tr("Add link"), cx)),
                    )
                }
                if !share && community["canUpload"] == true {
                    d = d.child(muted("Audio file uploads require a public playlist."))
                }
                if mode == "upload" && share && community["canUpload"] == true {
                    d = d.child(self.activity_file_form(false, cx))
                }
            }
            if tracks.is_empty() {
                d = d.child(muted("This playlist is empty."))
            }
            for (index, t) in tracks.iter().enumerate() {
                let mut line = track_row(t, "");
                if allowed {
                    line = line.child(small(
                        ("request-community", index),
                        "plus",
                        self.tr("Add to queue"),
                        json!({"action":"add","track":t["id"]}),
                        cx,
                    ))
                }
                if own {
                    line = line.child(safe_remove(
                        format!("song-{ix}-{index}"),
                        "Remove",
                        json!({"action":"remove","member":true,"list":list["id"],"track":t["id"]}),
                        p,
                        cx,
                    ))
                }
                d = d.child(line)
            }
        }
        d
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn local_schedule_uses_windows_timezone() {
        let ms = super::local_date("2026-12-11 13:15").unwrap();
        assert_eq!(super::time_label(ms), "12/11   13:15");
        for bad in [
            "",
            "2026-22-11 13:15",
            "2026-12-11 25:00",
            "2026-02-29 12:00",
        ] {
            assert!(super::local_date(bad).is_none())
        }
    }
}
