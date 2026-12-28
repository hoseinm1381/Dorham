use super::*;
pub(super) struct Game {
    pub key: &'static str,
    pub name: &'static str,
    pub glyph: &'static str,
    pub help: &'static str,
    pub min: u8,
    pub max: u8,
    pub color: u32,
    pub group: &'static str,
}
macro_rules! game {
    ($key:literal,$name:literal,$glyph:literal,$help:literal,$min:literal,$max:literal,$color:expr,$group:literal) => {
        Game {
            key: $key,
            name: $name,
            glyph: $glyph,
            help: $help,
            min: $min,
            max: $max,
            color: $color,
            group: $group,
        }
    };
}
pub(super) const GAMES: &[Game] = &[
    game!(
        "chess",
        "Chess",
        "chess-knight",
        "Standard chess and Elixer Chess",
        2,
        2,
        VIOLET,
        "board"
    ),
    game!(
        "poker",
        "Texas Hold’em",
        "playing-cards",
        "Poker with play chips only",
        2,
        8,
        MINT,
        "board"
    ),
    game!(
        "domino",
        "Dominoes",
        "dice-6",
        "Draw and Block dominoes",
        2,
        4,
        BLUE,
        "board"
    ),
    game!(
        "telephone",
        "Drawing Telephone",
        "pencil",
        "Write, draw, guess, and reveal",
        3,
        8,
        GOLD,
        "party"
    ),
    game!(
        "drawing",
        "Draw & Guess",
        "brush",
        "Draw a word for your friends to guess",
        2,
        8,
        ROSE,
        "party"
    ),
    game!(
        "words",
        "Team Word Clues",
        "messages-square",
        "Two teams, secret words, clever clues",
        4,
        8,
        VIOLET,
        "party"
    ),
    game!(
        "ludo",
        "Ludo",
        "dices",
        "Race your four tokens home",
        2,
        4,
        GOLD,
        "board"
    ),
    game!(
        "four",
        "Four in a Row",
        "circle-dot",
        "Connect four counters to win",
        2,
        2,
        ROSE,
        "board"
    ),
    game!(
        "rps",
        "Rock Paper Scissors",
        "hand",
        "Pick a hand and reveal together",
        2,
        16,
        MINT,
        "quick"
    ),
    game!(
        "high-low",
        "High or Low",
        "arrow-down-up",
        "Guess whether the next card is higher or lower",
        2,
        16,
        BLUE,
        "quick"
    ),
    game!(
        "target-dice",
        "Target Dice",
        "dice-5",
        "Bank your dice or risk one more to reach twelve",
        2,
        16,
        GOLD,
        "quick"
    ),
    game!(
        "odd-one",
        "Odd One Out",
        "shapes",
        "Spot the one symbol that is different",
        2,
        16,
        VIOLET,
        "quick"
    ),
    game!(
        "color-sequence",
        "Color Sequence",
        "palette",
        "Watch a pattern and repeat it from memory",
        2,
        16,
        ROSE,
        "quick"
    ),
    game!(
        "memory-match",
        "Memory Match",
        "copy",
        "Flip cards to find matching pairs",
        2,
        8,
        MINT,
        "quick"
    ),
    game!(
        "number-hunt",
        "Number Hunt",
        "hash",
        "Use higher and lower clues to find the secret number",
        2,
        8,
        BLUE,
        "quick"
    ),
    game!(
        "treasure-grid",
        "Treasure Grid",
        "gem",
        "Dig for treasure and follow the clues",
        2,
        4,
        GOLD,
        "quick"
    ),
];
pub(super) fn game_info(kind: &str) -> Option<&'static Game> {
    GAMES.iter().find(|g| g.key == kind)
}
fn seats(app: &Desktop, min: u8, max: u8) -> String {
    if min == max {
        app.tr("{count} players")
            .replace("{count}", &min.to_string())
    } else {
        app.tr("{min}–{max} players")
            .replace("{min}", &min.to_string())
            .replace("{max}", &max.to_string())
    }
}
fn release_parts(tag: &str) -> Option<[u64; 3]> {
    let mut parts = tag.split('.');
    let mut out = [0; 3];
    for n in &mut out {
        let s = parts.next()?;
        if s.len() > 1 && s.starts_with('0') || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = s.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}
fn unavailable(g: &Game, features: &Value) -> Option<&'static str> {
    if let Some(row) = items(features)
        .iter()
        .find(|f| items(&f["gameKinds"]).iter().any(|k| k == g.key))
    {
        if !release_parts(text(row, "minVersion"))
            .is_some_and(|minimum| release_parts(VERSION).is_some_and(|version| version >= minimum))
        {
            return Some("App update required");
        }
    } else if g.group == "quick" && features.is_array() {
        return Some("Unavailable on this server");
    }
    None
}
fn table_icon(g: &Game) -> Div {
    row()
        .justify_center()
        .rounded_lg()
        .size(px(44.))
        .flex_none()
        .bg(rgba((g.color << 8) | 0x28))
        .child(icon(g.glyph, 24., g.color))
}
pub(super) fn game_setting(
    id: &str,
    title: &str,
    values: &[i64],
    p: &Panel,
    cx: &Context<Desktop>,
) -> Div {
    let mut group = row().flex_wrap().gap_1();
    for &value in values {
        let key = id.to_owned();
        group = group.child(
            chip(
                format!("choose-{id}-{value}"),
                value.to_string(),
                p.choices[id] == value,
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.panel.choices[&key] = json!(value);
                cx.notify()
            })),
        );
    }
    column().gap_1().child(label(title.to_owned())).child(group)
}
fn normalize_number(s: &str) -> Option<i64> {
    s.trim()
        .chars()
        .map(|c| match c {
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            _ => c,
        })
        .collect::<String>()
        .parse()
        .ok()
}
pub(super) fn button_for(
    key: &'static str,
    title: &'static str,
    cmd: &'static str,
    primary: bool,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    button(key, title, primary)
        .on_click(cx.listener(move |v, _, _, cx| v.game_command(cmd, None, cx)))
}
pub(super) fn move_button(
    key: impl Into<ElementId>,
    title: impl Into<SharedString>,
    active: bool,
    action: Value,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    chip(key, title, active)
        .py_2()
        .when(!active, |d| d.opacity(0.52).cursor_default())
        .when(active, |d| {
            d.on_click(cx.listener(move |v, _, _, cx| v.game_action(action.clone(), cx)))
        })
}
pub(super) fn turn_label(app: &Desktop, v: &Value) -> Div {
    let turn = number(&v["state"], "turn");
    let mine = v["self"] == turn;
    indicator(
        if mine {
            app.tr("Your turn").into()
        } else {
            if app.snapshot.me.language.as_deref() == Some("fa-IR") {
                format!("نوبت {}", player_name(v, turn))
            } else {
                format!("{}’s turn", player_name(v, turn))
            }
        },
        if mine { MINT } else { BLUE },
    )
}
pub(super) fn game_setup(key: &str, channel: &str, server: &str, c: &Value) -> (String, Value) {
    if key == "chess" {
        let mut b = json!({"channelId":channel,"serverId":server,"mode":c["mode"],"minutes":c["minutes"],"increment":c["increment"]});
        if c["opponent"] == "people" {
            b["openSeat"] = json!(true)
        } else {
            b["difficulty"] = c["opponent"].clone()
        }
        ("/chess".to_owned(), b)
    } else {
        let mut settings = json!({});
        for k in [
            "maxPlayers",
            "seconds",
            "rounds",
            "language",
            "domino",
            "chips",
            "blind",
        ] {
            settings[k] = c[k].clone()
        }
        (
            format!("/games?clientVersion={VERSION}"),
            json!({"kind":key,"channelId":channel,"settings":settings}),
        )
    }
}
pub(super) fn lobby_defaults(g: &Game, persian: bool) -> Value {
    json!({"maxPlayers":g.max,"seconds":if matches!(g.key,"telephone"|"words"){90}else{60},"rounds":1,"language":if persian{"fa"}else{"en"},"domino":"draw","chips":1000,"blind":20,"opponent":"people","mode":"standard","minutes":5,"increment":2})
}
pub(super) fn command_body(revision: &Value, command: &str, action: Option<Value>) -> Value {
    let mut b = json!({"revision":revision,"kind":command});
    if let Some(action) = action {
        b["action"] = action
    }
    b
}
impl Desktop {
    pub(super) fn catalog_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let me = &self.snapshot.me.id;
        let mine = |e: &Value| e["seated"] == true || e["whiteId"] == *me || e["blackId"] == *me;
        let mut entries: Vec<_> = items(&p.data["games"])
            .iter()
            .chain(items(&p.data["chess"]))
            .collect();
        entries.sort_by_key(|e| {
            (
                !mine(e),
                !matches!(text(e, "status"), "waiting" | "pending"),
            )
        });
        let active = entries.iter().any(|m| mine(m));
        d = d.child(
            row()
                .flex_wrap()
                .child(p.select(
                    "group",
                    &[
                        ("all", self.tr("All games")),
                        ("quick", self.tr("Quick games")),
                        ("board", self.tr("Table games")),
                        ("party", self.tr("Drawing and words")),
                    ],
                    cx,
                ))
                .child(div().flex_1())
                .child(self.game_sound_controls(cx))
                .child(
                    control("lobby-refresh", "refresh-cw", "Refresh games", false)
                        .on_click(cx.listener(|v, _, _, cx| v.reload_activity(cx))),
                ),
        );
        if p.choices["audio"] == true {
            d = d.child(self.volume_choices(
                self.tr("Game sounds"),
                self.activity.preferences.game_volume,
                "game",
                cx,
            ));
        }
        if !entries.is_empty() {
            d = d.child(label(self.tr("Games in this voice channel")));
            for (ix, m) in entries.into_iter().enumerate() {
                let key = m["kind"].as_str().unwrap_or("chess");
                let Some(meta) = game_info(key) else { continue };
                let id = text(m, "id").to_owned();
                if !safe_key(&id) {
                    continue;
                }
                let own = mine(m);
                let waiting = matches!(text(m, "status"), "waiting" | "pending");
                let has_seat = waiting
                    && !active
                    && m["paused"] != true
                    && if key == "chess" {
                        m["openSeat"] == true
                    } else {
                        number(m, "players") < number(m, "maxPlayers")
                    };
                let count = if key == "chess" {
                    if m["openSeat"] == true {
                        "1/2".into()
                    } else {
                        "2/2".into()
                    }
                } else {
                    format!("{}/{}", m["players"], m["maxPlayers"])
                };
                let badge = if m["paused"] == true {
                    "Paused"
                } else if waiting {
                    "Lobby"
                } else {
                    "Playing"
                };
                d = d.child(
                    row()
                        .id(("lobby", ix))
                        .flex_none()
                        .bg(rgb(if own { 0x333650 } else { WELL }))
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(0x3b4056)))
                        .child(icon(meta.glyph, 22., meta.color))
                        .child(
                            column()
                                .flex_1()
                                .gap_0()
                                .child(
                                    div()
                                        .font_weight(FontWeight::BOLD)
                                        .truncate()
                                        .child(self.tr(meta.name)),
                                )
                                .child(
                                    label(format!("Hosted by {}  ·  {count}", text(m, "hostName")))
                                        .truncate(),
                                ),
                        )
                        .child(indicator(self.tr(badge), if waiting { MINT } else { GOLD }))
                        .child(indicator(
                            if own {
                                self.tr("Resume your game")
                            } else if has_seat {
                                self.tr("Seat open")
                            } else {
                                self.tr("Watch game")
                            },
                            VIOLET,
                        ))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.open_panel("activity-game", json!({"game":meta.key,"id":id}), w, cx)
                        })),
                );
            }
            d = d.child(separator())
        }
        let group = text(&p.choices, "group");
        let count = if self.viewport.width < px(730.) { 1 } else { 2 };
        if active {
            d = d.child(muted(
                self.tr("Open your existing game or close it before creating another."),
            ));
        }
        for (key, title, color) in [
            ("quick", "Quick games", 0xefc988),
            ("board", "Table games", 0xa1e2cf),
            ("party", "Drawing and words", 0xe7aedf),
        ] {
            if group != "all" && group != key {
                continue;
            }
            let matches = GAMES.iter().filter(|g| g.group == key).collect::<Vec<_>>();
            d = d.child(
                row()
                    .flex_none()
                    .child(
                        label(self.tr(title))
                            .text_color(rgb(color))
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(div().flex_1().h(px(1.)).bg(rgb(0x383c49))),
            );
            for part in matches.chunks(count) {
                let mut line = row().items_stretch().flex_none();
                for meta in part.iter().copied() {
                    let unavailable = unavailable(meta, &p.data["clientFeatures"]);
                    let blocked = active || unavailable.is_some();
                    line = line.child(
                        row()
                            .id(format!("new-{}", meta.key))
                            .flex_1()
                            .min_w_0()
                            .items_start()
                            .bg(rgb(WELL))
                            .rounded_lg()
                            .p_3()
                            .border_1()
                            .border_color(rgb(0x353948))
                            .child(table_icon(meta))
                            .child(
                                column()
                                    .gap_1()
                                    .flex_1()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::BOLD)
                                            .child(self.tr(meta.name)),
                                    )
                                    .child(
                                        label(seats(self, meta.min, meta.max))
                                            .text_color(rgb(meta.color)),
                                    )
                                    .child(
                                        muted(self.tr(unavailable.unwrap_or(meta.help)))
                                            .text_size(px(12.))
                                            .when(unavailable.is_some(), |d| {
                                                d.text_color(rgb(GOLD))
                                            }),
                                    ),
                            )
                            .when(blocked, |d| d.opacity(0.58))
                            .when(!blocked, |d| {
                                d.cursor_pointer()
                                    .hover(move |d| {
                                        d.bg(rgb(0x313442)).border_color(rgb(meta.color))
                                    })
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.panel_go(
                                            "activity-setup",
                                            json!({"game":meta.key}),
                                            w,
                                            cx,
                                        )
                                    }))
                            }),
                    );
                }
                if part.len() < count {
                    line = line.child(div().flex_1())
                }
                d = d.child(line)
            }
        }
        d
    }
    pub(super) fn setup_lobby(&self, p: &mut Panel) {
        let Some(g) = game_info(text(&p.target, "game")) else {
            return;
        };
        p.title = self.tr(g.name).into();
        p.icon = g.glyph;
        p.width = 520.;
        p.choices = lobby_defaults(g, self.snapshot.me.language.as_deref() == Some("fa-IR"));
        if let Some(previous) = p.target["options"].as_object() {
            for (k, v) in previous {
                if p.choices.get(k).is_some() {
                    p.choices[k] = v.clone()
                }
            }
        }
    }
    pub(super) fn lobby_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let Some(g) = game_info(text(&p.target, "game")) else {
            return d;
        };
        d = d.child(
            row().child(table_icon(g)).child(
                column()
                    .flex_1()
                    .gap_1()
                    .child(label(seats(self, g.min, g.max)).text_color(rgb(g.color)))
                    .child(self.tr(g.help)),
            ),
        );
        d = d.child(p.toggle("help", self.tr("How to play"), cx)).when(
            p.choices["help"] == true,
            |d| {
                d.child(guide::panel(
                    g.key,
                    self.snapshot.me.language.as_deref() == Some("fa-IR"),
                    |s| self.tr(s),
                ))
            },
        );
        if g.key == "chess" {
            d=d.child(label(self.tr("Opponent"))).child(p.select("opponent",&[("people",self.tr("Open seat")),("Easy",self.tr("Easy AI")),("Medium",self.tr("Medium AI")),("Hard",self.tr("Hard AI"))],cx))
                .child(label(self.tr("Game mode"))).child(p.select("mode",&[("standard",self.tr("Standard")),("elixer","Elixer")],cx))
                .when(p.choices["mode"]=="elixer",|d|d.child(muted("Begin with kings and 3 coins each. Spend coins to place pieces on legal squares.")))
                .child(game_setting("minutes","Minutes per player",&[3,5,10,15],p,cx)).child(game_setting("increment","Extra seconds after a move",&[0,2,5,10],p,cx));
        } else {
            if g.max != g.min {
                d = d.child(game_setting(
                    "maxPlayers",
                    self.tr("Player limit"),
                    &(g.min..=g.max).map(i64::from).collect::<Vec<_>>(),
                    p,
                    cx,
                ))
            }
            if matches!(g.key, "telephone" | "drawing" | "words") {
                d = d.child(game_setting(
                    "seconds",
                    self.tr("Round time"),
                    &[45, 60, 90],
                    p,
                    cx,
                ));
                if g.key != "telephone" {
                    d = d.child(label(self.tr("Word language"))).child(p.select(
                        "language",
                        &[("en", "English"), ("fa", "فارسی")],
                        cx,
                    ))
                }
                if g.key == "drawing" {
                    d = d.child(game_setting(
                        "rounds",
                        self.tr("Rounds per player"),
                        &[1, 2, 3],
                        p,
                        cx,
                    ))
                }
            } else if g.key == "domino" {
                d = d.child(label(self.tr("Game mode"))).child(p.select(
                    "domino",
                    &[
                        ("draw", self.tr("Draw dominoes")),
                        ("block", self.tr("Block dominoes")),
                    ],
                    cx,
                ));
            } else if g.key == "poker" {
                d = d
                    .child(game_setting(
                        "chips",
                        self.tr("Starting chips"),
                        &[1000, 2000],
                        p,
                        cx,
                    ))
                    .child(game_setting(
                        "blind",
                        self.tr("Big blind"),
                        &[10, 20, 50],
                        p,
                        cx,
                    ));
            }
        }
        let ai = g.key == "chess" && p.choices["opponent"] != "people";
        d.child(muted(if ai {
            "Your clock starts when the board opens."
        } else if g.key == "chess" {
            "The clocks start when another player takes the open seat."
        } else {
            self.tr("Create a lobby, let people press Play, then start when everyone is ready.")
        }))
        .child(p.submit(
            if ai {
                self.tr("Play against AI")
            } else {
                self.tr("Create game")
            },
            cx,
        ))
    }
    pub(super) fn create_game(&mut self, cx: &mut Context<Self>) {
        let p = &self.panel;
        let key = text(&p.target, "game");
        let c = &p.choices;
        if game_info(key).is_none() {
            return;
        }
        let (path, body) = game_setup(key, &self.rt.call.channel, self.activity_server(), c);
        if let Some((_, last, previous)) = &self.activity.pending
            && last == &path
        {
            let mut b = previous.clone();
            if let Some(obj) = b.as_object_mut() {
                obj.remove("requestId");
            }
            if b == body {
                self.retry_activity(cx);
                return;
            }
        }
        self.post_activity("act-create", path, body, cx)
    }
    pub(super) fn setup_game(&self, p: &mut Panel, w: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = game_info(text(&p.target, "game")) else {
            return;
        };
        p.title = self.tr(g.name).into();
        p.icon = g.glyph;
        p.width = if g.key == "chess" { 860. } else { 750. };
        p.choices = json!({"ink":"#20232b","brush":7,"count":1,"music":false});
        if g.key == "chess" {
            let focus = cx.focus_handle();
            focus.focus(w, cx);
            p.menu_focus = Some(focus);
        }
        let hint = match g.key {
            "drawing" => self.tr("Your guess"),
            "telephone" => "Enter a sentence or a guess",
            "words" => self.tr("One-word clue"),
            "number-hunt" => "Guess a number",
            "poker" => self.tr("Raise to"),
            _ => return,
        };
        p.add("guess", hint, "", false, w, cx)
    }
    pub(super) fn accept_game(&mut self, v: Value, w: &mut Window, cx: &mut Context<Self>) {
        let p = &self.panel;
        let old = &p.data;
        if v["id"] != p.target["id"]
            || !v["revision"].is_i64()
            || v["channelId"].is_string() && v["channelId"] != p.target["channelId"]
        {
            return;
        }
        let prev = number(old, "revision");
        let rev = number(&v, "revision");
        if prev > rev || prev == rev && number(old, "serverNow") > number(&v, "serverNow") {
            return;
        }
        let phase = text(&v["state"], "phase");
        let last = text(&old["state"], "phase");
        let reveal = matches!(phase, "quick-reveal" | "between" | "reveal");
        let cue = if prev > 0
            && rev > prev
            && number(&v, "pausedUntil") == 0
            && number(old, "pausedUntil") == 0
        {
            if v["status"] == "finished" {
                Some("finish")
            } else if v["status"] != "playing" {
                None
            } else if old["status"] != "playing"
                || v["state"]["turn"] != old["state"]["turn"] && v["state"]["turn"] == v["self"]
            {
                Some("turn")
            } else if reveal && last != phase {
                Some("success")
            } else if v["position"]["ply"] != old["position"]["ply"] {
                Some(if v["check"] == true {
                    "capture"
                } else {
                    "move"
                })
            } else if v["state"]["die"] != old["state"]["die"] && num(&v["state"]["die"]) != 0 {
                Some("roll")
            } else if matches!(text(&v, "kind"), "poker" | "domino" | "memory-match") {
                Some("card")
            } else if matches!(
                text(&v, "kind"),
                "four" | "ludo" | "words" | "treasure-grid"
            ) {
                Some("move")
            } else {
                None
            }
        } else {
            None
        };
        let reset = old["state"]["token"] != v["state"]["token"];
        let reset_field = reset
            || old["state"]["move"] != v["state"]["move"]
            || v["kind"] == "poker" && rev > prev;
        let flipped = if prev == 0 {
            v["blackId"] == self.snapshot.me.id
        } else {
            p.choices["flipped"] == true
        };
        let p = &mut self.panel;
        p.choices["flipped"] = json!(flipped);
        if reset || prev == 0 {
            p.choices["sequence"] = json!("");
            self.activity.scratch = Default::default();
            self.activity.last_cue.clear();
        }
        if reset_field {
            if let Some(e) = p.fields.get("guess") {
                field(e, String::new(), w, cx)
            }
        }
        if rev > prev {
            p.choices["confirm-clear"] = Value::Null;
            for key in ["promotion", "selected", "buy", "domino", "raise", "all-in"] {
                p.choices[key] = Value::Null
            }
            self.activity.confirmed = false;
        }
        self.activity.last_fetch = Some(Instant::now());
        self.activity.received = Some(Instant::now());
        p.data = v;
        if let Some(cue) = cue {
            self.game_cue(cue)
        }
        cx.notify();
    }
    pub(super) fn game_tick(&mut self, _w: &mut Window, _cx: &mut Context<Self>) {
        let v = &self.panel.data;
        if v["status"] != "playing" || number(v, "pausedUntil") != 0 || !self.activity_in_room() {
            return;
        }
        if self.panel.target["game"] == "chess" {
            let elapsed = self
                .activity
                .received
                .map_or(0, |t| t.elapsed().as_millis() as i64);
            if let Some(key) = chess::clock_warning(v, &self.snapshot.me.id, elapsed)
                && key != self.activity.last_cue
            {
                self.activity.last_cue = key;
                self.game_cue("tick");
            }
        } else if number(v, "deadline") > 0 {
            let remaining = number(v, "deadline") - clock(v, self.activity.received);
            if remaining <= -800
                && self
                    .activity
                    .last_fetch
                    .is_none_or(|t| t.elapsed() > Duration::from_secs(3))
            {
                self.activity.changed = true
            }
            if guide::urgent(v, remaining) && guide::my_action(v) {
                let key = number(v, "deadline").to_string();
                if key != self.activity.last_cue {
                    self.activity.last_cue = key;
                    self.game_cue("tick")
                }
            }
        }
    }
    pub(super) fn play_allowed(&self) -> bool {
        let p = &self.panel;
        self.activity_in_room()
            && !p.busy
            && p.data["status"] == "playing"
            && number(&p.data, "pausedUntil") == 0
            && p.data["self"].as_i64().is_some_and(|s| s >= 0)
    }
    pub(super) fn game_action(&mut self, action: Value, cx: &mut Context<Self>) {
        self.game_command("action", Some(action), cx)
    }
    pub(super) fn game_command(
        &mut self,
        command: &str,
        action: Option<Value>,
        cx: &mut Context<Self>,
    ) {
        let p = &self.panel;
        if p.busy || !self.activity_in_room() || p.kind != "activity-game" {
            return;
        }
        let id = text(&p.data, "id");
        if !safe_key(id) || p.data["id"] != p.target["id"] {
            return;
        }
        let b = command_body(&p.data["revision"], command, action);
        let route = game_path(id, p.target["game"] == "chess");
        let act = if matches!(command, "leave" | "close" | "cancel" | "decline") {
            "act-back"
        } else {
            "act-game"
        };
        self.post_activity(act, route, b, cx)
    }
    pub(super) fn submit_game_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.play_allowed() {
            return;
        }
        let p = &self.panel;
        let v = &p.data;
        let state = &v["state"];
        let body = p.value("guess", cx);
        let phase = text(state, "phase");
        let token = &state["token"];
        if body.is_empty() {
            return;
        }
        let act = match text(v, "kind") {
            "number-hunt" if v["self"] == state["turn"] && phase == "quick-turn" => {
                let Some(n) = normalize_number(&body)
                    .filter(|n| (number(state, "low")..=number(state, "high")).contains(n))
                else {
                    self.panel.error = "Pick a number inside the highlighted range.".into();
                    cx.notify();
                    return;
                };
                json!({"type":"quick-pick","choice":n})
            }
            "drawing"
                if v["self"] != state["drawer"]
                    && phase == "drawing"
                    && !items(&state["guessed"]).contains(&v["self"]) =>
            {
                json!({"type":"guess","text":body,"token":token})
            }
            "telephone" if matches!(phase, "write" | "describe") && state["submitted"] != true => {
                json!({"type":"submit","text":body,"token":token})
            }
            "words"
                if phase == "clue"
                    && state["captains"][number(state, "team").clamp(0, 1) as usize]
                        == v["self"] =>
            {
                json!({"type":"clue","text":body,"count":p.choices["count"],"token":token})
            }
            "poker"
                if v["self"] == state["turn"]
                    && state["controls"]["canRaise"] == true
                    && p.choices["raise"] == true =>
            {
                let max = number(&state["controls"], "maxRaise");
                let min = number(&state["controls"], "minRaise").min(max);
                let Some(n) = normalize_number(&body).filter(|v| (min..=max).contains(v)) else {
                    self.panel.error = "Enter a valid chip total.".into();
                    cx.notify();
                    return;
                };
                json!({"type":"raise","to":n})
            }
            _ => return,
        };
        if let Some(input) = p.fields.get("guess") {
            field(input, String::new(), w, cx)
        }
        self.game_action(act, cx)
    }
    fn player_strip(&self) -> Div {
        let v = &self.panel.data;
        let mut strip = row().gap_1().flex_wrap().flex_none();
        let kind = text(v, "kind");
        for (i, p) in items(&v["seats"]).iter().enumerate() {
            let color = match kind {
                "four" => {
                    if i == 0 {
                        TEAM[0]
                    } else {
                        TEAM[3]
                    }
                }
                "words" => TEAM[i % 2],
                "ludo" => TEAM[((num(&v["state"]["offsets"][i]) / 13) as usize).min(3)],
                _ => TEAM[i % 4],
            };
            let own = v["self"] == i;
            let subtitle = if p["left"] == true {
                self.tr("Left")
            } else if number(p, "missingAt") > 0 {
                self.tr("Reconnecting")
            } else if p["id"] == v["hostId"] {
                self.tr("Host")
            } else {
                ""
            };
            let points = &v["state"]["scores"][i];
            let turn = v["state"]["turn"] == i && v["status"] == "playing";
            strip = strip.child(
                row()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .max_w(px(192.))
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(if turn {
                        color
                    } else if own {
                        0x747bd4
                    } else {
                        0x363949
                    }))
                    .bg(rgb(if own { 0x373950 } else { 0x292c37 }))
                    .child(div().size(px(8.)).rounded_full().bg(rgb(color)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .child(text(p, "name").to_owned()),
                    )
                    .when(!subtitle.is_empty(), |d| d.child(label(subtitle)))
                    .when(points.is_number(), |d| {
                        d.child(label(points.to_string()).text_color(rgb(color)))
                    })
                    .when(v["state"]["submitted"][i] == true, |d| {
                        d.child(icon("check", 13., MINT))
                    }),
            );
        }
        strip
    }
    fn game_sound_controls(&self, cx: &Context<Self>) -> Div {
        let prefs = &self.activity.preferences;
        let enabled = prefs.game_enabled && prefs.game_volume > 0;
        row()
            .gap_1()
            .child(
                control(
                    "game-sound",
                    if enabled { "volume-2" } else { "volume-x" },
                    "Toggle game sounds",
                    false,
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    let p = &mut v.activity.preferences;
                    p.game_enabled = !enabled;
                    if p.game_volume == 0 {
                        p.game_volume = 60
                    }
                    v.save_local(cx);
                    v.sound_tick();
                    cx.notify()
                })),
            )
            .child(
                control(
                    "game-audio",
                    "sliders-horizontal",
                    self.tr("Game sound volume"),
                    false,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.panel.choices["audio"] = json!(v.panel.choices["audio"] != true);
                    cx.notify()
                })),
            )
    }
    pub(super) fn match_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let v = &p.data;
        let kind = text(&p.target, "game");
        let Some(meta) = game_info(kind) else {
            return d;
        };
        let status = text(v, "status");
        let chess = kind == "chess";
        let waiting = matches!(status, "waiting" | "pending");
        let done = status == "finished";
        let paused = number(v, "pausedUntil") > 0;
        let now = clock(v, self.activity.received);
        let remain = if paused {
            number(v, "pausedUntil") - now
        } else {
            number(v, "deadline") - now
        };
        let title = if paused {
            "Reconnecting"
        } else if waiting {
            "Lobby"
        } else if done {
            "Finished"
        } else {
            "Playing"
        };
        let spectator = if chess {
            v["whiteId"] != self.snapshot.me.id && v["blackId"] != self.snapshot.me.id
        } else {
            number(v, "self") < 0
        };
        d = d.child(
            row()
                .flex_wrap()
                .flex_none()
                .child(indicator(self.tr(title), if paused { GOLD } else { MINT }))
                .when(spectator, |d| d.child(indicator("Watching", BLUE)))
                .child(div().flex_1())
                .child(self.game_sound_controls(cx))
                .child(
                    control(
                        "game-guide",
                        "circle-question-mark",
                        self.tr("How to play"),
                        false,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.panel.choices["help"] = json!(v.panel.choices["help"] != true);
                        cx.notify()
                    })),
                )
                .child(chip("games", self.tr("All games"), false).on_click(
                    cx.listener(|v, _, w, cx| v.open_panel("activity-games", json!({}), w, cx)),
                )),
        );
        if p.choices["audio"] == true {
            d = d.child(self.volume_choices(
                self.tr("Game sounds"),
                self.activity.preferences.game_volume,
                "game",
                cx,
            ))
        }
        if !done && (paused || number(v, "deadline") > 0) {
            d = d.child(guide::countdown(&self.panel.data, remain, |s| self.tr(s)))
        }
        if p.choices["help"] == true {
            d = d.child(guide::panel(
                kind,
                self.snapshot.me.language.as_deref() == Some("fa-IR"),
                |s| self.tr(s),
            ))
        } else if waiting {
            d = d.child(muted(self.tr(meta.help)))
        }
        if paused {
            d = d.child(muted(
                self.tr("Waiting for disconnected players. Your game clock is paused."),
            ))
        }
        if done {
            d=d.child(pane().child(heading(v["result"].as_str().unwrap_or("Game over"))).child(
            button("replay",self.tr("Play again"),true).on_click(cx.listener(move|v,_,w,cx|{
                let state=&v.panel.data;
                let options=if chess{json!({"mode":state["position"]["mode"],"minutes":state["minutes"],"increment":state["increment"],"opponent":state["difficulty"].as_str().unwrap_or("people")})}else{state["settings"].clone()};
                v.open_panel("activity-setup",json!({"game":meta.key,"options":options}),w,cx)
            }))))
        }
        if !chess {
            d = d.child(self.player_strip());
            if waiting {
                d = d.child(muted(format!(
                    "{} / {} seats filled. At least {} players are needed.",
                    number(v, "players"),
                    number(v, "maxPlayers"),
                    meta.min
                )))
            }
        }
        let host = v["hostId"] == self.snapshot.me.id;
        let pending = v["blackId"] == self.snapshot.me.id && status == "pending";
        let danger_cmd = if chess {
            if status == "pending" {
                "cancel"
            } else {
                "resign"
            }
        } else {
            "leave"
        };
        if !done {
            let mut actions = row().flex_wrap().flex_none();
            if v["canPlay"] == true {
                actions = actions.child(button_for("join", self.tr("Play"), "join", true, cx))
            }
            if v["canStart"] == true {
                actions = actions.child(button_for(
                    "start",
                    self.tr("Start game"),
                    "start",
                    true,
                    cx,
                ))
            }
            if pending {
                actions = actions
                    .child(button_for("accept", "Accept", "accept", true, cx))
                    .child(button_for(
                        "decline",
                        self.tr("Decline"),
                        "decline",
                        false,
                        cx,
                    ))
            }
            if !spectator && !pending {
                if self.activity.confirmed {
                    actions = actions
                        .child(muted(if chess {
                            "Resign this game?"
                        } else {
                            self.tr("Leave this game? Your seat will be forfeited.")
                        }))
                        .child(button_for("confirm", "Confirm", danger_cmd, true, cx))
                        .child(button("stay", "Keep playing", false).on_click(cx.listener(
                            |v, _, _, cx| {
                                v.activity.confirmed = false;
                                cx.notify()
                            },
                        )));
                } else if waiting {
                    actions = actions.child(button_for(
                        "leave",
                        if chess {
                            self.tr("Cancel challenge")
                        } else {
                            self.tr("Leave game")
                        },
                        danger_cmd,
                        false,
                        cx,
                    ));
                    if host {
                        actions = actions.child(button_for(
                            "close",
                            self.tr("Close lobby"),
                            "close",
                            false,
                            cx,
                        ))
                    }
                } else {
                    actions = actions.child(
                        chip(
                            "leave",
                            if chess {
                                self.tr("Resign")
                            } else {
                                self.tr("Leave game")
                            },
                            false,
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.activity.confirmed = true;
                            cx.notify()
                        })),
                    )
                }
            }
            if v["canPlay"] == true || !spectator {
                d = d.child(actions)
            }
        }
        if chess {
            return self.chess_view(d, cx);
        }
        if waiting {
            return d;
        }
        match kind {
            "four" => self.four_view(d, cx),
            "ludo" => self.ludo_view(d, cx),
            "domino" => self.domino_view(d, cx),
            "poker" => self.poker_view(d, cx),
            "drawing" | "telephone" => self.drawing_view(d, cx),
            "words" => self.words_view(d, cx),
            _ => self.quick_view(d, cx),
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn catalog_and_numeric_input() {
        let mut ids = std::collections::HashSet::new();
        for g in super::GAMES {
            assert!(g.min >= 2 && g.max <= 16 && g.min <= g.max && ids.insert(g.key))
        }
        assert_eq!(ids.len(), 16);
        assert_eq!(super::normalize_number(" ۴۲ "), Some(42));
        assert_eq!(super::normalize_number("٢١"), Some(21));
        assert_eq!(super::normalize_number("۴x"), None);
    }
}
