use crate::{model::*, route};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::blocking::Client;
use serde_json::{Value, json};
use std::time::Duration;
use uuid::Uuid;

pub const ORIGIN: &str = "https://dorhamapp.ir";
type Result<T> = std::result::Result<T, String>;
pub struct Api {
    client: Client,
    origin: String,
    access: String,
    refresh: String,
    rotation: Option<Value>,
    account: String,
}
impl Api {
    pub fn connect(origin: &str, relay: bool) -> Result<Self> {
        let mut builder = Client::builder()
            .no_proxy()
            .user_agent("Dorham Native Windows/2.5 alpha")
            .timeout(Duration::from_secs(11))
            .redirect(reqwest::redirect::Policy::none());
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
        if client
            .get(format!("{origin}/ready"))
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.json::<Value>())
            .ok()
            .is_none_or(|v| v["status"] != "ready")
        {
            return Err("Dorham is unreachable. Check your connection.".into());
        }
        Ok(Self {
            client,
            origin: origin.into(),
            access: String::new(),
            refresh: String::new(),
            rotation: None,
            account: String::new(),
        })
    }
    fn raw(&self, path: &str, data: Option<&Value>) -> std::result::Result<Value, (u16, String)> {
        let url = format!("{}/api/v1{path}", self.origin);
        let mut req = if let Some(body) = data {
            self.client.post(url).json(body)
        } else {
            self.client.get(url)
        };
        if !self.access.is_empty() {
            req = req.bearer_auth(&self.access)
        }
        let res = req
            .header("X-Dorham-Native", "1")
            .send()
            .map_err(|_| (0, "Connection interrupted. Try again.".to_string()))?;
        let code = res.status();
        let v = res
            .json::<Value>()
            .map_err(|_| (code.as_u16(), "Invalid server response".to_string()))?;
        if !code.is_success() {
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
    fn tokens(&mut self, v: Value) -> Result<()> {
        let access = v["accessToken"].as_str().ok_or("Missing session")?;
        let refresh = v["refreshToken"].as_str().ok_or("Missing renewal")?;
        self.access = access.into();
        self.refresh = refresh.into();
        self.rotation = None;
        Ok(())
    }
    pub fn request(&mut self, path: &str, data: Option<&Value>) -> Result<Value> {
        match self.raw(path, data) {
            Err((401, _)) if !self.refresh.is_empty() => {
                let body=self.rotation.get_or_insert_with(||{
 let mut bytes=[0u8;32];bytes[..16].copy_from_slice(Uuid::new_v4().as_bytes());bytes[16..].copy_from_slice(Uuid::new_v4().as_bytes());
 json!({"requestId":Uuid::new_v4().to_string(),"refreshToken":self.refresh,"retryProof":URL_SAFE_NO_PAD.encode(bytes)})
 }).clone();
                let renewed = self
                    .raw("/auth/refresh-safe", Some(&body))
                    .map_err(|(_, s)| s)?;
                self.tokens(renewed)?;
                self.raw(path, data).map_err(|(_, s)| s)
            }
            r => r.map_err(|(_, s)| s),
        }
    }
    pub fn login(&mut self, user: &str, password: &str) -> Result<Snapshot> {
        let v=self.raw("/auth/login",Some(&json!({"requestId":Uuid::new_v4().to_string(),"username":user.trim(),"password":password}))).map_err(|(_,s)|s)?;
        self.tokens(v)?;
        let s = self.snapshot()?;
        self.account = s.me.id.clone();
        Ok(s)
    }
    pub fn snapshot(&mut self) -> Result<Snapshot> {
        serde_json::from_value(self.request("/bootstrap", None)?)
            .map_err(|e| format!("Invalid channel list: {e}"))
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
        if self.account.is_empty() || p.sender != self.account {
            return Err("Account changed".into());
        }
        let v = self.request(
            &format!("/messages?sender={}", self.account),
            Some(&p.body()),
        )?;
        p.confirm(v)
    }
    pub fn logout(&mut self) {
        if !self.access.is_empty() {
            let _ = self.request(
                "/auth/logout",
                Some(&json!({"requestId":Uuid::new_v4().to_string()})),
            );
        }
        self.access.clear();
        self.refresh.clear();
        self.account.clear();
        self.rotation = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        a.access = "expired".into();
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
