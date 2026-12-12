use crate::{
    api::{Api, ORIGIN},
    model::*,
};
use std::{
    sync::mpsc::{self, RecvTimeoutError},
    time::Duration,
};

pub enum Command {
    Connect,
    Login(String, String),
    Open(String),
    Older(u64),
    Send(Pending),
    Logout,
    Reload,
    Members(String),
}
pub enum Event {
    Connected(&'static str),
    Offline,
    SignedIn(Snapshot),
    LoggedOut,
    Error(String),
    Rows(String, History, bool, bool),
    Sent(Pending, Result<Message, String>),
    ReadError(String, String),
    Members(String, Vec<Member>),
}

pub fn start() -> (mpsc::Sender<Command>, async_channel::Receiver<Event>) {
    let (tx, rx) = mpsc::channel();
    let (result, events) = async_channel::unbounded();
    std::thread::spawn(move || {
        let mut api: Option<Api> = None;
        let mut active = String::new();
        let mut delay = 3;
        let mut cursor = None;
        let emit = |v| result.send_blocking(v).is_ok();
        loop {
            let command = match rx.recv_timeout(Duration::from_secs(delay)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) if active.is_empty() => continue,
                Err(RecvTimeoutError::Timeout) => None,
            };
            if matches!(command, Some(Command::Connect)) {
                if cfg!(feature = "loopback-test") {
                    match Api::connect("http://127.0.0.1:38473", false) {
                        Ok(client) => {
                            api = Some(client);
                            emit(Event::Connected("Local test"));
                        }
                        Err(_) => {
                            emit(Event::Offline);
                        }
                    }
                    continue;
                }
                let mut ready = false;
                for relay in [false, true] {
                    if let Ok(client) = Api::connect(ORIGIN, relay) {
                        api = Some(client);
                        ready = true;
                        emit(Event::Connected(if relay {
                            "Botkeep"
                        } else {
                            "TehranGaming"
                        }));
                        break;
                    }
                }
                if !ready {
                    emit(Event::Offline);
                }
                continue;
            }
            let Some(client) = api.as_mut() else { continue };
            let mut before = None;
            match command {
                Some(Command::Members(id)) => {
                    if let Ok(v) = client.request(&format!("/servers/{id}/members"), None)
                        && let Ok(rows) = serde_json::from_value(v)
                    {
                        emit(Event::Members(id, rows));
                    }
                    continue;
                }
                Some(Command::Login(u, p)) => {
                    match client.login(&u, &p) {
                        Ok(s) => {
                            emit(Event::SignedIn(s));
                        }
                        Err(e) => {
                            client.logout();
                            emit(Event::Error(e));
                        }
                    }
                    continue;
                }
                Some(Command::Logout) => {
                    active.clear();
                    client.logout();
                    emit(Event::LoggedOut);
                    continue;
                }
                Some(Command::Reload) => {
                    match client.snapshot() {
                        Ok(s) => {
                            active.clear();
                            emit(Event::SignedIn(s));
                        }
                        Err(e) => {
                            emit(Event::Error(e));
                        }
                    }
                    continue;
                }
                Some(Command::Open(id)) => {
                    active = id;
                    cursor = None;
                }
                Some(Command::Older(seq)) => before = Some(seq),
                Some(Command::Send(p)) => {
                    let response = client.send(&p);
                    emit(Event::Sent(p, response));
                    continue;
                }
                _ => {}
            }
            if active.is_empty() {
                continue;
            }
            let mut replace = before.is_none();
            let result = if let (Some(after), None) = (cursor, before) {
                match client.changes(&active, after) {
                    Ok(Some(delta)) if delta.messages.is_empty() => continue,
                    Ok(Some(delta)) => {
                        replace = false;
                        Ok(delta)
                    }
                    Ok(None) => client.history(&active, None),
                    Err(e) => Err(e),
                }
            } else {
                client.history(&active, before)
            };
            match result {
                Ok(h) => {
                    delay = 3;
                    if before.is_none() {
                        cursor = Some(h.sequence)
                    }
                    if !emit(Event::Rows(active.clone(), h, before.is_some(), replace)) {
                        break;
                    }
                }
                Err(e) => {
                    cursor = None;
                    delay = (delay * 2).min(30);
                    emit(Event::ReadError(active.clone(), e));
                }
            }
        }
    });
    (tx, events)
}
