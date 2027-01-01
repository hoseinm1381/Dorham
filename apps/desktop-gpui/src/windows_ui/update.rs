//! Official Windows update protocol. The preview and test builds cannot
//! start a check, download, or installer. Credentials are never attached.
use super::Event;
use async_channel::Sender;
use reqwest::{StatusCode, blocking::Client, header};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::Security::Cryptography::{
    BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALGORITHM, BCRYPT_ECDSA_PUBLIC_P256_MAGIC,
    BCRYPT_KEY_HANDLE, BCryptCloseAlgorithmProvider, BCryptDestroyKey, BCryptImportKeyPair,
    BCryptOpenAlgorithmProvider, BCryptVerifySignature,
};

const ORIGIN: &str = "https://dorhamapp.ir";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const MAX_MANIFEST: usize = 16384;
const MAX_INSTALLER: u64 = 300 * 1024 * 1024;
#[cfg(test)]
#[path = "update_fixture.rs"]
mod fixture;

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Release {
    pub version: String,
    app_id: String,
    url: String,
    size: u64,
    sha256: String,
}

#[derive(Deserialize)]
struct Manifest {
    schema: u32,
    version: String,
    windows: Release,
    signature: Option<String>,
}

fn version(value: &str) -> Option<[u64; 3]> {
    let mut parts = value.split('.');
    let mut values = [0; 3];
    for value in &mut values {
        let part = parts.next()?;
        if part.is_empty()
            || (part.len() > 1 && part.starts_with('0'))
            || !part.bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        *value = part.parse().ok()?;
    }
    parts.next().is_none().then_some(values)
}

fn parse_manifest(bytes: &[u8]) -> Result<Release, String> {
    let manifest: Manifest =
        serde_json::from_slice(bytes).map_err(|_| "Invalid Windows release manifest")?;
    let file = manifest.windows;
    let url = format!(
        "{ORIGIN}/downloads/{0}/Dorham-{0}-Windows-x64.exe",
        file.version
    );
    if manifest.schema != 1
        || version(&file.version).is_none()
        || manifest.version != file.version
        || file.app_id != "com.dorham.chat"
        || file.url != url
        || !(1024..=MAX_INSTALLER).contains(&file.size)
        || file.sha256.len() != 64
        || !file
            .sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("Untrusted Windows release manifest".into());
    }
    if let Some(public) = option_env!("DORHAM_WINDOWS_MANIFEST_P256") {
        let signature = manifest
            .signature
            .as_deref()
            .ok_or("Unsigned Windows update manifest")?;
        let bytes = format!(
            "{}\n{}\n{}\n{}\n{}\n",
            file.version, file.app_id, file.url, file.size, file.sha256
        );
        if !verify_manifest_signature(public, signature, bytes.as_bytes()) {
            return Err("Untrusted Windows update signature".into());
        }
    }
    Ok(file)
}

fn hex64(value: &str) -> Option<[u8; 64]> {
    if value.len() != 128 || !value.bytes().all(|part| part.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0; 64];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

fn verify_manifest_signature(public: &str, signature: &str, payload: &[u8]) -> bool {
    let (Some(coordinates), Some(signature)) = (hex64(public), hex64(signature)) else {
        return false;
    };
    let mut blob = [0; 72];
    blob[..4].copy_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob[4..8].copy_from_slice(&32u32.to_le_bytes());
    blob[8..].copy_from_slice(&coordinates);
    let hash = Sha256::digest(payload);
    unsafe {
        let mut algorithm = Default::default();
        if BCryptOpenAlgorithmProvider(
            &mut algorithm,
            BCRYPT_ECDSA_P256_ALGORITHM,
            None,
            Default::default(),
        )
        .is_err()
        {
            return false;
        }
        let mut key = BCRYPT_KEY_HANDLE::default();
        let imported =
            BCryptImportKeyPair(algorithm, None, BCRYPT_ECCPUBLIC_BLOB, &mut key, &blob, 0).is_ok();
        let valid = imported
            && BCryptVerifySignature(key, None, &hash, &signature, Default::default()).is_ok();
        if imported {
            let _ = BCryptDestroyKey(key);
        }
        let _ = BCryptCloseAlgorithmProvider(algorithm, 0);
        valid
    }
}

fn verified(path: &Path, release: &Release) -> io::Result<File> {
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.len() != release.size {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid installer size",
        ));
    }
    // Allow the image loader to read the executable while blocking replacement.
    let mut file = OpenOptions::new().read(true).share_mode(1).open(path)?;
    let mut digest = Sha256::new();
    let mut count = 0;
    let mut chunk = [0; 65536];
    loop {
        let length = file.read(&mut chunk)?;
        if length == 0 {
            break;
        }
        count += length as u64;
        if count > release.size {
            break;
        }
        digest.update(&chunk[..length]);
    }
    if count != release.size || format!("{:x}", digest.finalize()) != release.sha256 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid installer checksum",
        ));
    }
    Ok(file)
}

pub(super) fn allowed() -> bool {
    cfg!(all(
        feature = "installed",
        not(any(debug_assertions, test, feature = "loopback-test"))
    )) && version(CURRENT).is_some()
        && option_env!("DORHAM_WINDOWS_MANIFEST_P256")
            .and_then(hex64)
            .is_some()
}
fn directory() -> Result<PathBuf, String> {
    crate::placement::directory()
        .map(|d| d.join("updates"))
        .ok_or_else(|| "The update folder is unavailable.".into())
}
fn installer(release: &Release) -> Result<PathBuf, String> {
    Ok(directory()?.join(format!(
        "installer-{}-{}.exe",
        release.version, release.sha256
    )))
}
fn obsolete_installer(name: &str, current: [u64; 3]) -> bool {
    let Some((release, hash)) = name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".partial"))
        .and_then(|stem| stem.strip_prefix("installer-"))
        .and_then(|stem| stem.split_once('-'))
    else {
        return false;
    };
    version(release).is_some_and(|v| v < current)
        && hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn prune_installers(folder: &Path, current: [u64; 3]) {
    // Never descend into subdirectories or follow Windows junctions.
    let ordinary = |m: &fs::Metadata| m.file_attributes() & 0x400 == 0;
    if !folder
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && ordinary(&m))
    {
        return;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| obsolete_installer(name, current))
            && entry.metadata().is_ok_and(|m| m.is_file() && ordinary(&m))
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}
fn client() -> Result<Client, String> {
    let mut setup = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(20));
    if crate::route::backup() {
        let port = crate::route::port();
        if port == 0 {
            return Err("Wait for the route to reconnect.".into());
        }
        setup = setup.proxy(
            reqwest::Proxy::https(format!("http://127.0.0.1:{port}"))
                .map_err(|_| "The backup route is unavailable.")?,
        );
    }
    setup
        .build()
        .map_err(|_| "Could not initialize the Windows update connection.".into())
}
fn latest(client: &Client) -> Result<Release, String> {
    request_manifest(client.get(format!("{ORIGIN}/downloads/windows.json")))
}
fn request_manifest(request: reqwest::blocking::RequestBuilder) -> Result<Release, String> {
    let reply = request
        .header(header::CACHE_CONTROL, "no-cache")
        .timeout(Duration::from_secs(15))
        .send()
        .map_err(|_| "The update service is unavailable.")?;
    if reply.status() != StatusCode::OK {
        return Err("The update service could not return a release.".into());
    }
    let mut bytes = Vec::new();
    reply
        .take(MAX_MANIFEST as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Update response interrupted.")?;
    if bytes.len() > MAX_MANIFEST {
        return Err("The update manifest is too large.".into());
    }
    parse_manifest(&bytes)
}
fn range_ok(
    release: &Release,
    offset: u64,
    status: StatusCode,
    range: Option<&str>,
    size: Option<u64>,
) -> bool {
    if offset >= release.size {
        return false;
    }
    match status {
        StatusCode::OK => range.is_none() && size.is_none_or(|n| n == release.size),
        StatusCode::PARTIAL_CONTENT => {
            offset > 0
                && range
                    == Some(
                        format!("bytes {}-{}/{}", offset, release.size - 1, release.size).as_str(),
                    )
                && size.is_none_or(|n| n == release.size - offset)
        }
        _ => false,
    }
}
const PAUSED: &str = "Download paused. Resume when you’re ready.";
fn check(pause: &AtomicBool) -> Result<(), String> {
    if pause.load(Ordering::Acquire) {
        Err(PAUSED.into())
    } else {
        Ok(())
    }
}
fn prepare(
    client: &Client,
    release: &Release,
    stop: &AtomicBool,
    progress: &impl Fn(u8),
) -> Result<(), String> {
    let destination = installer(release)?;
    fs::create_dir_all(directory()?).map_err(|_| "Windows could not create the update folder.")?;
    download_to(
        client.get(&release.url),
        &destination,
        release,
        stop,
        progress,
    )
}
fn download_to(
    request: reqwest::blocking::RequestBuilder,
    destination: &Path,
    release: &Release,
    stop: &AtomicBool,
    progress: &impl Fn(u8),
) -> Result<(), String> {
    check(stop)?;
    if verified(destination, release).is_ok() {
        return Ok(());
    }
    let temp = destination.with_extension("partial");
    let offset = match temp.symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.len() <= release.size => meta.len(),
        Ok(_) => return Err("The temporary installer does not match the release.".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
        _ => return Err("Windows could not read the previous download.".into()),
    };
    if offset < release.size {
        let mut req = request.header(header::ACCEPT_ENCODING, "identity");
        if offset > 0 {
            req = req.header(header::RANGE, format!("bytes={offset}-"))
        }
        let mut reply = req
            .send()
            .map_err(|_| "Could not download the Windows update.")?;
        let range = reply
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok());
        if !range_ok(
            release,
            offset,
            reply.status(),
            range,
            reply.content_length(),
        ) {
            return Err("The update has the wrong range or download size.".into());
        }
        check(stop)?;
        let append = reply.status() == StatusCode::PARTIAL_CONTENT;
        // Never follow a reparse point when writing partially downloaded data.
        let mut output = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(!append)
            .append(append)
            .custom_flags(0x00200000)
            .share_mode(0)
            .open(&temp)
            .map_err(|_| "The temporary update is in use.")?;
        if append
            && output
                .metadata()
                .map_err(|_| "Could not inspect update.")?
                .len()
                != offset
        {
            return Err("The download changed. Try again.".into());
        }
        let mut received = if append { offset } else { 0 };
        let mut last = 101;
        let mut buffer = [0; 65536];
        loop {
            check(stop)?;
            let n = reply
                .read(&mut buffer)
                .map_err(|_| "Connection interrupted. Retry to resume.")?;
            if n == 0 {
                break;
            }
            check(stop)?;
            received += n as u64;
            if received > release.size {
                return Err("The update exceeded the expected size.".into());
            }
            output
                .write_all(&buffer[..n])
                .map_err(|_| "Windows could not save the update. Check your free space.")?;
            let pct = (received * 100 / release.size).min(99) as u8;
            if last != pct {
                last = pct;
                progress(pct)
            }
        }
        output
            .sync_all()
            .map_err(|_| "Windows could not finish saving the download.")?;
        if received < release.size {
            return Err("The download stopped early. Retry to resume.".into());
        }
    }
    check(stop)?;
    if verified(&temp, release).is_err() {
        let _ = fs::remove_file(&temp);
        return Err("The checksum did not match. The installer was discarded.".into());
    }
    check(stop)?;
    fs::rename(&temp, destination)
        .map_err(|_| "Windows could not stage the verified download.".into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Job {
    Check,
    Download,
    Install,
}
pub(super) enum Report {
    Current(String),
    Available(Release),
    Progress(u8),
    Ready(Release),
    InvalidInstaller,
    Verified(Release, File),
    Error(String),
}
pub(super) struct Updater {
    pub message: String,
    pub job: Option<Job>,
    pub progress: u8,
    pub candidate: Option<Release>,
    pub ready: bool,
    pub next: Instant,
    pub failed: bool,
    pub paused: bool,
    pub install_pending: bool,
    pub interrupted: bool,
    generation: u64,
    stop: Arc<AtomicBool>,
}
impl Default for Updater {
    fn default() -> Self {
        let mut interrupted = false;
        let mut message = "No update check yet.".to_owned();
        if allowed() {
            if let Ok(folder) = directory() {
                let path = folder.join("pending-install");
                if let Some(current) = version(CURRENT) {
                    let _ = std::thread::Builder::new()
                        .name("Dorham update cleanup".into())
                        .spawn(move || prune_installers(&folder, current));
                }
                if let Ok(s) = fs::read_to_string(&path) {
                    if version(s.trim()) > version(CURRENT) {
                        interrupted = true;
                        message =
                            "The previous installation didn’t finish. You can try it again.".into()
                    } else {
                        let _ = fs::remove_file(path);
                    }
                }
            }
        } else {
            message = "Updates are managed by the installed version. This build is isolated.".into()
        }
        Self {
            message,
            job: None,
            progress: 0,
            candidate: None,
            ready: false,
            next: Instant::now() + Duration::from_secs(10),
            failed: false,
            paused: false,
            install_pending: false,
            interrupted,
            generation: 0,
            stop: Arc::default(),
        }
    }
}
impl Updater {
    pub fn tray_caption(&self, fa: bool) -> String {
        if !allowed() {
            return if fa {
                "تنظیمات ویندوز"
            } else {
                "Windows settings"
            }
            .into();
        }
        if self.install_pending {
            return if fa {
                "در حال نصب…"
            } else {
                "Installing…"
            }
            .into();
        }
        match self.job {
            Some(Job::Download) => {
                if fa {
                    format!("دریافت به‌روزرسانی {}%", self.progress)
                } else {
                    format!("Downloading update {}%", self.progress)
                }
            }
            Some(Job::Install) => if fa {
                "بررسی فایل نصب…"
            } else {
                "Verifying installer…"
            }
            .into(),
            Some(Job::Check) => if fa {
                "بررسی به‌روزرسانی…"
            } else {
                "Checking for updates…"
            }
            .into(),
            None => match &self.candidate {
                Some(release) if self.ready => {
                    if fa {
                        format!("بررسی به‌روزرسانی {}", release.version)
                    } else {
                        format!("Review update {}", release.version)
                    }
                }
                Some(_) => if fa {
                    "به‌روزرسانی موجود است"
                } else {
                    "Update available"
                }
                .into(),
                None => String::new(),
            },
        }
    }
    pub fn is_current(&self, id: u64) -> bool {
        id == self.generation && self.job.is_some()
    }
    pub fn pause(&mut self, by_user: bool) {
        let Some(job) = self.job.take() else { return };
        self.stop.store(true, Ordering::Release);
        self.paused = by_user;
        self.generation = self.generation.wrapping_add(1);
        self.message = match job {
            Job::Check => "Update check cancelled.",
            Job::Download => PAUSED,
            Job::Install => "Installation cancelled. The update is still ready.",
        }
        .to_owned();
        self.next = Instant::now() + Duration::from_secs(8);
    }
    pub fn begin(&mut self, job: Job, events: Sender<Event>) {
        if !allowed()
            || self.job.is_some()
            || self.install_pending
            || job != Job::Check && self.candidate.is_none()
            || job == Job::Install && !self.ready
        {
            return;
        }
        self.job = Some(job);
        self.failed = false;
        self.paused = false;
        self.message = match job {
            Job::Check => "Checking for Windows updates…",
            Job::Download => "Downloading the update…",
            Job::Install => "Verifying the installer…",
        }
        .to_owned();
        self.generation = self.generation.wrapping_add(1);
        let id = self.generation;
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        let wanted = self.candidate.clone();
        std::thread::spawn(move || {
            let report = |status| {
                let _ = events.try_send(Event::UpdateResult(id, status));
            };
            let action = || -> Result<Report, String> {
                let client = client()?;
                let release = latest(&client)?;
                check(&stop)?;
                if version(&release.version) <= version(CURRENT) {
                    return Ok(Report::Current(release.version));
                }
                if job == Job::Check || wanted.as_ref() != Some(&release) {
                    return Ok(Report::Available(release));
                }
                if job == Job::Download {
                    prepare(&client, &release, &stop, &|pct| {
                        report(Report::Progress(pct))
                    })?;
                    return Ok(Report::Ready(release));
                }
                // Keep replacement blocked between verification and CreateProcess.
                let Ok(locked) = verified(&installer(&release)?, &release) else {
                    return Ok(Report::InvalidInstaller);
                };
                check(&stop)?;
                Ok(Report::Verified(release, locked))
            };
            report(action().unwrap_or_else(Report::Error))
        });
    }
    pub fn receive(&mut self, id: u64, event: Report) -> Option<(Release, File)> {
        if id != self.generation || self.job.is_none() {
            return None;
        }
        let job = self.job.take();
        self.next = Instant::now() + Duration::from_secs(15 * 60);
        match event {
            Report::Current(release) => {
                self.candidate = None;
                self.failed = false;
                self.ready = false;
                self.progress = 0;
                self.message = if release == CURRENT {
                    "You’re using the latest version.".into()
                } else {
                    "Your version is newer than the published release.".into()
                }
            }
            Report::Available(release) => {
                if self.candidate.as_ref() != Some(&release) {
                    self.failed = false;
                    self.ready = false;
                    self.progress = 0
                }
                self.message = format!("Windows {} is available.", release.version);
                self.candidate = Some(release);
            }
            Report::Progress(n) => {
                self.progress = n;
                self.job = job;
                self.message = format!("Downloading… {n}%");
            }
            Report::Ready(release) => {
                self.progress = 100;
                self.ready = true;
                self.message = format!("Windows {} is ready to install.", release.version);
                self.candidate = Some(release);
            }
            Report::Verified(release, lock)
                if job == Some(Job::Install)
                    && self.ready
                    && self.candidate.as_ref() == Some(&release) =>
            {
                return Some((release, lock));
            }
            Report::Verified(..) | Report::InvalidInstaller => {
                self.ready = false;
                self.progress = 0;
                self.failed = true;
                self.message = "The installer is missing or changed. Download it again.".into();
            }
            Report::Error(e) => {
                if job == Some(Job::Install) {
                    // Recheck the feed after backoff. prepare() reuses a verified
                    // installer, then a fresh countdown precedes another attempt.
                    self.ready = false;
                    self.progress = 0;
                }
                self.failed = true;
                self.message = e;
                self.next = Instant::now() + Duration::from_secs(120);
            }
        }
        None
    }
    pub fn launch(
        &mut self,
        release: &Release,
        _lock: File,
    ) -> Result<std::process::Child, String> {
        if !allowed()
            || !self.ready
            || self.job.is_some()
            || self.candidate.as_ref() != Some(release)
            || version(&release.version) <= version(CURRENT)
            || self.install_pending
        {
            return Err("Review the current update before installing.".into());
        }
        let marker = directory()?.join("pending-install");
        crate::placement::write(&marker, release.version.as_bytes())
            .map_err(|_| "Could not prepare the Windows installer.")?;
        let process = Command::new(installer(release)?)
            .args(["/S", "--updated", "--force-run"])
            .creation_flags(0x08000008)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match process {
            Ok(child) => {
                self.install_pending = true;
                self.message = "Installing…".into();
                Ok(child)
            }
            Err(_) => {
                let _ = fs::remove_file(marker);
                Err("Could not launch the verified installer.".into())
            }
        }
    }
}
impl Drop for Updater {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release)
    }
}
#[cfg(test)]
mod tests {
    use super::{
        Job, Release, Report, Updater, allowed, parse_manifest, range_ok, verified, version,
    };
    use reqwest::StatusCode;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use std::fs;
    // Explicit release checks only. These paths never use the installed profile
    // or launch the installer. verify.mjs excludes them during isolated tests.
    #[test]
    #[ignore = "set DORHAM_CHECK_CANDIDATE to a signed Windows candidate directory"]
    fn check_signed_candidate() {
        let Some(dir) = std::env::var_os("DORHAM_CHECK_CANDIDATE") else {
            return;
        };
        assert!(option_env!("DORHAM_WINDOWS_MANIFEST_P256").is_some());
        let dir = std::path::Path::new(&dir);
        let bytes = fs::read(dir.join("windows.json")).unwrap();
        let release = parse_manifest(&bytes).unwrap();
        assert_eq!(release.version, super::CURRENT);
        let previous =
            parse_manifest(&fs::read(dir.join("previous-windows.json")).unwrap()).unwrap();
        assert!(version(&previous.version).unwrap() < version(&release.version).unwrap());
        let exe = dir
            .join("windows")
            .join(format!("Dorham-{}-Windows-x64.exe", release.version));
        verified(&exe, &release).unwrap();
        let mut modified: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        modified["windows"]["size"] = json!(release.size + 1);
        assert!(parse_manifest(&serde_json::to_vec(&modified).unwrap()).is_err());
        println!(
            "Accepted {} -> {} and rejected altered metadata",
            previous.version, release.version
        );
    }

    #[test]
    #[ignore = "set DORHAM_CHECK_PUBLIC_FEED to direct or backup"]
    fn check_public_feed() {
        let backup = match std::env::var("DORHAM_CHECK_PUBLIC_FEED").as_deref() {
            Ok("direct") => false,
            Ok("backup") => true,
            _ => return,
        };
        assert!(option_env!("DORHAM_WINDOWS_MANIFEST_P256").is_some());
        let api = crate::api::Api::connect(super::ORIGIN, backup).unwrap();
        assert!(api.store.is_none() && api.session.access.is_empty());
        let client = super::client().unwrap();
        let release = super::latest(&client).unwrap();
        let reply = client
            .get(&release.url)
            .header(reqwest::header::RANGE, "bytes=0-4095")
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .send()
            .unwrap();
        assert_eq!(reply.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            reply.headers()[reqwest::header::CONTENT_RANGE],
            format!("bytes 0-4095/{}", release.size)
        );
        let data = reply.bytes().unwrap();
        assert_eq!(data.len(), 4096);
        assert!(data.starts_with(b"MZ"));
        println!(
            "Verified Windows feed {} / {} bytes / {}",
            release.version, release.size, release.sha256
        );
    }
    #[test]
    fn no_installs_from_preview_or_test() {
        assert!(!allowed());
        assert_eq!(version("02.5.0"), None);
        assert_eq!(version("2.5.0-alpha.1"), None);
        assert_eq!(version("2.5.1"), Some([2, 5, 1]));
    }
    #[test]
    fn cleanup_only_matches_older_updater_artifacts() {
        let hash = "a".repeat(64);
        let old = |name: &str| super::obsolete_installer(name, [3, 0, 6]);
        assert!(old(&format!("installer-3.0.5-{hash}.exe")));
        assert!(old(&format!("installer-2.6.10-{hash}.partial")));
        assert!(!old(&format!("installer-3.0.6-{hash}.exe")));
        assert!(!old(&format!("installer-3.0.10-{hash}.partial")));
        assert!(!old(&format!("installer-3.0.5-{hash}.exe.bak")));
        assert!(!old(&format!("installer-3.0.5-{}.exe", "z".repeat(64))));
        assert!(!old("pending-install"));
    }
    #[test]
    fn final_check_failure_can_retry_after_backoff() {
        let before = std::time::Instant::now();
        let mut state = Updater::default();
        state.job = Some(Job::Install);
        state.ready = true;
        state.progress = 100;
        assert!(state.receive(0, Report::Error("offline".into())).is_none());
        assert!(state.failed && !state.ready && !state.paused);
        assert!(state.job.is_none() && !state.install_pending);
        assert!(state.next >= before + std::time::Duration::from_secs(120));
    }
    #[test]
    fn stale_results_and_background_downloads_cannot_launch_installers() {
        let mut state = Updater::default();
        let mut item = Release {
            version: "2.5.1".into(),
            url: String::new(),
            app_id: "com.dorham.chat".into(),
            size: 4096,
            sha256: "a".repeat(64),
        };
        let file = || fs::File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
        state.job = Some(Job::Download);
        state.candidate = Some(item.clone());
        assert!(state.receive(0, Report::Progress(42)).is_none());
        assert_eq!(state.progress, 42);
        state.pause(true);
        assert!(state.paused);
        assert!(state.receive(0, Report::Ready(item.clone())).is_none());
        assert!(!state.ready);
        state.job = Some(Job::Download);
        assert!(
            state
                .receive(1, Report::Verified(item.clone(), file()))
                .is_none()
        );
        assert!(!state.ready);
        state.job = Some(Job::Download);
        state.receive(1, Report::Ready(item.clone()));
        assert!(state.ready);
        state.job = Some(Job::Install);
        state.pause(true);
        assert!(
            state
                .receive(1, Report::Verified(item.clone(), file()))
                .is_none()
        );
        assert!(state.ready);
        state.job = Some(Job::Install);
        item.version = "2.5.2".into();
        state.receive(2, Report::Available(item));
        assert!(!state.ready);
        assert_eq!(state.progress, 0);
    }
    #[test]
    fn restrict_manifest_to_official_app_and_normalized_path() {
        let valid = json!({"schema":1,"version":"2.5.1","windows":{"version":"2.5.1","appId":"com.dorham.chat","url":"https://dorhamapp.ir/downloads/2.5.1/Dorham-2.5.1-Windows-x64.exe","size":4096,"sha256":"0".repeat(64)}});
        let parse = |v: &serde_json::Value| parse_manifest(&serde_json::to_vec(v).unwrap());
        assert_eq!(
            parse(&valid).is_ok(),
            option_env!("DORHAM_WINDOWS_MANIFEST_P256").is_none()
        );
        for (key, value) in [
            ("version", json!("2.5.2")),
            ("url", json!("https://example.test/installer.exe")),
            ("appId", json!("other")),
            ("sha256", json!("x".repeat(64))),
            ("size", json!(0)),
        ] {
            let mut item = valid.clone();
            item["windows"][key] = value;
            assert!(parse(&item).is_err())
        }
    }
    #[test]
    fn interrupted_download_requires_exact_range_and_checksum() {
        let path = std::env::temp_dir().join(format!("dorham-{}.test", uuid::Uuid::new_v4()));
        let body = vec![0xaau8; 4096];
        let checksum = format!("{:x}", Sha256::digest(&body));
        let release = Release {
            version: "2.5.1".into(),
            url: String::new(),
            app_id: "com.dorham.chat".into(),
            sha256: checksum,
            size: 4096,
        };
        assert!(range_ok(
            &release,
            2048,
            StatusCode::PARTIAL_CONTENT,
            Some("bytes 2048-4095/4096"),
            Some(2048)
        ));
        assert!(!range_ok(
            &release,
            2048,
            StatusCode::PARTIAL_CONTENT,
            Some("bytes 0-4095/4096"),
            Some(4096)
        ));
        assert!(!range_ok(&release, 2048, StatusCode::OK, None, Some(2048)));
        fs::write(&path, &body).unwrap();
        assert!(verified(&path, &release).is_ok());
        fs::write(&path, [0u8; 4096]).unwrap();
        assert!(verified(&path, &release).is_err());
        fs::remove_file(path).unwrap()
    }
}
