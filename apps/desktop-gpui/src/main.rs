#![windows_subsystem = "windows"]
mod api;
mod model;
mod placement;
#[path = "../../desktop-tauri/src/route.rs"]
mod route;
mod visual;
mod worker;

use gpui::{div, prelude::*, px, rgb, *};
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{Input, InputEvent, InputState},
};
use model::*;
use std::collections::HashMap;
use worker::{Command, Event};

struct Desktop {
    legacy: bool,
    show_members: bool,
    server: String,
    members: Vec<model::Member>,
    logo: std::sync::Arc<Image>,
    #[cfg(feature = "loopback-test")]
    exercised: bool,
    tx: std::sync::mpsc::Sender<Command>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    composer: Entity<InputState>,
    route: &'static str,
    error: String,
    busy: bool,
    me: Option<User>,
    rooms: Vec<Room>,
    current: String,
    rows: Vec<Message>,
    more: bool,
    drafts: HashMap<String, String>,
    pending: Option<Pending>,
    sending: bool,
    scroll: ScrollHandle,
    loading: bool,
}

fn button(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .py_2()
        .rounded_md()
        .flex()
        .justify_center()
        .items_center()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .bg(rgb(if primary { 0x6355df } else { 0x303443 }))
        .hover(move |d| d.bg(rgb(if primary { 0x7667ef } else { 0x414759 })))
        .child(label)
}
fn muted(s: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(rgb(0xa6aec3)).child(s.into())
}
fn field(input: &Entity<InputState>, text: String, w: &mut Window, cx: &mut Context<Desktop>) {
    input.update(cx, |v, cx| v.set_value(text, w, cx));
}
impl Desktop {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let user = cx.new(|cx| InputState::new(w, cx).placeholder("Your username"));
        let password = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("At least 8 characters")
                .masked(true)
        });
        let composer = cx.new(|cx| InputState::new(w, cx).placeholder("Write a message"));
        cx.subscribe_in(&password, w, |this, _, e, w, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.login(w, cx)
            }
        })
        .detach();
        cx.subscribe_in(&composer, w, |this, _, e, w, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.send(w, cx)
            }
        })
        .detach();
        let (tx, events) = worker::start();
        cx.spawn_in(w, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update_in(cx, |this, w, cx| this.receive(event, w, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let _ = tx.send(Command::Connect);
        Self {
            legacy: placement::legacy(),
            show_members: true,
            server: String::new(),
            members: vec![],
            logo: std::sync::Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../web/public/icon-192.png").to_vec(),
            )),
            #[cfg(feature = "loopback-test")]
            exercised: false,
            tx,
            user,
            password,
            composer,
            route: "Connecting…",
            busy: true,
            error: String::new(),
            me: None,
            rooms: vec![],
            current: String::new(),
            rows: vec![],
            more: false,
            drafts: HashMap::new(),
            pending: None,
            sending: false,
            scroll: ScrollHandle::new(),
            loading: false,
        }
    }
    fn login(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.me.is_some() {
            return;
        }
        self.error.clear();
        self.busy = true;
        if self.route == "Offline" {
            let _ = self.tx.send(Command::Connect);
            self.route = "Connecting…";
        } else {
            let u = self.user.read(cx).value().to_string();
            let p = self.password.read(cx).value().to_string();
            if u.trim().is_empty() || p.is_empty() {
                self.error = "Enter your username and password.".into();
                self.busy = false;
            } else {
                field(&self.password, String::new(), w, cx);
                let _ = self.tx.send(Command::Login(u, p));
            }
        }
        cx.notify()
    }
    fn open(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        if !self.current.is_empty() {
            self.drafts.insert(
                self.current.clone(),
                self.composer.read(cx).value().to_string(),
            );
        }
        field(
            &self.composer,
            self.drafts.remove(&id).unwrap_or_default(),
            w,
            cx,
        );
        self.current = id.clone();
        let server = self
            .rooms
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.server.clone())
            .unwrap_or_default();
        if self.server != server {
            self.members.clear();
            self.server = server;
            if !self.server.is_empty() {
                let _ = self.tx.send(Command::Members(self.server.clone()));
            }
        }
        self.rows.clear();
        self.more = false;
        self.error.clear();
        self.loading = !id.is_empty();
        self.scroll = ScrollHandle::new();
        let _ = self.tx.send(Command::Open(id));
        cx.notify()
    }
    fn send(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy
            || self.pending.is_some()
            || !self
                .rooms
                .iter()
                .any(|r| r.id == self.current && r.writable)
        {
            return;
        }
        let text = self.composer.read(cx).value();
        if text.trim().is_empty() {
            return;
        }
        let Some(me) = &self.me else { return };
        let item = Pending::new(&me.id, &self.current, &text);
        self.pending = Some(item.clone());
        self.sending = true;
        field(&self.composer, String::new(), w, cx);
        let _ = self.tx.send(Command::Send(item));
        cx.notify()
    }
    fn receive(&mut self, e: Event, w: &mut Window, cx: &mut Context<Self>) {
        match e {
            Event::Members(id, members) if self.server == id => self.members = members,
            Event::Connected(name) => {
                self.busy = false;
                self.route = name;
                #[cfg(feature = "loopback-test")]
                if name == "Local test" {
                    field(&self.user, "preview_test".into(), w, cx);
                    field(
                        &self.password,
                        std::env::var("DORHAM_FIXTURE_PASSWORD").unwrap_or_default(),
                        w,
                        cx,
                    );
                    self.login(w, cx);
                }
            }
            Event::Offline => {
                self.busy = false;
                self.route = "Offline";
                self.error = "Both routes failed. Check your connection.".into()
            }
            Event::Error(e) => {
                self.busy = false;
                self.error = e
            }
            Event::ReadError(id, e) if id == self.current => {
                self.loading = false;
                self.error = e;
                self.rows.clear()
            }
            Event::SignedIn(s) => {
                self.server.clear();
                self.members.clear();
                self.busy = false;
                self.rooms = s.rooms();
                self.me = Some(s.me);
                let id = self
                    .rooms
                    .iter()
                    .find(|r| r.id == self.current)
                    .or(self.rooms.first())
                    .map(|r| r.id.clone())
                    .unwrap_or_default();
                self.open(id, w, cx);
            }
            Event::LoggedOut => {
                self.server.clear();
                self.members.clear();
                self.busy = false;
                self.me = None;
                self.rooms.clear();
                self.rows.clear();
                self.error.clear();
                self.current.clear();
                self.drafts.clear();
                self.pending = None;
                self.sending = false;
                field(&self.composer, String::new(), w, cx);
                field(&self.user, String::new(), w, cx);
            }
            Event::Rows(id, h, older, replace) if self.current == id => {
                if replace {
                    self.rows.clear();
                }
                let tail = self.rows.is_empty()
                    || self.scroll.max_offset().y + self.scroll.offset().y < px(32.);
                if self.rows.is_empty() || older {
                    self.more = h.has_more;
                }
                self.loading = false;
                self.error.clear();
                merge(&mut self.rows, &id, h.messages);
                #[cfg(feature = "loopback-test")]
                if replace
                    && !self.exercised
                    && self.rows.is_empty()
                    && self.pending.is_none()
                    && self.route == "Local test"
                    && self.rooms.len() > 1
                {
                    self.exercised = true;
                    let other = self.rooms[1].id.clone();
                    field(&self.composer, "سلام از دورهم".into(), w, cx);
                    self.open(other, w, cx);
                    assert!(self.composer.read(cx).value().is_empty());
                    self.open(id, w, cx);
                    assert_eq!(self.composer.read(cx).value().as_ref(), "سلام از دورهم");
                    self.send(w, cx);
                }
                if tail && !older {
                    self.scroll.scroll_to_bottom()
                }
            }
            Event::Sent(p, response) => {
                self.sending = false;
                match response {
                    Ok(m) => {
                        self.pending = None;
                        if self.current == p.room {
                            merge(&mut self.rows, &p.room, vec![m]);
                            self.scroll.scroll_to_bottom();
                        }
                    }
                    Err(e) => {
                        self.error = e;
                    }
                }
            }
            _ => return,
        }
        cx.notify()
    }
}
impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .size_full()
            .flex()
            .bg(rgb(if self.legacy { 0x202431 } else { 0x202126 }))
            .text_size(px(if self.legacy { 13. } else { 14. }))
            .text_color(rgb(0xf1f2fa))
            .font_family("Segoe UI");
        let error = div()
            .text_sm()
            .text_color(rgb(0xffa49b))
            .child(self.error.clone());
        let width = window.viewport_size().width;
        let Some(me) = &self.me else {
            return root.child(self.welcome(window, cx));
        };
        let room = self.rooms.iter().find(|r| r.id == self.current);
        let side = self.channels(me, room, cx, width < px(860.));
        let mut feed = div()
            .id("history")
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_5()
            .py_3();
        if self.more {
            feed = feed.child(
                button("older", "Earlier messages", false).on_click(cx.listener(
                    |this, _, _, _| {
                        if let Some(first) = this.rows.first() {
                            let _ = this.tx.send(Command::Older(first.sequence));
                        }
                    },
                )),
            )
        }
        if !self.more
            && !self.loading
            && self.error.is_empty()
            && let Some(r) = room
        {
            feed = feed.child(self.intro(r))
        }
        if self.rows.is_empty() && (room.is_none() || self.loading) {
            feed = feed.child(muted(if self.loading {
                "Loading messages…"
            } else {
                "Join a channel or start a DM in Dorham, then refresh."
            }))
        }
        for row in &self.rows {
            let mine = row.author.id == me.id;
            let mut msg = div().py_2().flex().flex_col().gap_1().child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(if mine { 0x9c92ff } else { 0x6adcc2 }))
                            .child(row.author.display_name.clone()),
                    )
                    .child(muted(time_label(row.created_at))),
            );
            if row.deleted {
                msg = msg.child(muted("Message deleted"))
            } else {
                let rtl = row
                    .content
                    .chars()
                    .find(|c| c.is_alphabetic())
                    .is_some_and(|c| ('\u{0590}'..='\u{08ff}').contains(&c));
                msg = msg.child(
                    div()
                        .w_full()
                        .when(rtl, |d| d.text_right())
                        .child(row.content.clone()),
                );
                for file in &row.attachments {
                    msg = msg.child(muted(format!(
                        "Attachment  ·  {}",
                        file["name"].as_str().unwrap_or("File")
                    )))
                }
                for reaction in &row.reactions {
                    msg = msg.child(muted(format!(
                        "{}  {}",
                        reaction["emoji"].as_str().unwrap_or(""),
                        reaction["userIds"].as_array().map_or(0, Vec::len)
                    )))
                }
            }
            feed = feed.child(
                div()
                    .flex()
                    .gap_3()
                    .items_start()
                    .child(visual::message_avatar(&row.author.display_name, self.legacy).mt_2())
                    .child(msg.flex_1().min_w_0()),
            );
        }
        let mut main = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(self.top(room, cx, width))
            .child(feed)
            .when(!self.error.is_empty(), |d| {
                d.child(div().px_4().child(error))
            });
        if let Some(p) = &self.pending {
            let target = self
                .rooms
                .iter()
                .find(|r| r.id == p.room)
                .map_or("Conversation", |r| r.title.as_str());
            main = main.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .child(div().flex_1().min_w_0().truncate().child(muted(format!(
                        "{}  ·  {target}  ·  {}",
                        if self.sending {
                            "Sending"
                        } else {
                            "Unconfirmed"
                        },
                        p.text
                    ))))
                    .when(!self.sending, |d| {
                        d.child(button("retry", "Retry", true).on_click(cx.listener(
                            |this, _, _, cx| {
                                if !this.sending
                                    && !this.busy
                                    && let Some(p) = &this.pending
                                {
                                    this.sending = true;
                                    let _ = this.tx.send(Command::Send(p.clone()));
                                    cx.notify()
                                }
                            },
                        )))
                        .child(
                            button("discard", "Dismiss", false).on_click(cx.listener(
                                |this, _, _, cx| {
                                    if !this.sending {
                                        this.pending = None;
                                        cx.notify()
                                    }
                                },
                            )),
                        )
                    }),
            );
        }
        if room.is_some_and(|r| r.writable) {
            main = main.child(self.compose(cx));
        } else if room.is_some() {
            main = main.child(div().p_4().child(muted("Read only")))
        }
        root.child(self.rail(cx)).child(side).child(main).when(
            width >= px(1080.) && self.show_members && !self.server.is_empty(),
            |d| d.child(self.roster()),
        )
    }
}
fn time_label(ms: i64) -> String {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let ticks = (ms as i128 + 11644473600000) * 10000;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
        {
            return String::new();
        }
    }
    format!(
        "{:02}/{:02}   {:02}:{:02}",
        local.wMonth, local.wDay, local.wHour, local.wMinute
    )
}
fn main() {
    use windows_sys::{
        Win32::{
            Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError},
            System::Threading::CreateMutexW,
        },
        core::w,
    };
    let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, w!("Local\\DorhamGPUI25Preview")) };
    if mutex.is_null() {
        return;
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), w!("Dorham 2.5 Preview"));
            if !hwnd.is_null() {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetForegroundWindow(hwnd);
            }
            CloseHandle(mutex);
        }
        return;
    }
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(|cx| {
            gpui_component::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let bounds = placement::restore(cx);
            let opened = cx.open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("Dorham 2.5 Preview".into()),
                        ..Default::default()
                    }),
                    window_bounds: Some(bounds),
                    window_min_size: Some(size(px(650.), px(440.))),
                    ..Default::default()
                },
                |w, cx| {
                    w.set_window_title("Dorham 2.5 Preview");
                    w.on_window_should_close(cx, |w, _| {
                        placement::save(w.window_bounds());
                        true
                    });
                    let view = cx.new(|cx| Desktop::new(w, cx));
                    cx.new(|cx| Root::new(view, w, cx))
                },
            );
            cx.spawn(async move |cx| {
                if let Err(e) = opened.await {
                    eprintln!("Windows renderer initialization failed: {e:#}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            cx.activate(true);
        });
    unsafe {
        CloseHandle(mutex);
    }
}
