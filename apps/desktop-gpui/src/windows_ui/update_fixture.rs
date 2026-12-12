//! Opt-in, localhost-only feed exercise. Payloads are synthetic inert bytes in
//! a private temporary directory. No installed paths, credentials, updater
//! worker, registry access or installer process are involved.
use super::{Release, download_to, request_manifest, verified};
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

struct Response<'a> {
    status: &'a str,
    headers: &'a str,
    declared: usize,
    bytes: &'a [u8],
}
fn ok(bytes: &[u8]) -> Response<'_> {
    Response {
        status: "200 OK",
        headers: "",
        declared: bytes.len(),
        bytes,
    }
}

/// Send exactly one response. Capture the request to verify resume offsets
/// and make sure no authentication or session fields can go to the feed.
fn serve<T>(
    path: &str,
    response: Response<'_>,
    range: Option<usize>,
    request: impl FnOnce(RequestBuilder) -> T,
) -> T {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let endpoint = listener.local_addr().unwrap();
    assert!(endpoint.ip().is_loopback());
    listener.set_nonblocking(true).unwrap();
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    thread::scope(|scope| {
        let worker = scope.spawn(move || {
            let until = Instant::now() + Duration::from_secs(5);
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, peer)) => {
                        assert!(peer.ip().is_loopback());
                        break socket;
                    }
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < until =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(_) => panic!("Expected one request on the loopback fixture"),
                }
            };
            // Winsock can inherit FIONBIO from the listening socket. Switch
            // back explicitly before reading the HTTP request line.
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line, format!("GET {path} HTTP/1.1\r\n"));
            let mut offset = None;
            loop {
                line.clear();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                let header = line.trim().to_ascii_lowercase();
                assert!(!header.starts_with("authorization:"));
                assert!(!header.starts_with("proxy-authorization:"));
                assert!(!header.starts_with("cookie:"));
                if let Some(value) = header.strip_prefix("range: bytes=") {
                    offset = Some(value.to_owned())
                }
            }
            assert_eq!(offset, range.map(|n| format!("{n}-")));
            write!(
                socket,
                "HTTP/1.1 {}\r\nConnection: close\r\nContent-Length: {}\r\n{}\r\n",
                response.status, response.declared, response.headers
            )
            .unwrap();
            // Cancelled or rejected responses may be closed before all bytes
            // have left the local socket.
            let _ = socket.write_all(response.bytes);
        });
        let value = request(client.get(format!("http://{endpoint}{path}")));
        worker.join().unwrap();
        value
    })
}

#[test]
fn isolated_update_feed_resume_cancel_and_reject_mismatch() {
    if std::env::var("DORHAM_UPDATER_FIXTURE").as_deref() != Ok("1") {
        return;
    }
    const MANIFEST: &str = "/downloads/windows.json";
    const BINARY: &str = "/downloads/2.5.1/Dorham-2.5.1-Windows-x64.exe";
    let body: Vec<u8> = (0..524288).map(|i| (i % 251) as u8).collect();
    let release = Release {
        version: "2.5.1".into(),
        url: format!("https://dorhamapp.ir{BINARY}"),
        app_id: "com.dorham.chat".into(),
        size: body.len() as u64,
        sha256: format!("{:x}", Sha256::digest(&body)),
    };
    let manifest=serde_json::to_vec(&json!({"schema":1,"version":"2.5.1","windows":{
        "appId":release.app_id,"url":release.url,"version":release.version,"size":release.size,"sha256":release.sha256
    }})).unwrap();
    let result = serve(MANIFEST, ok(&manifest), None, request_manifest);
    if option_env!("DORHAM_WINDOWS_MANIFEST_P256").is_some() {
        // Never bypass signature policy for fixtures.
        assert!(result.is_err())
    } else {
        assert!(result.unwrap() == release)
    }
    let redirected = Response {
        status: "302 Found",
        headers: "Location: /redirect-must-not-be-followed\r\n",
        ..ok(&[])
    };
    assert!(serve(MANIFEST, redirected, None, request_manifest).is_err());
    let large = vec![b' '; super::MAX_MANIFEST + 1];
    assert!(serve(MANIFEST, ok(&large), None, request_manifest).is_err());

    let directory = std::env::temp_dir().join(format!("dorham-feed-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&directory).unwrap();
    let path = directory.join("sample.bin");
    let incomplete = path.with_extension("partial");
    let stop = AtomicBool::new(false);
    let load = |request| download_to(request, &path, &release, &stop, &|_| {});
    let short = Response {
        declared: body.len(),
        ..ok(&body[..98304])
    };
    assert!(serve(BINARY, short, None, load).is_err());
    assert!(!path.exists());
    let offset = fs::metadata(&incomplete).unwrap().len() as usize;
    assert!((1..body.len()).contains(&offset));
    let invalid = Response {
        status: "206 Partial Content",
        headers: "Content-Range: bytes 0-5/6\r\n",
        ..ok(&body[offset..])
    };
    assert!(serve(BINARY, invalid, Some(offset), load).is_err());
    assert_eq!(fs::metadata(&incomplete).unwrap().len(), offset as u64);
    let range = |n| {
        format!(
            "Content-Range: bytes {n}-{}/{}\r\n",
            body.len() - 1,
            body.len()
        )
    };
    let content = range(offset);
    let chunk = Response {
        status: "206 Partial Content",
        headers: &content,
        ..ok(&body[offset..])
    };
    let cancelled = serve(BINARY, chunk, Some(offset), |request| {
        download_to(request, &path, &release, &stop, &|_| {
            stop.store(true, Ordering::Release);
        })
    });
    assert!(cancelled.is_err());
    assert!(!path.exists());
    let next = fs::metadata(&incomplete).unwrap().len() as usize;
    assert!(offset < next && next < body.len());
    stop.store(false, Ordering::Release);
    let header = range(next);
    let resume = Response {
        status: "206 Partial Content",
        headers: &header,
        ..ok(&body[next..])
    };
    serve(BINARY, resume, Some(next), load).unwrap();
    assert!(!incomplete.exists());
    let lock = verified(&path, &release).unwrap();
    assert!(fs::OpenOptions::new().write(true).open(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), body);
    drop(lock);
    fs::remove_file(&path).unwrap();

    let mut tampered = body.clone();
    tampered[4] ^= 1;
    assert!(serve(BINARY, ok(&tampered), None, load).is_err());
    assert!(!path.exists() && !incomplete.exists());
    fs::remove_dir(&directory).unwrap();
}
