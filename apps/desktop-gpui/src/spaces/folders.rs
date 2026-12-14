use super::*;
use panels::text;
use serde::{Deserialize, Serialize};
use widgets::{option, separator};

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    id: String,
    name: String,
    server_ids: Vec<String>,
    expanded: bool,
}

// A move belongs to the local account. It never mutates server membership.
fn move_server(folders: &mut Vec<Folder>, server: &str, destination: Option<&str>) {
    if destination.is_some_and(|id| !folders.iter().any(|f| f.id == id)) {
        return;
    }
    for folder in folders.iter_mut() {
        folder.server_ids.retain(|id| id != server);
        if Some(folder.id.as_str()) == destination {
            folder.server_ids.push(server.into());
            folder.expanded = true;
        }
    }
    folders.retain(|f| !f.server_ids.is_empty());
}

impl Desktop {
    pub(super) fn folder_rail(&self, mut list: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let mut grouped = std::collections::HashSet::new();
        for folder in &self.local.folders {
            let servers = folder
                .server_ids
                .iter()
                .filter_map(|id| self.snapshot.servers.iter().find(|s| &s.id == id))
                .filter(|s| grouped.insert(s.id.as_str()))
                .collect::<Vec<_>>();
            if servers.is_empty() {
                continue;
            }
            let current = servers.iter().any(|s| s.id == self.server);
            let unread = !folder.expanded
                && self
                    .rooms
                    .iter()
                    .any(|r| servers.iter().any(|s| s.id == r.server) && self.unread(&r.id) > 0);
            let id = folder.id.clone();
            let first = servers[0].id.clone();
            let hint = format!("{} · {}", folder.name, servers.len());
            let toggle = row()
                .id(format!("folder-{id}"))
                .relative()
                .cursor_pointer()
                .size(px(46.))
                .rounded(px(14.))
                .justify_center()
                .gap_1()
                .bg(rgb(if current && !folder.expanded {
                    0x504476
                } else {
                    0x303454
                }))
                .hover(|d| d.bg(rgb(0x505893)))
                .child(icon(
                    if folder.expanded {
                        "folder-open"
                    } else {
                        "folder"
                    },
                    19.,
                    0xc9cdff,
                ))
                .child(label(servers.len().to_string()).text_color(rgb(0xeceefa)))
                .when(unread, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .right_0()
                            .size(px(9.))
                            .rounded_full()
                            .bg(rgb(0xff637a)),
                    )
                })
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(f) = v.local.folders.iter_mut().find(|f| f.id == id) {
                        f.expanded = !f.expanded;
                        v.save_local(cx);
                        cx.notify()
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |v, _, w, cx| {
                        v.open_panel("folders", json!({"id":first}), w, cx)
                    }),
                );
            let mut group = column()
                .flex_none()
                .items_center()
                .gap_1()
                .py_1()
                .w(px(54.))
                .rounded(px(17.))
                .bg(rgba(0x6675ff25))
                .child(toggle);
            if folder.expanded {
                for server in servers {
                    group = group.child(self.server_button(server, cx))
                }
            }
            list = list.child(group)
        }
        for server in &self.snapshot.servers {
            if !grouped.contains(server.id.as_str()) {
                list = list.child(self.server_button(server, cx))
            }
        }
        list
    }
    pub(crate) fn create_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let server = text(&self.panel.target, "id").to_owned();
        if !self.snapshot.servers.iter().any(|s| s.id == server) {
            return;
        }
        let mut name = self.panel.value("name", cx);
        if name.is_empty() {
            name = self.tr("Folder").into()
        }
        if name.chars().count() > 24 {
            self.panel.error = self.tr("Use up to 24 characters.").into();
            cx.notify();
            return;
        }
        let id = uuid::Uuid::new_v4().to_string();
        self.local.folders.push(Folder {
            id: id.clone(),
            name,
            server_ids: vec![],
            expanded: true,
        });
        move_server(&mut self.local.folders, &server, Some(&id));
        self.save_local(cx);
        self.close_panel(w, cx)
    }
    pub(crate) fn folders_view(&self, mut d: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let p = &self.panel;
        let server = text(&p.target, "id");
        let Some(s) = self.snapshot.servers.iter().find(|s| s.id == server) else {
            return d.child(muted(self.tr("Server unavailable")));
        };
        d = d
            .child(widgets::heading(s.name.clone()))
            .child(p.input("name", self.tr("Folder name")))
            .child(p.submit(self.tr("Create folder"), cx));
        if !self.local.folders.is_empty() {
            d = d.child(separator())
        }
        let mut current = None;
        for folder in &self.local.folders {
            let selected = folder.server_ids.iter().any(|id| id == server);
            if selected {
                current = Some(folder.id.clone())
            }
            let title = format!(
                "{} · {}",
                self.tr(if selected {
                    "Current folder"
                } else {
                    "Move to"
                }),
                folder.name
            );
            let id = folder.id.clone();
            let target = server.to_owned();
            let mut choice = option(
                format!("move-{id}"),
                if selected { "check" } else { "folder" },
                title,
                selected,
            );
            if !selected {
                choice = choice.on_click(cx.listener(move |v, _, w, cx| {
                    move_server(&mut v.local.folders, &target, Some(&id));
                    v.save_local(cx);
                    v.close_panel(w, cx)
                }))
            }
            d = d.child(choice)
        }
        if let Some(id) = current {
            let target = server.to_owned();
            d =
                d.child(separator())
                    .child(
                        option("remove", "x", self.tr("Remove from folder"), false).on_click(
                            cx.listener(move |v, _, w, cx| {
                                move_server(&mut v.local.folders, &target, None);
                                v.save_local(cx);
                                v.close_panel(w, cx)
                            }),
                        ),
                    )
                    .child(
                        option("ungroup", "folder-open", self.tr("Ungroup folder"), false)
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.local.folders.retain(|f| f.id != id);
                                v.save_local(cx);
                                v.close_panel(w, cx)
                            })),
                    )
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::{Folder, channel_link, json, move_server};
    fn folder(id: &str, server: &str) -> Folder {
        Folder {
            id: id.into(),
            name: "دورهم".into(),
            server_ids: vec![server.into()],
            expanded: false,
        }
    }
    #[test]
    fn folders_move_once_expand_persist_and_remove_empty() {
        let mut f = vec![folder("one", "s1"), folder("two", "s2")];
        move_server(&mut f, "s1", Some("missing"));
        assert_eq!(f[0].server_ids, ["s1"]);
        move_server(&mut f, "s1", Some("two"));
        move_server(&mut f, "s1", Some("two"));
        let mut f: Vec<Folder> = serde_json::from_value(json!(f)).unwrap();
        assert_eq!(f.len(), 1);
        assert!(f[0].expanded);
        assert_eq!(f[0].name, "دورهم");
        assert_eq!(f[0].server_ids, ["s2", "s1"]);
        move_server(&mut f, "s1", None);
        assert_eq!(f[0].server_ids, ["s2"]);
        move_server(&mut f, "s2", None);
        assert!(f.is_empty())
    }
    #[test]
    fn channel_link_uses_dorham_origin_and_both_ids() {
        assert_eq!(
            channel_link("https://chat.test/", "space", "room"),
            "https://chat.test/?server=space&channel=room"
        )
    }
}
