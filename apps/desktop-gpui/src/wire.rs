//! Dorham uses the root Socket.IO namespace on Engine.IO v4. Keep heartbeats
//! and acknowledgements independent of audio, disk and UI work.
use crate::route;
use anyhow::{Result, anyhow, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::{mpsc, oneshot, watch},
    time::{interval, sleep, timeout},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, client_async_tls,
    tungstenite::{Message, client::IntoClientRequest},
};
use url::Url;
use uuid::Uuid;
pub type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;
pub type Reply = std::result::Result<Value, String>;

/// The CONNECT tunnel is limited to Dorham's official endpoints. The TLS
/// handshake always uses the original hostname, including certificate checks.
pub async fn connect(url: &Url, headers: Vec<livekit_net::Header>, relay: bool) -> Result<Ws> {
    let host = url.host_str().ok_or_else(|| anyhow!("Missing server"))?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| anyhow!("Missing port"))?;
    ensure!(
        url.scheme() == "wss"
            || (url.scheme() == "ws" && matches!(host, "127.0.0.1" | "localhost" | "::1")),
        "Insecure server"
    );
    let stream = if relay {
        ensure!(
            matches!(host, "dorhamapp.ir" | "voice.dorhamapp.ir") && port == 443 && route::backup(),
            "Invalid backup endpoint"
        );
        let mut s = TcpStream::connect(("127.0.0.1", route::port() as u16)).await?;
        s.write_all(format!("CONNECT {host}:443 HTTP/1.1\r\nHost: {host}:443\r\n\r\n").as_bytes())
            .await?;
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            ensure!(head.len() < 4096, "Invalid proxy response");
            head.push(s.read_u8().await?);
        }
        ensure!(head.starts_with(b"HTTP/1.1 200 "), "Backup unavailable");
        s
    } else {
        TcpStream::connect((host, port)).await?
    };
    stream.set_nodelay(true)?;
    let mut request = url.as_str().into_client_request()?;
    for header in headers {
        request.headers_mut().insert(
            tokio_tungstenite::tungstenite::http::HeaderName::from_bytes(header.name.as_bytes())?,
            header.value.parse()?,
        );
    }
    let (ws, _) = client_async_tls(request, stream).await?;
    Ok(ws)
}
#[derive(Debug)]
pub enum Incoming {
    Up,
    Down,
    Reauth,
    Push(String, Value),
}
#[derive(Clone)]
pub struct Wire {
    tx: mpsc::Sender<Call>,
}
struct Call {
    name: String,
    body: Value,
    reply: oneshot::Sender<Reply>,
    expires: Instant,
}
impl Wire {
    pub async fn call(&self, name: &str, body: Value) -> Reply {
        self.enqueue(name, body)?.await
    }
    // Queue synchronously so bursts of keyboard input cannot be reordered by spawned tasks.
    pub fn enqueue(
        &self,
        name: &str,
        mut body: Value,
    ) -> Result<impl std::future::Future<Output = Reply> + Send + use<>, String> {
        if let Some(fields) = body.as_object_mut() {
            fields
                .entry("requestId")
                .or_insert_with(|| json!(Uuid::new_v4().to_string()));
        }
        let (reply, rx) = oneshot::channel();
        self.tx
            .try_send(Call {
                name: name.to_string(),
                body,
                reply,
                expires: Instant::now()
                    + Duration::from_secs(if name == "share:input" { 1 } else { 12 }),
            })
            .map_err(|_| "Connection busy. Try again.".to_string())?;
        Ok(async move {
            timeout(Duration::from_secs(13), rx)
                .await
                .map_err(|_| "The room did not respond.".to_string())?
                .map_err(|_| "Dorham disconnected. Try again.".to_string())?
        })
    }
}
enum Packet {
    Ping(String),
    Ready,
    Denied,
    Close,
    Push(Option<u64>, String, Value),
    Ack(u64, Reply),
    Ignore,
}
fn parse(text: &str) -> Packet {
    if let Some(body) = text.strip_prefix('2') {
        return Packet::Ping(body.to_owned());
    }
    if text.starts_with("40") {
        return Packet::Ready;
    }
    if text.starts_with("44") {
        return Packet::Denied;
    }
    if text == "1" || text.starts_with("41") {
        return Packet::Close;
    }
    let Some(rest) = text.strip_prefix("42").or_else(|| text.strip_prefix("43")) else {
        return Packet::Ignore;
    };
    let Some(index) = rest.find('[') else {
        return Packet::Ignore;
    };
    let id = if index == 0 {
        None
    } else if let Ok(n) = rest[..index].parse::<u64>() {
        Some(n)
    } else {
        return Packet::Ignore;
    };
    let Ok(Value::Array(mut a)) = serde_json::from_str::<Value>(&rest[index..]) else {
        return Packet::Ignore;
    };
    if text.starts_with("42") {
        if let Some(event) = a.first().and_then(Value::as_str).map(str::to_owned) {
            return Packet::Push(
                id,
                event,
                if a.len() > 1 {
                    a.swap_remove(1)
                } else {
                    Value::Null
                },
            );
        }
    } else if let (Some(id), Some(answer)) = (id, a.first_mut()) {
        let reply = if answer["ok"] == true {
            Ok(answer["data"].take())
        } else {
            Err(answer["error"]["message"]
                .as_str()
                .unwrap_or("The server refused this action.")
                .to_owned())
        };
        return Packet::Ack(id, reply);
    }
    Packet::Ignore
}
async fn handshake(origin: &str, token: &str, relay: bool) -> Result<Ws> {
    let mut url = Url::parse(origin)?;
    url.set_scheme(if url.scheme() == "https" { "wss" } else { "ws" })
        .map_err(|_| anyhow!("Invalid server"))?;
    url.set_path("/socket.io/");
    url.set_query(Some("EIO=4&transport=websocket"));
    let mut ws = connect(&url, vec![], relay).await?;
    let first = ws
        .next()
        .await
        .ok_or_else(|| anyhow!("Missing handshake"))??;
    ensure!(first.to_text()?.starts_with("0{"), "Invalid handshake");
    ws.send(Message::text(format!("40{}", json!({"token":token}))))
        .await?;
    Ok(ws)
}
async fn pump(
    ws: &mut Ws,
    calls: &mut mpsc::Receiver<Call>,
    events: &mpsc::Sender<Incoming>,
) -> Result<()> {
    let mut ready = false;
    let mut pending = HashMap::<u64, Call>::new();
    let mut next = 0u64;
    let mut last = Instant::now();
    let mut tick = interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            _=tick.tick()=>{
                if last.elapsed()>Duration::from_secs(if ready{50}else{10}){bail!("Socket timed out")}
                // A black-holed TCP connection can otherwise outlive the 30s voice lease.
                if pending.values().any(|c| c.name=="voice:heartbeat" && c.expires <= Instant::now()+Duration::from_secs(4)) {
                    bail!("Voice heartbeat timed out");
                }
                pending.retain(|_,c|c.expires>Instant::now() && !c.reply.is_closed());
            }
            call=calls.recv(), if ready=>{
                let Some(call)=call else{return Ok(())};
                if call.reply.is_closed() || call.expires<Instant::now(){continue}
                #[cfg(test)]
                if call.name=="fixture:drop-local-transport"{
                    let _=call.reply.send(Ok(Value::Null));break
                }
                next=next.wrapping_add(1);
                let text=format!("42{next}{}",json!([call.name,call.body]));
                timeout(Duration::from_secs(5),ws.send(Message::text(text))).await??;
                pending.insert(next,call);
            }
            msg=ws.next()=>{
                let Some(m)=msg else{break};let m=m?;
                last=Instant::now();
                match m {
                    Message::Text(s)=>match parse(&s){
                        Packet::Ping(data)=>timeout(Duration::from_secs(5),ws.send(Message::text(format!("3{data}")))).await??,
                        Packet::Ready=>{ready=true;events.send(Incoming::Up).await?;}
                        Packet::Denied=>{events.send(Incoming::Reauth).await?;break}
                        Packet::Close=>break,
                        Packet::Ack(id,value)=>if let Some(call)=pending.remove(&id){let _=call.reply.send(value);},
                        Packet::Push(ack,name,data)=>{
                            if name=="connection:probe"{
                                if let Some(id)=ack{ws.send(Message::text(format!("43{id}[{{\"version\":1}}]"))).await?;}
                            }else{events.send(Incoming::Push(name,data)).await?;}
                        }
                        Packet::Ignore=>{}
                    },
                    Message::Close(_)=>break,
                    Message::Ping(_)=>ws.flush().await?,
                    _=>{}
                }
            }
        }
    }
    Ok(())
}
pub fn start(
    origin: String,
    mut auth: watch::Receiver<String>,
    relay: bool,
) -> (Wire, mpsc::Receiver<Incoming>) {
    let (tx, mut calls) = mpsc::channel::<Call>(128);
    let (events, out) = mpsc::channel::<Incoming>(512);
    tokio::spawn(async move {
        let mut backoff = 500u64;
        loop {
            let token = auth.borrow_and_update().clone();
            if token.is_empty() {
                break;
            }
            let start = Instant::now();
            let attempt = async {
                if let Ok(Ok(mut ws)) =
                    timeout(Duration::from_secs(12), handshake(&origin, &token, relay)).await
                {
                    let _ = pump(&mut ws, &mut calls, &events).await;
                }
            };
            tokio::select! {
                _ = events.closed() => break,
                changed = auth.changed() => {
                    if changed.is_err() || auth.borrow().is_empty() {
                        break;
                    }
                }
                _ = attempt => {}
            }
            if auth.borrow().is_empty() || events.send(Incoming::Down).await.is_err() {
                break;
            }
            if start.elapsed() > Duration::from_secs(15) {
                backoff = 500;
            }
            let wait = sleep(Duration::from_millis(backoff));
            tokio::pin!(wait);
            loop {
                tokio::select! {
                    _ = &mut wait => break,
                    _ = events.closed() => return,
                    changed = auth.changed() => {
                        if changed.is_err() || auth.borrow().is_empty() {
                            return;
                        }
                    }
                    c = calls.recv() => if let Some(call) = c {
                        let _ = call.reply.send(Err("Reconnecting. Try again in a moment.".into()));
                    } else {
                        return;
                    }
                }
            }
            backoff = (backoff * 2).min(8000);
        }
    });
    (Wire { tx }, out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protocol() {
        assert!(matches!(parse("2"), Packet::Ping(_)));
        assert!(matches!(
            parse("427[\"connection:probe\",{\"version\":1}]"),
            Packet::Push(Some(7), _, _)
        ));
        assert!(matches!(
            parse("4319[{\"ok\":true,\"data\":{\"room\":{}}}]"),
            Packet::Ack(19, Ok(_))
        ));
        assert!(
            matches!(parse("430[{\"ok\":false,\"error\":{\"message\":\"Blocked\"}}]"),Packet::Ack(0,Err(s)) if s=="Blocked")
        );
        for bad in [
            "",
            "4",
            "4😀",
            "42[",
            "43[]",
            "42bad[]",
            "42[]",
            "4310[null",
        ] {
            assert!(matches!(parse(bad), Packet::Ignore));
        }
    }

    #[tokio::test]
    async fn wire_cancels_immediately_when_auth_cleared_during_backoff() {
        let (auth_tx, auth_rx) = watch::channel("token".to_owned());
        let (_wire, mut events) = start("http://127.0.0.1:1".into(), auth_rx, false);
        let first = timeout(Duration::from_secs(3), events.recv()).await;
        assert!(matches!(first, Ok(Some(Incoming::Down))));
        let t0 = Instant::now();
        let _ = auth_tx.send(String::new());
        let closed = timeout(Duration::from_millis(300), events.recv()).await;
        assert!(
            matches!(closed, Ok(None)),
            "wire task should close promptly on auth clear: {closed:?}"
        );
        assert!(t0.elapsed() < Duration::from_millis(300));
    }
}

/// Optional public connectivity check. Only read the same readiness and
/// pre-authentication hello that the app receives. Never supply a token,
/// subscribe to a room, or read the Windows profile.
#[cfg(test)]
#[test]
#[ignore = "opt in with DORHAM_PUBLIC_READINESS=yes and run only this test"]
fn windows_public_readiness() {
    if std::env::var("DORHAM_PUBLIC_READINESS").as_deref() != Ok("yes") {
        return;
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut failures = Vec::new();
    for relay in [false, true] {
        let start = Instant::now();
        let route_name = if relay { "Botkeep" } else { "TehranGaming" };
        let ready = || -> Result<()> {
            let client =
                crate::api::Api::connect(crate::api::ORIGIN, relay).map_err(|e| anyhow!("{e}"))?;
            ensure!(
                client.session.access.is_empty()
                    && client.session.refresh.is_empty()
                    && client.store.is_none()
            );
            ensure!(crate::route::backup() == relay);
            let config = client
                .raw("/config", None)
                .map_err(|(status, _)| anyhow!("config returned {status}"))?;
            ensure!(
                config["publicUrl"]
                    .as_str()
                    .is_some_and(|s| s.trim_end_matches('/') == crate::api::ORIGIN),
                "Unexpected server"
            );
            ensure!(
                runtime.block_on(async {
                    timeout(Duration::from_secs(12), async {
                        let url =
                            Url::parse("wss://dorhamapp.ir/socket.io/?EIO=4&transport=websocket")?;
                        let mut ws = connect(&url, vec![], relay).await?;
                        let first = ws
                            .next()
                            .await
                            .ok_or_else(|| anyhow!("No initial frame"))??;
                        let valid = first.to_text()?.starts_with("0{");
                        ws.close(None).await?;
                        Ok::<bool, anyhow::Error>(valid)
                    })
                    .await?
                })?,
                "Bad opening frame"
            );
            Ok(())
        };
        match ready() {
            Ok(()) => println!(
                "{route_name} readiness, public configuration and initial WebSocket frame verified in {} ms",
                start.elapsed().as_millis()
            ),
            Err(e) => failures.push(format!("{route_name}: {e}")),
        }
        crate::route::select(false)
    }
    assert!(failures.is_empty(), "{failures:?}");
}
