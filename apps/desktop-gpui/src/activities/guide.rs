//! Native counterpart to web/game-experience.tsx, including its locale keys.
use super::*;

pub(super) struct Guide {
    pub tag: &'static str,
    pub goal: &'static str,
    pub steps: &'static [&'static str],
}

fn details(key: &str) -> Option<Guide> {
    Some(match key {
        "chess" => Guide {
            tag: "Strategy",
            goal: "Protect your king and checkmate your opponent.",
            steps: &[
                "Choose Standard for familiar chess, or Elixer to buy pieces with coins.",
                "Select a piece, then a marked square. Elixer purchases go on your home two ranks.",
                "Human-match clocks start when someone takes the open seat. Closing the viewer keeps your match and voice connected.",
            ],
        },
        "poker" => Guide {
            tag: "Cards",
            goal: "Win the pot with the best five-card hand, or make everyone else fold.",
            steps: &[
                "Your two cards are private. Combine them with the five community cards.",
                "Call matches the current bet. Raise to is your total bet for this street.",
                "The host deals the next hand. New players can take a seat between hands.",
            ],
        },
        "domino" => Guide {
            tag: "Strategy",
            goal: "Empty your hand or finish with the fewest pips. First to 100 points wins.",
            steps: &[
                "Select a highlighted tile, then choose the left or right end.",
                "The highest double opens. Draw until you can play, or pass in Block mode.",
                "A blocked round awards the other hands’ pips to the sole lowest hand.",
            ],
        },
        "telephone" => Guide {
            tag: "Party",
            goal: "Turn a sentence into drawings and guesses, then discover what changed.",
            steps: &[
                "Everyone writes a funny sentence in private.",
                "Draw the sentence you receive, then describe the next drawing. Submit before time runs out.",
                "At the end, browse each album together. There are no winners or points.",
            ],
        },
        "drawing" => Guide {
            tag: "Drawing",
            goal: "Draw a secret word while your friends race to guess it.",
            steps: &[
                "The drawer sees the word. Everyone else types guesses below the canvas.",
                "Faster correct guesses earn more points. The drawer earns points for each correct guess.",
                "Use the eraser or Undo to fix a drawing. Keep the word secret in voice chat.",
            ],
        },
        "words" => Guide {
            tag: "Teams",
            goal: "Help your team find all its words without choosing the danger word.",
            steps: &[
                "Seats alternate teams. The first player in each team is captain and sees the secret key.",
                "The captain gives one word and a number. Teammates get that number plus one guesses.",
                "A neutral or opposing word ends the turn. The danger word immediately loses.",
            ],
        },
        "ludo" => Guide {
            tag: "Strategy",
            goal: "Race all four tokens into your home lane before the other players.",
            steps: &[
                "Roll a six to bring a token out. Select a highlighted token or its button above the board.",
                "Six grants another roll. Three consecutive sixes lose the turn. Stars are safe from capture.",
                "Land on an opponent to send it home. You need an exact roll to finish.",
            ],
        },
        "four" => Guide {
            tag: "Quick play",
            goal: "Connect four counters horizontally, vertically, or diagonally.",
            steps: &[
                "Choose a column. Your counter falls to the lowest empty space.",
                "Block your opponent’s lines while building your own.",
                "A full board without four in a row is a draw.",
            ],
        },
        "rps" => Guide {
            tag: "Party",
            goal: "Score a point for each other hand yours beats.",
            steps: &[
                "Choose rock, paper, or scissors in secret.",
                "Rock beats scissors, scissors beat paper, and paper beats rock.",
                "The highest score after five rounds wins.",
            ],
        },
        "high-low" => Guide {
            tag: "Cards",
            goal: "Predict the next card’s rank.",
            steps: &[
                "Everyone sees the same starting card. Ace is low and king is high.",
                "Choose Higher or Lower. The two ranks always differ.",
                "Each correct guess earns a point. Play five rounds.",
            ],
        },
        "target-dice" => Guide {
            tag: "Quick play",
            goal: "Get as close to 12 as you can without going over.",
            steps: &[
                "Everyone starts with the same two dice.",
                "Bank that total or roll one more die just for you.",
                "The closest valid totals earn one point each. Play five rounds.",
            ],
        },
        "odd-one" => Guide {
            tag: "Quick play",
            goal: "Pick the only symbol that differs from the rest.",
            steps: &[
                "Tap or click the odd tile before time runs out.",
                "Every correct choice earns a point. Play five rounds.",
            ],
        },
        "color-sequence" => Guide {
            tag: "Memory",
            goal: "Remember the colors and numbers in order.",
            steps: &[
                "Watch the pattern before it disappears.",
                "Tap the numbered colors in the same order, then submit.",
                "Each correct sequence earns a point. The pattern gets longer over five rounds.",
            ],
        },
        "memory-match" => Guide {
            tag: "Memory",
            goal: "Find the most matching pairs.",
            steps: &[
                "On your turn, flip two cards. Matching cards stay open and earn one point.",
                "Remember the symbols when cards turn back over. The turn passes after each try.",
            ],
        },
        "number-hunt" => Guide {
            tag: "Quick play",
            goal: "Be the first to guess the secret number.",
            steps: &[
                "Take turns guessing a number from 1 to 50.",
                "Use the higher or lower clue and the updated range to choose your next guess.",
            ],
        },
        "treasure-grid" => Guide {
            tag: "Strategy",
            goal: "Dig up the most gems on a shared board.",
            steps: &[
                "On your turn, dig one unopened square. Each gem is worth one point.",
                "A number counts gems in the eight surrounding squares, including gems already found.",
                "The game ends when all five gems have been found.",
            ],
        },
        _ => return None,
    })
}

fn clock_info(v: &Value) -> (&'static str, i64) {
    if number(v, "pausedUntil") > 0 {
        return ("Time to reconnect", 30);
    }
    if v["status"] == "waiting" {
        return ("Lobby closes in", 600);
    }
    let kind = text(v, "kind");
    let phase = text(&v["state"], "phase");
    if phase == "between" {
        return (
            if kind == "poker" {
                "Time to deal the next hand"
            } else {
                "Time to start the next round"
            },
            300,
        );
    }
    let seconds = number(&v["settings"], "seconds").max(1);
    match kind {
        "drawing" if phase == "reveal" => ("Next drawing in", 5),
        "drawing" | "telephone" => ("Round time remaining", seconds),
        "words" if phase == "clue" => ("Clue time remaining", seconds),
        "words" => ("Guess time remaining", seconds),
        "poker" => ("Turn time remaining", 30),
        _ => match phase {
            "quick-watch" => ("Memorize the sequence", 6),
            "quick-pair" => ("Pair reveal", 2),
            "quick-reveal" => ("Next round in", 5),
            "quick-pick" => ("Round time remaining", 20),
            "quick-turn" => ("Turn time remaining", 20),
            _ => ("Turn time remaining", 60),
        },
    }
}
pub(super) fn my_action(v: &Value) -> bool {
    let Some(me) = v["self"].as_i64().filter(|n| *n >= 0) else {
        return false;
    };
    if v["status"] != "playing" || number(v, "pausedUntil") != 0 {
        return false;
    }
    let s = &v["state"];
    let phase = text(s, "phase");
    if phase == "between" {
        return v["hostId"].is_string() && v["seats"][me as usize]["id"] == v["hostId"];
    }
    match text(v, "kind") {
        "telephone" => s["submitted"] != true,
        "drawing" => {
            phase == "drawing" && (s["drawer"] == me || !items(&s["guessed"]).contains(&v["self"]))
        }
        "words" => {
            s["team"] == me % 2
                && if phase == "clue" {
                    s["captains"][(me % 2) as usize] == me
                } else {
                    !items(&s["captains"]).contains(&v["self"])
                }
        }
        _ if phase == "quick-pick" => s["submitted"][me as usize] != true,
        _ if phase.starts_with("quick-") => phase == "quick-turn" && s["turn"] == me,
        _ => s["turn"] == me,
    }
}
pub(super) fn urgent(v: &Value, remaining: i64) -> bool {
    let seconds = (remaining + 999) / 1000;
    seconds > 0 && seconds <= 10.min(clock_info(v).1 / 3)
}
impl Desktop {
    pub(super) fn guide_panel(&self, key: &str) -> Div {
        let Some(info) = details(key) else {
            return div();
        };
        let mut d = pane().gap_2().child(
            row().child(indicator(self.tr(info.tag), VIOLET)).child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.tr(info.goal)),
            ),
        );
        for (i, &step) in info.steps.iter().enumerate() {
            let translated = if key == "ludo"
                && self.snapshot.me.language.as_deref() == Some("fa-IR")
            {
                match i {
                    0 => {
                        "برای بیرون آوردن مهره شش بیاورید. مهرهٔ مشخص‌شده یا دکمهٔ آن در بالای صفحه را انتخاب کنید."
                    }
                    1 => {
                        "با شش دوباره تاس می‌اندازید. سه شش پیاپی نوبتتان را می‌سوزاند. ستاره‌ها امن هستند."
                    }
                    _ => self.tr(step),
                }
            } else {
                self.tr(step)
            };
            d = d.child(
                row()
                    .items_start()
                    .child(
                        label(format!("{}.", i + 1))
                            .text_color(rgb(VIOLET))
                            .w(px(16.)),
                    )
                    .child(muted(translated).flex_1()),
            );
        }
        d
    }
    pub(super) fn game_countdown(&self, remain: i64) -> Div {
        let v = &self.panel.data;
        let (key, duration) = clock_info(v);
        let fraction = (remain as f32 / (duration as f32 * 1000.)).clamp(0., 1.);
        let color = if urgent(v, remain) {
            ROSE
        } else if my_action(v) {
            MINT
        } else {
            VIOLET
        };
        row()
            .flex_none()
            .min_w_0()
            .child(label(self.tr(key)).truncate())
            .child(
                div()
                    .flex_1()
                    .rounded_full()
                    .bg(rgb(0x383c49))
                    .h(px(4.))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .w(relative(fraction))
                            .bg(rgb(color)),
                    ),
            )
            .child(
                label(pretty_time(remain + 999))
                    .text_color(rgb(color))
                    .font_weight(FontWeight::BOLD),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{arcade, details, json, my_action, urgent};
    #[test]
    fn native_guides_cover_the_entire_catalog() {
        for g in arcade::GAMES {
            let info = details(g.key).unwrap();
            assert!(info.steps.len() >= 2 && !info.goal.is_empty());
        }
    }
    #[test]
    fn a_deadline_warns_only_people_who_can_act() {
        let mut r = json!({"status":"playing","kind":"rps","self":1,"state":{"phase":"quick-pick","submitted":[false,false]}});
        assert!(my_action(&r) && urgent(&r, 6000));
        assert!(!urgent(&r, 7000));
        r["state"]["submitted"][1] = json!(true);
        assert!(!my_action(&r));
        r["state"]["phase"] = json!("quick-watch");
        r["self"] = json!(0);
        assert!(!my_action(&r));
        let mut words = json!({"status":"playing","kind":"words","self":0,"state":{"phase":"clue","captains":[0,1],"team":0}});
        assert!(my_action(&words));
        words["state"]["phase"] = json!("guess");
        assert!(!my_action(&words));
        words["self"] = json!(2);
        assert!(my_action(&words));
        words["pausedUntil"] = json!(4000);
        assert!(!my_action(&words));
    }
}
