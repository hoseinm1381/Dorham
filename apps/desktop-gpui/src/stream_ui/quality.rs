use super::*;

const PRESETS: [(&str, u32, u32, u64); 4] = [
    ("Save data", 480, 15, 300_000),
    ("Balanced", 720, 15, 750_000),
    ("High quality", 720, 30, 1_500_000),
    ("Full HD", 1080, 30, 1_500_000),
];

fn bounded(mut q: Settings, max: u64, fallback: bool) -> Settings {
    if max < 30 || (fallback && q.height < 1080) {
        q.fps = q.fps.min(15);
    }
    q
}

fn rates(cap: u64) -> impl Iterator<Item = u64> {
    (2..=10)
        .map(|i| i * 150_000)
        .filter(move |&n| n < cap)
        .chain(std::iter::once(cap))
}

pub(super) fn initial_rate(saved: Option<u64>, cap: u64) -> u64 {
    // Older profiles used the server cap. Never round a saved limit up when
    // the server changes its policy between sessions.
    let requested = saved.unwrap_or(cap);
    rates(cap)
        .filter(|&n| n <= requested)
        .last()
        .unwrap_or(cap.min(300_000))
}

impl Desktop {
    pub(super) fn bandwidth_cap(&self) -> u64 {
        self.snapshot.screen_policy["maxBitrate"]
            .as_u64()
            .unwrap_or(450_000)
            .min(1_500_000)
    }

    pub(super) fn bounded_quality(&self, quality: Settings) -> Settings {
        bounded(
            quality,
            self.snapshot.screen_policy["maxFrameRate"]
                .as_u64()
                .unwrap_or(30),
            self.rt
                .sending
                .as_ref()
                .is_some_and(|s| s.lease["tier"] == "fallback"),
        )
    }

    pub(super) fn share_presets(&self, p: &Picker, cx: &Context<Self>) -> Div {
        let mut row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(label(self.tr("Quality")).w(px(76.)).flex_none());
        let mut custom = true;
        for (i, (name, h, f, b)) in PRESETS.into_iter().enumerate() {
            let q = self.bounded_quality(Settings::quality(h, f));
            if h == 720 && f == 30 && q.fps != f && self.bandwidth_cap() <= 750_000 {
                continue; // Identical to Balanced under this server policy.
            }
            let rate = b.min(self.bandwidth_cap());
            let selected = p.quality == q && p.bandwidth == rate;
            custom &= !selected;
            row = row.child(
                chip(("share-preset", i), self.tr(name), selected)
                    .px_1()
                    .flex_1()
                    .tooltip(move |w, cx| {
                        Tooltip::new(format!("{h}p · {} fps · {} kbps", q.fps, rate / 1000))
                            .build(w, cx)
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(p) = &mut v.screens.pick {
                            p.quality = q;
                            p.bandwidth = rate;
                            cx.notify()
                        }
                    })),
            );
        }
        row.child(
            chip(
                "share-advanced",
                self.tr(if custom { "Custom" } else { "Advanced" }),
                custom,
            )
            .px_2()
            .child(icon(
                if p.advanced {
                    "chevron-up"
                } else {
                    "chevron-down"
                },
                14.,
                0xcdd1ff,
            ))
            .on_click(cx.listener(|v, _, _, cx| {
                if let Some(p) = &mut v.screens.pick {
                    p.advanced = !p.advanced;
                    cx.notify()
                }
            })),
        )
    }

    pub(super) fn share_bandwidth(&self, p: &Picker, cx: &Context<Self>) -> Div {
        let cap = self.bandwidth_cap();
        let mut row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .child(label(self.tr("Bandwidth")).w(px(80.)).flex_none());
        if let Some(s) = &self.rt.sending {
            let rate = s.lease["maxBitrate"]
                .as_u64()
                .unwrap_or(p.bandwidth)
                .min(p.bandwidth);
            return row
                .child(label(format!("{} kbps", rate / 1000)))
                .child(muted(self.tr("Restart sharing to change bandwidth.")));
        }
        for (i, rate) in rates(cap).enumerate() {
            row = row.child(
                chip(
                    ("share-rate", i),
                    format!("{}", rate / 1000),
                    rate == p.bandwidth,
                )
                .px_1()
                .flex_1()
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(p) = &mut v.screens.pick {
                        p.bandwidth = rate;
                        cx.notify()
                    }
                })),
            );
        }
        row.child(label("kbps"))
    }
}

#[cfg(test)]
mod tests {
    use super::{Settings, bounded, initial_rate, rates};
    #[test]
    fn fallback_limits_standard_capture_but_hd_still_obeys_server() {
        for h in [480, 720] {
            let q = Settings::quality(h, 30);
            assert_eq!(bounded(q, 30, false).fps, 30);
            assert_eq!(bounded(q, 30, true).fps, 15);
            assert_eq!(bounded(q, 15, false).fps, 15);
        }
        let hd = Settings::quality(1080, 30);
        assert_eq!(bounded(hd, 30, true).fps, 30);
        assert_eq!(bounded(hd, 15, true).fps, 15);
    }

    #[test]
    fn server_bandwidth_caps_include_nonstandard_and_low_limits() {
        assert_eq!(initial_rate(None, 1_500_000), 1_500_000);
        assert_eq!(initial_rate(Some(500_000), 750_000), 450_000);
        assert_eq!(initial_rate(Some(600_000), 500_000), 500_000);
        assert_eq!(rates(64_000).collect::<Vec<_>>(), [64_000]);
        assert_eq!(
            rates(500_000).collect::<Vec<_>>(),
            [300_000, 450_000, 500_000]
        );
        assert_eq!(rates(1_500_000).count(), 9);
    }
}
