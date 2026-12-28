//! Live video surface entity and fitted-frame pointer geometry.
use super::interaction;
use crate::{Desktop, broadcast::Frame, visual::label};
use gpui::{
    Bounds, ClickEvent, Context, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ObjectFit, Pixels, Point, Render, ScrollEvent, WeakEntity, Window, canvas, div, img, point,
    prelude::*, px, relative, rgb, rgba, size,
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

/// Image bounds in device-independent units. Letterbox bars do not take clicks.
pub(super) fn fitted(b: Bounds<Pixels>, w: u32, h: u32, fill: bool) -> Bounds<Pixels> {
    let sx = f32::from(b.size.width) / w.max(1) as f32;
    let sy = f32::from(b.size.height) / h.max(1) as f32;
    let k = if fill { sx.max(sy) } else { sx.min(sy) };
    let size = size(px(w as f32 * k), px(h as f32 * k));
    Bounds {
        origin: b.origin
            + point(
                (b.size.width - size.width) * 0.5,
                (b.size.height - size.height) * 0.5,
            ),
        size,
    }
}

pub(super) fn normalized(area: Bounds<Pixels>, p: Point<Pixels>) -> Option<(u32, u32)> {
    if !area.contains(&p) || area.size.width <= px(0.) || area.size.height <= px(0.) {
        return None;
    }
    let offset = p - area.origin;
    Some((
        (offset.x / area.size.width * 10000.).round() as u32,
        (offset.y / area.size.height * 10000.).round() as u32,
    ))
}

#[derive(Clone)]
pub(super) struct Surface {
    pub(super) interaction: interaction::VideoInput,
    pub(super) owner: WeakEntity<Desktop>,
    pub(super) connecting: &'static str,
    pub(super) delayed: &'static str,
    pub(super) interrupted: &'static str,
    pub(super) last_frame: Instant,
    pub(super) stalled: bool,
    pub(super) pointer: &'static str,
    pub(super) frame: Option<Frame>,
    pub(super) lease: String,
    pub(super) marker: Option<(Value, Instant)>,
    pub(super) point: bool,
    pub(super) fill: bool,
    pub(super) allow: bool,
    pub(super) area: Rc<Cell<Bounds<Pixels>>>,
}

impl Render for Surface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut layer = div()
            .id("live-video")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(0x08090b))
            .flex()
            .items_center()
            .justify_center();
        let Some(frame) = &self.frame else {
            return layer.child(label(if self.stalled {
                self.delayed
            } else {
                self.connecting
            }));
        };
        let area = self.area.clone();
        let fill = self.fill;
        let (w, h) = (frame.w, frame.h);
        let remote = self.has_control(cx);
        if !remote || self.stalled || !window.is_window_active() {
            self.interaction.disarm();
        }
        layer = layer
            .child(img(frame.image.clone()).size_full().object_fit(if fill {
                ObjectFit::Cover
            } else {
                ObjectFit::Contain
            }))
            .child(
                canvas(
                    move |b, _, _| area.set(fitted(b, w, h, fill)),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .when_some(self.keyboard_indicator(window, cx), |d, badge| {
                d.child(badge)
            })
            .when(self.point && self.allow && !remote, |d| {
                d.cursor_crosshair()
            })
            .when(remote, |d| {
                d.track_focus(&self.interaction.focus)
                    .cursor_crosshair()
                    .on_mouse_down_out(cx.listener(|v, _: &MouseDownEvent, _, cx| {
                        v.interaction.disarm();
                        cx.notify();
                    }))
                    .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, w, cx| {
                        v.send_position("move", e.position, None, w, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|v, e: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            v.send_position("right", e.position, None, w, cx);
                        }),
                    )
                    .on_scroll(cx.listener(|v, e: &ScrollEvent, w, cx| {
                        if !e.modifiers.modified() && normalized(v.area.get(), e.position).is_some()
                        {
                            cx.stop_propagation();
                            v.send_position("scroll", e.position, Some(e.delta), w, cx);
                        }
                    }))
            })
            .on_click(cx.listener(move |v, e: &ClickEvent, w, cx| {
                if remote {
                    cx.stop_propagation();
                    if !matches!(e, ClickEvent::Keyboard(_)) && !e.is_right_click() {
                        v.send_position("click", e.position(), None, w, cx);
                    }
                    return;
                }
                if !v.allow || !v.point {
                    return;
                }
                cx.stop_propagation();
                if let Some((x, y)) = normalized(v.area.get(), e.position()) {
                    let _ = v.owner.update(cx, |d, _| {
                        d.rpc(
                            "share:point",
                            "share:pointer",
                            json!({"leaseId":v.lease,"x":x,"y":y}),
                        )
                    });
                }
            }));
        if self.stalled {
            layer = layer.child(
                div()
                    .absolute()
                    .bottom(px(42.))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgba(0x10121be0))
                    .text_color(rgb(0xffcc88))
                    .text_size(px(12.))
                    .child(self.interrupted),
            );
        }
        if let Some((event, at)) = &self.marker
            && at.elapsed() < Duration::from_millis(2100)
        {
            let bounds = self.area.get();
            let x = (event["x"].as_u64().unwrap_or_default() as f32) / 10000.;
            let y = (event["y"].as_u64().unwrap_or_default() as f32) / 10000.;
            // Use the fitted rectangle so a viewer with a different aspect
            // ratio sees the marker over exactly the same part of the frame.
            layer = layer.child(
                div()
                    .absolute()
                    .left(relative(0.5))
                    .top(relative(0.5))
                    .child(
                        div()
                            .absolute()
                            .left(bounds.size.width * (x - 0.5) - px(8.))
                            .top(bounds.size.height * (y - 0.5) - px(8.))
                            .child(
                                div()
                                    .size(px(16.))
                                    .rounded_full()
                                    .border_2()
                                    .border_color(rgb(0xffffff))
                                    .bg(rgb(0xfd5b64)),
                            )
                            .child(
                                div()
                                    .mt_1()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .whitespace_nowrap()
                                    .text_size(px(11.))
                                    .bg(rgb(0xab3246))
                                    .text_color(rgb(0xffffff))
                                    .child(
                                        event["name"].as_str().unwrap_or(self.pointer).to_string(),
                                    ),
                            ),
                    ),
            )
        }
        layer
    }
}
