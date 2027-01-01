use super::*;
use crate::{
    visual::icon,
    widgets::{chip, row},
};

#[derive(Default)]
pub(super) struct Restart {
    pub requested: bool,
    deadline: Option<Instant>,
    later: Option<Instant>,
    seconds: Option<u64>,
}
impl Restart {
    pub fn cancel(&mut self) {
        self.deadline = None;
        self.requested = false;
        self.seconds = None;
    }
    fn postpone(&mut self, now: Instant) {
        self.cancel();
        self.later = Some(now + Duration::from_secs(3600));
    }
    fn due(&mut self, now: Instant, safe: bool) -> bool {
        if !safe || self.later.is_some_and(|until| now < until) {
            self.deadline = None;
            self.seconds = None;
            return false;
        }
        let end = *self.deadline.get_or_insert(now + Duration::from_secs(30));
        self.seconds = Some(end.saturating_duration_since(now).as_secs_f32().ceil() as u64);
        now >= end
    }
}
impl Desktop {
    pub(super) fn bar_restart_safe(&self) -> bool {
        self.me.is_some()
            && super::native::main_in_foreground(&self.windows.guard)
            && self.updates_online()
            && !self.windows_busy()
            && !self.windows.guard.blocked()
            && !self.windows_input_blocked()
            && self.rt.prompt.is_none()
            && self.access.codes.is_empty()
            && self.local.profile_issue.is_none()
            && !self.screens.expanded
    }
    pub(crate) fn update_composer_changed(&mut self) {
        let win = &mut self.windows;
        if win.restart.requested && win.updater.job == Some(Job::Install) {
            win.updater.pause(false);
        }
        win.restart.cancel();
    }
    fn bar_install(&mut self) {
        if !self.bar_restart_safe() {
            return;
        }
        let win = &mut self.windows;
        if !win.updater.ready || win.updater.job.is_some() || win.updater.install_pending {
            return;
        }
        win.restart.cancel();
        win.install_panel = None;
        win.restart.requested = true;
        win.updater.begin(Job::Install, win.tx.clone());
    }
    pub(super) fn tick_restart(&mut self, cx: &mut Context<Self>) {
        let u = &self.windows.updater;
        if !u.ready && self.windows.restart.seconds.is_none() {
            return;
        }
        let allowed = u.ready
            && !u.failed
            && !u.interrupted
            && !u.install_pending
            && u.job.is_none()
            && !u.paused
            && self.windows.prefs.auto
            && self.windows.prefs.auto_install
            && self.bar_restart_safe();
        let restart = &mut self.windows.restart;
        let old = restart.seconds;
        if restart.due(Instant::now(), allowed) {
            self.bar_install();
            cx.notify();
        } else if old != restart.seconds {
            cx.notify();
        }
    }
    pub(crate) fn update_bar(&self, cx: &Context<Self>) -> Option<Div> {
        let u = &self.windows.updater;
        let file = u.candidate.as_ref()?;
        let fa = self.snapshot.me.language.as_deref() == Some("fa-IR");
        let tr = |en: &'static str, fa_text: &'static str| if fa { fa_text } else { en };
        let downloading = u.job == Some(Job::Download);
        let installing = u.install_pending || u.job == Some(Job::Install);
        let busy = self.windows_busy() || !self.updates_online();
        let countdown = self.windows.restart.seconds;
        let status = if u.install_pending {
            tr("Installing…", "در حال نصب…").to_owned()
        } else if installing {
            tr("Verifying…", "در حال بررسی…").to_owned()
        } else if downloading {
            format!("{} {}%", tr("Downloading", "در حال دریافت"), u.progress)
        } else if u.job == Some(Job::Check) {
            tr("Checking…", "در حال بررسی…").into()
        } else if u.failed {
            tr("Update interrupted", "به‌روزرسانی متوقف شد").into()
        } else if busy {
            tr("Waiting until idle", "در انتظار پایان فعالیت").into()
        } else if u.ready {
            countdown.map_or_else(
                || tr("Ready", "آماده نصب").to_string(),
                |n| {
                    if fa {
                        format!("راه‌اندازی مجدد تا {n} ثانیه")
                    } else {
                        format!("Restart in {n}s")
                    }
                },
            )
        } else if u.paused || u.progress > 0 {
            format!("{} {}%", tr("Paused", "متوقف"), u.progress)
        } else {
            tr("Update available", "نسخه جدید").into()
        };
        let accent = if u.ready { 0x61e0b0 } else { 0xb6b8ff };
        let mut bar = row()
            .flex_none()
            .h(px(36.))
            .px_2()
            .bg(rgb(0x20243a))
            .text_size(px(12.))
            .text_color(rgb(0xeceeff))
            .child(icon(
                if u.ready { "circle-check" } else { "download" },
                15.,
                accent,
            ))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(file.version.clone()),
            )
            .child(div().min_w_0().truncate().child(status))
            .child(div().flex_1().min_w_0().when(!u.ready && !installing, |d| {
                d.h(px(5.)).rounded_full().bg(rgb(0x404663)).child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(rgb(0x999cff))
                        .w(relative(u.progress as f32 / 100.)),
                )
            }));
        if downloading {
            // Reserve the action in the same position until verification finishes.
            bar = bar.child(
                chip("bar-pause", tr("Pause", "مکث"), false).on_click(cx.listener(
                    |v, _, _, cx| {
                        if v.windows.updater.job == Some(Job::Download) {
                            v.windows.updater.pause(true);
                        }
                        cx.notify()
                    },
                )),
            );
            bar = bar.child(
                div()
                    .flex_none()
                    .rounded_md()
                    .px_3()
                    .py_1()
                    .bg(rgb(0x30374c))
                    .text_color(rgb(0xa6adc4))
                    .child(tr("Install", "نصب")),
            );
        } else if u.job.is_none() && !installing && !busy {
            if u.ready {
                if countdown.is_some() {
                    bar = bar.child(chip("bar-later", tr("Later", "بعداً"), false).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.windows.restart.postpone(Instant::now());
                            cx.notify()
                        }),
                    ));
                }
                bar = bar.child(
                    chip("bar-install", tr("Install now", "نصب اکنون"), true)
                        .bg(rgb(0x167254))
                        .hover(|d| d.bg(rgb(0x15845f)))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.bar_install();
                            cx.notify()
                        })),
                );
            } else {
                let action = if u.progress > 0 || u.paused {
                    tr("Resume", "ادامه")
                } else {
                    tr("Download", "دریافت")
                };
                bar = bar.child(chip("bar-download", action, true).on_click(cx.listener(
                    |v, _, _, cx| {
                        if v.updates_online() && !v.windows_busy() && !v.windows.updater.ready {
                            v.windows.updater.begin(Job::Download, v.windows.tx.clone())
                        }
                        cx.notify()
                    },
                )));
            }
        }
        Some(bar)
    }
}
#[cfg(test)]
mod tests {
    use super::{Duration, Instant, Restart};
    #[test]
    fn hiding_the_main_window_discards_elapsed_countdown() {
        let t = Instant::now();
        let mut r = Restart::default();
        assert!(!r.due(t, true));
        r.cancel();
        assert!(!r.due(t + Duration::from_secs(60), false));
        assert!(r.seconds.is_none());
        assert!(!r.due(t + Duration::from_secs(90), true));
        assert_eq!(r.seconds, Some(30));
    }
    #[test]
    fn safety_interruption_restarts_the_entire_countdown() {
        let mut r = Restart::default();
        let t = Instant::now();
        assert!(!r.due(t, true));
        assert_eq!(r.seconds, Some(30));
        assert!(!r.due(t + Duration::from_secs(29), false));
        assert_eq!(r.seconds, None);
        assert!(!r.due(t + Duration::from_secs(30), true));
        assert!(!r.due(t + Duration::from_secs(59), true));
        assert!(r.due(t + Duration::from_secs(60), true));
    }
    #[test]
    fn later_and_editing_prevent_an_unexpected_restart() {
        let mut r = Restart::default();
        let t = Instant::now();
        r.postpone(t);
        assert!(!r.due(t + Duration::from_secs(3599), true));
        assert_eq!(r.seconds, None);
        assert!(!r.due(t + Duration::from_secs(3600), true));
        r.cancel();
        assert!(!r.due(t + Duration::from_secs(3630), true));
        assert_eq!(r.seconds, Some(30));
    }
}
