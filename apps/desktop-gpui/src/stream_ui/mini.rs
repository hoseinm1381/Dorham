use super::*;

/// A separate surface keeps hit testing and crop bounds local to this window.
/// Only the decoded frame, status and pointer events are shared with the stage.
pub(super) struct Mini {
    surface: Entity<Surface>,
    main: AnyWindowHandle,
    who: String,
}

impl Mini {
    pub(super) fn new(
        source: Entity<Surface>,
        main: AnyWindowHandle,
        who: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let surface = cx.new(|cx| {
            cx.observe(&source, |s: &mut Surface, src, cx| {
                let current = src.read(cx);
                s.frame = current.frame.clone();
                s.stalled = current.stalled;
                s.marker = current.marker.clone();
                s.allow = current.allow;
                if !s.allow {
                    s.point = false;
                }
                cx.notify()
            })
            .detach();
            Surface {
                area: Default::default(),
                point: false,
                fill: false,
                ..source.read(cx).clone()
            }
        });
        cx.observe(&surface, |_, _, cx| cx.notify()).detach();
        Self { surface, main, who }
    }

    fn finish(&self, restore: bool, w: &mut Window, cx: &mut Context<Self>) {
        let owner = self.surface.read(cx).owner.clone();
        let lease = self.surface.read(cx).lease.clone();
        let _ = self.main.update(cx, |_, main, cx| {
            let _ = owner.update(cx, |v, cx| {
                if !v
                    .screens
                    .surface
                    .get(&self.who)
                    .is_some_and(|s| s.read(cx).lease == lease)
                {
                    return;
                }
                v.screens.mini = None;
                if restore {
                    v.windows_open(main);
                    if let Some(room) = v
                        .rooms
                        .iter()
                        .find(|r| r.channel == v.rt.call.channel)
                        .cloned()
                    {
                        v.enter_voice(&room, main, cx);
                        v.rt.focus = self.who.clone();
                    }
                } else {
                    if v.snapshot.me.id == self.who {
                        v.screens.preview = false;
                        v.screen_sync(main, cx);
                    } else {
                        v.action(Action::Watch(self.who.clone(), false));
                    }
                    if v.rt.focus == self.who {
                        v.rt.focus.clear();
                    }
                }
                cx.notify()
            });
        });
        w.remove_window();
    }
}

impl Render for Mini {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.surface.read(cx);
        let Some(owner) = s.owner.upgrade() else {
            return div();
        };
        let d = owner.read(cx);
        let own = d.snapshot.me.id == self.who;
        let controls = div()
            .absolute()
            .top_1()
            .right_1()
            .flex()
            .gap_1()
            .bg(rgba(0x0e101acf))
            .rounded_md()
            .invisible()
            .group_hover("mini", |d| d.visible())
            .when(s.allow, |row| {
                row.child(
                    control(
                        "mini-point",
                        "mouse-pointer-2",
                        d.tr("Point on the stream"),
                        false,
                    )
                    .when(s.point, |d| d.bg(rgb(0x4955bd)))
                    .on_click(cx.listener(|m, _, _, cx| {
                        m.surface.update(cx, |s, cx| {
                            s.point = s.allow && !s.point;
                            cx.notify()
                        })
                    })),
                )
            })
            .child(
                control(
                    "mini-fit",
                    if s.fill { "shrink" } else { "expand" },
                    d.tr(if s.fill {
                        "Fit entire screen"
                    } else {
                        "Fill and crop"
                    }),
                    false,
                )
                .on_click(cx.listener(|m, _, _, cx| {
                    m.surface.update(cx, |s, cx| {
                        s.fill = !s.fill;
                        cx.notify()
                    })
                })),
            )
            .child(
                control("mini-restore", "maximize-2", d.tr("Restore stream"), false)
                    .on_click(cx.listener(|m, _, w, cx| m.finish(true, w, cx))),
            )
            .child(
                control(
                    "mini-stop",
                    "x",
                    d.tr(if own { "Hide preview" } else { "Stop watching" }),
                    false,
                )
                .on_click(cx.listener(|m, _, w, cx| m.finish(false, w, cx))),
            );
        div()
            .relative()
            .group("mini")
            .size_full()
            .bg(rgb(0x08090c))
            .child(self.surface.clone())
            .child(controls)
    }
}
