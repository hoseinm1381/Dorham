use crate::vault::{Session, Vault};
use crate::{model::*, route};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::blocking::Client;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
pub const ROUTE_WINDOW: Duration = Duration::from_secs(11);
const PROBE_DELAY: Duration = Duration::from_millis(900);

/// Bound the entire launch phase, including retries. The HTTP client keeps its
/// regular timeout for chat and uploads after a short final probe succeeds.
fn ready_within(
    budget: Duration,
    delay: Duration,
    retry: bool,
    mut probe: impl FnMut(Duration) -> bool,
) -> bool {
    let start = Instant::now();
    loop {
        let left = budget.saturating_sub(start.elapsed());
        if left.is_zero() {
            return false;
        }
        if probe(left) {
            return true;
        }
        if !retry {
            return false;
        }
        let left = budget.saturating_sub(start.elapsed());
        if left.is_zero() {
            return false;
        }
        std::thread::sleep(delay.min(left))
    }
}

use uuid::Uuid;

pub const ORIGIN: &str = "https://dorhamapp.ir";
type Result<T> = std::result::Result<T, String>;
pub struct Api {
    pub(crate) client: Client,
    pub(crate) origin: String,
    pub session: Session,
    pub store: Option<Vault>,
    pub status: std::cell::Cell<u16>,
    pub(crate) last_code: std::cell::RefCell<String>,
    pub auth: Option<tokio::sync::watch::Sender<String>>,
}
impl Api {
    /// Parallel readers cannot rotate credentials or commit to the profile.
    /// Only the owning worker processes expiration and retries a rejected read.
    pub(crate) fn reader(&self) -> Self {
        Self {
            client: self.client.clone(),
            origin: self.origin.clone(),
            session: Session {
                origin: self.origin.clone(),
                access: self.session.access.clone(),
                ..Default::default()
            },
            store: None,
            auth: None,
            status: Default::default(),
            last_code: Default::default(),
        }
    }
    pub fn connect(origin: &str, relay: bool) -> Result<Self> {
        let mut builder = Client::builder()
            .no_proxy()
            .user_agent(concat!("Dorham Native Windows/", env!("CARGO_PKG_VERSION")))
            .timeout(ROUTE_WINDOW)
            .redirect(reqwest::redirect::Policy::none());
        if !relay && route::backup() {
            route::select(false)
        }
        if relay {
            if origin != ORIGIN {
                return Err("Relay unavailable for this server".into());
            }
            if route::port() == 0 {
                route::launch().ok_or("Could not start the local route")?;
            }
            route::select(true);
            builder = builder.proxy(
                reqwest::Proxy::https(format!("http://127.0.0.1:{}", route::port()))
                    .map_err(|_| "Invalid route")?,
            );
        }
        let client = builder
            .build()
            .map_err(|_| "Windows TLS initialization failed")?;
        if !ready_within(ROUTE_WINDOW, PROBE_DELAY, origin == ORIGIN, |left| {
            client
                .get(format!("{origin}/ready"))
                .timeout(left)
                .send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.json::<Value>())
                .inspect_err(|_error| {
                    #[cfg(test)]
                    if std::env::var("DORHAM_PUBLIC_READINESS").as_deref() == Ok("yes") {
                        eprintln!("Windows readiness failed with relay={relay}, {:?}", _error)
                    }
                })
                .ok()
                .is_some_and(|v| v["status"] == "ready")
        }) {
            return Err("Dorham is unreachable. Check your connection.".into());
        }
        Ok(Self {
            client,
            origin: origin.into(),
            session: Session {
                origin: origin.into(),
                ..Default::default()
            },
            store: None,
            auth: None,
            status: std::cell::Cell::new(0),
            last_code: Default::default(),
        })
    }
    pub(crate) fn raw(
        &self,
        path: &str,
        data: Option<&Value>,
    ) -> std::result::Result<Value, (u16, String)> {
        self.perform(if data.is_some() { "POST" } else { "GET" }, path, data)
    }
    fn perform(
        &self,
        method: &str,
        path: &str,
        data: Option<&Value>,
    ) -> std::result::Result<Value, (u16, String)> {
        self.status.set(0);
        self.last_code.borrow_mut().clear();
        let method = reqwest::Method::from_bytes(method.as_bytes())
            .map_err(|_| (0u16, "Invalid operation".to_string()))?;
        let mut req = self
            .client
            .request(method, format!("{}/api/v1{path}", self.origin));
        if let Some(data) = data {
            req = req.json(data);
        }
        if !self.session.access.is_empty() && path != "/auth/refresh-safe" {
            req = req.bearer_auth(&self.session.access)
        }
        let res = req
            .header("X-Dorham-Native", "1")
            .send()
            .map_err(|_| (0, "Connection interrupted. Try again.".to_string()))?;
        let code = res.status();
        self.status.set(code.as_u16());
        let v = res
            .json::<Value>()
            .map_err(|_| (code.as_u16(), "Invalid server response".to_string()))?;
        if !code.is_success() {
            *self.last_code.borrow_mut() =
                v["error"]["code"].as_str().unwrap_or_default().to_owned();
            return Err((
                code.as_u16(),
                v["error"]["message"]
                    .as_str()
                    .or(v["message"].as_str())
                    .unwrap_or("Request refused by server")
                    .into(),
            ));
        }
        Ok(v)
    }
    pub fn attach(&mut self, store: Vault, saved: Session) -> Result<()> {
        if saved.origin != self.origin && !saved.origin.is_empty() {
            return Err("Saved credentials belong to another server.".into());
        }
        self.store = Some(store);
        self.session = saved;
        self.session.origin = self.origin.clone();
        Ok(())
    }
    fn persist(&self) -> Result<()> {
        if let Some(v) = &self.store {
            v.commit(&self.session)?;
        }
        Ok(())
    }
    pub(crate) fn tokens(&mut self, v: Value) -> Result<()> {
        let access = v["accessToken"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Missing access token")?;
        let refresh = v["refreshToken"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Missing renewal")?;
        if access.len() < 20 || refresh.len() < 20 || !access.is_ascii() || !refresh.is_ascii() {
            return Err("Incomplete session response. Please retry.".into());
        }
        if let Some(id) = v["user"]["id"].as_str() {
            self.session.account = id.into();
            self.session.username = v["user"]["username"].as_str().unwrap_or_default().into();
        }
        self.session.access = access.into();
        self.session.refresh = refresh.into();
        self.session.rotation = None;
        self.session.revoked = false;
        self.session.issued = crate::vault::now();
        self.persist()?;
        if let Some(tx) = &self.auth {
            tx.send_replace(access.into());
        }
        Ok(())
    }
    pub fn renew(&mut self) -> Result<()> {
        if self.session.revoked || self.session.refresh.is_empty() {
            return Err("Please sign in again.".into());
        }
        if self.session.rotation.is_none() {
            let mut proof = [0u8; 32];
            proof[..16].copy_from_slice(Uuid::new_v4().as_bytes());
            proof[16..].copy_from_slice(Uuid::new_v4().as_bytes());
            self.session.rotation = Some(
                json!({"requestId":Uuid::new_v4().to_string(),"retryProof":URL_SAFE_NO_PAD.encode(proof)}),
            );
        }
        // Persist the proof before the server may consume the current refresh token.
        self.persist()?;
        let mut body = self.session.rotation.clone().unwrap();
        body["refreshToken"] = json!(self.session.refresh);
        match self.raw("/auth/refresh-safe", Some(&body)) {
            Ok(data) => self.tokens(data),
            Err((401, _)) if self.last_code.borrow().as_str() == "REFRESH_INVALID" => {
                self.session.revoked = true;
                let _ = self.persist();
                Err("The server no longer accepts this session. Please sign in again.".into())
            }
            Err((_, msg)) => Err(msg),
        }
    }
    pub fn request(&mut self, path: &str, data: Option<&Value>) -> Result<Value> {
        self.request_method(if data.is_some() { "POST" } else { "GET" }, path, data)
    }
    pub fn request_method(
        &mut self,
        method: &str,
        path: &str,
        data: Option<&Value>,
    ) -> Result<Value> {
        if self.session.revoked {
            return Err("Session ended on the server. Please sign in again.".into());
        }
        self.ensure_fresh()?;
        match self.perform(method, path, data) {
            Err((401, _))
                if !self.session.refresh.is_empty()
                    && self.last_code.borrow().as_str() == "UNAUTHENTICATED" =>
            {
                self.renew()?;
                self.perform(method, path, data).map_err(|(_, s)| s)
            }
            r => r.map_err(|(_, s)| s),
        }
    }
    pub(crate) fn ensure_fresh(&mut self) -> Result<()> {
        if !self.session.refresh.is_empty()
            && (self.session.rotation.is_some()
                || self.session.access.is_empty()
                || crate::vault::now() - self.session.issued > 13 * 60000)
        {
            self.renew()?;
        }
        Ok(())
    }
    #[cfg(test)]
    pub fn login(&mut self, user: &str, password: &str) -> Result<Snapshot> {
        let v=self.raw("/auth/login",Some(&json!({"requestId":Uuid::new_v4().to_string(),"username":user.trim(),"password":password}))).map_err(|(_,s)|s)?;
        self.tokens(v)?;
        self.snapshot()
    }
    pub fn snapshot(&mut self) -> Result<Snapshot> {
        let s: Snapshot = serde_json::from_value(self.request("/bootstrap", None)?)
            .map_err(|e| format!("Invalid channel list: {e}"))?;
        if s.me.id.is_empty()
            || (!self.session.account.is_empty() && self.session.account != s.me.id)
        {
            return Err("Unexpected account in server response.".into());
        }
        if self.session.account.is_empty() || self.session.username != s.me.username {
            self.session.account = s.me.id.clone();
            self.session.username = s.me.username.clone();
            self.persist()?
        }
        if let Some(v) = &self.store {
            let _ = v.save_snapshot(&self.session, &s);
        }
        Ok(s)
    }
    pub fn history(&mut self, id: &str, before: Option<u64>) -> Result<History> {
        let suffix = before.map(|s| format!("?before={s}")).unwrap_or_default();
        let path = format!("/conversations/{id}/messages{suffix}");
        serde_json::from_value(self.request(&path, None)?)
            .map_err(|e| format!("Invalid message history: {e}"))
    }
    pub fn changes(&mut self, id: &str, after: u64) -> Result<Option<History>> {
        let v = self.request(&format!("/conversations/{id}/messages?after={after}"), None)?;
        Ok(serde_json::from_value::<Delta>(v)
            .ok()
            .and_then(|d| d.parse(id, after)))
    }
    pub fn send(&mut self, p: &Pending) -> Result<Message> {
        if self.session.account.is_empty() || p.sender != self.session.account {
            return Err("Account changed".into());
        }
        let v = if let Some(id) = &p.edit {
            self.request_method(
                "PATCH",
                &format!("/messages/{id}"),
                Some(&serde_json::json!({"requestId":p.id,"content":p.text})),
            )?
        } else {
            self.request(
                &format!("/messages?sender={}", self.session.account),
                Some(&p.body()),
            )?
        };
        p.confirm(v)
    }
    pub fn logout(&mut self) {
        if !self.session.access.is_empty() {
            self.store = None;
            self.auth = None;
            let _ = self.request(
                "/auth/logout",
                Some(&json!({"requestId":Uuid::new_v4().to_string()})),
            );
        }
        self.session = Session {
            origin: self.origin.clone(),
            ..Default::default()
        };
        self.auth = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_launch_retries_a_transient_failure_without_extending_the_route_window() {
        let mut timeouts = vec![];
        assert!(ready_within(
            Duration::from_millis(1000),
            Duration::from_millis(3),
            true,
            |max| {
                timeouts.push(max);
                timeouts.len() == 2
            }
        ));
        assert_eq!(timeouts.len(), 2);
        assert!(timeouts[1] < timeouts[0]);
        let mut n = 0;
        assert!(!ready_within(
            Duration::from_millis(12),
            Duration::from_millis(50),
            true,
            |_| {
                n += 1;
                false
            }
        ));
        assert_eq!(n, 1);
        assert!(!ready_within(ROUTE_WINDOW, PROBE_DELAY, false, |_| {
            n += 1;
            false
        }));
        assert_eq!(n, 2);
        assert_eq!(ROUTE_WINDOW.as_millis(), 11000);
    }

    #[test]
    fn temporary_gateway_failures_keep_the_same_rotation() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = format!("http://{}", server.local_addr().unwrap());
        let access = "A".repeat(43);
        let refresh = "R".repeat(43);
        let ok = json!({"accessToken":access,"refreshToken":refresh}).to_string();
        let replies=[
            ("200 OK",r#"{"status":"ready"}"#),
            ("401 Unauthorized","<html>Gateway unavailable</html>"),
            ("401 Unauthorized",r#"{"error":{"code":"GATEWAY"}}"#),
            ("429 Too Many Requests","{}"),
            ("503 Service Unavailable","{}"),
            ("200 OK",r#"{"accessToken":"incomplete"}"#),
            ("200 OK",ok.as_str())
        ].map(|(code,body)|format!("HTTP/1.1 {code}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()));
        let server = std::thread::spawn(move || {
            for reply in replies {
                let (mut socket, _) = server.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut buf = vec![];
                let mut byte = [0];
                while !buf.ends_with(b"\r\n\r\n") && buf.len() < 8192 {
                    socket.read_exact(&mut byte).unwrap();
                    buf.push(byte[0]);
                }
                let header = String::from_utf8_lossy(&buf).to_ascii_lowercase();
                let n = header
                    .lines()
                    .find_map(|line| {
                        line.strip_prefix("content-length: ")
                            .and_then(|v| v.parse::<usize>().ok())
                    })
                    .unwrap_or_default();
                if n > 0 {
                    let mut b = vec![0; n.min(8192)];
                    socket.read_exact(&mut b).unwrap();
                }
                socket.write_all(reply.as_bytes()).unwrap();
            }
        });
        let store = Vault::open().unwrap();
        let mut a = Api::connect(&host, false).unwrap();
        let initial = "S".repeat(43);
        a.attach(
            store.clone(),
            Session {
                account: "qa".into(),
                refresh: initial.clone(),
                ..Default::default()
            },
        )
        .unwrap();
        let mut proof = None;
        for _ in 0..5 {
            assert!(a.renew().is_err());
            let saved = store.read().unwrap();
            assert!(!saved.revoked);
            assert_eq!(saved.refresh, initial);
            if proof.is_none() {
                proof = saved.rotation.clone()
            }
            assert!(proof.is_some());
            assert_eq!(proof, saved.rotation);
        }
        a.renew().unwrap();
        server.join().unwrap();
        assert_eq!(store.read().unwrap().refresh, refresh);
        assert!(a.session.rotation.is_none());
        assert!(a.renew().is_err());
        assert_eq!(store.read().unwrap().refresh, refresh);
        assert!(!a.session.revoked);
    }

    #[test]
    #[ignore = "requires isolated Go backend on loopback"]
    fn loopback() {
        let mut a = Api::connect("http://127.0.0.1:38473", false).unwrap();
        let username = format!("qa{}", &Uuid::new_v4().simple().to_string()[..10]);
        let password = Uuid::new_v4().to_string();
        let post = |mut v: Value| {
            v["requestId"] = json!(Uuid::new_v4().to_string());
            v
        };
        let registration = a
            .request(
                "/auth/register",
                Some(&post(
                    json!({"username":username,"password":password,"displayName":"Native QA"}),
                )),
            )
            .unwrap();
        a.tokens(registration).unwrap();
        a.logout();
        assert!(a.login(&username, "incorrect-password").is_err());
        let me = a.login(&username, &password).unwrap().me;
        a.request("/servers", Some(&post(json!({"name":"Private QA"}))))
            .unwrap();
        a.session.access = "expired".into();
        let rooms = a.snapshot().unwrap().rooms();
        let room = rooms.iter().find(|r| r.writable).unwrap();
        let p = Pending::new(&me.id, &room.id, "سلام Dorham");
        let m = a.send(&p).unwrap();
        assert_eq!(m.id, a.send(&p).unwrap().id);
        let history = a.history(&room.id, None).unwrap();
        assert_eq!(
            history
                .messages
                .iter()
                .filter(|row| row.content == p.text)
                .count(),
            1
        );
        assert!(
            a.history(&room.id, Some(m.sequence))
                .unwrap()
                .messages
                .iter()
                .all(|row| row.sequence < m.sequence)
        );
        assert!(
            a.changes(&room.id, history.sequence)
                .unwrap()
                .unwrap()
                .messages
                .is_empty()
        );
        let mut peer = Api::connect("http://127.0.0.1:38473", false).unwrap();
        let name = format!("qa{}", &Uuid::new_v4().simple().to_string()[..10]);
        let reg = peer
            .request(
                "/auth/register",
                Some(&post(
                    json!({"username":name,"password":password,"displayName":"Peer"}),
                )),
            )
            .unwrap();
        peer.tokens(reg).unwrap();
        peer.logout();
        let other = peer.login(&name, &password).unwrap().me;
        assert!(peer.history(&room.id, None).is_err());
        assert!(peer.send(&p).is_err());
        a.request("/dms", Some(&post(json!({"userId":other.id}))))
            .unwrap();
        let dm = a.snapshot().unwrap().dms.remove(0).id;
        let before = peer.history(&dm, None).unwrap().sequence;
        let dm_message = a.send(&Pending::new(&me.id, &dm, "one")).unwrap();
        let batch = peer.changes(&dm, before).unwrap().unwrap();
        assert_eq!(batch.messages[0].id, dm_message.id);
        peer.send(&Pending::new(&other.id, &dm, "two")).unwrap();
        assert_eq!(
            a.history(&dm, None)
                .unwrap()
                .messages
                .last()
                .unwrap()
                .content,
            "two"
        );
        peer.logout();
        a.logout();
        assert!(a.snapshot().is_err());
    }
}
