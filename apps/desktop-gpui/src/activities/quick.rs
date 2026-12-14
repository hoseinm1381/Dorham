//! Eight short games share the same command envelope. Never derive a
//! hidden card, other players' choices or a secret number on this client.
use super::arcade::{move_button, turn_label};
use super::*;

const CREDITS: &str = include_str!("../../../web/public/licenses/quick-games.txt");

const FACES: [&str; 12] = ["●", "▲", "■", "◆", "★", "♥", "☾", "✚", "ϟ", "✿", "∩", "⚑"];
const COLORS: [u32; 4] = [0xff8b92, 0x78baff, 0x9de8ad, 0xffd77b];
const OPTIONS: [(&str, &[&str]); 3] = [
    ("rps", &["Rock", "Paper", "Scissors"]),
    ("high-low", &["Lower", "Higher"]),
    ("target-dice", &["Bank", "Roll one more"]),
];
pub(super) fn pick(ix: usize, s: &Value) -> Value {
    let mut body = json!({"type":"quick-pick","choice":ix});
    if s["token"].is_string() {
        body["token"] = s["token"].clone()
    }
    body
}
fn answer(app: &Desktop, kind: &str, value: &Value) -> String {
    if value.is_null() {
        return "Missed".into();
    }
    if let Some((_, options)) = OPTIONS.iter().find(|(k, _)| *k == kind) {
        return app
            .tr(options.get(num(value) as usize).copied().unwrap_or("–"))
            .to_string();
    }
    if kind == "odd-one" {
        return format!("Tile {}", num(value) + 1);
    }
    value.as_str().unwrap_or_default().into()
}
fn color_row(sequence: &str, n: usize, focus: Option<usize>) -> Div {
    let mut line = row().gap_1().justify_center().flex_none();
    for i in 0..n.min(7) {
        let number = sequence
            .as_bytes()
            .get(i)
            .copied()
            .unwrap_or_default()
            .saturating_sub(b'0');
        let color = if (1..=4).contains(&number) {
            COLORS[usize::from(number) - 1]
        } else {
            0x40455b
        };
        line = line.child(
            row()
                .size(px(38.))
                .rounded_md()
                .justify_center()
                .font_weight(FontWeight::BOLD)
                .bg(rgb(color))
                .text_color(rgb(BASE))
                .border_2()
                .border_color(rgb(if focus == Some(i) { 0xffffff } else { color }))
                .when(focus.is_some() && focus != Some(i), |d| d.opacity(0.65))
                .when(number != 0, |d| d.child(number.to_string())),
        );
    }
    line
}
fn rank_tile(rank: i64) -> Div {
    let face = [
        "?", "A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K",
    ]
    .get(rank as usize)
    .copied()
    .unwrap_or("?");
    row()
        .justify_center()
        .w(px(78.))
        .h(px(104.))
        .rounded_lg()
        .border_2()
        .border_color(rgb(0x51597a))
        .bg(rgb(if rank == 0 { 0x373f77 } else { 0xf6f7ff }))
        .text_color(rgb(if rank == 0 { VIOLET } else { BASE }))
        .font_weight(FontWeight::BOLD)
        .text_size(px(34.))
        .child(face)
}
impl Desktop {
    fn quick_grid(&self, kind: &str, can: bool, cx: &Context<Self>) -> Div {
        let s = &self.panel.data["state"];
        let (key, cols) = match kind {
            "odd-one" => ("symbols", 6),
            "memory-match" => ("cards", 6),
            _ => ("tiles", 5),
        };
        let mut table = column()
            .gap_1()
            .items_center()
            .p_2()
            .rounded_lg()
            .bg(rgb(BASE))
            .flex_none();
        let size = ((f32::from(self.viewport.width) - 128.) / cols as f32).clamp(28., 62.);
        for (r, tiles) in items(&s[key]).chunks(cols).enumerate() {
            let mut line = row().gap_1().flex_none();
            for (j, tile) in tiles.iter().enumerate() {
                let ix = r * cols + j;
                let active = can && (tile.is_null() || kind == "odd-one");
                let color = if s["matched"][ix] == true || s["answer"] == ix {
                    MINT
                } else if s["ownEntry"] == ix || s["last"] == ix {
                    GOLD
                } else {
                    0x424868
                };
                let (mark, fg, bg) = if tile.is_null() {
                    if kind == "memory-match" {
                        ("✧".to_owned(), VIOLET, 0x33396d)
                    } else {
                        ("·".to_owned(), GOLD, 0x463832)
                    }
                } else if kind == "treasure-grid" {
                    if tile == -1 {
                        ("◆".to_owned(), GOLD, 0x754c2b)
                    } else {
                        (num(tile).to_string(), BLUE, WELL)
                    }
                } else {
                    let n = (num(tile) as usize) % 12;
                    (
                        FACES[n].to_owned(),
                        if kind == "odd-one" {
                            VIOLET
                        } else {
                            COLORS[n % 4]
                        },
                        WELL,
                    )
                };
                let act = pick(ix, s);
                line = line.child(
                    row()
                        .id(("pick", ix))
                        .size(px(size))
                        .rounded_lg()
                        .bg(rgb(bg))
                        .border_2()
                        .border_color(rgb(color))
                        .text_color(rgb(fg))
                        .justify_center()
                        .text_size(px(size * 0.49))
                        .child(mark)
                        .when(active, |d| {
                            d.cursor_pointer()
                                .hover(|d| d.bg(rgb(0x494e72)).border_color(rgb(VIOLET)))
                                .on_click(
                                    cx.listener(move |v, _, _, cx| v.game_action(act.clone(), cx)),
                                )
                        }),
                );
            }
            table = table.child(line)
        }
        table
    }
    fn sequence_game(&self, can: bool, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let v = &p.data;
        let s = &v["state"];
        let n = number(s, "length").clamp(1, 7) as usize;
        let watch = s["phase"] == "quick-watch";
        let sequence = if s["sequence"].is_string() {
            text(s, "sequence")
        } else if s["ownEntry"].is_string() {
            text(s, "ownEntry")
        } else {
            text(&p.choices, "sequence")
        };
        let index = ((6000 + clock(v, self.activity.received) - number(v, "deadline"))
            .clamp(0, 5999) as usize
            * n)
            / 6000;
        let mut game = pane()
            .items_center()
            .child(heading(if watch {
                "Remember the order"
            } else if s["sequence"].is_string() {
                "Correct sequence"
            } else {
                "Repeat the sequence"
            }))
            .child(color_row(sequence, n, watch.then_some(index)));
        if can {
            let mut choices = row().justify_center();
            for (i, color) in COLORS.iter().copied().enumerate() {
                choices = choices.child(
                    row()
                        .id(("color", i))
                        .size(px(48.))
                        .rounded_lg()
                        .justify_center()
                        .bg(rgb(color))
                        .text_color(rgb(BASE))
                        .font_weight(FontWeight::BOLD)
                        .child((i + 1).to_string())
                        .when(sequence.len() < n, |d| {
                            d.cursor_pointer()
                                .hover(|d| d.opacity(0.85))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    let c = &mut v.panel.choices;
                                    let prev = text(c, "sequence");
                                    if prev.len() < n {
                                        c["sequence"] = json!(format!("{prev}{}", i + 1));
                                        v.game_cue("move");
                                        cx.notify()
                                    }
                                }))
                        }),
                );
            }
            game = game.child(choices).child(
                row()
                    .child(
                        chip("erase-color", self.tr("Undo"), false).on_click(cx.listener(
                            |v, _, _, cx| {
                                let mut sequence = text(&v.panel.choices, "sequence").to_owned();
                                sequence.pop();
                                v.panel.choices["sequence"] = json!(sequence);
                                cx.notify()
                            },
                        )),
                    )
                    .child(move_button(
                        "send-colors",
                        "Lock in",
                        sequence.len() == n,
                        json!({"type":"quick-pick","text":sequence,"token":s["token"]}),
                        cx,
                    )),
            );
        }
        game
    }
    pub(super) fn quick_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let v = &p.data;
        let s = &v["state"];
        let kind = text(v, "kind");
        let turn = s["phase"] == "quick-turn" && v["self"] == s["turn"] && self.play_allowed();
        let can = s["phase"] == "quick-pick" && s["ownEntry"].is_null() && self.play_allowed();
        let chooser = !s["round"].is_null();
        let mut top = row().flex_wrap().flex_none();
        if chooser {
            top = top.child(indicator(
                format!("Round {} / {}", number(s, "round"), number(s, "roundCount")),
                VIOLET,
            ));
            if s["phase"] == "quick-pick" && !s["ownEntry"].is_null() {
                top = top.child(indicator(
                    format!("Locked in   ·   {}", answer(self, kind, &s["ownEntry"])),
                    MINT,
                ))
            }
        } else if v["status"] == "playing" {
            top = top.child(turn_label(self, v))
        }
        if kind == "treasure-grid" {
            top = top.child(indicator(
                format!("{} gems left", number(s, "remaining")),
                GOLD,
            ))
        }
        let credits = p.choices["credits"] == true;
        d = d.child(
            top.child(div().flex_1())
                .child(
                    chip("quick-credits", self.tr("Game asset credits"), credits).on_click(
                        cx.listener(move |v, _, _, cx| {
                            v.panel.choices["credits"] = json!(!credits);
                            cx.notify()
                        }),
                    ),
                )
                .child(
                    chip(
                        "quick-music",
                        if p.choices["music"] == true {
                            self.tr("Music on")
                        } else {
                            self.tr("Music off")
                        },
                        p.choices["music"] == true,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.panel.choices["music"] = json!(v.panel.choices["music"] != true);
                        if v.panel.choices["music"] == true {
                            v.activity.preferences.game_enabled = true;
                            if v.activity.preferences.game_volume == 0 {
                                v.activity.preferences.game_volume = 60
                            }
                            v.save_local(cx)
                        }
                        v.sound_tick();
                        cx.notify()
                    })),
                ),
        );
        if credits {
            d = d.child(
                pane()
                    .child(heading(self.tr("Game asset credits")))
                    .child(div().text_sm().child(CREDITS)),
            );
        }
        match kind {
            "number-hunt" => {
                let last = &s["last"];
                d = d.child(
                    pane()
                        .items_center()
                        .child(label("CHOOSE A NUMBER BETWEEN"))
                        .child(
                            heading(format!("{}   –   {}", number(s, "low"), number(s, "high")))
                                .text_size(px(30.))
                                .text_color(rgb(BLUE)),
                        )
                        .when(last.is_object(), |d| {
                            d.child(muted(format!(
                                "{} guessed {}   ·   {}",
                                player_name(v, number(last, "seat")),
                                number(last, "choice"),
                                match text(last, "hint") {
                                    "lower" => "Try lower",
                                    "higher" => "Try higher",
                                    _ => "Found!",
                                }
                            )))
                        }),
                );
                if turn {
                    d = d.child(
                        row()
                            .items_end()
                            .child(p.input("guess", self.tr("Your number")).flex_1())
                            .child(p.submit(self.tr("Guess"), cx)),
                    )
                }
            }
            "memory-match" | "treasure-grid" | "odd-one" => {
                if kind == "odd-one" {
                    d = d.child(label("Choose the different shape"))
                }
                d = d.child(self.quick_grid(kind, if chooser { can } else { turn }, cx))
            }
            "color-sequence" => d = d.child(self.sequence_game(can, cx)),
            _ => {
                let mut game = pane().items_center().gap_3();
                if kind == "high-low" {
                    game = game
                        .child(
                            row()
                                .child(rank_tile(number(s, "rank")))
                                .child(icon("arrow-right", 18., BLUE))
                                .child(rank_tile(number(s, "answer"))),
                        )
                        .child(label("Ace is low   ·   King is high"))
                } else if kind == "target-dice" {
                    let a = num(&s["dice"][0]);
                    let b = num(&s["dice"][1]);
                    game = game.child(
                        row()
                            .child(super::boards::die(a))
                            .child(super::boards::die(b))
                            .child(heading(format!("{} / 12", a + b))),
                    );
                } else {
                    game = game.child(heading("Choose your hand"))
                }
                if let Some((_, opts)) = OPTIONS.iter().find(|(k, _)| *k == kind) {
                    let mut line = row().flex_wrap().justify_center();
                    for (i, &opt) in opts.iter().enumerate() {
                        let action = pick(i, s);
                        let glyph = match (kind, i) {
                            ("rps", 0) => "✊",
                            ("rps", 1) => "✋",
                            ("rps", 2) => "✌",
                            ("high-low", 0) => "↓",
                            ("high-low", _) => "↑",
                            (_, 0) => "✓",
                            _ => "⚄",
                        };
                        line = line.child(
                            column()
                                .id(("pick-option", i))
                                .items_center()
                                .justify_center()
                                .w(px(96.))
                                .h(px(94.))
                                .rounded_lg()
                                .bg(rgb(if s["ownEntry"] == i {
                                    0x365445
                                } else {
                                    0x373d5a
                                }))
                                .border_1()
                                .border_color(rgb(if s["ownEntry"] == i { MINT } else { 0x565e88 }))
                                .child(heading(glyph).text_size(px(31.)))
                                .child(self.tr(opt))
                                .when(can, |d| {
                                    d.cursor_pointer()
                                        .hover(|d| d.bg(rgb(0x4d567e)).border_color(rgb(VIOLET)))
                                        .on_click(cx.listener(move |v, _, _, cx| {
                                            v.game_action(action.clone(), cx)
                                        }))
                                }),
                        );
                    }
                    game = game.child(line);
                }
                d = d.child(game);
            }
        }
        if s["entries"].is_array() {
            d = d.child(label("ROUND RESULTS"));
            for (ix, entry) in items(&s["entries"]).iter().enumerate() {
                let gain = num(&s["gains"][ix]);
                d = d.child(
                    row()
                        .flex_none()
                        .child(
                            div()
                                .truncate()
                                .flex_1()
                                .min_w_0()
                                .child(player_name(v, ix as i64)),
                        )
                        .child(label(answer(self, kind, entry)))
                        .when(s["totals"][ix].is_number(), |d| {
                            d.child(indicator(format!("{} / 12", num(&s["totals"][ix])), GOLD))
                        })
                        .child(indicator(
                            format!("+{gain}"),
                            if gain > 0 { MINT } else { 0xaeb1c5 },
                        )),
                );
            }
        }
        d
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn quick_game_attribution_is_bundled_for_offline_use() {
        for credit in [
            "OpenGames contributors",
            "MIT License",
            "Dorham",
            "Kenney Casino Audio",
        ] {
            assert!(super::CREDITS.contains(credit));
        }
    }
    #[test]
    fn token_is_round_specific() {
        assert_eq!(
            super::pick(0, &serde_json::json!({"token":"quick-7"})),
            serde_json::json!({"type":"quick-pick","choice":0,"token":"quick-7"})
        );
        assert_eq!(
            super::pick(3, &serde_json::json!({})),
            serde_json::json!({"type":"quick-pick","choice":3})
        );
    }
}
