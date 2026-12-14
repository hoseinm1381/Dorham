//! Server-supplied legal actions cover captures, castling, promotion and
//! Elixer purchases without a second, potentially divergent rules engine.
use super::{arcade::button_for, *};
use std::sync::{Arc, OnceLock};

fn art(piece: &str) -> Option<Arc<Image>> {
    macro_rules! image {
        ($asset:literal) => {{
            static IMAGE: OnceLock<Arc<Image>> = OnceLock::new();
            IMAGE
                .get_or_init(|| {
                    Arc::new(Image::from_bytes(
                        ImageFormat::Svg,
                        include_bytes!(concat!("../../../web/public/chess/", $asset, ".svg"))
                            .to_vec(),
                    ))
                })
                .clone()
        }};
    }
    Some(match piece {
        "p" => image!("BPawn"),
        "P" => image!("WPawn"),
        "n" => image!("BKnight"),
        "N" => image!("WKnight"),
        "b" => image!("BBishop"),
        "B" => image!("WBishop"),
        "r" => image!("BRook"),
        "R" => image!("WRook"),
        "q" => image!("BQueen"),
        "Q" => image!("WQueen"),
        "k" => image!("BKing"),
        "K" => image!("WKing"),
        _ => return None,
    })
}
fn square(id: usize) -> String {
    format!("{}{}", char::from(b'a' + (id % 8) as u8), 8 - id / 8)
}
// Move in the displayed orientation. Legal actions always use the server's
// absolute square indices, even after the player flips the board.
fn navigate(cell: usize, flipped: bool, key: &str, control: bool) -> Option<usize> {
    let orient = |x: usize| if flipped { 63 - x } else { x };
    let shown = orient(cell.min(63));
    let (row, col) = (shown / 8, shown % 8);
    Some(orient(match key {
        "left" => row * 8 + col.saturating_sub(1),
        "right" => row * 8 + (col + 1).min(7),
        "up" => row.saturating_sub(1) * 8 + col,
        "down" => (row + 1).min(7) * 8 + col,
        "home" => {
            if control {
                0
            } else {
                row * 8
            }
        }
        "end" => {
            if control {
                63
            } else {
                row * 8 + 7
            }
        }
        _ => return None,
    }))
}

pub(super) fn clock_warning(v: &Value, me: &str, elapsed: i64) -> Option<String> {
    let turn = v["position"]["turn"].as_u64()?;
    if turn > 1
        || me.is_empty()
        || v["status"] != "playing"
        || number(v, "pausedUntil") != 0
        || v[if turn == 0 { "whiteId" } else { "blackId" }] != me
    {
        return None;
    }
    let ms = v["remaining"][turn as usize]
        .as_i64()?
        .saturating_sub(elapsed);
    (1..=10000)
        .contains(&ms)
        .then(|| format!("chess/{}/{}", text(v, "id"), number(&v["position"], "ply")))
}
fn belongs(action: &Value, p: &Value) -> bool {
    if p["buy"].is_string() {
        return action["buy"] == p["buy"];
    }
    p["selected"].is_number() && action["from"] == p["selected"] && !action["buy"].is_string()
}
fn enabled(v: &Value) -> bool {
    v["status"] == "playing" && number(v, "pausedUntil") == 0 && !items(&v["actions"]).is_empty()
}
fn piece_name(key: &str) -> &'static str {
    match key {
        "p" => "Pawn",
        "n" => "Knight",
        "b" => "Bishop",
        "r" => "Rook",
        "q" => "Queen",
        "k" => "King",
        _ => "",
    }
}
fn piece_img(key: &str, dark: bool, size: f32) -> Div {
    let code = if dark {
        key.to_ascii_lowercase()
    } else {
        key.to_ascii_uppercase()
    };
    let mut d = div().size(px(size)).flex_none();
    if let Some(im) = art(&code) {
        d = d.child(img(im).size_full().object_fit(ObjectFit::Contain))
    }
    d
}
fn move_hint(v: &Value, c: &Value) -> String {
    if v["status"] == "pending" {
        return "Waiting for a second player".into();
    }
    if v["status"] == "finished" {
        return "Final position".into();
    }
    if number(v, "pausedUntil") > 0 {
        return "Clocks paused".into();
    }
    let side = if v["position"]["turn"] == 0 {
        "White"
    } else {
        "Black"
    };
    if !enabled(v) {
        return format!("{side} to move");
    }
    if c["promotion"].is_array() {
        return "Promote your pawn".into();
    }
    if let Some(piece) = c["buy"].as_str() {
        return format!(
            "Choose a square for your {}",
            piece_name(piece).to_lowercase()
        );
    }
    if let Some(id) = c["selected"].as_u64() {
        return format!("Move from {}", square(id as usize));
    }
    "Your turn".into()
}
impl Desktop {
    pub(crate) fn activity_shortcut(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if self.panel.kind != "activity-game"
            || self.chat.browse.page.is_some()
            || self.rt.prompt.is_some()
            || self.picker_open()
            || self.files.viewer.is_some()
            || self.files.open
            || !self.access.codes.is_empty()
        {
            return false;
        }
        let stroke = &ev.keystroke;
        let key = stroke.key.as_str();
        let ctrl = stroke.modifiers.control;
        if stroke.modifiers.alt
            || stroke.modifiers.platform
            || stroke.modifiers.shift
            || (ctrl && !matches!(key, "home" | "end"))
        {
            return false;
        }
        if key == "escape" && self.panel.choices["confirm-clear"].is_object() {
            self.panel.choices["confirm-clear"] = Value::Null;
            cx.notify();
            return true;
        }
        if self.panel.target["game"] != "chess"
            || !self.activity_in_room()
            || self.activity.confirmed
            || !self.panel.data["position"]["board"].is_array()
        {
            return false;
        }
        let p = &mut self.panel;
        let c = &mut p.choices;
        let actions = items(&p.data["actions"]);
        let flipped = c["flipped"] == true;
        let cursor = c["cursor"]
            .as_u64()
            .or_else(|| c["selected"].as_u64())
            .or_else(|| actions.iter().find_map(|a| a["from"].as_u64()))
            .unwrap_or(if flipped { 63 } else { 0 })
            .min(63) as usize;
        if key == "escape" {
            if c["promotion"].is_null() && c["selected"].is_null() && c["buy"].is_null() {
                return false;
            }
            for name in ["promotion", "selected", "buy"] {
                c[name] = Value::Null;
            }
        } else if c["promotion"].is_array() {
            if !matches!(key, "q" | "n" | "b" | "r") {
                return false;
            }
            if !ev.is_held
                && !p.busy
                && enabled(&p.data)
                && let Some(mv) = items(&c["promotion"])
                    .iter()
                    .find(|a| a["promotion"] == key && actions.contains(a))
                    .cloned()
            {
                self.game_action(mv, cx);
            }
        } else if let Some(to) = navigate(cursor, flipped, key, ctrl) {
            c["cursor"] = json!(to);
        } else if matches!(key, "space" | " " | "enter") {
            if !ev.is_held {
                c["cursor"] = json!(cursor);
                self.chess_click(cursor, cx);
            }
        } else if matches!(key, "q" | "n" | "b" | "r" | "p")
            && !p.busy
            && enabled(&p.data)
            && let Some(to) = actions
                .iter()
                .find(|a| a["buy"] == key)
                .and_then(|a| a["to"].as_u64())
        {
            c["selected"] = Value::Null;
            c["buy"] = json!(key);
            c["cursor"] = json!(to);
        } else {
            return false;
        }
        cx.notify();
        true
    }

    fn chess_click(&mut self, cell: usize, cx: &mut Context<Self>) {
        if !self.activity_in_room() || self.panel.busy || !enabled(&self.panel.data) {
            return;
        }
        let p = &mut self.panel;
        if p.choices["promotion"].is_array() {
            return;
        }
        let legal = items(&p.data["actions"]);
        let next = legal
            .iter()
            .filter(|a| a["to"] == cell && belongs(a, &p.choices))
            .cloned()
            .collect::<Vec<_>>();
        if next.len() > 1 {
            p.choices["promotion"] = Value::Array(next);
        } else if let Some(mv) = next.into_iter().next() {
            self.game_action(mv, cx);
            return;
        } else {
            let selected = legal.iter().any(|a| a["from"] == cell) && p.choices["selected"] != cell;
            p.choices["buy"] = Value::Null;
            p.choices["selected"] = if selected { json!(cell) } else { Value::Null };
        }
        cx.notify();
    }
    fn chess_grid(&self, size: f32, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let v = &p.data;
        let pos = &v["position"];
        let last = &pos["last"];
        let choices = &p.choices;
        let flip = choices["flipped"] == true;
        let legal = items(&v["actions"]);
        let moving =
            enabled(v) && !p.busy && !choices["promotion"].is_array() && self.activity_in_room();
        let mut board = column()
            .gap_0()
            .flex_none()
            .rounded_lg()
            .overflow_hidden()
            .size(px(8. * size))
            .bg(rgb(0x413b69));
        for rank in 0..8 {
            let mut line = row().gap_0().h(px(size)).flex_none();
            for file in 0..8 {
                let ix: usize = rank * 8 + file;
                let id = if flip { 63 - ix } else { ix };
                let light = (rank + file) % 2 == 0;
                let piece = pos["board"][id].as_str().unwrap_or_default();
                let selected = choices["selected"] == id;
                let here = legal.iter().any(|a| a["from"] == id);
                let target = legal.iter().any(|a| a["to"] == id && belongs(a, choices));
                let check = v["check"] == true && piece == if pos["turn"] == 0 { "K" } else { "k" };
                let highlight = last["from"] == id || last["to"] == id;
                let bg = if check {
                    0xf66c72
                } else if selected {
                    0xe2ba55
                } else if highlight {
                    if light { 0xd6da83 } else { 0xa8b457 }
                } else if light {
                    0xe7ddc9
                } else {
                    0x756693
                };
                let ink = if light || selected || highlight {
                    0x584974
                } else {
                    0xede4f6
                };
                let hint = if piece.is_empty() {
                    square(id)
                } else {
                    format!(
                        "{}  ·  {}",
                        square(id),
                        piece_name(&piece.to_ascii_lowercase())
                    )
                };
                let mut cell = row()
                    .id(("chess-square", id))
                    .relative()
                    .size(px(size))
                    .justify_center()
                    .flex_none()
                    .bg(rgb(bg))
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx));
                if let Some(im) = art(piece) {
                    cell = cell.child(img(im).size(px(size * 0.88)).object_fit(ObjectFit::Contain));
                }
                if target {
                    cell = cell.child(if piece.is_empty() {
                        div()
                            .absolute()
                            .rounded_full()
                            .bg(rgba(0x16353792))
                            .size(px(size * 0.27))
                    } else {
                        div()
                            .absolute()
                            .inset_0()
                            .border_4()
                            .border_color(rgb(0xc95c60))
                            .rounded_full()
                    })
                }
                if file == 0 {
                    cell = cell.child(
                        div()
                            .absolute()
                            .left(px(2.))
                            .top_0()
                            .text_size(px(9.))
                            .text_color(rgb(ink))
                            .child((8 - id / 8).to_string()),
                    )
                }
                if rank == 7 {
                    cell = cell.child(
                        div()
                            .absolute()
                            .right(px(2.))
                            .bottom_0()
                            .text_size(px(9.))
                            .text_color(rgb(ink))
                            .child(char::from(b'a' + (id % 8) as u8).to_string()),
                    )
                }
                if moving {
                    cell = cell
                        .when(here || target, |d| {
                            d.cursor_pointer().hover(|d| d.bg(rgb(0x99ccaa)))
                        })
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.panel.choices["cursor"] = Value::Null;
                            v.chess_click(id, cx)
                        }));
                }
                if choices["cursor"] == id {
                    cell = cell.child(
                        div()
                            .absolute()
                            .inset_0()
                            .border_2()
                            .border_color(rgb(0x151739))
                            .child(div().size_full().border_2().border_color(rgb(0x79faff))),
                    );
                }
                line = line.child(cell)
            }
            board = board.child(line)
        }
        board
    }
    fn chess_clocks(&self) -> Div {
        let v = &self.panel.data;
        let turn = number(&v["position"], "turn");
        let elixer = v["position"]["mode"] == "elixer";
        let running = v["status"] == "playing" && number(v, "pausedUntil") == 0;
        let elapsed = self
            .activity
            .received
            .map_or(0, |t| t.elapsed().as_millis() as i64);
        let mut clocks = column().gap_1();
        for color in [0, 1] {
            let name = text(v, if color == 0 { "whiteName" } else { "blackName" });
            let active = running && turn == color;
            let ms =
                (num(&v["remaining"][color as usize]) - if active { elapsed } else { 0 }).max(0);
            let coins = num(&v["position"]["coins"][color as usize]);
            clocks = clocks.child(
                row()
                    .bg(rgb(if active { 0x343a57 } else { WELL }))
                    .rounded_md()
                    .py_2()
                    .px_2()
                    .child(
                        div()
                            .size(px(13.))
                            .rounded_full()
                            .bg(rgb(if color == 0 { 0xf6f2e9 } else { 0x0c0d15 }))
                            .border_1()
                            .border_color(rgb(0xafa9c9)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(if name.is_empty() {
                                self.tr("Open seat").into()
                            } else {
                                name.to_owned()
                            }),
                    )
                    .when(elixer, |d| {
                        d.child(label(format!("{coins} ◈")).text_color(rgb(GOLD)))
                    })
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(if ms <= 20000 && active {
                                ROSE
                            } else if active {
                                MINT
                            } else {
                                0xbcbfd0
                            }))
                            .child(pretty_time(ms + 999)),
                    ),
            );
        }
        clocks
    }
    pub(super) fn chess_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        if let Some(focus) = &p.menu_focus {
            d = d.track_focus(focus);
        }
        let v = &p.data;
        if !v["position"]["board"].is_array() {
            return d;
        }
        let me = &self.snapshot.me.id;
        let dark = v["blackId"] == *me;
        let seated = dark || v["whiteId"] == *me;
        let playing = seated && v["status"] == "playing" && number(v, "pausedUntil") == 0;
        let elixer = v["position"]["mode"] == "elixer";
        let mut side = column()
            .gap_2()
            .min_w_0()
            .flex_1()
            .child(self.chess_clocks());
        let banner = row()
            .flex_wrap()
            .child(indicator(
                move_hint(v, &p.choices),
                if enabled(v) { MINT } else { VIOLET },
            ))
            .when(v["check"] == true, |d| {
                d.child(indicator(self.tr("Check"), ROSE))
            })
            .child(div().flex_1())
            .child(label(format!(
                "{}  ·  {} + {}",
                if elixer {
                    "Elixer"
                } else {
                    self.tr("Standard")
                },
                v["minutes"],
                v["increment"]
            )))
            .child(
                control("flip", "arrow-down-up", self.tr("Flip board"), false).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.panel.choices["flipped"] = json!(v.panel.choices["flipped"] != true);
                        cx.notify()
                    }),
                ),
            );
        d = d.child(banner);
        if p.choices["help"] == true || p.choices["cursor"].is_number() {
            d = d.child(muted(
                self.tr("Arrows to move · Enter to select · Esc to cancel"),
            ));
            if elixer && seated {
                d = d.child(muted(self.tr("Buy a piece with P, N, B, R or Q.")));
            }
        }
        if p.choices["promotion"].is_array() {
            let mut choices = row().flex_wrap().child(label(self.tr("Promote your pawn")));
            for (ix, mv) in items(&p.choices["promotion"]).iter().cloned().enumerate() {
                let key = text(&mv, "promotion");
                choices = choices.child(
                    row()
                        .id(("promote", ix))
                        .cursor_pointer()
                        .bg(rgb(WELL))
                        .rounded_lg()
                        .p_1()
                        .hover(|d| d.bg(rgb(0x4b5066)))
                        .child(piece_img(key, dark, 28.))
                        .child(format!(
                            "{} · {}",
                            self.tr(piece_name(key)),
                            key.to_ascii_uppercase()
                        ))
                        .on_click(cx.listener(move |v, _, _, cx| v.game_action(mv.clone(), cx))),
                );
            }
            choices = choices.child(
                control("cancel-promo", "x", "Cancel promotion", false).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.panel.choices["promotion"] = Value::Null;
                        cx.notify()
                    },
                )),
            );
            d = d.child(choices)
        } else if elixer && seated {
            let mut buy = row().flex_wrap().gap_1();
            for (key, cost) in [("p", 1), ("n", 3), ("b", 3), ("r", 5), ("q", 9)] {
                let allowed =
                    enabled(v) && !p.busy && items(&v["actions"]).iter().any(|a| a["buy"] == key);
                let selected = p.choices["buy"] == key;
                buy = buy.child(
                    row()
                        .id(format!("buy-{key}"))
                        .p_1()
                        .gap_1()
                        .rounded_md()
                        .bg(rgb(if selected { 0x6a60c0 } else { 0x303443 }))
                        .child(piece_img(key, dark, 26.))
                        .child(label(format!("{cost}")).text_color(rgb(GOLD)))
                        .tooltip(move |w, cx| Tooltip::new(piece_name(key)).build(w, cx))
                        .when(!allowed, |d| d.opacity(0.42))
                        .when(allowed, |d| {
                            d.cursor_pointer()
                                .hover(|d| d.bg(rgb(0x484c67)))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.panel.choices["buy"] =
                                        if selected { Value::Null } else { json!(key) };
                                    v.panel.choices["selected"] = Value::Null;
                                    cx.notify()
                                }))
                        }),
                );
            }
            side = side.child(label("BUY A PIECE")).child(buy)
        }
        if playing && v["blackId"].as_str().is_some_and(|id| !id.is_empty()) {
            if v["drawBy"].is_null() {
                side = side.child(button_for(
                    "offer-draw",
                    self.tr("Offer draw"),
                    "offerDraw",
                    false,
                    cx,
                ));
            } else if v["drawBy"] == *me {
                side = side.child(muted("Draw offered"))
            } else {
                side = side.child(
                    row()
                        .flex_wrap()
                        .child(button_for(
                            "accept-draw",
                            self.tr("Accept draw"),
                            "acceptDraw",
                            true,
                            cx,
                        ))
                        .child(button_for(
                            "decline-draw",
                            self.tr("Decline"),
                            "declineDraw",
                            false,
                            cx,
                        )),
                )
            }
        }
        if playing && v["canClaimDraw"] == true && enabled(v) {
            side = side.child(button_for(
                "claim",
                self.tr("Claim draw"),
                "claimDraw",
                true,
                cx,
            ))
        }
        let log = items(&v["log"]);
        if !log.is_empty() {
            let mut moves = column()
                .gap_1()
                .id("chess-log")
                .max_h(px(138.))
                .overflow_y_scroll();
            for (id, mv) in log.chunks(2).enumerate().rev() {
                moves = moves.child(
                    row()
                        .flex_none()
                        .child(label(format!("{}.", id + 1)))
                        .children(
                            mv.iter()
                                .filter_map(|m| m.as_str())
                                .map(|s| div().flex_1().truncate().text_sm().child(s.to_owned())),
                        ),
                )
            }
            side = side.child(label("MOVES")).child(moves)
        }
        let side_by_side = self.viewport.width >= px(657.);
        let width =
            (f32::from(self.viewport.width) - if side_by_side { 325. } else { 90. }).min(488.);
        let unit = ((f32::from(self.viewport.height) - 204.)
            .clamp(256., 488.)
            .min(width)
            / 8.)
            .floor()
            .max(28.);
        let grid = self.chess_grid(unit, cx);
        if side_by_side {
            d.child(
                row()
                    .items_start()
                    .flex_none()
                    .gap_3()
                    .child(grid)
                    .child(side),
            )
        } else {
            d.child(
                column()
                    .child(row().justify_center().child(grid))
                    .child(side.flex_none()),
            )
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn board_keys_follow_the_display_and_stop_at_edges() {
        use super::navigate;
        for flipped in [false, true] {
            for cell in 0..64 {
                for key in ["up", "down", "left", "right", "home", "end"] {
                    let to = navigate(cell, flipped, key, false).unwrap();
                    assert!(to < 64);
                    assert_eq!(navigate(63 - cell, !flipped, key, false), Some(63 - to));
                    if !matches!(key, "up" | "down") {
                        assert_eq!(to / 8, cell / 8);
                    }
                }
            }
        }
        assert_eq!(navigate(0, false, "left", false), Some(0));
        assert_eq!(navigate(25, true, "up", false), Some(33));
        assert_eq!(navigate(25, true, "home", true), Some(63));
        assert_eq!(navigate(25, false, "end", true), Some(63));
    }
    #[test]
    fn chess_clock_warns_only_the_active_player_once_per_ply() {
        let mut v = json!({"id":"game","status":"playing","whiteId":"a","blackId":"b","position":{"turn":1,"ply":3},"remaining":[5000,11000]});
        assert!(super::clock_warning(&v, "a", 2000).is_none());
        assert!(super::clock_warning(&v, "b", 999).is_none());
        let cue = super::clock_warning(&v, "b", 1000).unwrap();
        assert_eq!(super::clock_warning(&v, "b", 10001), Some(cue.clone()));
        assert!(super::clock_warning(&v, "b", 11000).is_none());
        v["position"]["ply"] = json!(5);
        assert_ne!(super::clock_warning(&v, "b", 1000), Some(cue));
        v["pausedUntil"] = json!(20);
        assert!(super::clock_warning(&v, "b", 1000).is_none());
    }
    use super::{art, belongs, json, square};
    #[test]
    fn mapping_and_purchases() {
        assert_eq!(square(0), "a8");
        assert_eq!(square(63), "h1");
        for s in ["k", "q", "r", "b", "n", "p", "K", "Q", "R", "B", "N", "P"] {
            assert!(art(s).is_some())
        }
        assert!(art("x").is_none());
        assert!(!belongs(&json!({"buy":"q","to":3}), &json!({"selected":0})));
        assert!(belongs(&json!({"from":0,"to":3}), &json!({"selected":0})));
    }
}
