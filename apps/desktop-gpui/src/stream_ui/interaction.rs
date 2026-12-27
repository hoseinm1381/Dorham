//! Viewer input is scoped to the main video, never a preview or mini-player.
use super::*;

#[derive(Clone)]
pub(super) struct VideoInput {
    pub(super) focus: FocusHandle,
    clicked_token: Option<String>,
    moved: Option<Instant>,
    wheel: f32,
}

impl VideoInput {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Surface>) -> Self {
        let focus = cx.focus_handle();
        cx.on_blur(&focus, w, |view, _, cx| {
            view.interaction.disarm();
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(w, |view, w, cx| {
            if !w.is_window_active() {
                view.interaction.disarm();
                cx.notify();
            }
        })
        .detach();
        Self {
            focus,
            clicked_token: None,
            moved: None,
            wheel: 0.,
        }
    }

    pub(super) fn disarm(&mut self) {
        self.clicked_token = None;
        self.wheel = 0.;
    }
}

fn wheel_ticks(remainder: &mut f32, delta: ScrollDelta) -> i32 {
    // Accumulate small trackpad events rather than sending one notch per pixel.
    *remainder += f32::from(delta.pixel_delta(px(40.)).y) / 40.;
    let ticks = remainder.trunc();
    *remainder -= ticks;
    (ticks as i32).clamp(-5, 5)
}

impl Surface {
    pub(super) fn keyboard_indicator(&self, w: &Window, cx: &Context<Self>) -> Option<Div> {
        let token = self.interaction.clicked_token.as_deref()?;
        let owner = self.owner.upgrade()?;
        let d = owner.read(cx);
        if !self.interaction.focus.is_focused(w)
            || d.input_blocked_by_local_ui()
            || !d.screens.assist.keyboard(&self.lease)
            || d.screens.assist.token(&self.lease) != Some(token)
        {
            return None;
        }
        let small = self.area.get().size.width < px(560.);
        let fa = d.snapshot.me.language.as_deref() == Some("fa-IR");
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(if small { 47. } else { 10. }))
                .flex()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .items_center()
                        .rounded_full()
                        .px_2()
                        .py_1()
                        .bg(rgba(0x101923e8))
                        .text_size(px(11.))
                        .text_color(rgb(0x9fe6d1))
                        .child(icon("keyboard", 14., 0x9fe6d1))
                        .child(if fa {
                            "صفحه‌کلید فعال"
                        } else {
                            "Keyboard active"
                        })
                        .when(!small, |d| {
                            d.child(if fa {
                                "· Esc برای قطع"
                            } else {
                                "· Esc to stop"
                            })
                        }),
                ),
        )
    }

    pub(super) fn has_control(&self, cx: &Context<Self>) -> bool {
        self.owner.upgrade().is_some_and(|owner| {
            let d = owner.read(cx);
            d.screens.assist.controlling(&self.lease)
                && d.screens
                    .surface
                    .values()
                    .any(|s| s.entity_id() == cx.entity_id())
        })
    }

    pub(super) fn send_position(
        &mut self,
        kind: &str,
        position: Point<Pixels>,
        scroll: Option<ScrollDelta>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.stalled || self.frame.is_none() || !w.is_window_active() || !self.has_control(cx) {
            return;
        }
        let Some((x, y)) = normalized(self.area.get(), position) else {
            if kind == "click" {
                self.interaction.disarm();
                cx.notify();
            }
            return;
        };
        if kind == "move" {
            if self
                .interaction
                .moved
                .is_some_and(|t| t.elapsed() < Duration::from_millis(50))
            {
                return;
            }
            self.interaction.moved = Some(Instant::now());
        }
        let mut event = json!({"kind":kind,"x":x as f64 / 10000., "y":y as f64 / 10000.});
        if let Some(delta) = scroll {
            let ticks = wheel_ticks(&mut self.interaction.wheel, delta);
            if ticks == 0 {
                return;
            }
            event["delta"] = json!(ticks);
        }
        let _ = self.owner.update(cx, |d, cx| {
            if d.input_blocked_by_local_ui() {
                return;
            }
            if kind == "click" {
                self.interaction.clicked_token =
                    d.screens.assist.token(&self.lease).map(str::to_owned);
                self.interaction.focus.focus(w, cx);
            }
            d.assist_input(&self.lease, event);
        });
        if kind == "click" {
            cx.notify();
        }
    }
}

fn typed_input(k: &Keystroke) -> Option<Value> {
    let m = k.modifiers;
    if m.control || m.alt || m.platform || m.function {
        return None;
    }
    let code = match k.key.as_str() {
        "enter" => "Enter",
        "backspace" => "Backspace",
        "tab" => "Tab",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "delete" => "Delete",
        "space" => "Space",
        "escape" => return None,
        _ => {
            let text = k.key_char.as_deref()?;
            let mut chars = text.chars();
            if chars.next()?.is_control() || chars.next().is_some() {
                return None;
            }
            return Some(json!({"kind":"text","text":text}));
        }
    };
    Some(json!({"kind":"key","key":code}))
}

impl Desktop {
    fn input_blocked_by_local_ui(&self) -> bool {
        self.screens
            .assist
            .sessions
            .values()
            .any(|s| s.host && s.state["state"] == "pending")
            || self.panel.active()
            || self.picker_open()
            || self.rt.prompt.is_some()
            || self.files.open
            || self.files.viewer.is_some()
            || self.files.review_active()
            || self.screens.menu.is_some()
            || self.chat.browse.page.is_some()
    }

    pub(crate) fn assist_focused_key(
        &mut self,
        ev: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !w.is_window_active() || self.input_blocked_by_local_ui() {
            return false;
        }
        let Some(lease) = self.screens.surface.values().find_map(|entity| {
            let video = entity.read(cx);
            let token = video.interaction.clicked_token.as_deref()?;
            (video.interaction.focus.is_focused(w)
                && !video.stalled
                && video.frame.is_some()
                && self.screens.assist.controlling(&video.lease)
                && self.screens.assist.token(&video.lease) == Some(token))
            .then(|| video.lease.clone())
        }) else {
            return false;
        };
        if ev.keystroke.key == "escape" {
            self.assist_stop(&lease);
            cx.notify();
            return true;
        }
        if !self.screens.assist.keyboard(&lease) {
            return false;
        }
        let Some(input) = typed_input(&ev.keystroke) else {
            return false;
        };
        self.assist_input(&lease, input);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Keystroke, ScrollDelta, json, point, px, typed_input, wheel_ticks};

    #[test]
    fn accepts_one_persian_character_but_not_shortcuts_or_paste() {
        let mut k = Keystroke {
            key: "s".into(),
            key_char: Some("س".into()),
            ..Default::default()
        };
        assert_eq!(typed_input(&k), Some(json!({"kind":"text","text":"س"})));
        k.modifiers.control = true;
        assert!(typed_input(&k).is_none());
        k.modifiers.control = false;
        k.key_char = Some("two".into());
        assert!(typed_input(&k).is_none());
        k.key = "escape".into();
        assert!(typed_input(&k).is_none());
    }

    #[test]
    fn precise_scroll_accumulates_and_limits_bursts() {
        let mut rem = 0.;
        let half = ScrollDelta::Pixels(point(px(0.), px(-20.)));
        assert_eq!(wheel_ticks(&mut rem, half), 0);
        assert_eq!(wheel_ticks(&mut rem, half), -1);
        assert_eq!(wheel_ticks(&mut rem, ScrollDelta::Lines(point(0., 18.))), 5);
    }
}
