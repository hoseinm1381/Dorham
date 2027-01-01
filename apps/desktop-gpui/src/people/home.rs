use super::*;
use crate::visual::icon;

pub(crate) struct Friends {
    query: Entity<InputState>,
    tab: &'static str,
}

pub(super) fn matches_query(user: &User, query: &str) -> bool {
    query.is_empty() || norm(&format!("{} @{}", user.display_name, user.username)).contains(query)
}

impl Desktop {
    #[cfg(feature = "loopback-test")]
    pub(crate) fn fixture_all_friends(&mut self) {
        if let Some(home) = &mut self.friends {
            home.tab = "all";
        }
    }

    pub(super) fn message_friend(&mut self, uid: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.panel.active()
            && let Some(dm) = self
                .snapshot
                .dms
                .iter()
                .find(|dm| dm.user.id == uid && !dm.blocked)
        {
            self.open(dm.id.clone(), w, cx);
        } else {
            self.panel_request("dm", "POST", "/dms", Some(json!({"userId":uid})), cx);
        }
    }

    pub(crate) fn show_friends(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.legacy {
            self.open_panel("people", json!({"tab":"online"}), w, cx);
            return;
        }
        self.open(String::new(), w, cx);
        self.chat.browse.page = None;
        let hint = self.tr("Search");
        let query = cx.new(|cx| InputState::new(w, cx).placeholder(hint));
        cx.subscribe_in(&query, w, |_, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        self.friends = Some(Friends {
            query,
            tab: "online",
        });
        self.fetch_directory();
        cx.notify();
    }

    pub(crate) fn friends_page(&self, home: &Friends, width: Pixels, cx: &Context<Self>) -> Div {
        let palette = self.palette();
        let mut tabs = row().flex_wrap();
        for (tab, title) in [("online", "Online"), ("all", "All"), ("blocked", "Blocked")] {
            let selected = home.tab == tab;
            tabs = tabs.child(
                chip(tab, self.tr(title), selected)
                    .bg(rgb(if selected {
                        palette.active
                    } else {
                        palette.main
                    }))
                    .text_color(rgb(if selected {
                        palette.text
                    } else {
                        palette.muted
                    }))
                    .hover(move |d| d.bg(rgb(palette.active)).text_color(rgb(palette.text)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(home) = &mut v.friends {
                            home.tab = tab;
                            cx.notify();
                        }
                    })),
            );
        }
        let mut tools = row()
            .flex_none()
            .flex_wrap()
            .child(tabs)
            .child(div().flex_1());
        if width < px(1080.) {
            tools = tools.child(
                chip("friends-active", self.tr("Active Now"), false).on_click(cx.listener(
                    |v, _, w, cx| v.open_panel("people", json!({"tab":"active"}), w, cx),
                )),
            );
        }
        tools = tools.child(
            button("friends-new", self.tr("New direct message"), true)
                .bg(rgb(0x20894e))
                .hover(|d| d.bg(rgb(0x187842)))
                .on_click(
                    cx.listener(|v, _, w, cx| v.open_panel("people", json!({"tab":"all"}), w, cx)),
                ),
        );
        let q = norm(home.query.read(cx).value().trim());
        let users = contacts::directory_users(&self.snapshot, &self.rt.online, home.tab);
        let mut list = column()
            .id(format!("friends-list-{}", home.tab))
            .gap_0()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let mut count = 0;
        for u in users.into_iter().filter(|u| matches_query(u, &q)) {
            count += 1;
            list = list.child(self.directory_row(u, true, home.tab, cx));
        }
        if count == 0 {
            let title = match home.tab {
                "online" if q.is_empty() => "No one is online right now",
                "blocked" if q.is_empty() => "No blocked accounts",
                _ => "No matching people.",
            };
            let hint =
                self.tr("Start a direct message or join a server to connect with your people.");
            list = list.child(
                column()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(icon("users", 42., palette.muted))
                    .child(heading(self.tr(title)))
                    .when(q.is_empty(), |d| {
                        d.child(
                            muted(hint)
                                .max_w(px(360.))
                                .text_center()
                                .text_color(rgb(palette.muted)),
                        )
                    }),
            );
        }
        let title = self.tr(match home.tab {
            "online" => "Online",
            "blocked" => "Blocked",
            _ => "All",
        });
        column()
            .flex_1()
            .min_h_0()
            .p_5()
            .gap_3()
            .child(tools)
            .child(separator().bg(rgb(palette.border)))
            .child(Input::new(&home.query).aria_label(self.tr("Search people")))
            .child(
                label(format!("{} — {count}", title.to_uppercase())).text_color(rgb(palette.muted)),
            )
            .when(!self.panel.active() && !self.panel.error.is_empty(), |d| {
                d.child(
                    div()
                        .text_color(rgb(0xe45962))
                        .child(self.panel.error.clone()),
                )
            })
            .child(list)
    }

    pub(crate) fn active_sidebar(&self, cx: &Context<Self>) -> Stateful<Div> {
        let palette = self.palette();
        let side = column()
            .id("friends-active-now")
            .h_full()
            .w(px(272.))
            .flex_none()
            .bg(rgb(palette.side))
            .border_l_1()
            .border_color(rgb(palette.border))
            .p_3()
            .gap_3()
            .overflow_y_scroll()
            .child(label(self.tr("YOUR LITTLE CORNER")).text_color(rgb(palette.muted)))
            .child(heading(self.tr("Active Now")));
        let count = self.rt.online.len();
        self.activity_rooms(side, cx).child(div().flex_1()).child(
            row()
                .child(div().rounded_full().size(px(7.)).bg(rgb(0x43c28c)))
                .child(
                    label(
                        self.tr(if count == 1 {
                            "{count} person online"
                        } else {
                            "{count} people online"
                        })
                        .replace("{count}", &count.to_string()),
                    )
                    .text_color(rgb(palette.muted)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{User, json, matches_query};
    #[test]
    fn friends_search_checks_both_names() {
        let user: User =
            serde_json::from_value(json!({"id":"a","displayName":"Maryam","username":"M42"}))
                .unwrap();
        assert!(matches_query(&user, ""));
        assert!(matches_query(&user, "mary"));
        assert!(matches_query(&user, "@m42"));
        assert!(!matches_query(&user, "other"));
    }
}
