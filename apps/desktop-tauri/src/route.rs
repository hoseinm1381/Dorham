//! Per-WebView routing. Only Dorham's two TLS origins use this loopback listener.
//! The client and the original server retain the TLS session and certificate checks.
use std::{
    io::{Read, Write},
    net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    thread,
    time::Duration,
};
static ALTERNATE: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
use std::sync::{Arc, Mutex, Weak};
// Close pooled CONNECT sessions on a route change so WebView cannot reuse the old path.
static CLIENTS: Mutex<Vec<Weak<TcpStream>>> = Mutex::new(Vec::new());
pub fn select(value: bool) {
    let mut clients = CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
    if ALTERNATE.swap(value, Ordering::SeqCst) != value {
        for socket in clients.drain(..).filter_map(|s| s.upgrade()) {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}
pub fn backup() -> bool {
    ALTERNATE.load(Ordering::SeqCst)
}
static PORT: AtomicUsize = AtomicUsize::new(0);
pub fn port() -> usize {
    PORT.load(Ordering::Relaxed)
}

pub fn launch() -> Option<String> {
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    PORT.store(port as usize, Ordering::Relaxed);
    thread::Builder::new()
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                if ACTIVE.load(Ordering::Relaxed) >= 96 {
                    continue;
                }
                let _ = thread::Builder::new().spawn(move || {
                    ACTIVE.fetch_add(1, Ordering::Relaxed);
                    let _ = serve(stream, port);
                    ACTIVE.fetch_sub(1, Ordering::Relaxed);
                });
            }
        })
        .ok()?;
    Some(format!(
        "--proxy-pac-url=http://127.0.0.1:{port}/dorham.pac"
    ))
}

fn serve(mut client: TcpStream, port: u16) -> std::io::Result<()> {
    client.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut request = Vec::new();
    let mut chunk = [0; 4096];
    let end = loop {
        let n = client.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        request.extend_from_slice(&chunk[..n]);
        if let Some(i) = request.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if request.first() == Some(&0) && backup() {
            return tunnel(client, &request);
        }
        if request.len() > 8192 {
            return Ok(());
        }
    };
    let text = String::from_utf8_lossy(&request[..end]);
    let first = text.lines().next().unwrap_or_default();
    if first == "GET /dorham.pac HTTP/1.1" {
        let pac = format!(
            r#"function FindProxyForURL(url,host){{return (host==="dorhamapp.ir"||host==="voice.dorhamapp.ir")?"PROXY 127.0.0.1:{port}; DIRECT":"DIRECT";}}"#
        );
        return write!(
            client,
            "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            pac.len(),
            pac
        );
    }
    let destination = match first {
        "CONNECT dorhamapp.ir:443 HTTP/1.1" => "dorhamapp.ir:443",
        "CONNECT voice.dorhamapp.ir:443 HTTP/1.1" => "voice.dorhamapp.ir:443",
        _ => return Ok(()),
    };
    let session = Arc::new(client.try_clone()?);
    {
        let mut clients = CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
        clients.retain(|s| s.strong_count() > 0);
        clients.push(Arc::downgrade(&session));
    }
    if backup() {
        client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
        return tunnel(client, &request[end..]);
    }
    let Some(mut upstream) = destination.to_socket_addrs().ok().and_then(|mut ips| {
        ips.find_map(|addr| TcpStream::connect_timeout(&addr, Duration::from_secs(4)).ok())
    }) else {
        return client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n");
    };
    if backup() {
        return Ok(());
    }
    client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
    upstream.write_all(&request[end..])?;
    client.set_read_timeout(None)?;
    upstream.set_nodelay(true)?;
    client.set_nodelay(true)?;
    let mut outgoing = upstream.try_clone()?;
    let mut local = client.try_clone()?;
    let writer = thread::Builder::new().spawn(move || {
        let _ = std::io::copy(&mut local, &mut outgoing);
        let _ = outgoing.shutdown(Shutdown::Both);
    })?;
    let _ = std::io::copy(&mut upstream, &mut client);
    let _ = client.shutdown(Shutdown::Both);
    let _ = writer.join();
    Ok(())
}

use std::{ffi::c_void, ptr::null};
use windows_sys::{Win32::Networking::WinHttp::*, core::w};
struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> std::io::Result<Self> {
        if raw.is_null() {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

// One reader and one writer per connection. The thread is joined before its WinHTTP handle drops.
fn tunnel(mut client: TcpStream, pending: &[u8]) -> std::io::Result<()> {
    client.set_nodelay(true)?;
    client.set_read_timeout(Some(Duration::from_secs(155)))?;
    client.set_write_timeout(Some(Duration::from_secs(15)))?;
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("Dorham"),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 4000, 5000, 10000, 15000);
        let host = Handle::new(WinHttpConnect(session.0, w!("dorham.bot-keep.xyz"), 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            host.0,
            w!("GET"),
            w!("/dorham/v1"),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let no_redirect = WINHTTP_DISABLE_REDIRECTS;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&no_redirect as *const u32).cast(),
            4,
        ) == 0
            || WinHttpSetOption(req.0, WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, null(), 0) == 0
            || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        let ws = Handle::new(WinHttpWebSocketCompleteUpgrade(req.0, 0))?;
        drop(req);
        if !pending.is_empty()
            && WinHttpWebSocketSend(ws.0, 0, pending.as_ptr().cast(), pending.len() as u32) != 0
        {
            return Ok(());
        }
        let mut local = client.try_clone()?;
        let ptr = ws.0 as usize;
        let writer = thread::Builder::new().spawn(move || {
            let mut chunk = [0; 32768];
            while let Ok(n) = local.read(&mut chunk) {
                if n == 0 || WinHttpWebSocketSend(ptr as _, 0, chunk.as_ptr().cast(), n as u32) != 0
                {
                    break;
                }
            }
            WinHttpWebSocketShutdown(ptr as _, 1000, null(), 0);
        })?;
        let mut buf = [0; 32768];
        let (mut n, mut kind) = (0, 0);
        while WinHttpWebSocketReceive(
            ws.0,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut n,
            &mut kind,
        ) == 0
        {
            if !matches!(
                kind,
                WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE
                    | WINHTTP_WEB_SOCKET_BINARY_FRAGMENT_BUFFER_TYPE
            ) || client.write_all(&buf[..n as usize]).is_err()
            {
                break;
            }
        }
        let _ = client.shutdown(Shutdown::Both);
        let _ = writer.join();
    }
    Ok(())
}
