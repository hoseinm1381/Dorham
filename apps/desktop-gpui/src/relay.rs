//! Use Dorham's existing loopback bridge only for the two official TLS hosts.
//! Keep LiveKit's rotating TURN credentials in memory, replacing only the URL.
use crate::{route, wire};
use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use livekit_net::{Header, TransportError as Error, WsClient, WsConnectResult, WsConnection};
use livekit_protocol::{
    ClientConfigSetting, ClientConfiguration, IceServer, SignalResponse,
    signal_response::Message as Signal,
};
use prost::Message as ProstMessage;
use std::{
    sync::{Arc, Once},
    time::Duration,
};
use tokio::{sync::Mutex, time::timeout};
use tokio_tungstenite::tungstenite::Message;
use url::Url;
struct Client(Arc<dyn WsClient>);
struct Tunnel {
    send: Mutex<SplitSink<wire::Ws, Message>>,
    recv: Mutex<SplitStream<wire::Ws>>,
    port: usize,
}
pub fn install() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if let Some(native) = livekit_net::ws_client() {
            livekit_net::set_ws_client(Arc::new(Client(native)))
        }
    });
}
fn policy(
    servers: &mut Vec<IceServer>,
    config: &mut Option<ClientConfiguration>,
    port: usize,
) -> Result<(), Error> {
    servers.retain_mut(|s| {
        if s.username.is_empty() || s.credential.is_empty() {
            return false;
        }
        let valid = s.urls.iter().any(|u| {
            let u = u.to_ascii_lowercase();
            u.strip_prefix("turn:")
                .or_else(|| u.strip_prefix("turns:"))
                .is_some_and(|v| v.split([':', '?']).next() == Some("turn.dorhamapp.ir"))
        });
        if valid {
            s.urls = vec![format!("turn:127.0.0.1:{port}?transport=tcp")];
        }
        valid
    });
    if servers.is_empty() || port == 0 {
        return Err(Error::Connection(
            "No usable Dorham TURN server on the backup route".into(),
        ));
    }
    config.get_or_insert_default().force_relay = ClientConfigSetting::Enabled as i32;
    Ok(())
}
fn adapt(bytes: Vec<u8>, port: usize) -> Result<Vec<u8>, Error> {
    let mut res = SignalResponse::decode(bytes.as_slice())
        .map_err(|_| Error::Other("Invalid LiveKit response".into()))?;
    match res.message.as_mut() {
        Some(Signal::Join(join)) => {
            policy(&mut join.ice_servers, &mut join.client_configuration, port)?
        }
        Some(Signal::Reconnect(r)) if !r.ice_servers.is_empty() => {
            policy(&mut r.ice_servers, &mut r.client_configuration, port)?
        }
        _ => return Ok(bytes),
    }
    Ok(res.encode_to_vec())
}
#[async_trait::async_trait]
impl WsClient for Client {
    async fn connect(
        &self,
        url: String,
        headers: Vec<Header>,
        timeout_ms: u64,
    ) -> Result<WsConnectResult, Error> {
        if !route::backup() {
            return self.0.connect(url, headers, timeout_ms).await;
        }
        let url = Url::parse(&url).map_err(|_| Error::Other("Invalid SFU address".into()))?;
        if url.host_str() != Some("voice.dorhamapp.ir") || url.scheme() != "wss" {
            return Err(Error::Other("Unexpected backup destination".into()));
        }
        let stream = timeout(
            Duration::from_millis(timeout_ms.max(1000)),
            wire::connect(&url, headers, true),
        )
        .await
        .map_err(|_| Error::Timeout)?
        .map_err(|_| Error::Connection("Voice route failed".into()))?;
        let (send, recv) = stream.split();
        Ok(WsConnectResult {
            connection: Arc::new(Tunnel {
                send: Mutex::new(send),
                recv: Mutex::new(recv),
                port: route::port(),
            }),
        })
    }
}
#[async_trait::async_trait]
impl WsConnection for Tunnel {
    async fn send(&self, frame: Vec<u8>) -> Result<(), Error> {
        self.send
            .lock()
            .await
            .send(Message::binary(frame))
            .await
            .map_err(|_| Error::Closed)
    }
    async fn recv(&self) -> Result<Option<Vec<u8>>, Error> {
        loop {
            let next = self.recv.lock().await.next().await;
            match next {
                Some(Ok(Message::Binary(data))) => {
                    return adapt(data.to_vec(), self.port).map(Some);
                }
                Some(Ok(Message::Ping(_))) => self
                    .send
                    .lock()
                    .await
                    .flush()
                    .await
                    .map_err(|_| Error::Closed)?,
                Some(Ok(Message::Close(_))) | None => return Ok(None),
                Some(Err(_)) => return Err(Error::Closed),
                _ => {}
            }
        }
    }
    async fn close(&self) {
        let _ = self.send.lock().await.close().await;
    }
}
#[test]
fn rewrites_only_authenticated_dorham_turn() {
    let mut s = vec![
        IceServer {
            urls: vec!["turns:turn.dorhamapp.ir:443?transport=tcp".into()],
            username: "user".into(),
            credential: "test".into(),
        },
        IceServer {
            urls: vec!["turn:turn.dorhamapp.ir.invalid".into()],
            username: "x".into(),
            credential: "x".into(),
        },
    ];
    let mut config = None;
    policy(&mut s, &mut config, 41000).unwrap();
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].urls[0], "turn:127.0.0.1:41000?transport=tcp");
    assert_eq!(s[0].credential, "test");
    assert_eq!(
        config.unwrap().force_relay,
        ClientConfigSetting::Enabled as i32
    );
    assert!(policy(&mut vec![], &mut None, 41000).is_err());
}

/// Only our authenticated relay and the isolated fixture need a local TURN adapter.
#[unsafe(no_mangle)]
pub extern "C" fn dorham_local_turn() -> bool {
    cfg!(any(test, feature = "loopback-test")) || (route::backup() && route::port() != 0)
}
