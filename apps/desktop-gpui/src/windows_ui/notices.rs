//! Notifications stay in memory and use the existing Windows tray icon.
//! Keep one visible target and at most one recent pending message. A click
//! cannot carry a title, body, URL or untrusted action back to the UI.
use super::{Desktop, Guard};
use crate::model::Snapshot;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Shell::{
    NIF_INFO, NIF_REALTIME, NIIF_INFO, NIIF_NOSOUND, NIIF_RESPECT_QUIET_TIME, NIM_MODIFY,
    NOTIFYICONDATAW, QUNS_ACCEPTS_NOTIFICATIONS, SHQueryUserNotificationState, Shell_NotifyIconW,
};

#[derive(Clone, Eq, PartialEq)]
pub(super) struct Identity {
    account: String,
    origin: String,
    login: u64,
    // Any privacy/rule change invalidates visible and queued text, including
    // a notification waiting behind an earlier Windows balloon.
    previews: bool,
    revision: u64,
}
pub(super) struct Target {
    identity: Identity,
    pub room: String,
}
impl Target {
    fn valid(&self, identity: Option<&Identity>, accessible: bool) -> bool {
        accessible && !self.room.is_empty() && Some(&self.identity) == identity
    }
}
pub(super) struct Message {
    target: Target,
    title: [u16; 64],
    body: [u16; 256],
    created: Instant,
}
fn line<const N: usize>(text: &str) -> [u16; N] {
    let mut buffer = [0; N];
    let mut n = 0;
    let mut gap = false;
    for ch in text.chars() {
        if ch.is_control() || ch.is_whitespace() {
            gap = n > 0;
            continue;
        }
        if matches!(ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
            continue;
        }
        if n + usize::from(gap) + ch.len_utf16() >= N {
            break;
        }
        if gap {
            buffer[n] = 32;
            n += 1;
            gap = false
        }
        n += ch.encode_utf16(&mut buffer[n..]).len();
    }
    buffer
}
// A tray click may arrive after a channel was removed, permissions changed,
// or the recipient blocked a DM. Do not rely on the original alert decision.
fn accessible(snapshot: &Snapshot, room: &str) -> bool {
    if let Some(dm) = snapshot.dms.iter().find(|dm| dm.id == room) {
        return !dm.blocked
            && !dm.blocked_by_me
            && !dm.user.deleted
            && !snapshot.blocked_users.iter().any(|u| u.id == dm.user.id);
    }
    snapshot.channels.iter().any(|channel| {
        channel.conversation_id.as_deref() == Some(room)
            && channel.permissions["view"] != false
            && snapshot.servers.iter().any(|s| s.id == channel.server_id)
    })
}
impl Desktop {
    pub(super) fn windows_identity(&self) -> Option<Identity> {
        let me = self.me.as_ref()?;
        if me.id.is_empty()
            || me.id != self.snapshot.me.id
            || self.origin.is_empty()
            || !self.preferences.desktop_alerts
            || self.snapshot.me.status == "busy"
            || self.snapshot.me.must_change_password
            || self.rt.sending.is_some()
            || self.picker_open()
            || !self.access.codes.is_empty()
        {
            return None;
        }
        Some(Identity {
            account: me.id.clone(),
            origin: self.origin.clone(),
            login: self.rt.id,
            previews: self.preferences.message_previews,
            revision: self.preferences.notice_revision,
        })
    }
    pub(super) fn accepts_notice(&self, t: &Target) -> bool {
        !self.windows.guard.blocked()
            && t.valid(
                self.windows_identity().as_ref(),
                self.rooms.iter().any(|r| r.id == t.room) && accessible(&self.snapshot, &t.room),
            )
    }
    pub fn windows_notice(&mut self, room: &str, title: String, body: String) {
        if cfg!(any(test, feature = "loopback-test"))
            || self.windows.guard.blocked()
            || room.is_empty()
            || room.len() > 256
        {
            return;
        }
        // A first DM can precede its room list refresh. settings_alert
        // already screened the event. Recheck permissions before opening it.
        let Some(identity) = self.windows_identity() else {
            return;
        };
        if !super::native::in_background(&self.windows.guard) {
            return;
        }
        let mut title = line(if identity.previews { &title } else { "Dorham" });
        let mut body = line(if identity.previews {
            &body
        } else {
            self.tr("You have a new message.")
        });
        if title[0] == 0 {
            title = line("Dorham")
        }
        if body[0] == 0 {
            body = line(if self.snapshot.me.language.as_deref() == Some("fa-IR") {
                "پیام جدید"
            } else {
                "New message"
            })
        }
        if let Ok(mut shared) = self.windows.shared.lock() {
            shared.identity = Some(identity.clone());
            shared.pending = Some(Message {
                target: Target {
                    identity,
                    room: room.to_owned(),
                },
                title,
                body,
                created: Instant::now(),
            });
        }
    }
}

#[derive(Default)]
pub(super) struct TrayNotice {
    active: Option<(Target, Instant)>,
    pending: Option<Message>,
}
impl TrayNotice {
    pub fn dismiss(&mut self) {
        self.active = None
    }
    pub fn click(&mut self) -> Option<Target> {
        let (target, stamp) = self.active.take()?;
        self.pending = None;
        (stamp.elapsed() < Duration::from_secs(30)).then_some(target)
    }
    pub fn sync(
        &mut self,
        mut data: NOTIFYICONDATAW,
        guard: &Guard,
        ready: bool,
        identity: Option<&Identity>,
        pending: Option<Message>,
    ) {
        if cfg!(any(test, feature = "loopback-test")) {
            return;
        }
        if let Some(message) = pending {
            self.pending = Some(message)
        }
        if self.pending.is_none() && self.active.is_none() {
            return;
        }
        let allowed =
            ready && !guard.blocked() && identity.is_some() && super::native::in_background(guard);
        data.uFlags = NIF_INFO | NIF_REALTIME;
        data.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        if !allowed {
            self.pending = None
        }
        if let Some((target, stamp)) = &self.active {
            if !allowed
                || Some(&target.identity) != identity
                || stamp.elapsed() > Duration::from_secs(30)
            {
                self.active = None;
                // Empty szInfo removes the outstanding balloon.
                data.uFlags = NIF_INFO;
                unsafe {
                    Shell_NotifyIconW(NIM_MODIFY, &data);
                }
            }
            return;
        }
        let Some(message) = self.pending.take() else {
            return;
        };
        if message.created.elapsed() > Duration::from_secs(5)
            || Some(&message.target.identity) != identity
        {
            return;
        }
        let mut state = 0;
        if unsafe { SHQueryUserNotificationState(&mut state) } != 0
            || state != QUNS_ACCEPTS_NOTIFICATIONS
        {
            return;
        }
        data.szInfo = message.body;
        data.szInfoTitle = message.title;
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } != 0 {
            self.active = Some((message.target, Instant::now()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Identity, Snapshot, Target, TrayNotice, accessible, line};
    use std::time::{Duration, Instant};
    #[test]
    fn a_click_rechecks_channel_access_and_dm_blocks() {
        let mut state: Snapshot = serde_json::from_value(serde_json::json!({
            "servers":[{"id":"s"}],
            "channels":[{"serverId":"s","conversationId":"c"}],
            "dms":[{"id":"d","user":{"id":"recipient"}}]
        }))
        .unwrap();
        assert!(accessible(&state, "c") && accessible(&state, "d"));
        assert!(!accessible(&state, "missing"));
        state.channels[0].permissions = serde_json::json!({"view":false});
        state.dms[0].blocked_by_me = true;
        assert!(!accessible(&state, "c") && !accessible(&state, "d"));
    }
    #[test]
    fn notification_text_is_bounded_and_never_splits_utf16() {
        assert_eq!(line::<4>("🧡🧡")[2], 0);
        let raw = line::<64>(" \t  سلا\nم\u{202e}\0   تست  ");
        let count = raw.iter().position(|u| *u == 0).unwrap();
        assert_eq!(String::from_utf16(&raw[..count]).unwrap(), "سلا م تست");
        assert_eq!(line::<64>(&"x".repeat(200))[63], 0);
        assert_eq!(line::<256>(&"😃".repeat(300))[254], 0);
    }
    #[test]
    fn only_the_current_account_and_an_accessible_room_can_open() {
        let me = Identity {
            account: "me".into(),
            origin: "one".into(),
            login: 9,
            previews: true,
            revision: 1,
        };
        let target = || Target {
            identity: me.clone(),
            room: "room".into(),
        };
        let mut tray = TrayNotice {
            active: Some((target(), Instant::now())),
            pending: None,
        };
        let click = tray.click().unwrap();
        assert!(click.valid(Some(&me), true));
        assert!(!click.valid(Some(&me), false));
        assert!(!click.valid(None, true));
        assert!(!click.valid(
            Some(&Identity {
                previews: false,
                ..me.clone()
            }),
            true
        ));
        assert!(!click.valid(
            Some(&Identity {
                revision: 2,
                ..me.clone()
            }),
            true
        ));
        assert!(!click.valid(
            Some(&Identity {
                login: 10,
                ..me.clone()
            }),
            true
        ));
        assert!(!click.valid(
            Some(&Identity {
                origin: "other".into(),
                ..me.clone()
            }),
            true
        ));
        assert!(!click.valid(
            Some(&Identity {
                account: "other".into(),
                ..me.clone()
            }),
            true
        ));
        assert!(tray.click().is_none());
        tray.active = Some((target(), Instant::now() - Duration::from_secs(35)));
        assert!(tray.click().is_none());
    }
}
