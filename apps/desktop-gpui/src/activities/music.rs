//! Music commands go to the server's voice-room bot. Listening preferences
//! are per-account and adjust only the bot's receive track in the local mix.
use super::*;
use std::cell::Cell;
use std::rc::Rc;
const BOT: &str = "dorham-music";
fn amount(level: u16, duck: &str, talking: bool) -> u16 {
    let factor = if !talking {
        100
    } else {
        match duck {
            "light" => 52,
            "strong" => 24,
            _ => 100,
        }
    };
    (level.min(100) * factor + 50) / 100
}
fn phase(s: &Value) -> &'static str {
    if s["policy"]["disabled"] == true {
        return "Music disabled";
    }
    if s["disconnected"] == true {
        return "Disconnected";
    }
    match text(s, "status") {
        "playing" => "Playing",
        "paused" => "Paused",
        "buffering" => "Buffering…",
        "error" => "Playback error",
        _ => "Ready",
    }
}
fn current_position(s: &Value, since: Option<Instant>) -> i64 {
    let elapsed = if s["status"] == "playing" {
        since.map_or(0, |t| t.elapsed().as_millis() as i64)
    } else {
        0
    };
    (number(s, "position") + elapsed)
        .max(0)
        .min(number(&s["current"]["track"], "duration").max(0))
}
fn pct(b: Bounds<Pixels>, p: Point<Pixels>) -> f32 {
    (f32::from(p.x - b.origin.x) / f32::from(b.size.width).max(1.)).clamp(0., 1.)
}
// Apply the change once at mouse release. Dragging a seek bar must never
// cause dozens of restarts of the music bot for everyone else in voice.
pub(super) fn bar(
    id: &'static str,
    value: f32,
    enabled: bool,
    cx: &Context<Desktop>,
    change: impl Fn(&mut Desktop, f32, &mut Context<Desktop>) + 'static,
) -> Stateful<Div> {
    let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let handle = bounds.clone();
    row()
        .id(id)
        .relative()
        .h(px(24.))
        .min_w(px(54.))
        .flex_1()
        .gap_0()
        .child(
            div()
                .w_full()
                .h(px(6.))
                .rounded_full()
                .bg(rgb(0x474e66))
                .child(
                    div()
                        .relative()
                        .h_full()
                        .rounded_full()
                        .w(relative(value.clamp(0., 1.)))
                        .bg(rgb(VIOLET))
                        .when(enabled, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .right(px(-5.))
                                    .top(px(-3.))
                                    .rounded_full()
                                    .size(px(12.))
                                    .bg(rgb(0xe4e6ff)),
                            )
                        }),
                ),
        )
        .child(
            gpui::canvas(move |b, _, _| handle.set(b), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
        .when(enabled, |d| {
            d.cursor_pointer()
                .on_click(cx.listener(move |v, e: &ClickEvent, _, cx| {
                    change(v, pct(bounds.get(), e.position()), cx)
                }))
        })
}
pub(super) fn cmd(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    body: Value,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    chip(id, title, false)
        .on_click(cx.listener(move |v, _, _, cx| v.music_command(body.clone(), cx)))
}
pub(super) fn small(
    id: impl Into<ElementId>,
    glyph: &'static str,
    title: &'static str,
    body: Value,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .size(px(29.))
        .rounded_md()
        .justify_center()
        .cursor_pointer()
        .hover(|d| d.bg(rgb(0x464d6a)))
        .child(icon(
            glyph,
            16.,
            if glyph == "trash-2" { ROSE } else { 0xd6daed },
        ))
        .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
        .on_click(cx.listener(move |v, _, _, cx| v.music_command(body.clone(), cx)))
}
pub(super) fn track_row(t: &Value, subtitle: &str) -> Div {
    let name = text(t, "title");
    let left = if subtitle.is_empty() {
        text(t, "artist").to_owned()
    } else {
        subtitle.to_owned()
    };
    let length = if t["live"] == true {
        "Live".to_owned()
    } else {
        pretty_time(number(t, "duration"))
    };
    row()
        .flex_none()
        .min_w_0()
        .gap_1()
        .px_1()
        .py_1()
        .rounded_md()
        .hover(|d| d.bg(rgb(0x282c39)))
        .child(
            row()
                .size(px(32.))
                .rounded_md()
                .justify_center()
                .bg(rgb(0x33394d))
                .child(icon(
                    if t["live"] == true { "radio" } else { "music" },
                    16.,
                    VIOLET,
                )),
        )
        .child(
            column()
                .flex_1()
                .gap_0()
                .mx_1()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.to_owned()),
                )
                .child(label(left).truncate()),
        )
        .when(t["explicit"] == true, |d| d.child(indicator("E", GOLD)))
        .child(label(length))
}
pub(super) fn can_request(d: &Value) -> bool {
    d["canRequest"] == true && d["state"]["policy"]["disabled"] != true
}
// Fold only for library comparisons, keeping the server's titles and IDs intact.
fn library_key(value: &str) -> String {
    use icu_normalizer::DecomposingNormalizer;
    use icu_properties::{
        CodePointMapData,
        props::{GeneralCategory, GeneralCategoryGroup},
    };
    let categories = CodePointMapData::<GeneralCategory>::new();
    DecomposingNormalizer::new_nfkd()
        .normalize_iter(value.chars())
        .flat_map(char::to_lowercase)
        .filter(|&c| {
            !c.is_whitespace()
                && !matches!(c, 'ـ' | '\u{200c}' | '\u{200d}')
                && !GeneralCategoryGroup::Mark.contains(categories.get(c))
        })
        .map(|c| match c {
            'ي' | 'ى' => 'ی',
            'ك' => 'ک',
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            _ => c,
        })
        .collect()
}

fn track_matches(t: &Value, key: &str, raw: &str) -> bool {
    key.is_empty()
        || text(t, "id").eq_ignore_ascii_case(raw.trim())
        || library_key(&format!(
            "{} {} {}",
            text(t, "title"),
            text(t, "artist"),
            text(t, "album")
        ))
        .contains(key)
}

fn album_tracks(library: &[Value], key: &str) -> Vec<Value> {
    library
        .iter()
        .filter(|t| !key.is_empty() && library_key(text(t, "album")) == key)
        .map(|t| t["id"].clone())
        .collect()
}
pub(super) fn dj(d: &Value) -> bool {
    d["canDJ"] == true && d["state"]["policy"]["disabled"] != true
}
fn request_label(d: &Value) -> &'static str {
    if d["state"]["policy"]["mode"] == "approval" && !dj(d) {
        "Request"
    } else if d["state"]["current"].is_object() {
        "Queue"
    } else {
        "Play track"
    }
}
pub(super) fn submit_form(
    id: &'static str,
    title: &'static str,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    button(id, title, true).on_click(cx.listener(move |v, _, w, cx| v.music_form(id, w, cx)))
}
impl Desktop {
    pub(super) fn setup_music(&self, p: &mut Panel, w: &mut Window, cx: &mut Context<Self>) {
        p.title = self.tr("Music").into();
        p.width = 740.;
        p.icon = "music";
        p.choices = json!({"tab":"library","filter":"all","selected":[],"shared":false,"collaborative":false,"public":false,"queue":true});
        for (key, hint) in [
            ("link", "Paste an audio or playlist link"),
            ("query", self.tr("Search by title, artist, or album")),
            ("name", "Name your playlist"),
            ("party", "Listening party title"),
            ("when", "YYYY-MM-DD HH:MM"),
            ("search", self.tr("Search community playlists")),
            ("member-name", self.tr("Playlist name")),
            ("member-url", self.tr("Paste a link")),
            ("audio-name", self.tr("Track title")),
        ] {
            p.add(key, hint, "", false, w, cx)
        }
    }
    pub(super) fn music_tick(&mut self, _cx: &mut Context<Self>) {
        if !self.activity_ready() {
            return;
        }
        let a = &mut self.activity;
        if a.sleep.is_some_and(|t| t <= Instant::now()) {
            a.sleep = None;
            a.music_muted = true
        }
        if self.rt.call.speakers.iter().any(|id| id != BOT) {
            a.last_speech = Some(Instant::now())
        }
        let talking = a
            .last_speech
            .is_some_and(|t| t.elapsed() < Duration::from_millis(380));
        let level = amount(
            if a.music_muted {
                0
            } else {
                a.preferences.volume
            },
            &a.preferences.duck,
            talking,
        );
        if self.rt.settings.levels.get(BOT) != Some(&level) {
            self.rt.settings.levels.insert(BOT.to_owned(), level);
            self.configure_audio()
        }
    }
    fn activity_volume(&mut self, key: &str, value: u16, cx: &mut Context<Self>) {
        let n = value.min(100);
        let prefs = &mut self.activity.preferences;
        match key {
            "clips" => prefs.sounds = n,
            "game" => {
                prefs.game_volume = n;
                prefs.game_enabled = n > 0
            }
            "music" => {
                self.activity.music_muted = false;
                prefs.volume = n;
                if n > 0 {
                    prefs.restore = n
                }
            }
            _ => return,
        }
        self.music_tick(cx);
        self.sound_tick();
        self.save_local(cx);
        cx.notify()
    }
    pub(super) fn volume_choices(
        &self,
        title: &'static str,
        value: u16,
        key: &'static str,
        cx: &Context<Self>,
    ) -> Div {
        let prefs = &self.activity.preferences;
        let old = if key == "game" {
            60
        } else if key == "music" {
            prefs.restore.max(1)
        } else {
            45
        };
        let n = if key == "game" && !prefs.game_enabled {
            0
        } else {
            value.min(100)
        };
        row()
            .flex_none()
            .gap_2()
            .child(
                control(
                    "mute-local",
                    if n > 0 { "volume-2" } else { "volume-x" },
                    if n > 0 {
                        self.tr("Mute for me")
                    } else {
                        self.tr("Unmute for me")
                    },
                    n == 0,
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.activity_volume(key, if n == 0 { old } else { 0 }, cx)
                })),
            )
            .child(label(title))
            .child(bar(
                "local-volume",
                n as f32 / 100.,
                true,
                cx,
                move |v, k, cx| v.activity_volume(key, (k * 100.).round() as u16, cx),
            ))
            .child(label(format!("{n}%")).w(px(39.)).text_right())
    }
    fn music_command(&mut self, mut body: Value, cx: &mut Context<Self>) {
        if !self.activity_in_room() || self.panel.kind != "activity-music" || self.panel.busy {
            return;
        }
        let member = body.as_object_mut().and_then(|b| b.remove("member")) == Some(json!(true));
        let base = music_path(&self.rt.call.channel);
        self.panel.choices["command"] = body["action"].clone();
        if member {
            self.post_activity("act-member-write", format!("{base}/community"), body, cx)
        } else {
            self.post_activity("act-music", base, body, cx)
        }
    }
    pub(super) fn music_result(
        &mut self,
        tag: &str,
        value: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel.kind != "activity-music" {
            return;
        }
        let c = &mut self.panel.choices;
        let command = text(c, "command").to_owned();
        c["command"] = Value::Null;
        c["confirm"] = Value::Null;
        if tag == "act-member-load" {
            c["community"] = value;
            return;
        }
        if tag == "act-member-write" || tag == "act-music-upload" {
            if command == "create" {
                c["member"] = value["id"].clone();
                c["public"] = json!(false)
            }
            if command == "delete" {
                c["member"] = Value::Null
            }
            c["member-mode"] = Value::Null;
            for k in ["member-url", "member-name"] {
                if let Some(e) = self.panel.fields.get(k) {
                    field(e, String::new(), w, cx)
                }
            }
            self.clear_activity_upload(w, cx);
            self.load_community(cx);
            self.panel.notice = if tag == "act-music-upload" {
                "Track uploaded".into()
            } else {
                "Playlist updated".into()
            };
            return;
        }
        match command.as_str() {
            "addLink" => {
                if let Some(e) = self.panel.fields.get("link") {
                    field(e, String::new(), w, cx)
                }
            }
            "savePlaylist" | "updatePlaylist" | "deletePlaylist" => {
                c["editor"] = Value::Null;
                c["playlist"] = Value::Null;
                c["selected"] = json!([]);
                if let Some(e) = self.panel.fields.get("name") {
                    field(e, String::new(), w, cx)
                }
            }
            "schedule" => {
                c["schedule"] = json!(false);
                for k in ["party", "when"] {
                    if let Some(e) = self.panel.fields.get(k) {
                        field(e, String::new(), w, cx)
                    }
                }
            }
            "policy" => c["policy-open"] = json!(false),
            _ => {}
        }
        self.reload_activity(cx);
        if value["added"].is_number() {
            self.panel.notice = format!(
                "Added {}    ·    Skipped {}",
                number(&value, "added"),
                number(&value, "skipped")
            )
        }
    }
    pub(super) fn music_submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let p = &self.panel;
        let active = |k: &str| {
            p.fields
                .get(k)
                .is_some_and(|e| e.read(cx).focus_handle(cx).is_focused(w))
        };
        let form = if active("link") {
            "link"
        } else if active("query") {
            return;
        } else if active("name") {
            "playlist"
        } else if active("party") || active("when") {
            "event"
        } else if active("search") {
            "search"
        } else if active("member-name") {
            "member-name"
        } else if active("member-url") {
            "member-url"
        } else if active("audio-name") || p.choices["member-mode"] == "upload" {
            "upload"
        } else {
            return;
        };
        self.music_form(form, w, cx)
    }
    fn music_form(&mut self, form: &str, _w: &mut Window, cx: &mut Context<Self>) {
        if !self.activity_in_room() || self.panel.kind != "activity-music" || self.panel.busy {
            return;
        }
        let p = &self.panel;
        let c = &p.choices;
        let body = match form {
            "link" if can_request(&p.data) => json!({"action":"addLink","url":p.value("link",cx)}),
            "search" => {
                self.load_community(cx);
                return;
            }
            "member-name" if c["member-mode"] == "create" => {
                json!({"action":"create","member":true,"name":p.value("member-name",cx),"public":c["public"]})
            }
            "member-name" if c["member-mode"] == "rename" => {
                json!({"action":"rename","member":true,"name":p.value("member-name",cx),"list":c["member"]})
            }
            "member-url" if c["member-mode"] == "link" => {
                json!({"action":"addLink","member":true,"url":p.value("member-url",cx),"list":c["member"]})
            }
            "upload" if c["member-mode"] == "upload" => {
                let list = text(c, "member").to_owned();
                self.submit_activity_audio(Some(&list), cx);
                return;
            }
            "playlist" if c["editor"] == "new" => {
                let shared = dj(&p.data) && c["shared"] == true;
                json!({"action":"savePlaylist","name":p.value("name",cx),"shared":shared,"collaborative":shared&&c["collaborative"]==true,"queue":c["queue"]==true,"tracks":c["selected"]})
            }
            "playlist" if c["editor"] == "edit" => {
                let name = if c["rename"] == true {
                    p.value("name", cx)
                } else {
                    String::new()
                };
                json!({"action":"updatePlaylist","name":name,"playlist":c["playlist"],"tracks":c["selected"]})
            }
            "event" if c["schedule"] == true => {
                let Some(at) = super::playlists::local_date(&p.value("when", cx)) else {
                    self.panel.error = "Use YYYY-MM-DD HH:MM in your local time.".into();
                    cx.notify();
                    return;
                };
                json!({"action":"schedule","title":p.value("party",cx),"playlist":c["event-list"],"at":at})
            }
            _ => return,
        };
        self.music_command(body, cx)
    }
    fn music_now(&self, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let d = &p.data;
        let s = &d["state"];
        let e = &s["current"];
        let t = &e["track"];
        let current = e.is_object();
        let playing = matches!(text(s, "status"), "playing" | "buffering");
        let duration = number(t, "duration");
        let live = t["live"] == true;
        let title = if current {
            text(t, "title")
        } else {
            "Listen together"
        };
        let by = if current {
            format!("{}   ·   Added by {}", text(t, "artist"), text(e, "name"))
        } else {
            "Choose a track or paste a link to start.".to_string()
        };
        let mut hero = pane().bg(rgb(0x262940)).child(
            row()
                .child(
                    row()
                        .size(px(50.))
                        .flex_none()
                        .rounded_lg()
                        .justify_center()
                        .bg(rgb(0x454a78))
                        .child(icon(if live { "radio" } else { "music-2" }, 24., 0xc6cbff)),
                )
                .child(
                    column()
                        .gap_0()
                        .flex_1()
                        .child(heading(title.to_owned()))
                        .child(label(by).truncate()),
                )
                .child(indicator(
                    self.tr(phase(s)),
                    if playing { MINT } else { GOLD },
                ))
                .when(current && s["disconnected"] != true, |r| {
                    r.child(small(
                        "disconnect-bot",
                        "log-out",
                        self.tr("Remove music bot from voice"),
                        json!({"action":"stop"}),
                        cx,
                    ))
                }),
        );
        if current && !live && duration > 0 {
            let position = current_position(s, self.activity.received);
            hero=hero.child(row().child(label(pretty_time(position)))
                .child(bar("music-seek",position as f32/duration as f32,dj(d)&&!p.busy,cx,move|v,c,cx|{
                    let target=(c*duration as f32).round() as i64;
                    v.music_command(json!({"action":"seek","position":target.min((duration-100).max(0))}),cx)
                })).child(label(pretty_time(duration))));
        }
        if dj(d) && (current || !items(&s["queue"]).is_empty()) {
            let play = if !current {
                "start"
            } else if playing {
                "pause"
            } else {
                "resume"
            };
            hero = hero.child(
                row()
                    .justify_center()
                    .gap_3()
                    .when(!items(&s["history"]).is_empty(), |r| {
                        r.child(small(
                            "music-previous",
                            "skip-back",
                            self.tr("Previous track"),
                            json!({"action":"previous"}),
                            cx,
                        ))
                    })
                    .when(current && !live, |r| {
                        r.child(small(
                            "music-restart",
                            "rotate-ccw",
                            "Restart track",
                            json!({"action":"restart"}),
                            cx,
                        ))
                    })
                    .child(
                        small(
                            "music-play",
                            if playing { "pause" } else { "play" },
                            if playing {
                                self.tr("Pause music")
                            } else {
                                self.tr("Play track")
                            },
                            json!({"action":play}),
                            cx,
                        )
                        .size(px(40.))
                        .rounded_full()
                        .bg(rgb(0x5963d9)),
                    )
                    .when(current, |r| {
                        r.child(small(
                            "music-next",
                            "skip-forward",
                            self.tr("Skip track"),
                            json!({"action":"skip","entry":e["id"]}),
                            cx,
                        ))
                    }),
            );
        } else if current && d["canVote"] == true {
            let vote = format!(
                "{}    {} / {}",
                if d["voted"] == true {
                    self.tr("Vote cast")
                } else {
                    self.tr("Vote to skip")
                },
                number(d, "votes"),
                number(d, "skipThreshold")
            );
            hero = if d["voted"] == true {
                hero.child(indicator(vote, MINT))
            } else {
                hero.child(cmd(
                    "music-vote",
                    vote,
                    json!({"action":"vote","entry":e["id"]}),
                    cx,
                ))
            };
        }
        if live {
            hero = hero.child(indicator(
                if t["source"] == "link" {
                    self.tr("Linked audio")
                } else {
                    self.tr("Live radio")
                },
                MINT,
            ))
        }
        let value = if self.activity.music_muted {
            0
        } else {
            self.activity.preferences.volume
        };
        hero.child(self.volume_choices(self.tr("Your listening"), value, "music", cx))
            .when(self.rt.call.deaf(), |d| {
                d.child(label("You are deafened. Undeafen to listen.").text_color(rgb(GOLD)))
            })
            .when(!text(s, "message").is_empty(), |d| {
                d.child(muted(text(s, "message").to_owned()).text_color(rgb(GOLD)))
            })
    }
    pub(super) fn music_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let s = &p.data["state"];
        let tab = text(&p.choices, "tab");
        if can_request(&p.data) {
            d = d.child(
                row()
                    .flex_none()
                    .child(p.input("link", "").flex_1())
                    .child(submit_form("link", self.tr(request_label(&p.data)), cx)),
            )
        }
        d = d.child(self.music_now(cx));
        let mut nav = row().flex_wrap().gap_1().flex_none();
        for (key, title) in [
            ("library", self.tr("Library")),
            ("queue", self.tr("Queue")),
            ("lists", self.tr("Playlists")),
            ("community", self.tr("Community")),
            ("settings", "Settings"),
        ] {
            let count = items(&s["queue"]).len() + items(&s["pending"]).len();
            let title = if key == "queue" && count > 0 {
                format!("{title}  {count}")
            } else {
                title.to_owned()
            };
            nav = nav.child(
                chip(format!("tab-{key}"), title, key == tab).on_click(cx.listener(
                    move |v, _, _, cx| {
                        if v.panel.busy {
                            return;
                        }
                        v.panel.choices["tab"] = json!(key);
                        v.panel.choices["confirm"] = Value::Null;
                        v.panel.error.clear();
                        v.panel.notice.clear();
                        if key == "community" {
                            v.load_community(cx)
                        }
                        cx.notify()
                    },
                )),
            );
        }
        d = d.child(nav);
        match tab {
            "library" => self.music_library(d, cx),
            "queue" => self.music_queue(d, cx),
            "lists" => self.music_lists(d, cx),
            "community" => self.community_music(d, cx),
            "settings" => self.music_settings(d, cx),
            _ => d,
        }
    }

    fn music_library(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let data = &p.data;
        let c = &p.choices;
        let s = &data["state"];
        let raw = p.value("query", cx);
        let query = library_key(&raw);
        let prefs = &self.activity.preferences;
        let allowed = can_request(data);
        d = d.child(
            row()
                .flex_wrap()
                .flex_none()
                .child(p.input("query", "").flex_1().min_w(px(160.)))
                .child(p.select(
                    "filter",
                    &[
                        ("all", self.tr("All tracks")),
                        ("liked", self.tr("Favorites")),
                        ("radio", self.tr("Radio")),
                    ],
                    cx,
                )),
        );
        if query.is_empty()
            && c["filter"] == "all"
            && let Some(list) = items(&s["playlists"])
                .iter()
                .find(|l| l["original"] == true)
        {
            d = d.child(
                row()
                    .flex_none()
                    .child(icon("list-music", 20., MINT))
                    .child(
                        column()
                            .gap_0()
                            .flex_1()
                            .child(div().truncate().child(text(list, "name").to_owned()))
                            .child(label(self.tr("Official playlist"))),
                    )
                    .when(allowed && !items(&list["tracks"]).is_empty(), |r| {
                        r.child(cmd(
                            "import-official",
                            self.tr("Play playlist"),
                            json!({"action":"import","playlist":list["id"]}),
                            cx,
                        ))
                    }),
            );
        }
        let tracks = items(&data["library"])
            .iter()
            .filter(|t| {
                let ok = match text(c, "filter") {
                    "liked" => prefs.favorites.iter().any(|id| t["id"] == *id),
                    "radio" => t["live"] == true,
                    _ => true,
                };
                ok && track_matches(t, &query, &raw)
            })
            .collect::<Vec<_>>();
        if allowed && !query.is_empty() {
            let mut ids = album_tracks(items(&data["library"]), &query);
            if ids.len() > 1 {
                let title = if ids.len() > 100 {
                    "Add first 100 tracks"
                } else {
                    "Add album"
                };
                ids.truncate(100);
                d = d.child(cmd(
                    "album",
                    self.tr(title),
                    json!({"action":"import","tracks":ids}),
                    cx,
                ))
            }
        }
        if tracks.is_empty() {
            return d.child(muted(self.tr(if query.is_empty() {
                "There are no tracks here yet."
            } else {
                "No tracks match your search."
            })));
        }
        for (i, t) in tracks.into_iter().enumerate() {
            let id = text(t, "id").to_owned();
            let fav = prefs.favorites.contains(&id);
            let mut line = track_row(t, "").child(control_favorite(i, fav, id, cx));
            if allowed && dj(data) && s["current"].is_object() {
                line = line.child(small(
                    ("request-next", i),
                    "list-plus",
                    self.tr("Play next"),
                    json!({"action":"add","track":t["id"],"next":true}),
                    cx,
                ))
            }
            if allowed {
                line = line.child(cmd(
                    ("queue-track", i),
                    self.tr(request_label(data)),
                    json!({"action":"add","track":t["id"]}),
                    cx,
                ))
            }
            d = d.child(line);
        }
        d
    }
    fn music_queue(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let data = &p.data;
        let s = &data["state"];
        let queue = items(&s["queue"]);
        let owner = dj(data);
        if owner {
            let repeat = match text(s, "repeat") {
                "off" => "track",
                "track" => "queue",
                _ => "off",
            };
            let mut tools = row()
                .flex_wrap()
                .gap_1()
                .flex_none()
                .child(cmd(
                    "repeat",
                    format!("Repeat · {}", text(s, "repeat")),
                    json!({"action":"repeat","value":repeat}),
                    cx,
                ))
                .when(queue.len() > 1, |r| {
                    r.child(cmd(
                        "shuffle",
                        self.tr("Shuffle"),
                        json!({"action":"shuffle"}),
                        cx,
                    ))
                })
                .when(data["canUnshuffle"] == true, |r| {
                    r.child(cmd(
                        "unshuffle",
                        self.tr("Undo shuffle"),
                        json!({"action":"unshuffle"}),
                        cx,
                    ))
                })
                .when(data["canUndo"] == true, |r| {
                    r.child(cmd(
                        "undo-queue",
                        self.tr("Restore queue"),
                        json!({"action":"undo"}),
                        cx,
                    ))
                });
            if !queue.is_empty() {
                tools = tools.child(chip("clear-queue", self.tr("Clear queue"), false).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.panel.choices["confirm"] = json!("clear");
                        cx.notify()
                    }),
                ));
                if p.choices["confirm"] == "clear" {
                    tools = tools.child(
                        cmd(
                            "empty-queue",
                            self.tr("Confirm clear"),
                            json!({"action":"clear"}),
                            cx,
                        )
                        .text_color(rgb(ROSE)),
                    )
                }
            }
            d = d.child(tools)
        }
        for (key, title) in [
            ("pending", "Requests"),
            ("queue", self.tr("Up next")),
            ("history", self.tr("Recently played")),
        ] {
            let entries = items(&s[key]);
            let pending = key == "pending";
            if entries.is_empty() && key != "queue" {
                continue;
            }
            d = d.child(label(format!("{title}   ·   {}", entries.len())));
            if entries.is_empty() {
                d = d.child(muted("The queue is empty. Choose music from the library."))
            }
            for (i, e) in entries.iter().enumerate() {
                let id = &e["id"];
                let mut line = track_row(&e["track"], &format!("Requested by {}", text(e, "name")));
                if key == "history" {
                    if can_request(data) {
                        line = line.child(small(
                            ("again", i),
                            "plus",
                            "Queue again",
                            json!({"action":"add","track":e["track"]["id"]}),
                            cx,
                        ))
                    }
                } else if pending && owner {
                    line = line
                        .child(small(
                            ("approve", i),
                            "check",
                            "Approve",
                            json!({"action":"approve","entry":id}),
                            cx,
                        ))
                        .child(small(
                            ("reject", i),
                            "x",
                            "Reject",
                            json!({"action":"reject","entry":id}),
                            cx,
                        ));
                } else {
                    if owner {
                        for (action, glyph, tip, dest) in [
                            ("top", "chevrons-up", self.tr("Play next"), 0),
                            ("up", "chevron-up", self.tr("Move up"), i.saturating_sub(1)),
                            ("down", "chevron-down", self.tr("Move down"), i + 1),
                        ] {
                            if dest == i || dest >= entries.len() || action == "top" && i < 2 {
                                continue;
                            }
                            line=line.child(small(format!("{action}-{i}"),glyph,tip,json!({"action":"move","entry":id,"index":dest,"revision":s["revision"]}),cx));
                        }
                    }
                    if owner || e["requester"] == self.snapshot.me.id {
                        line = line.child(small(
                            format!("remove-{key}-{i}"),
                            "x",
                            "Remove from queue",
                            json!({"action":"remove","entry":id,"pending":pending}),
                            cx,
                        ))
                    }
                }
                d = d.child(line)
            }
        }
        d
    }
    fn music_settings(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let data = &p.data;
        let s = &data["state"];
        let prefs = &self.activity.preferences;
        let active = prefs.muted_at_start;
        d = d.child(heading(self.tr("Your listening"))).child(
            chip(
                "muted-at-start",
                if active {
                    "Start muted · On"
                } else {
                    "Start muted · Off"
                },
                active,
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.activity.preferences.muted_at_start = !active;
                v.save_local(cx);
                cx.notify()
            })),
        );
        let mut duck = row()
            .flex_wrap()
            .flex_none()
            .child(label("Lower music during speech"));
        for (key, name) in [
            ("off", self.tr("Off")),
            ("light", self.tr("Light")),
            ("strong", self.tr("Strong")),
        ] {
            duck = duck.child(
                chip(format!("duck-{key}"), name, prefs.duck == key).on_click(cx.listener(
                    move |v, _, _, cx| {
                        v.activity.preferences.duck = key.into();
                        v.music_tick(cx);
                        v.save_local(cx);
                        cx.notify()
                    },
                )),
            )
        }
        let mut sleep = row()
            .flex_wrap()
            .flex_none()
            .child(label(self.tr("Sleep timer")));
        for n in [0u64, 15, 30, 60, 90] {
            sleep = sleep.child(
                chip(
                    format!("sleep-{n}"),
                    if n == 0 {
                        self.tr("Off").into()
                    } else {
                        format!("{n} min")
                    },
                    n == 0 && self.activity.sleep.is_none(),
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.activity.sleep =
                        (n > 0).then(|| Instant::now() + Duration::from_secs(n * 60));
                    cx.notify()
                })),
            )
        }
        if let Some(t) = self.activity.sleep {
            sleep = sleep.child(indicator(
                pretty_time(t.saturating_duration_since(Instant::now()).as_millis() as i64),
                GOLD,
            ))
        }
        d = d.child(duck).child(sleep);
        if dj(data) {
            let limit = number(&s["policy"], "maxVolume").clamp(10, 100);
            let level = number(s, "volume");
            d=d.child(separator()).child(heading(self.tr("Room playback")))
                .child(row().child(label("Room volume")).child(bar("room-volume",level as f32/limit as f32,!p.busy,cx,move|v,k,cx|{
                    v.music_command(json!({"action":"volume","value":(k*limit as f32).round() as i64}),cx)
                })).child(label(format!("{level} / {limit}"))))
                .child(cmd("quality",if s["lowBandwidth"]==true{"Low bandwidth · On"}else{"Low bandwidth · Off"},json!({"action":"quality","lowBandwidth":s["lowBandwidth"]!=true}),cx));
            let mut autoplay = row().flex_wrap().child(label("Autoplay")).child(cmd(
                "autoplay-off",
                self.tr("Off"),
                json!({"action":"autoplay","playlist":""}),
                cx,
            ));
            for (ix, l) in items(&s["playlists"])
                .iter()
                .enumerate()
                .filter(|(_, l)| l["shared"] == true)
            {
                autoplay = autoplay.child(
                    cmd(
                        ("autoplay", ix),
                        text(l, "name").to_owned(),
                        json!({"action":"autoplay","playlist":l["id"]}),
                        cx,
                    )
                    .when(s["autoplay"] == l["id"], |d| d.bg(rgb(0x505388))),
                );
            }
            d = d.child(autoplay);
            d = self.music_events(d, cx)
        }
        if data["canManage"] == true {
            let c = &p.choices;
            let edit = c["policy-open"] == true;
            d = d.child(separator()).child(
                chip(
                    "policy-edit",
                    if edit {
                        "Cancel permission changes"
                    } else {
                        "Edit channel permissions"
                    },
                    edit,
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    let p = &mut v.panel;
                    if let Some(policy) = p.data["state"]["policy"].as_object() {
                        for (k, item) in policy {
                            p.choices[k] = item.clone()
                        }
                        p.choices["djRole"] = json!(text(&p.data["state"]["policy"], "djRole"));
                    }
                    p.choices["policy-open"] = json!(!edit);
                    cx.notify()
                })),
            );
            if edit {
                d = d
                    .child(label(self.tr("Who can queue music?")))
                    .child(p.select(
                        "mode",
                        &[
                            ("open", self.tr("Members in voice")),
                            ("dj", self.tr("DJs only")),
                            ("approval", "Approval required"),
                        ],
                        cx,
                    ));
                let mut roles = vec![("", self.tr("None"))];
                roles.extend(
                    items(&data["roles"])
                        .iter()
                        .map(|role| (text(role, "id"), text(role, "name"))),
                );
                d = d
                    .child(label(self.tr("Additional DJ role")))
                    .child(p.select("djRole", &roles, cx));
                let cap = number(c, "maxVolume").clamp(10, 100);
                d = d.child(
                    row()
                        .child(label(self.tr("Maximum room level")))
                        .child(bar("cap", (cap - 10) as f32 / 90., true, cx, |v, k, cx| {
                            v.panel.choices["maxVolume"] = json!(10 + (90. * k).round() as i64);
                            cx.notify()
                        }))
                        .child(label(format!("{cap}%"))),
                );
                let mut body = json!({"action":"policy","mode":c["mode"],"djRole":c["djRole"],"maxVolume":cap});
                for (key, name) in [
                    ("disabled", self.tr("Disable music in this channel")),
                    ("fair", self.tr("Rotate requests between listeners")),
                    ("allowUploads", self.tr("Allow audio uploads")),
                    ("allowExplicit", self.tr("Allow explicit tracks")),
                    ("history", self.tr("Keep playback history")),
                ] {
                    d = d.child(p.toggle(key, name, cx));
                    body[key] = json!(c[key] == true)
                }
                d = d.child(cmd("apply-policy", "Save channel permissions", body, cx));
            }
        }
        d
    }
}
fn control_favorite(ix: usize, fav: bool, id: String, cx: &Context<Desktop>) -> Stateful<Div> {
    row()
        .id(("favorite", ix))
        .size(px(29.))
        .rounded_md()
        .justify_center()
        .cursor_pointer()
        .hover(|d| d.bg(rgb(0x43485e)))
        .child(icon("heart", 16., if fav { ROSE } else { 0xb3b6c4 }))
        .tooltip(move |w, cx| {
            Tooltip::new(if fav {
                "Remove from favorites"
            } else {
                "Add to favorites"
            })
            .build(w, cx)
        })
        .on_click(cx.listener(move |v, _, _, cx| {
            let ids = &mut v.activity.preferences.favorites;
            ids.retain(|v| v != &id);
            if !fav {
                ids.insert(0, id.clone());
                ids.truncate(200)
            }
            v.save_local(cx);
            cx.notify()
        }))
}
#[cfg(test)]
mod tests {
    #[test]
    fn music_search_folds_accents_persian_and_combined_fields_without_changing_ids() {
        use super::{album_tracks, json, library_key, track_matches};
        let library = [
            json!({"id":"TR-8","title":"Café","artist":"كِيان ۲","album":"Aéro"}),
            json!({"id":"TR-9","album":"Aero"}),
            json!({"id":"TR-10","album":"Other"}),
        ];
        for raw in [" tr-8 ", "cafe کیان 2", "كـيان۲ aero", "Café"] {
            assert!(track_matches(&library[0], &library_key(raw), raw));
        }
        assert!(!track_matches(&library[0], "tr-", "tr-"));
        assert_eq!(
            album_tracks(&library, "aero"),
            vec![json!("TR-8"), json!("TR-9")]
        );
        assert!(album_tracks(&library, "").is_empty());
    }
    #[test]
    fn listening_gain() {
        assert_eq!(super::amount(30, "light", false), 30);
        assert_eq!(super::amount(50, "light", true), 26);
        assert_eq!(super::amount(50, "strong", true), 12);
        assert_eq!(super::amount(0, "strong", true), 0)
    }
}

impl Desktop {
    /// Render a music participant as a player, never as a personal profile.
    /// The adjacent controls are only actionable in the connected channel.
    pub fn music_guest(&self, room: &Room, m: &Value, cx: &Context<Self>) -> Div {
        let here = self.rt.call.channel == room.channel && self.activity_ready();
        let silent = self.activity.music_muted || self.activity.preferences.volume == 0;
        let playing = here && m["playbackStatus"] == "playing" && !silent && !self.rt.call.deaf();
        let name = text(m, "trackTitle");
        let status = text(m, "playbackStatus");
        let title = if name.is_empty() {
            self.tr("Dorham Music").to_owned()
        } else {
            format!("{name}  ·  {status}")
        };
        let room_id = room.channel.clone();
        let dest = room.clone();
        let open = cx.listener(move |v: &mut Desktop, _: &ClickEvent, w, cx| {
            if v.rt.call.channel == dest.channel {
                v.open_panel("activity-music", json!({}), w, cx)
            } else {
                v.enter_voice(&dest, w, cx)
            }
        });
        let mut d = row()
            .flex_none()
            .gap_1()
            .px_1()
            .py_1()
            .rounded_md()
            .hover(|d| d.bg(rgb(0x303344)));
        let main = row()
            .id(format!("music-guest-{room_id}"))
            .flex_1()
            .min_w_0()
            .gap_1()
            .cursor_pointer()
            .child(
                row()
                    .size(px(23.))
                    .flex_none()
                    .rounded_full()
                    .justify_center()
                    .bg(rgb(if playing { 0x225348 } else { 0x3e4261 }))
                    .child(icon(
                        if playing { "audio-lines" } else { "music" },
                        14.,
                        if playing { MINT } else { VIOLET },
                    )),
            )
            .child(
                column()
                    .flex_1()
                    .gap_0()
                    .child(
                        row()
                            .gap_1()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(12.))
                                    .child(self.tr("Dorham Music")),
                            )
                            .child(
                                label(self.tr("BOT"))
                                    .px_1()
                                    .rounded_sm()
                                    .bg(rgb(0x4a528c))
                                    .text_color(rgb(0xf1f1ff))
                                    .text_size(px(9.)),
                            ),
                    )
                    .when(!name.is_empty(), |d| {
                        d.child(label(name.to_owned()).truncate())
                    }),
            )
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .on_click(open);
        d = d.child(main);
        if here {
            d = d.child(
                control(
                    "quiet-bot",
                    if silent { "volume-x" } else { "volume-2" },
                    if silent {
                        self.tr("Unmute music for me")
                    } else {
                        self.tr("Mute music for me")
                    },
                    silent,
                )
                .size(px(22.))
                .on_click(cx.listener(move |v, _, _, cx| {
                    let level = if silent {
                        v.activity.preferences.restore.max(1)
                    } else {
                        0
                    };
                    v.activity_volume("music", level, cx)
                })),
            );
            d = d.child(
                control(
                    "leave-music",
                    "log-out",
                    self.tr("Remove music bot from voice"),
                    false,
                )
                .size(px(22.))
                .on_click(cx.listener(move |v, _, _, cx| {
                    if !v.activity_ready()
                        || v.rt.call.channel != room_id
                        || v.activity
                            .removing
                            .is_some_and(|t| t.elapsed() < Duration::from_secs(8))
                    {
                        return;
                    }
                    v.activity.removing = Some(Instant::now());
                    v.request(
                        &format!("activity/stop/{room_id}"),
                        "POST",
                        music_path(&room_id),
                        Some(json!({"action":"stop","requestId":uuid::Uuid::new_v4().to_string()})),
                    );
                    cx.notify()
                })),
            );
        } else if m["serverDeafened"] == true {
            d = d.child(icon("headphone-off", 14., 0x969aad))
        }
        d
    }
}
