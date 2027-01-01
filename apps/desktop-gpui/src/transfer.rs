//! Cancellable transfers. Never give a transfer thread the refresh credential.
//! Server offsets are authoritative after an interruption. Only metadata and
//! the request identity are persisted, scoped to the current account and host.
use crate::{voice, worker};
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Client, Method, RequestBuilder, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, Instant},
};
use tokio::{
    sync::watch,
    time::{sleep, timeout},
};
use uuid::Uuid;
const MIB: u64 = 1024 * 1024;
const MAX: u64 = 100 * MIB;
const MIN: usize = 128 * 1024;
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Stage {
    Queued,
    Running,
    Paused,
    Ready,
    Failed,
    Cancelled,
    Saved,
    CancelPending,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Job {
    pub key: String,
    pub room: String,
    pub name: String,
    pub size: u64,
    pub file: PathBuf,
    pub remote: String,
    pub download: bool,
    #[serde(default)]
    pub paste: bool,
    pub done: u64,
    pub state: Stage,
    pub error: String,
    pub hash: String,
    pub started: bool,
    pub created: i64,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Intent {
    Run,
    Pause,
    Cancel,
}
#[derive(Clone)]
pub struct Endpoint {
    client: Client,
    pub origin: String,
    auth: watch::Receiver<String>,
    renew: std::sync::mpsc::Sender<worker::Command>,
}
#[derive(Debug)]
struct TemporaryTransfer;
impl std::fmt::Display for TemporaryTransfer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Transfer interrupted. Resume when your connection returns.")
    }
}
impl std::error::Error for TemporaryTransfer {}

fn retry_offset(status: u16) -> bool {
    matches!(status, 408 | 425 | 429 | 500..=599)
}

#[test]
fn offset_retries_only_temporary_http_errors() {
    for status in [408, 425, 429, 500, 502, 503, 504] {
        assert!(retry_offset(status));
    }
    for status in [400, 401, 403, 404, 409, 410, 413] {
        assert!(!retry_offset(status));
    }
}
fn remote_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
fn windows_device(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}
pub fn supported(name: &str) -> bool {
    !name.is_empty()
        && !windows_device(name)
        && name.chars().count() <= 180
        && !name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        && !name.ends_with(['.', ' '])
        && !name.contains(['\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}'])
}
pub fn pretty(n: u64) -> String {
    if n < MIB {
        format!("{:.0} KiB", n as f64 / 1024.)
    } else {
        format!("{:.1} MiB", n as f64 / MIB as f64)
    }
}
pub fn run(f: impl std::future::Future<Output = ()> + Send + 'static) {
    static WORKERS: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    WORKERS
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("dorham-transfer")
                .enable_all()
                .build()
                .unwrap()
        })
        .spawn(f);
}
// Progress samples can be coalesced, but a completion is what releases the
// corresponding UI slot. Wait asynchronously if the consumer is saturated.
pub async fn complete(pipe: &async_channel::Sender<worker::Event>, event: worker::Event) {
    let _ = pipe.send(event).await;
}

#[test]
fn terminal_events_survive_a_saturated_ui_pipe() {
    use futures_util::FutureExt;
    use worker::Event;
    let (pipe, events) = async_channel::bounded(1);
    for event in [
        Event::Transfer(Job::new(
            "room",
            PathBuf::new(),
            "a.png",
            1,
            String::new(),
            false,
        )),
        Event::Pasted("owner".into(), "room".into(), Err("failed".into())),
        Event::Result("photo".into(), Ok(Value::Null)),
    ] {
        assert!(pipe.try_send(Event::Offline).is_ok());
        let mut pending = std::pin::pin!(complete(&pipe, event));
        assert!(pending.as_mut().now_or_never().is_none());
        assert!(matches!(events.try_recv(), Ok(Event::Offline)));
        assert_eq!(pending.as_mut().now_or_never(), Some(()));
        assert!(events.try_recv().is_ok());
    }
}
impl Endpoint {
    pub(crate) fn asset_client(&self) -> reqwest::Client {
        self.client.clone()
    }
    pub fn from_live(
        origin: &str,
        h: &voice::Live,
        relay: bool,
        renew: std::sync::mpsc::Sender<worker::Command>,
    ) -> Result<Self> {
        Self::new(origin, h.auth.subscribe(), relay, renew)
    }
    pub fn new(
        origin: &str,
        auth: watch::Receiver<String>,
        relay: bool,
        renew: std::sync::mpsc::Sender<worker::Command>,
    ) -> Result<Self> {
        ensure!(
            crate::vault::origin(origin).as_deref() == Ok(origin),
            "Invalid file server."
        );
        let mut b = Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(11))
            .timeout(Duration::from_secs(90))
            .redirect(reqwest::redirect::Policy::none());
        if relay {
            ensure!(
                origin == crate::api::ORIGIN && crate::route::backup() && crate::route::port() != 0,
                "Reconnect before continuing the transfer."
            );
            b = b.proxy(reqwest::Proxy::https(format!(
                "http://127.0.0.1:{}",
                crate::route::port()
            ))?);
        }
        Ok(Self {
            client: b.build()?,
            origin: origin.to_owned(),
            auth,
            renew,
        })
    }
    pub async fn response(
        &self,
        method: Method,
        path: &str,
        build: impl Fn(RequestBuilder) -> RequestBuilder,
    ) -> Result<Response> {
        ensure!(
            path.starts_with('/') && !path.starts_with("//") && !path.contains(".."),
            "Invalid file request."
        );
        for attempt in 0..2 {
            let mut auth = self.auth.clone();
            let token = auth.borrow_and_update().clone();
            ensure!(
                !token.is_empty() && auth.has_changed().is_ok(),
                "Reconnect before continuing this transfer."
            );
            let request = self
                .client
                .request(method.clone(), format!("{}/api/v1{path}", self.origin))
                .bearer_auth(&token)
                .header("X-Dorham-Native", "1");
            let response = build(request).send().await.map_err(|_| TemporaryTransfer)?;
            if response.status().is_success() {
                return Ok(response);
            }
            let status = response.status().as_u16();
            if path.ends_with("/transfer") && retry_offset(status) {
                return Err(TemporaryTransfer.into());
            }
            let reason = response.json::<Value>().await.unwrap_or_default();
            if status == 401 && reason["error"]["code"] == "UNAUTHENTICATED" && attempt == 0 {
                if auth.borrow().as_str() == token {
                    let _ = self.renew.send(worker::Command::Renew);
                    timeout(Duration::from_secs(20), auth.changed())
                        .await
                        .context("Waiting for your connection. Resume when online.")?
                        .context("The account changed.")?;
                }
                continue;
            }
            bail!(
                "{}",
                reason["error"]["message"]
                    .as_str()
                    .unwrap_or(if status == 413 {
                        "The server refused the file size."
                    } else {
                        "The file request was interrupted. Try again."
                    })
            )
        }
        bail!("Your session is reconnecting. Please resume afterwards.")
    }
    pub async fn json(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value> {
        self.response(method, path, |r| {
            if let Some(b) = &body { r.json(b) } else { r }
        })
        .await?
        .json()
        .await
        .context("The server returned an incomplete transfer response.")
    }
    async fn upload_position(&self, path: &str) -> Result<Value> {
        for delay in [650, 1300, 2600, 0] {
            let read = async {
                self.response(Method::GET, path, |r| r)
                    .await?
                    .json::<Value>()
                    .await
                    .map_err(|_| anyhow::Error::new(TemporaryTransfer))
            };
            match read.await {
                Err(error) if delay != 0 && error.is::<TemporaryTransfer>() => {
                    sleep(Duration::from_millis(delay)).await;
                }
                result => return result,
            }
        }
        unreachable!()
    }
    pub async fn bytes(&self, path: &str, max: usize) -> Result<Vec<u8>> {
        let mut r = self.response(Method::GET, path, |r| r).await?;
        ensure!(
            r.content_length().unwrap_or_default() <= max as u64,
            "The preview is too large."
        );
        let mut out = vec![];
        while let Some(buf) = r.chunk().await? {
            ensure!(out.len() + buf.len() <= max, "The preview is too large.");
            out.extend_from_slice(&buf);
        }
        Ok(out)
    }
}
fn digest(f: &mut (impl Read + Seek + ?Sized)) -> Result<String> {
    f.rewind()?;
    let mut sha = Sha256::new();
    let mut data = vec![0; 128 * 1024];
    loop {
        let count = f.read(&mut data)?;
        if count == 0 {
            break;
        }
        sha.update(&data[..count])
    }
    Ok(format!("{:x}", sha.finalize()))
}
impl Job {
    pub fn paste(vault: &crate::vault::Vault, room: &str, bytes: &[u8]) -> Result<Self> {
        let mut j = Self::new(
            room,
            PathBuf::new(),
            &format!("Dorham-{}.png", crate::vault::now()),
            bytes.len() as u64,
            String::new(),
            false,
        );
        j.file = vault.paste(&j.key, bytes).map_err(anyhow::Error::msg)?;
        j.paste = true;
        Ok(j)
    }
    pub fn attach(room: &str, path: PathBuf) -> Result<Self> {
        let meta = path
            .metadata()
            .context("Windows cannot read the selected file.")?;
        ensure!(
            meta.is_file() && path.is_absolute(),
            "Drop files here, or compress a folder first."
        );
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("Choose a filename supported on Windows.")?;
        ensure!(
            supported(name),
            "Choose a valid Windows file name up to 180 characters."
        );
        ensure!(
            (1..=MAX).contains(&meta.len()),
            "Files must be non-empty and at most 100 MiB."
        );
        Ok(Self::new(
            room,
            path.clone(),
            name,
            meta.len(),
            String::new(),
            false,
        ))
    }
    pub fn download(room: &str, path: PathBuf, name: &str, id: &str, size: u64) -> Result<Self> {
        ensure!(
            path.is_absolute() && !path.exists(),
            "Choose a new file name so the existing file stays intact."
        );
        let chosen = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        ensure!(
            supported(chosen)
                && match (Path::new(name).extension(), path.extension()) {
                    (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                    (None, None) => true,
                    _ => false,
                },
            "Save with the original file extension."
        );
        ensure!(
            remote_id(id) && (1..=MAX).contains(&size),
            "Invalid attachment."
        );
        Ok(Self::new(room, path, name, size, id.to_owned(), true))
    }
    fn new(
        room: &str,
        file: PathBuf,
        name: &str,
        size: u64,
        remote: String,
        download: bool,
    ) -> Self {
        Self {
            key: Uuid::new_v4().to_string(),
            room: room.into(),
            file,
            name: name.into(),
            size,
            remote,
            download,
            done: 0,
            paste: false,
            state: Stage::Queued,
            error: String::new(),
            hash: String::new(),
            started: false,
            created: crate::vault::now(),
        }
    }
    fn partial(&self) -> Result<PathBuf> {
        ensure!(
            self.download && Uuid::parse_str(&self.key).is_ok(),
            "Invalid local transfer."
        );
        Ok(self
            .file
            .with_file_name(format!(".dorham-{}.part", self.key)))
    }
    pub fn discard_partial(&self) -> Result<()> {
        let path = self.partial()?;
        if self.started
            && path.is_absolute()
            && path.exists()
            && path.symlink_metadata()?.file_type().is_file()
        {
            fs::remove_file(path)?;
        }
        Ok(())
    }
    async fn reserve(&mut self, net: &Endpoint) -> Result<()> {
        if !self.remote.is_empty() {
            ensure!(remote_id(&self.remote), "Invalid attachment identifier.");
            return Ok(());
        }
        self.started = true;
        let reply=net.json(Method::POST,"/attachments",Some(json!({"requestId":self.key,"conversationId":self.room,"name":self.name,"size":self.size,"resumable":true}))).await?;
        let remote = reply["id"]
            .as_str()
            .filter(|s| remote_id(s))
            .context("No file reservation returned.")?;
        self.remote = remote.to_owned();
        ensure!(
            reply["resumable"] == true,
            "This server does not support resumable uploads."
        );
        Ok(())
    }
    async fn upload(
        &mut self,
        net: &Endpoint,
        report: &impl Fn(&Self),
        stop: &mut watch::Receiver<Intent>,
        slow: bool,
    ) -> Result<()> {
        trait Source: Read + Seek + Send {}
        impl<T: Read + Seek + Send> Source for T {}
        let mut file: Box<dyn Source> = if self.paste {
            let bytes = crate::vault::Vault::read_paste(&self.file).map_err(anyhow::Error::msg)?;
            ensure!(bytes.len() as u64 == self.size, "Paste the image again.");
            Box::new(std::io::Cursor::new(bytes))
        } else {
            let f = OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&self.file)
                .context("This file is locked, missing or has moved. Restore it and resume.")?;
            ensure!(
                f.metadata()?.len() == self.size,
                "The file changed. Remove it and attach it again."
            );
            Box::new(f)
        };
        let sha = digest(&mut file)?;
        ensure!(
            self.hash.is_empty() || self.hash == sha,
            "The source file changed. Remove it and attach it again."
        );
        self.hash = sha;
        if *stop.borrow() != Intent::Run {
            return Ok(());
        }
        self.started = true;
        report(self);
        // Keep the reservation reply even if the user pressed Cancel while
        // this request was in flight. Its id is needed to release the slot.
        self.reserve(net).await?;
        report(self);
        let path = format!("/attachments/{}", self.remote);
        let mut next = MIN;
        let mut retry = 0;
        'refresh: loop {
            if *stop.borrow() != Intent::Run {
                return Ok(());
            }
            let position = format!("{path}/transfer");
            let progress = tokio::select! {
                biased;
                _ = stop.changed() => return Ok(()),
                result = net.upload_position(&position) => result?,
            };
            self.done = progress["offset"]
                .as_u64()
                .filter(|n| *n <= self.size)
                .context("Invalid resume position.")?;
            report(self);
            if progress["state"] == "ready" {
                ensure!(self.done == self.size, "Incomplete upload.");
                return Ok(());
            }
            ensure!(
                progress["state"] == "reserved",
                "The reservation expired. Attach the file again."
            );
            file.seek(SeekFrom::Start(self.done))?;
            loop {
                if *stop.borrow() != Intent::Run {
                    return Ok(());
                }
                let count = next.min((self.size - self.done) as usize);
                let mut bytes = vec![0; count];
                file.read_exact(&mut bytes)?;
                let start = Instant::now();
                let request = async {
                    let res = net
                        .response(
                            Method::PATCH,
                            &format!("{path}/content?offset={}", self.done),
                            |r| {
                                r.header("Content-Type", "application/octet-stream")
                                    .body(bytes.clone())
                            },
                        )
                        .await?;
                    res.json::<Value>().await.context("No upload confirmation.")
                };
                let result = tokio::select! {biased;_=stop.changed()=>return Ok(()),r=request=>r};
                let reply = match result {
                    Ok(reply) => reply,
                    Err(_) if retry < 2 => {
                        retry += 1;
                        next = MIN;
                        tokio::select! {_=stop.changed()=>return Ok(()),_=sleep(Duration::from_millis(650*retry))=>{}}
                        continue 'refresh;
                    }
                    Err(e) => return Err(e),
                };
                let end = self.done + count as u64;
                ensure!(
                    reply["offset"] == end,
                    "The server returned an unexpected upload position."
                );
                self.done = end;
                report(self);
                if reply["state"] == "ready" {
                    ensure!(end == self.size, "Incomplete upload.");
                    return Ok(());
                }
                ensure!(
                    count > 0 && end < self.size,
                    "Upload still awaiting verification. Resume to check."
                );
                retry = 0;
                if slow {
                    sleep(Duration::from_millis(85)).await
                } else if start.elapsed() < Duration::from_millis(750) {
                    next = (next * 2).min(MIB as usize)
                } else if start.elapsed() > Duration::from_millis(2500) {
                    next = (next / 2).max(MIN)
                }
            }
        }
    }
    async fn receive(
        &mut self,
        net: &Endpoint,
        report: &impl Fn(&Self),
        stop: &mut watch::Receiver<Intent>,
        slow: bool,
    ) -> Result<()> {
        let temp = self.partial()?;
        ensure!(
            remote_id(&self.remote) && !self.file.exists(),
            "Download destination is occupied. Choose another filename."
        );
        if temp.exists() {
            ensure!(
                self.started && temp.symlink_metadata()?.file_type().is_file(),
                "Another file is using the temporary download path."
            )
        }
        let mut file = OpenOptions::new()
            .write(true)
            .read(true)
            .share_mode(0)
            .create_new(!temp.exists())
            .open(&temp)?;
        self.done = file.metadata()?.len();
        self.started = true;
        ensure!(
            self.done <= self.size,
            "The partially saved file is too large. Cancel and restart."
        );
        file.seek(SeekFrom::End(0))?;
        report(self);
        let mut last = Instant::now();
        if self.done < self.size {
            let offset = self.done;
            let path = format!("/attachments/{}/download", self.remote);
            let request = net.response(Method::GET, &path, |r| {
                if offset > 0 {
                    r.header("Range", format!("bytes={offset}-"))
                } else {
                    r
                }
            });
            let mut res = tokio::select! {_=stop.changed()=>return Ok(()),r=request=>r?};
            if offset > 0 {
                let expected = format!("bytes {}-{}/{}", offset, self.size - 1, self.size);
                ensure!(
                    res.status() == 206
                        && res
                            .headers()
                            .get("Content-Range")
                            .and_then(|v| v.to_str().ok())
                            == Some(&expected),
                    "This download could not be resumed safely."
                );
            }
            let sha = res
                .headers()
                .get("ETag")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .trim_matches('"');
            ensure!(
                sha.len() == 64
                    && sha.bytes().all(|b| b.is_ascii_hexdigit())
                    && (self.hash.is_empty() || self.hash == sha),
                "The attachment changed. Restart the download."
            );
            self.hash = sha.into();
            report(self);
            let mut mark = offset;
            loop {
                if *stop.borrow() != Intent::Run {
                    return Ok(());
                }
                let Some(chunk) = (tokio::select! {_=stop.changed()=>return Ok(()),r=res.chunk()=>r.context("Connection interrupted. Resume the download.")?})
                else {
                    break;
                };
                ensure!(
                    self.done + chunk.len() as u64 <= self.size,
                    "Unexpected file size."
                );
                file.write_all(&chunk)?;
                self.done += chunk.len() as u64;
                if self.done - mark >= MIN as u64 {
                    if mark == offset {
                        report(self)
                    }
                    mark = self.done;
                    if slow {
                        sleep(Duration::from_millis(70)).await
                    }
                }
                if last.elapsed() >= Duration::from_millis(100) {
                    report(self);
                    last = Instant::now()
                }
            }
        }
        if *stop.borrow() != Intent::Run {
            return Ok(());
        }
        ensure!(
            self.done == self.size && digest(&mut file)? == self.hash,
            "The download is incomplete or changed. Cancel and restart."
        );
        file.sync_all()?;
        drop(file);
        // Preserve Windows' Internet zone on NTFS. Never open a download automatically.
        let mut zone = temp.as_os_str().to_os_string();
        zone.push(":Zone.Identifier");
        let _ = fs::write(zone, b"[ZoneTransfer]\r\nZoneId=3\r\n");
        // Hard links fail if the chosen filename already exists. On exFAT,
        // copy through a create-new destination instead of replacing a file.
        if fs::hard_link(&temp, &self.file).is_err() {
            let mut dest = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&self.file)?;
            std::io::copy(&mut File::open(&temp)?, &mut dest)?;
            dest.sync_all()?;
        }
        let _ = fs::remove_file(temp);
        self.state = Stage::Saved;
        Ok(())
    }
    async fn cancel(&mut self, net: &Endpoint) -> Result<()> {
        if self.download {
            self.discard_partial()?;
        } else if self.started {
            if self.remote.is_empty() {
                ensure!(
                    Uuid::parse_str(&self.key).is_ok(),
                    "Invalid local transfer."
                );
                let lookup = net
                    .json(
                        Method::GET,
                        &format!("/uploads/reservation/{}", self.key),
                        None,
                    )
                    .await?;
                self.remote = lookup["id"]
                    .as_str()
                    .context("Waiting for a reservation lookup.")?
                    .to_owned();
                if self.remote.is_empty() {
                    self.state = Stage::Cancelled;
                    return Ok(());
                }
            }
            ensure!(remote_id(&self.remote), "Invalid attachment identifier.");
            let path = format!("/attachments/{}", self.remote);
            let body = json!({"requestId":Uuid::new_v4().to_string()});
            for i in 0..4 {
                match net.json(Method::DELETE, &path, Some(body.clone())).await {
                    Ok(_) => break,
                    Err(e) if i == 3 => return Err(e),
                    _ => sleep(Duration::from_millis(400 * (i + 1))).await,
                }
            }
        }
        self.state = Stage::Cancelled;
        Ok(())
    }
    pub async fn execute(
        mut self,
        net: &Endpoint,
        mut signal: watch::Receiver<Intent>,
        slow: bool,
        report: impl Fn(&Self),
    ) -> Self {
        self.state = Stage::Running;
        self.error.clear();
        let result = if *signal.borrow() != Intent::Run {
            Ok(())
        } else if self.download {
            self.receive(net, &report, &mut signal, slow).await
        } else {
            self.upload(net, &report, &mut signal, slow).await
        };
        let action = *signal.borrow();
        if self.state == Stage::Saved {
            return self;
        }
        if action == Intent::Cancel {
            if let Err(e) = self.cancel(net).await {
                self.state = Stage::CancelPending;
                self.error = e.to_string()
            }
        } else if action == Intent::Pause || signal.has_changed().is_err() {
            self.state = Stage::Paused
        } else if let Err(e) = result {
            self.state = Stage::Failed;
            self.error = e.to_string()
        } else if self.download {
            self.state = Stage::Paused
        } else {
            self.state = Stage::Ready
        }
        self
    }
}

#[test]
fn windows_attachment_names_do_not_target_devices() {
    for name in [
        "prn.txt",
        "NUL.backup.png",
        "Aux .zip",
        "lpt4.md",
        "COM³.csv",
        "conin$.json",
        "temp/secret.pdf",
        "..",
        "a.",
        "spoof\u{202e}exe",
    ] {
        assert!(!supported(name), "{name}")
    }
    for name in [
        "connect.txt",
        "موسیقی.mp3",
        "Photo 1.png",
        "LPT101.md",
        "archive.7z",
        "archive.rar",
        "setup.exe",
        "README",
        ".env",
        "doc.docx",
    ] {
        assert!(supported(name), "{name}")
    }
}
