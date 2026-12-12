//! Tabletop games. The client only offers actions for the recipient of
//! the server projection. The board and cards never contain inferred data.
use super::arcade::{move_button, turn_label};
use super::*;
use std::sync::{Arc, OnceLock};

fn pips(face: i64, side: f32) -> Div {
    // Bit masks encode rows on a three-by-three die face.
    let bits = [
        0,
        0b000010000,
        0b100000001,
        0b100010001,
        0b101000101,
        0b101010101,
        0b101101101,
    ]
    .get(face as usize)
    .copied()
    .unwrap_or_default();
    let mut tile = div()
        .relative()
        .flex_none()
        .size(px(side))
        .rounded_md()
        .bg(rgb(0xf5f2e9));
    for n in 0..9 {
        if bits & (1 << n) == 0 {
            continue;
        }
        let x = 0.12 + (n % 3) as f32 * 0.295;
        let y = 0.12 + (n / 3) as f32 * 0.295;
        tile = tile.child(
            div()
                .absolute()
                .left(px(side * x))
                .top(px(side * y))
                .size(px(side * 0.17))
                .rounded_full()
                .bg(rgb(if face == 1 { 0xc93656 } else { 0x282639 })),
        )
    }
    tile
}
pub(super) fn die(face: i64) -> Div {
    pips(face, 42.)
}
fn double_six(index: i64) -> (i64, i64) {
    (0..=6)
        .flat_map(|a| (a..=6).map(move |b| (a, b)))
        .nth(index as usize)
        .unwrap_or_default()
}
fn bone((a, b): (i64, i64), sz: f32) -> Div {
    row()
        .gap_0()
        .flex_none()
        .rounded_md()
        .bg(rgb(0xf5f2e9))
        .child(pips(a, sz))
        .child(div().w(px(1.)).h(px(sz - 5.)).bg(rgb(0x9e9ea6)))
        .child(pips(b, sz))
}
fn card_art(id: i64) -> Option<Arc<Image>> {
    macro_rules! face {
        ($asset:literal) => {{
            static IMAGE: OnceLock<Arc<Image>> = OnceLock::new();
            IMAGE
                .get_or_init(|| {
                    Arc::new(Image::from_bytes(
                        ImageFormat::Svg,
                        include_bytes!(concat!(
                            "../../../web/src/games/assets/cards/",
                            $asset,
                            ".svg"
                        ))
                        .to_vec(),
                    ))
                })
                .clone()
        }};
    }
    Some(match id {
        -1 => face!("B-1"),
        0 => face!("S-2"),
        1 => face!("S-3"),
        2 => face!("S-4"),
        3 => face!("S-5"),
        4 => face!("S-6"),
        5 => face!("S-7"),
        6 => face!("S-8"),
        7 => face!("S-9"),
        8 => face!("S-10"),
        9 => face!("S-J"),
        10 => face!("S-Q"),
        11 => face!("S-K"),
        12 => face!("S-A"),
        13 => face!("H-2"),
        14 => face!("H-3"),
        15 => face!("H-4"),
        16 => face!("H-5"),
        17 => face!("H-6"),
        18 => face!("H-7"),
        19 => face!("H-8"),
        20 => face!("H-9"),
        21 => face!("H-10"),
        22 => face!("H-J"),
        23 => face!("H-Q"),
        24 => face!("H-K"),
        25 => face!("H-A"),
        26 => face!("D-2"),
        27 => face!("D-3"),
        28 => face!("D-4"),
        29 => face!("D-5"),
        30 => face!("D-6"),
        31 => face!("D-7"),
        32 => face!("D-8"),
        33 => face!("D-9"),
        34 => face!("D-10"),
        35 => face!("D-J"),
        36 => face!("D-Q"),
        37 => face!("D-K"),
        38 => face!("D-A"),
        39 => face!("C-2"),
        40 => face!("C-3"),
        41 => face!("C-4"),
        42 => face!("C-5"),
        43 => face!("C-6"),
        44 => face!("C-7"),
        45 => face!("C-8"),
        46 => face!("C-9"),
        47 => face!("C-10"),
        48 => face!("C-J"),
        49 => face!("C-Q"),
        50 => face!("C-K"),
        51 => face!("C-A"),
        _ => return None,
    })
}
fn card(value: &Value, w: f32) -> Div {
    let tile = div()
        .flex_none()
        .w(px(w))
        .h(px(w * 1.41))
        .rounded_md()
        .overflow_hidden();
    if let Some(im) = value.as_i64().and_then(card_art) {
        tile.child(img(im).size_full().object_fit(ObjectFit::Contain))
    } else {
        tile.bg(rgba(0x11182352))
            .border_1()
            .border_color(rgba(0xa6cbcf3a))
    }
}
const PATH: [(usize, usize); 52] = [
    (6, 1),
    (6, 2),
    (6, 3),
    (6, 4),
    (6, 5),
    (5, 6),
    (4, 6),
    (3, 6),
    (2, 6),
    (1, 6),
    (0, 6),
    (0, 7),
    (0, 8),
    (1, 8),
    (2, 8),
    (3, 8),
    (4, 8),
    (5, 8),
    (6, 9),
    (6, 10),
    (6, 11),
    (6, 12),
    (6, 13),
    (6, 14),
    (7, 14),
    (8, 14),
    (8, 13),
    (8, 12),
    (8, 11),
    (8, 10),
    (8, 9),
    (9, 8),
    (10, 8),
    (11, 8),
    (12, 8),
    (13, 8),
    (14, 8),
    (14, 7),
    (14, 6),
    (13, 6),
    (12, 6),
    (11, 6),
    (10, 6),
    (9, 6),
    (8, 5),
    (8, 4),
    (8, 3),
    (8, 2),
    (8, 1),
    (8, 0),
    (7, 0),
    (6, 0),
];
fn token_position(offset: usize, value: i64, piece: usize) -> (usize, usize) {
    let color = (offset / 13) % 4;
    if value >= 51 {
        let n = (value - 50).min(6) as usize;
        return [(7, n), (n, 7), (7, 14 - n), (14 - n, 7)][color];
    }
    if value >= 0 {
        return PATH[(value as usize + offset) % 52];
    }
    let (y, x) = [(1, 1), (1, 10), (10, 10), (10, 1)][color];
    (y + piece / 2 * 2, x + piece % 2 * 2)
}
fn cell_tint(y: usize, x: usize) -> (u32, bool) {
    if let Some(i) = PATH.iter().position(|&cell| cell == (y, x)) {
        return (
            if i % 13 == 0 { TEAM[i / 13] } else { 0xe0e5f1 },
            matches!(i % 13, 0 | 8),
        );
    }
    if (6..=8).contains(&x) || (6..=8).contains(&y) {
        return (
            match (y, x) {
                (7, 7) => 0xfaedcf,
                (7, 0..=6) => TEAM[0],
                (0..=6, 7) => TEAM[1],
                (7, _) => TEAM[2],
                (_, 7) => TEAM[3],
                _ => 0xadb4cc,
            },
            false,
        );
    }
    let i = match (y < 6, x < 6) {
        (true, true) => 0,
        (true, false) => 1,
        (false, false) => 2,
        _ => 3,
    };
    ([0x643748, 0x275549, 0x625338, 0x284975][i], false)
}
impl Desktop {
    pub(super) fn four_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let v = &self.panel.data;
        let s = &v["state"];
        let turn = self.play_allowed() && s["phase"] == "turn" && s["turn"] == v["self"];
        if v["status"] == "playing" {
            d = d.child(
                row()
                    .child(turn_label(self, v))
                    .when(turn, |d| d.child(label("Choose a column to drop a piece"))),
            )
        }
        let stride = ((f32::from(self.viewport.width) - 130.) / 7.)
            .min((f32::from(self.viewport.height) - 320.) / 6.)
            .clamp(29., 64.);
        let mut board = row()
            .gap_0()
            .p_2()
            .bg(rgb(0x394780))
            .rounded_lg()
            .flex_none();
        for col in 0usize..7 {
            let enabled = turn && s["board"][col] == -1;
            let mut cells = column()
                .id(("drop", col))
                .w(px(stride))
                .items_center()
                .gap_0()
                .flex_none()
                .rounded_lg()
                .child(
                    label(if enabled {
                        "▼".into()
                    } else {
                        (col + 1).to_string()
                    })
                    .text_color(rgb(if enabled { MINT } else { 0x9da6c6 })),
                );
            for r in 0..6 {
                let ix = r * 7 + col;
                let highlight = items(&s["winning"]).iter().any(|t| t == &ix);
                let color = match s["board"][ix].as_i64() {
                    Some(0) => TEAM[0],
                    Some(1) => TEAM[3],
                    _ => BASE,
                };
                cells = cells.child(
                    row().size(px(stride)).justify_center().child(
                        row()
                            .justify_center()
                            .size(px(stride * 0.84))
                            .bg(rgb(color))
                            .rounded_full()
                            .border_2()
                            .border_color(rgb(if highlight {
                                0xffffff
                            } else if s["last"] == ix {
                                GOLD
                            } else {
                                0x303a68
                            }))
                            .when(highlight, |d| d.child(icon("star", stride * 0.4, 0xffffff))),
                    ),
                );
            }
            board = board.child(cells.when(enabled, |d| {
                d.cursor_pointer()
                    .hover(|d| d.bg(rgb(0x5868a5)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.game_action(json!({"type":"drop","column":col}), cx)
                    }))
            }));
        }
        d.child(row().justify_center().flex_none().child(board))
    }

    pub(super) fn ludo_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let v = &self.panel.data;
        let s = &v["state"];
        let turn = self.play_allowed() && s["turn"] == v["self"];
        let legal = items(&s["legal"]);
        let stride = ((f32::from(self.viewport.width) - 110.) / 15.)
            .min((f32::from(self.viewport.height) - 318.) / 15.)
            .clamp(17., 32.);
        let mut top = row().flex_wrap().flex_none();
        if v["status"] == "playing" {
            top = top.child(turn_label(self, v))
        }
        if number(s, "die") != 0 {
            top = top.child(die(number(s, "die")))
        }
        if s["phase"] == "roll" {
            top = top.child(move_button(
                "roll",
                self.tr("Roll dice"),
                turn,
                json!({"type":"roll"}),
                cx,
            ))
        }
        if !legal.is_empty() {
            top = top.child(label("Move token"));
            for pick in legal {
                let n = num(pick) as usize;
                top = top.child(move_button(
                    ("ludo-piece", n),
                    (n + 1).to_string(),
                    turn,
                    json!({"type":"token","piece":n}),
                    cx,
                ))
            }
        }
        d = d.child(top);
        // Keep separate positions for all pieces. A stacked square activates
        // the first available piece, and the buttons above disambiguate.
        let mut cells = vec![Vec::<(usize, usize, bool)>::new(); 225];
        for (seat, pieces) in items(&s["tokens"]).iter().take(4).enumerate() {
            let offset = num(&s["offsets"][seat]).clamp(0, 39) as usize;
            for (piece, value) in items(pieces).iter().take(4).enumerate() {
                let (y, x) = token_position(offset, num(value), piece);
                cells[y * 15 + x].push((
                    offset / 13,
                    piece,
                    v["self"] == seat && turn && legal.iter().any(|n| n == &piece),
                ))
            }
        }
        let mut board = column()
            .gap_0()
            .flex_none()
            .rounded_md()
            .overflow_hidden()
            .bg(rgb(BASE));
        for y in 0usize..15 {
            let mut line = row().gap_0().flex_none();
            for x in 0..15 {
                let index = y * 15 + x;
                let (bg, safe) = cell_tint(y, x);
                let tokens = &cells[index];
                let movable = tokens.iter().find(|t| t.2).copied();
                let mut cell = row()
                    .id(("ludo-cell", index))
                    .justify_center()
                    .relative()
                    .size(px(stride))
                    .flex_none()
                    .bg(rgb(bg))
                    .border_1()
                    .border_color(rgba(0x10152449));
                if tokens.is_empty() && (safe || x == 7 && y == 7) {
                    cell = cell.child(
                        div()
                            .text_size(px(stride * 0.65))
                            .text_color(rgb(0x534776))
                            .child("★"),
                    )
                }
                for (i, &(team, piece, enabled)) in tokens.iter().take(4).enumerate() {
                    let stacked = tokens.len() > 1;
                    let sz = stride * if stacked { 0.51 } else { 0.91 };
                    let mut disc = row()
                        .size(px(sz))
                        .justify_center()
                        .bg(rgb(TEAM[team]))
                        .rounded_full()
                        .border_2()
                        .border_color(rgb(if enabled { 0xffffff } else { BASE }));
                    if stacked {
                        disc = disc
                            .absolute()
                            .left(px((i % 2) as f32 * stride * 0.44))
                            .top(px((i / 2) as f32 * stride * 0.44))
                    }
                    if !stacked {
                        disc = disc
                            .text_color(rgb(BASE))
                            .text_size(px(sz * 0.57))
                            .font_weight(FontWeight::BOLD)
                            .child((piece + 1).to_string())
                    }
                    cell = cell.child(disc);
                }
                if let Some((_, piece, _)) = movable {
                    cell = cell
                        .cursor_pointer()
                        .bg(rgb(0xf9e492))
                        .hover(|d| d.bg(rgb(0xfff9d1)))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.game_action(json!({"type":"token","piece":piece}), cx)
                        }));
                }
                line = line.child(cell);
            }
            board = board.child(line);
        }
        d.child(row().justify_center().flex_none().child(board))
    }
    pub(super) fn domino_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let v = &p.data;
        let s = &v["state"];
        let legal = items(&s["legal"]);
        let draw = s["mode"] == "draw";
        let own = s["turn"] == v["self"] && s["phase"] == "turn" && self.play_allowed();
        let mut badges = row().flex_wrap().flex_none().child(indicator(
            format!("Round {}   ·   First to 100", number(s, "round")),
            GOLD,
        ));
        if s["phase"] == "turn" {
            badges = badges.child(turn_label(self, v))
        }
        if draw {
            badges = badges.child(indicator(
                format!("Boneyard   {}", number(s, "boneyard")),
                VIOLET,
            ))
        }
        d = d.child(badges);
        let mut counts = row().flex_wrap().flex_none();
        for (seat, n) in items(&s["counts"]).iter().enumerate() {
            counts = counts.child(label(format!(
                "{}   {} tiles",
                player_name(v, seat as i64),
                num(n)
            )))
        }
        d = d.child(counts);
        let mut table = row()
            .flex_wrap()
            .flex_none()
            .justify_center()
            .gap_1()
            .p_4()
            .rounded_lg()
            .bg(rgb(0x204641))
            .min_h(px(100.));
        let chain = items(&s["chain"]);
        if chain.is_empty() {
            table = table.child(label("Play the opening tile").text_color(rgb(0xbee8d8)))
        } else {
            table = table.child(indicator("L", MINT));
            for pair in chain {
                table = table.child(bone((num(&pair[0]), num(&pair[1])), 27.))
            }
            table = table.child(indicator("R", MINT));
        }
        d = d.child(table);
        if !items(&s["hand"]).is_empty() {
            d = d.child(label("YOUR TILES"));
            let mut hand = row().flex_wrap().gap_1().flex_none();
            for entry in items(&s["hand"]) {
                let tile = num(entry);
                let choices = legal
                    .iter()
                    .filter(|l| l["tile"] == tile)
                    .collect::<Vec<_>>();
                let sel = p.choices["domino"] == tile;
                let enabled = own && !choices.is_empty();
                let single = if choices.len() == 1 {
                    Some(choices[0]["end"].clone())
                } else {
                    None
                };
                hand = hand.child(
                    row()
                        .id(("domino", tile as usize))
                        .rounded_md()
                        .p_1()
                        .border_2()
                        .border_color(rgb(if sel {
                            GOLD
                        } else if enabled {
                            MINT
                        } else {
                            0x424654
                        }))
                        .child(bone(double_six(tile), 33.))
                        .when(own && !enabled, |d| d.opacity(0.55))
                        .when(enabled, |d| {
                            d.cursor_pointer()
                                .hover(|d| d.bg(rgb(0x34615b)))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(end) = &single {
                                        v.game_action(
                                            json!({"type":"tile","tile":tile,"end":end}),
                                            cx,
                                        )
                                    } else {
                                        v.panel.choices["domino"] = json!(tile);
                                        cx.notify()
                                    }
                                }))
                        }),
                );
            }
            d = d.child(hand);
        }
        if own && legal.is_empty() {
            let can_draw = draw && number(s, "boneyard") > 0;
            d = d.child(move_button(
                "domino-skip",
                if can_draw {
                    self.tr("Draw tile")
                } else {
                    self.tr("Pass")
                },
                true,
                json!({"type":if can_draw{"draw"}else{"pass"}}),
                cx,
            ));
        } else if own && p.choices["domino"].is_number() {
            let selected = &p.choices["domino"];
            let mut ends = row().flex_none().child(label("Place tile on"));
            for opt in legal.iter().filter(|a| a["tile"] == *selected) {
                let end = text(opt, "end");
                ends = ends.child(move_button(
                    format!("domino-end-{end}"),
                    if end == "right" {
                        self.tr("Play on right")
                    } else {
                        self.tr("Play on left")
                    },
                    true,
                    json!({"type":"tile","tile":selected,"end":end}),
                    cx,
                ))
            }
            d = d.child(ends)
        }
        if let Some(result) = s["roundResult"].as_str() {
            d = d.child(muted(result.to_owned()))
        }
        self.next_hand(d, self.tr("Next round"), cx)
    }
    fn next_hand(
        &self,
        d: Stateful<Div>,
        title: &'static str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let v = &self.panel.data;
        if v["state"]["phase"] != "between" {
            return d;
        }
        if v["hostId"] == self.snapshot.me.id {
            d.child(move_button(
                "next-round",
                title,
                self.play_allowed(),
                json!({"type":"next"}),
                cx,
            ))
        } else {
            d.child(label("The host can start the next round."))
        }
    }

    pub(super) fn poker_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let v = &p.data;
        let s = &v["state"];
        let controls = &s["controls"];
        let pot = items(&s["committed"]).iter().map(num).sum::<i64>();
        let street = match items(&s["board"]).len() {
            0 => self.tr("Pre-flop"),
            3 => self.tr("Flop"),
            4 => self.tr("Turn"),
            _ => self.tr("River"),
        };
        let betting = s["phase"] == "betting";
        let board_width = ((f32::from(self.viewport.width) - 150.) / 5.).clamp(35., 67.);
        let mut table = column()
            .items_center()
            .p_3()
            .flex_none()
            .bg(rgb(0x164941))
            .rounded_xl()
            .child(
                row()
                    .flex_wrap()
                    .child(indicator(format!("Hand {}", number(s, "hand")), MINT))
                    .child(indicator(street, 0xb6d5ff))
                    .child(indicator(format!("Big blind {}", number(s, "blind")), GOLD))
                    .when(betting, |d| d.child(turn_label(self, v))),
            );
        let mut cards = row().justify_center().gap_1();
        for i in 0usize..5 {
            cards = cards.child(card(&s["board"][i], board_width))
        }
        table = table.child(cards).child(
            row()
                .child(heading(format!("Pot  {pot}")).text_color(rgb(GOLD)))
                .when(betting, |d| {
                    d.child(indicator(format!("Bet  {}", number(s, "bet")), MINT))
                }),
        );
        d = d.child(table);
        let mut players = row().items_stretch().flex_wrap().gap_1().flex_none();
        let mut order = (0..items(&v["seats"]).len()).collect::<Vec<_>>();
        order.sort_by_key(|i| v["self"] != *i);
        for i in order {
            let folded = s["folded"][i] == true;
            let turn = betting && s["turn"] == i;
            let me = v["self"] == i;
            let mut cards = row().gap_1();
            for value in items(&s["holes"][i]) {
                cards = cards.child(card(value, if me { 45. } else { 33. }))
            }
            let payout = num(&s["payouts"][i]);
            let rank = s["handRanks"][i].as_u64().and_then(|n| {
                [
                    self.tr("High card"),
                    self.tr("One pair"),
                    self.tr("Two pairs"),
                    self.tr("Three of a kind"),
                    self.tr("Straight"),
                    self.tr("Flush"),
                    self.tr("Full house"),
                    self.tr("Four of a kind"),
                    self.tr("Straight flush"),
                ]
                .get(n as usize)
                .copied()
            });
            let mut player = column()
                .items_center()
                .gap_1()
                .rounded_lg()
                .w(px(144.))
                .p_2()
                .bg(rgb(if me { 0x36394e } else { WELL }))
                .border_1()
                .border_color(rgb(if turn {
                    MINT
                } else if me {
                    VIOLET
                } else {
                    0x3e4353
                }))
                .child(
                    row()
                        .w_full()
                        .child(
                            div()
                                .truncate()
                                .flex_1()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(player_name(v, i as i64)),
                        )
                        .when(s["dealer"] == i, |d| d.child(indicator("D", GOLD))),
                )
                .child(cards)
                .child(label(format!(
                    "{} chips  ·  Bet {}",
                    num(&s["stack"][i]),
                    num(&s["street"][i])
                )));
            if let Some(rank) = rank {
                player = player.child(label(rank).text_color(rgb(BLUE)))
            }
            if folded {
                player = player.opacity(0.65).child(label(self.tr("Folded")))
            }
            if payout > 0 {
                player = player.child(indicator(format!("+{payout}"), MINT))
            }
            players = players.child(player)
        }
        d = d.child(players);
        if controls.is_object() {
            let allowed = self.play_allowed() && s["turn"] == v["self"] && betting;
            let check = controls["canCheck"] == true;
            let call = number(controls, "call");
            let mut line = row()
                .flex_wrap()
                .flex_none()
                .child(move_button(
                    "poker-call",
                    if check {
                        self.tr("Check").into()
                    } else {
                        format!("Call  {call}")
                    },
                    allowed,
                    json!({"type":if check{"check"}else{"call"}}),
                    cx,
                ))
                .child(
                    move_button(
                        "poker-fold",
                        self.tr("Fold"),
                        allowed,
                        json!({"type":"fold"}),
                        cx,
                    )
                    .text_color(rgb(ROSE)),
                );
            if controls["canRaise"] == true {
                line = line.child(
                    chip("poker-raise", "Raise…", p.choices["raise"] == true).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.panel.choices["raise"] = json!(v.panel.choices["raise"] != true);
                            cx.notify()
                        }),
                    ),
                )
            }
            d = d.child(line);
            if controls["canRaise"] == true && p.choices["raise"] == true {
                let max = number(controls, "maxRaise");
                let min = number(controls, "minRaise").min(max);
                let bet = number(s, "bet");
                let mut line = row().flex_wrap();
                for (id, name, total) in [
                    ("min", "Minimum", min),
                    ("half", self.tr("Half pot"), bet + (pot + call + 1) / 2),
                    ("pot", self.tr("Pot"), bet + pot + call),
                ] {
                    let amount = total.clamp(min, max);
                    line = line.child(chip(id, name, false).on_click(cx.listener(
                        move |v, _, w, cx| {
                            if let Some(e) = v.panel.fields.get("guess") {
                                field(e, amount.to_string(), w, cx)
                            }
                            cx.notify()
                        },
                    )));
                }
                line = line.child(
                    chip("all-in", self.tr("All-in"), false).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.panel.choices["all-in"] = json!(true);
                            cx.notify()
                        },
                    )),
                );
                let mut controls = pane()
                    .child(label(format!("Raise to {min}–{max} chips")))
                    .child(line)
                    .child(
                        row()
                            .child(p.input("guess", "").flex_1())
                            .child(p.submit(self.tr("Raise"), cx)),
                    );
                if p.choices["all-in"] == true {
                    controls = controls.child(
                        row()
                            .flex_wrap()
                            .child(move_button(
                                "all-in-confirm",
                                format!("Confirm all-in  ·  {max}"),
                                allowed,
                                json!({"type":"raise","to":max}),
                                cx,
                            ))
                            .child(chip("all-in-cancel", self.tr("Cancel"), false).on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.panel.choices["all-in"] = json!(false);
                                    cx.notify()
                                }),
                            )),
                    );
                }
                d = d.child(controls)
            }
        }
        if let Some(result) = s["handResult"].as_str() {
            d = d.child(muted(result.to_owned()))
        }
        d = self.next_hand(d, self.tr("Next hand"), cx);
        if !items(&s["log"]).is_empty() {
            d = d.child(p.toggle("history", self.tr("Hand history"), cx));
            for item in items(&s["log"])
                .iter()
                .rev()
                .take(if p.choices["history"] == true { 60 } else { 1 })
            {
                if let Some(item) = item.as_str() {
                    d = d.child(label(item.to_owned()))
                }
            }
        }
        d
    }
    pub(super) fn words_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let v = &p.data;
        let s = &v["state"];
        let team = number(s, "team").clamp(0, 1) as usize;
        let captain = s["captains"][team] == v["self"];
        let same_team = number(v, "self") % 2 == team as i64 && number(v, "self") >= 0;
        let guess = self.play_allowed() && s["phase"] == "guess" && same_team && !captain;
        let mut teams = row().flex_none().items_stretch();
        for i in 0usize..2 {
            let color = TEAM[i];
            teams = teams.child(
                pane()
                    .flex_1()
                    .gap_1()
                    .border_1()
                    .border_color(rgb(if team == i { color } else { WELL }))
                    .child(indicator(
                        format!(
                            "{}   ·   {} left",
                            if i == 0 {
                                self.tr("Red")
                            } else {
                                self.tr("Green")
                            },
                            num(&s["remaining"][i])
                        ),
                        color,
                    ))
                    .child(
                        label(format!(
                            "Captain  ·  {}",
                            player_name(v, num(&s["captains"][i]))
                        ))
                        .truncate(),
                    ),
            );
        }
        d = d.child(teams);
        if s["phase"] == "clue" && captain {
            d = d
                .child(
                    row()
                        .items_end()
                        .child(p.input("guess", self.tr("One-word clue")).flex_1())
                        .child(p.submit(self.tr("Give clue"), cx)),
                )
                .child(super::arcade::game_setting(
                    "count",
                    "Number of words",
                    &[1, 2, 3, 4, 5, 6, 7, 8, 9],
                    p,
                    cx,
                ))
                .child(label(
                    "The dark tile is the trap. Avoid it and the opposing team's words.",
                ));
        } else if s["phase"] == "clue" {
            d = d.child(label("Waiting for the captain’s clue…"))
        }
        if s["clue"].is_object() {
            let clue = &s["clue"];
            d = d.child(
                row()
                    .flex_wrap()
                    .flex_none()
                    .child(heading(format!(
                        "{}  ·  {}",
                        text(clue, "text"),
                        number(clue, "count")
                    )))
                    .child(indicator(
                        format!("{} guesses left", number(s, "guesses")),
                        TEAM[team],
                    ))
                    .when(guess, |d| {
                        d.child(move_button(
                            "pass",
                            self.tr("End guesses"),
                            true,
                            json!({"type":"pass","token":s["token"]}),
                            cx,
                        ))
                    }),
            );
        }
        let mut board = column().gap_1().flex_none();
        for (r, chunk) in items(&s["board"]).chunks(5).enumerate() {
            let mut line = row().gap_1().flex_none();
            for (col, word) in chunk.iter().enumerate() {
                let ix = r * 5 + col;
                let role = s["roles"][ix].as_i64();
                let color = match role {
                    Some(0) => TEAM[0],
                    Some(1) => TEAM[1],
                    Some(2) => 0xd8be94,
                    Some(3) => 0x0f1018,
                    _ => 0x41475e,
                };
                let known = s["revealed"][ix] == true;
                let active = guess && !known;
                let token = s["token"].clone();
                let full = word.as_str().unwrap_or_default().to_owned();
                line = line.child(
                    row()
                        .id(("word", ix))
                        .h(px(48.))
                        .min_w_0()
                        .flex_1()
                        .px_1()
                        .justify_center()
                        .rounded_md()
                        .bg(rgb(color))
                        .text_color(rgb(if role.is_none() || role == Some(3) {
                            0xf4f5ff
                        } else {
                            BASE
                        }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(known, |d| {
                            d.opacity(0.59).child(icon(
                                "check",
                                13.,
                                if role == Some(3) { ROSE } else { BASE },
                            ))
                        })
                        .child(div().min_w_0().truncate().child(full.clone()))
                        .tooltip(move |w, cx| Tooltip::new(full.clone()).build(w, cx))
                        .when(active, |d| {
                            d.cursor_pointer()
                                .hover(|d| d.bg(rgb(0x565e7d)))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.game_action(
                                        json!({"type":"word","index":ix,"token":token}),
                                        cx,
                                    )
                                }))
                        }),
                );
            }
            board = board.child(line)
        }
        d = d.child(board);
        if !items(&s["history"]).is_empty() {
            d = d.child(p.toggle("history", self.tr("Clue history"), cx))
        }
        if p.choices["history"] == true {
            for clue in items(&s["history"]).iter().rev() {
                d = d.child(indicator(
                    format!("{}   ·   {}", text(clue, "text"), number(clue, "count")),
                    TEAM[number(clue, "team").clamp(0, 1) as usize],
                ))
            }
        }
        d
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn ludo_positions_and_offsets() {
        for offset in [0, 13, 26, 39] {
            assert_eq!(super::token_position(offset, 0, 1), super::PATH[offset]);
            for piece in 0..4 {
                for step in -1..57 {
                    let (y, x) = super::token_position(offset, step, piece);
                    assert!(x < 15 && y < 15)
                }
            }
        }
        assert_eq!(super::token_position(13, 56, 3), (6, 7));
        assert_eq!(super::token_position(26, 56, 3), (7, 8));
    }
    #[test]
    fn all_dominoes() {
        let set = (0..28)
            .map(super::double_six)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(set.len(), 28);
        assert!(set.iter().all(|&(a, b)| a <= b && b <= 6));
        assert_eq!(super::double_six(7), (1, 1));
    }
    #[test]
    fn card_art_range() {
        for i in -1..52 {
            assert!(super::card_art(i).is_some())
        }
        assert!(super::card_art(52).is_none());
    }
}
