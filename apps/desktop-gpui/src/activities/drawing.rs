//! Shared whiteboard for Draw & Guess and each private Telephone page.
//! Draw during slow requests. A bounded FIFO serializes the strokes and a
//! phase token prevents a delayed reply spilling ink into the next page.
use super::arcade::move_button;
use super::*;
use std::cell::Cell;
use std::rc::Rc;

const PALETTE: [(&str, &str, u32); 8] = [
    ("#20232b", "Black", 0x20232b),
    ("#ffffff", "Eraser", 0xffffff),
    ("#e45b63", "Red", 0xe45b63),
    ("#4a86e8", "Blue", 0x4a86e8),
    ("#43a477", "Green", 0x43a477),
    ("#ecc64c", "Yellow", 0xecc64c),
    ("#9a69d5", "Purple", 0x9a69d5),
    ("#e78e48", "Orange", 0xe78e48),
];
const MAX_POINTS: usize = 1000;
const MAX_STROKES: usize = 160;
const MAX_SEGMENT: usize = 100;

#[derive(Default)]
pub(super) struct Sketch {
    points: Vec<[i64; 2]>,
    queue: VecDeque<Value>,
    continued: bool,
}
impl Sketch {
    pub(super) fn empty(&self) -> bool {
        self.points.is_empty() && self.queue.is_empty()
    }
    fn finish(&mut self, c: &Value, token: &Value, continuing: bool) {
        let Some(last) = self.points.last().copied() else {
            return;
        };
        if !self.continued || self.points.len() > 1 {
            self.queue.push_back(json!({"type":"stroke","token":token,"stroke":{"color":c["ink"],"width":c["brush"],"points":self.points}}))
        }
        self.points.clear();
        self.continued = continuing;
        if continuing {
            self.points.push(last)
        }
    }
}
fn local_point(bounds: Bounds<Pixels>, p: Point<Pixels>) -> [i64; 2] {
    let unit = |v: Pixels, range: Pixels| {
        ((f32::from(v) / f32::from(range).max(1.0)) * 1000.)
            .round()
            .clamp(0., 1000.) as i64
    };
    [
        unit(p.x - bounds.origin.x, bounds.size.width),
        unit(p.y - bounds.origin.y, bounds.size.height),
    ]
}
fn render_stroke(stroke: &Value, b: Bounds<Pixels>, w: &mut Window) {
    let Some(&(_, _, color)) = PALETTE.iter().find(|t| t.0 == text(stroke, "color")) else {
        return;
    };
    let width =
        (number(stroke, "width").clamp(3, 14) as f32 * f32::from(b.size.width) / 1000.).max(1.);
    let mut points = items(&stroke["points"]).iter().take(MAX_SEGMENT).map(|p| {
        point(
            b.origin.x + b.size.width * (num(&p[0]).clamp(0, 1000) as f32 / 1000.),
            b.origin.y + b.size.height * (num(&p[1]).clamp(0, 1000) as f32 / 1000.),
        )
    });
    let Some(first) = points.next() else { return };
    let radius = px(width / 2.);
    let dot = |w: &mut Window, p: Point<Pixels>| {
        w.paint_quad(
            gpui::fill(
                Bounds::new(
                    point(p.x - radius, p.y - radius),
                    size(px(width), px(width)),
                ),
                rgb(color),
            )
            .corner_radii(radius),
        )
    };
    dot(w, first);
    let mut path = gpui::PathBuilder::stroke(px(width));
    path.move_to(first);
    let mut last = first;
    for p in points {
        path.line_to(p);
        last = p
    }
    if last != first || items(&stroke["points"]).len() > 2 {
        if let Ok(path) = path.build() {
            w.paint_path(path, rgb(color))
        }
        dot(w, last)
    }
}
fn is_artist(v: &Value) -> bool {
    let s = &v["state"];
    v["status"] == "playing"
        && number(v, "pausedUntil") == 0
        && v["self"].as_i64().is_some_and(|seat| seat >= 0)
        && (v["kind"] == "drawing" && s["phase"] == "drawing" && v["self"] == s["drawer"]
            || v["kind"] == "telephone" && s["phase"] == "draw" && s["submitted"] != true)
}
fn clear_request(v: &Value) -> Option<Value> {
    let token = &v["state"]["token"];
    (is_artist(v) && !token.is_null() && number(&v["state"]["picture"], "points") > 0)
        .then(|| json!({"token":token,"revision":v["revision"]}))
}
impl Desktop {
    fn request_clear(&mut self, request: &Value, confirm: bool, cx: &mut Context<Self>) {
        let current = clear_request(&self.panel.data);
        if self.play_allowed() && self.activity.scratch.empty() && current.as_ref() == Some(request)
        {
            if confirm && self.panel.choices["confirm-clear"] == *request {
                self.panel.choices["confirm-clear"] = Value::Null;
                self.game_action(json!({"type":"clear","token":request["token"]}), cx);
            } else if !confirm {
                self.panel.choices["confirm-clear"] = request.clone();
            }
        }
        cx.notify();
    }
    fn queued_paint(&self) -> impl Iterator<Item = &Value> {
        let sending = self.activity.pending.as_ref().map(|(_, _, b)| &b["action"]);
        sending
            .into_iter()
            .chain(self.activity.scratch.queue.iter())
            .filter(|action| {
                action["type"] == "stroke" && action["token"] == self.panel.data["state"]["token"]
            })
            .map(|a| &a["stroke"])
    }
    fn ink_total(&self) -> (usize, usize) {
        let picture = &self.panel.data["state"]["picture"];
        let current = number(picture, "points").max(0) as usize;
        self.queued_paint().fold(
            (
                current + self.activity.scratch.points.len(),
                items(&picture["strokes"]).len(),
            ),
            |(n, k), s| (n + items(&s["points"]).len(), k + 1),
        )
    }
    fn paint_at(&mut self, point: [i64; 2], begin: bool, cx: &mut Context<Self>) {
        if begin {
            self.panel.choices["confirm-clear"] = Value::Null;
        }
        if !self.activity_in_room() || !is_artist(&self.panel.data) {
            return;
        }
        let (points, strokes) = self.ink_total();
        if points >= MAX_POINTS || strokes >= MAX_STROKES {
            self.paint_end(cx);
            return;
        }
        let sketch = &mut self.activity.scratch;
        if begin {
            sketch.points.clear();
            sketch.continued = false
        } else if let Some([x, y]) = sketch.points.last().copied() {
            if (point[0] - x).pow(2) + (point[1] - y).pow(2) < 16 {
                return;
            }
        } else {
            return;
        }
        sketch.points.push(point);
        if sketch.points.len() >= MAX_SEGMENT {
            sketch.finish(
                &self.panel.choices,
                &self.panel.data["state"]["token"],
                points + 1 < MAX_POINTS && strokes + 1 < MAX_STROKES,
            );
            self.next_stroke(cx)
        }
        cx.notify()
    }
    fn paint_end(&mut self, cx: &mut Context<Self>) {
        if self.activity.scratch.points.is_empty() {
            return;
        }
        self.activity.scratch.finish(
            &self.panel.choices,
            &self.panel.data["state"]["token"],
            false,
        );
        self.next_stroke(cx);
        cx.notify()
    }
    pub(super) fn next_stroke(&mut self, cx: &mut Context<Self>) {
        if !self.play_allowed()
            || !is_artist(&self.panel.data)
            || self.activity.pending.is_some()
            || !self.panel.error.is_empty()
        {
            return;
        }
        while let Some(action) = self.activity.scratch.queue.pop_front() {
            if action["token"] == self.panel.data["state"]["token"] {
                self.game_action(action, cx);
                break;
            }
        }
    }
    fn drawing_surface(&self, picture: &Value, edit: bool, cx: &Context<Self>) -> Div {
        let mut lines = items(&picture["strokes"])
            .iter()
            .take(MAX_STROKES)
            .cloned()
            .collect::<Vec<_>>();
        let sketch = &self.activity.scratch;
        if edit {
            lines.extend(self.queued_paint().cloned());
            if !sketch.points.is_empty() {
                lines.push(json!({"color":self.panel.choices["ink"],"width":self.panel.choices["brush"],"points":sketch.points}))
            }
        }
        let width = (f32::from(self.viewport.width) - 98.)
            .min((f32::from(self.viewport.height) - 337.) / 0.7)
            .clamp(245., 610.);
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let before = bounds.clone();
        let down = bounds.clone();
        let stroke_layer = gpui::canvas(
            move |b, _, _| before.set(b),
            move |b, _, w, _| {
                for line in &lines {
                    render_stroke(line, b, w)
                }
            },
        )
        .size_full();
        let surface = div()
            .flex_none()
            .w(px(width))
            .h(px(width * 0.7))
            .max_w_full()
            .bg(rgb(0xffffff))
            .rounded_md()
            .overflow_hidden()
            .child(stroke_layer)
            .when(edit, |d| {
                d.cursor(CursorStyle::Crosshair)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            v.paint_at(local_point(down.get(), e.position), true, cx)
                        }),
                    )
                    .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, _, cx| {
                        if e.pressed_button == Some(MouseButton::Left) {
                            v.paint_at(local_point(bounds.get(), e.position), false, cx)
                        } else {
                            v.paint_end(cx)
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|v, _, _, cx| v.paint_end(cx)),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|v, _, _, cx| v.paint_end(cx)),
                    )
            });
        row().justify_center().flex_none().child(surface)
    }
    fn drawing_tools(&self, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let s = &p.data["state"];
        let (n, k) = self.ink_total();
        let full = n >= MAX_POINTS || k >= MAX_STROKES;
        let mut toolbar = row().flex_wrap().gap_1().flex_none();
        for (i, (code, title, paint)) in PALETTE.into_iter().enumerate() {
            let active = p.choices["ink"] == code;
            toolbar = toolbar.child(
                row()
                    .id(("ink", i))
                    .size(px(28.))
                    .justify_center()
                    .rounded_full()
                    .bg(rgb(paint))
                    .border_2()
                    .border_color(rgb(if active { VIOLET } else { 0x4f556c }))
                    .when(active, |d| {
                        d.child(icon("check", 16., if i == 0 { 0xffffff } else { BASE }))
                    })
                    .when(!active && i == 1, |d| d.child(icon("eraser", 15., BASE)))
                    .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
                    .cursor_pointer()
                    .hover(|d| d.border_color(rgb(0xffffff)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.panel.choices["ink"] = json!(code);
                        cx.notify()
                    })),
            );
        }
        for width in [3usize, 7, 14] {
            let active = p.choices["brush"] == width;
            toolbar = toolbar.child(
                row()
                    .id(("brush", width))
                    .size(px(28.))
                    .justify_center()
                    .rounded_md()
                    .bg(rgb(if active { 0x5d60ac } else { 0x363b4d }))
                    .cursor_pointer()
                    .child(
                        div()
                            .rounded_full()
                            .bg(rgb(0xffffff))
                            .size(px(width as f32)),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.panel.choices["brush"] = json!(width);
                        cx.notify()
                    })),
            );
        }
        let ready = self.play_allowed() && self.activity.scratch.empty() && n > 0;
        toolbar = toolbar
            .child(move_button(
                "undo",
                self.tr("Undo"),
                ready,
                json!({"type":"undo","token":s["token"]}),
                cx,
            ))
            .when_some(clear_request(&p.data).filter(|_| ready), |d, request| {
                if p.choices["confirm-clear"] == request {
                    d.child(label(self.tr("Clear this drawing?")))
                        .child(
                            widgets::danger("confirm-clear", self.tr("Clear drawing")).on_click(
                                cx.listener(move |v, _, _, cx| v.request_clear(&request, true, cx)),
                            ),
                        )
                        .child(chip("cancel-clear", self.tr("Cancel"), false).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.panel.choices["confirm-clear"] = Value::Null;
                                cx.notify()
                            }),
                        ))
                } else {
                    d.child(chip("clear", self.tr("Clear"), false).on_click(
                        cx.listener(move |v, _, _, cx| v.request_clear(&request, false, cx)),
                    ))
                }
            })
            .child(indicator(
                if full {
                    "Page full".into()
                } else {
                    format!("{n} / 1000")
                },
                if full { ROSE } else { VIOLET },
            ));
        toolbar
    }
    fn telephone_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let v = &p.data;
        let s = &v["state"];
        let phase = text(s, "phase");
        if phase == "reveal" {
            let index = p.choices["album"]
                .as_u64()
                .unwrap_or(number(v, "self").max(0) as u64) as usize;
            let mut list = row().flex_wrap().flex_none();
            for (ix, _) in items(&s["albums"]).iter().enumerate() {
                list = list.child(
                    chip(("album", ix), player_name(v, ix as i64), index == ix).on_click(
                        cx.listener(move |v, _, _, cx| {
                            v.panel.choices["album"] = json!(ix);
                            cx.notify()
                        }),
                    ),
                )
            }
            d = d.child(heading(self.tr("The reveal"))).child(list);
            for (ix, entry) in items(&s["albums"][index]).iter().enumerate() {
                let picture = entry["type"] == "picture";
                let title = if ix == 0 {
                    self.tr("Original sentence")
                } else if picture {
                    self.tr("Drawing")
                } else {
                    self.tr("Guess")
                };
                d = d.child(label(format!(
                    "{title}   ·   {}",
                    player_name(v, number(entry, "author"))
                )));
                d = if picture {
                    d.child(self.drawing_surface(&entry["picture"], false, cx))
                } else {
                    d.child(pane().child(text(entry, "text").to_owned()))
                };
            }
            return d;
        }
        d = d.child(
            row()
                .flex_wrap()
                .flex_none()
                .child(indicator(
                    format!("Step {} / {}", number(s, "step") + 1, number(s, "total")),
                    BLUE,
                ))
                .child(indicator(
                    format!(
                        "{} / {} submitted",
                        items(&s["done"]).len(),
                        number(s, "total")
                    ),
                    MINT,
                )),
        );
        if number(v, "self") < 0 {
            return d.child(muted("Prompts and drawings stay private until the reveal."));
        }
        if s["submitted"] == true {
            return d.child(indicator(
                self.tr("Submitted. Waiting for the other players."),
                MINT,
            ));
        }
        let prev = &s["previous"];
        if phase == "draw" {
            let edit = is_artist(v);
            d = d
                .child(label(self.tr("Draw this sentence")))
                .child(pane().child(text(prev, "text").to_owned()));
            if edit {
                d = d.child(self.drawing_tools(cx))
            }
            d = d
                .child(self.drawing_surface(&s["picture"], edit, cx))
                .child(move_button(
                    "send-drawing",
                    if self.ink_total().0 > 0 {
                        self.tr("Submit drawing")
                    } else {
                        self.tr("Submit blank drawing")
                    },
                    self.play_allowed() && self.activity.scratch.empty(),
                    json!({"type":"submit","token":s["token"]}),
                    cx,
                ));
        } else {
            if prev["type"] == "picture" {
                d = d.child(self.drawing_surface(&prev["picture"], false, cx))
            }
            d = d.child(
                row()
                    .items_end()
                    .child(
                        p.input(
                            "guess",
                            if phase == "write" {
                                self.tr("Write a sentence")
                            } else {
                                "Describe the drawing"
                            },
                        )
                        .flex_1(),
                    )
                    .child(p.submit(self.tr("Submit"), cx)),
            );
        }
        d
    }
    pub(super) fn drawing_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let v = &p.data;
        let s = &v["state"];
        if v["kind"] == "telephone" {
            return self.telephone_view(d, cx);
        }
        let edit = is_artist(v);
        let guessed = items(&s["guessed"]).contains(&v["self"]);
        let word = text(s, "word");
        let reveal = s["phase"] != "drawing";
        let hint = if edit {
            format!("Draw {word}")
        } else if reveal || guessed {
            word.to_owned()
        } else {
            format!("{} letters", number(s, "wordLength"))
        };
        d = d.child(
            row()
                .flex_wrap()
                .flex_none()
                .child(indicator(
                    format!(
                        "Round {} / {}",
                        number(s, "round").min(number(s, "total")),
                        number(s, "total")
                    ),
                    VIOLET,
                ))
                .child(indicator(
                    format!("{} is drawing", player_name(v, number(s, "drawer"))),
                    BLUE,
                ))
                .child(heading(hint)),
        );
        if edit {
            d = d.child(self.drawing_tools(cx))
        }
        d = d.child(self.drawing_surface(&s["picture"], edit, cx));
        if guessed {
            d = d.child(indicator("You got it!", MINT))
        } else if !reveal && number(v, "self") >= 0 && v["self"] != s["drawer"] {
            d = d.child(
                row()
                    .items_end()
                    .child(p.input("guess", self.tr("Your guess")).flex_1())
                    .child(p.submit(self.tr("Guess"), cx)),
            )
        }
        for guess in items(&s["guesses"]).iter().rev() {
            let correct = guess["correct"] == true;
            d = d.child(
                row()
                    .flex_none()
                    .child(indicator(
                        player_name(v, number(guess, "seat")),
                        if correct { MINT } else { BLUE },
                    ))
                    .child(div().truncate().min_w_0().flex_1().child(if correct {
                        "Correct!".to_owned()
                    } else {
                        text(guess, "text").to_owned()
                    })),
            );
        }
        d
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn clear_confirmation_is_bound_to_the_current_drawing_and_artist() {
        use serde_json::json;
        let mut v = json!({"status":"playing","self":1,"kind":"drawing","revision":2,
            "state":{"phase":"drawing","drawer":1,"token":"round-1","picture":{"points":8}}});
        let expected = super::clear_request(&v).unwrap();
        v["revision"] = json!(3);
        assert_ne!(super::clear_request(&v).as_ref(), Some(&expected));
        v["state"]["drawer"] = json!(0);
        assert_eq!(super::clear_request(&v), None);
        v["kind"] = json!("telephone");
        v["state"]["phase"] = json!("draw");
        assert!(super::clear_request(&v).is_some());
        v["state"]["submitted"] = json!(true);
        assert_eq!(super::clear_request(&v), None);
    }
    #[test]
    fn segment_joins_and_taps() {
        let mut sketch = super::Sketch::default();
        let token = serde_json::json!("draw-1");
        let c = serde_json::json!({"brush":7,"ink":"#ffffff"});
        sketch.points.push([15, 23]);
        sketch.finish(&c, &token, false);
        assert!(sketch.points.is_empty());
        assert_eq!(
            sketch.queue[0]["stroke"]["points"],
            serde_json::json!([[15, 23]])
        );
        sketch.points = vec![[1, 2], [8, 9]];
        sketch.finish(&c, &token, true);
        assert_eq!(sketch.points, vec![[8, 9]]);
        sketch.finish(&c, &token, false);
        assert_eq!(sketch.queue.len(), 2);
    }
    #[test]
    fn spectator_cannot_draw() {
        assert!(!super::is_artist(
            &serde_json::json!({"kind":"telephone","self":-1,"status":"playing","state":{"phase":"draw"}})
        ));
        assert!(super::is_artist(
            &serde_json::json!({"kind":"drawing","self":1,"status":"playing","state":{"phase":"drawing","drawer":1}})
        ));
    }
}
