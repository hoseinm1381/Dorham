//! Credentials, drafts and private snapshots are encrypted for the signed-in
//! Windows user. No account password is persisted. A failed read is never a
//! sign-out, and an interrupted replacement leaves the old document intact.
use crate::model::{History, Snapshot};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    },
    core::PCWSTR,
};
use zeroize::Zeroizing;
type Result<T> = std::result::Result<T, String>;
const MAX: usize = 32 * 1024 * 1024;
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Session {
    pub origin: String,
    pub account: String,
    pub access: String,
    pub refresh: String,
    pub rotation: Option<Value>,
    pub issued: i64,
    pub revoked: bool,
    pub username: String,
}
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
pub fn origin(s: &str) -> Result<String> {
    let u = url::Url::parse(s.trim()).map_err(|_| "Invalid Dorham server address")?;
    let local = matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "::1"));
    if !u.has_host()
        || !u.username().is_empty()
        || u.password().is_some()
        || !(u.scheme() == "https" || local && u.scheme() == "http")
    {
        return Err("Use an HTTPS Dorham address.".into());
    }
    Ok(u.origin().ascii_serialization())
}
fn dpapi(input: &[u8], protect: bool) -> Result<Vec<u8>> {
    if input.is_empty() || input.len() > MAX + 4096 {
        return Err("Invalid encrypted profile size.".into());
    }
    let src = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut dst = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let res = if protect {
            CryptProtectData(
                &src,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        } else {
            CryptUnprotectData(
                &src,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        };
        res.map_err(
            |_| "Windows could not unlock the Dorham profile. Your saved sign-in has been kept.",
        )?;
        if dst.pbData.is_null() {
            return Err("No credential data from Windows.".into());
        }
        let data = std::slice::from_raw_parts_mut(dst.pbData, dst.cbData as usize);
        let value = data.to_vec();
        if !protect {
            use zeroize::Zeroize;
            data.zeroize();
        }
        let _ = LocalFree(Some(HLOCAL(dst.pbData.cast())));
        Ok(value)
    }
}
#[derive(Clone)]
pub struct Vault {
    root: PathBuf,
    #[cfg(any(test, feature = "installed"))]
    previous: Option<PathBuf>,
}
impl Vault {
    pub fn open() -> Result<Self> {
        if cfg!(any(test, feature = "loopback-test")) {
            let isolated = std::env::var_os("DORHAM_FIXTURE_PROFILE")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    std::env::temp_dir().join(format!("DorhamTest-{}", Uuid::new_v4()))
                });
            return Self::at(isolated);
        }
        let root = PathBuf::from(
            std::env::var_os("LOCALAPPDATA").ok_or("Windows local app data unavailable")?,
        );
        #[cfg(feature = "installed")]
        {
            let profile = root.join("com.dorham.chat");
            let mut store = Self::at(profile.join("native"))?;
            store.previous = Some(profile.join("settings.json"));
            Ok(store)
        }
        #[cfg(not(feature = "installed"))]
        Self::at(root.join("DorhamGPUI-Preview"))
    }
    fn at(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root).map_err(|_| "Windows could not open the Dorham profile.")?;
        Ok(Self {
            root,
            #[cfg(any(test, feature = "installed"))]
            previous: None,
        })
    }
    fn key(&self, parts: &[&str]) -> PathBuf {
        let mut digest = Sha256::new();
        for part in parts {
            digest.update(part.as_bytes());
            digest.update([0]);
        }
        self.root.join(format!("{:x}.dpapi", digest.finalize()))
    }
    fn load<T: DeserializeOwned>(&self, p: &Path) -> Result<Option<T>> {
        let meta = match fs::metadata(p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("Your Windows profile is temporarily unavailable.".into()),
            Ok(m) => m,
        };
        if meta.len() > (MAX + 4096) as u64 {
            return Err("Cached document too large.".into());
        }
        let disk = fs::read(p).map_err(|_| "Could not read the Windows profile.")?;
        let bytes = Zeroizing::new(dpapi(&disk, false)?);
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| "Could not read the saved session. The original file is untouched.".into())
    }
    fn save<T: Serialize>(&self, p: &Path, value: &T) -> Result<()> {
        let raw =
            Zeroizing::new(serde_json::to_vec(value).map_err(|_| "Invalid profile contents")?);
        if raw.len() > MAX {
            return Err("Document exceeds local storage limit".into());
        }
        let cipher = dpapi(&raw, true)?;
        Self::atomic(p, &cipher)
    }
    fn atomic(p: &Path, cipher: &[u8]) -> Result<()> {
        let tmp = p.with_extension(format!("{}.tmp", Uuid::new_v4()));
        let written = (|| -> std::io::Result<()> {
            let mut f = OpenOptions::new().create_new(true).write(true).open(&tmp)?;
            f.write_all(cipher)?;
            f.sync_all()?;
            drop(f);
            fs::rename(&tmp, p)
        })();
        if written.is_err() {
            let _ = fs::remove_file(tmp);
            return Err("Dorham could not save your session. Check free disk space and Windows folder access.".into());
        }
        Ok(())
    }
    pub fn read(&self) -> Result<Session> {
        #[cfg(any(test, feature = "installed"))]
        if let Some(path) = &self.previous {
            return installed::read(path);
        }
        let s: Session = self
            .load(&self.root.join("session.dpapi"))?
            .unwrap_or_default();
        if !s.origin.is_empty() && origin(&s.origin)? != s.origin {
            return Err("Invalid cached server address.".into());
        }
        Ok(s)
    }
    pub fn commit(&self, s: &Session) -> Result<()> {
        #[cfg(any(test, feature = "installed"))]
        if let Some(path) = &self.previous {
            return installed::commit(path, s);
        }
        self.save(&self.root.join("session.dpapi"), s)
    }
    pub fn sign_out(&self, server: &str) -> Result<()> {
        self.commit(&Session {
            origin: server.to_owned(),
            ..Default::default()
        })
    }
    /// Carry forward an explicit local download location only during the
    /// first migration of that particular device session. Never probe a
    /// network share while restoring an account or opening the app offline.
    pub fn initial_download_folder(&self, server: &str, account: &str) -> Option<PathBuf> {
        #[cfg(any(test, feature = "installed"))]
        if let Some(path) = &self.previous {
            let session = self.read().ok()?;
            if session.origin != server
                || session.account != account
                || session.revoked
                || session.refresh.is_empty()
            {
                return None;
            }
            let settings = installed::document(path).ok()?;
            let old = PathBuf::from(settings.get("downloadFolder")?.as_str()?);
            use std::path::{Component, Prefix};
            if old.is_absolute()
                && matches!(old.components().next(),Some(Component::Prefix(root)) if matches!(root.kind(),Prefix::Disk(_)))
                && !old.components().any(|c| matches!(c, Component::ParentDir))
            {
                return Some(old);
            }
        }
        let _ = (server, account);
        None
    }
    pub fn snapshot(&self, s: &Session) -> Option<Snapshot> {
        if s.revoked || s.account.is_empty() || s.refresh.is_empty() {
            return None;
        }
        self.load::<Snapshot>(&self.key(&["snapshot", &s.origin, &s.account]))
            .ok()
            .flatten()
            .filter(|v| v.me.id == s.account)
    }
    pub fn save_snapshot(&self, s: &Session, data: &Snapshot) -> Result<()> {
        if data.me.id.is_empty() || s.account != data.me.id {
            return Err("The account changed.".into());
        }
        self.save(&self.key(&["snapshot", &s.origin, &s.account]), data)
    }
    pub fn get_history(&self, s: &Session, id: &str) -> Option<History> {
        if s.revoked || s.account.is_empty() || s.refresh.is_empty() {
            return None;
        }
        self.load(&self.key(&["chat", &s.origin, &s.account, id]))
            .ok()
            .flatten()
    }
    pub fn save_history(&self, s: &Session, id: &str, h: &History) -> Result<()> {
        let _lock = HISTORY_LOCK.lock().map_err(|_| "Cache unavailable.")?;
        self.save(&self.key(&["chat", &s.origin, &s.account, id]), h)
    }
    pub fn load_scoped<T: DeserializeOwned>(
        &self,
        server: &str,
        account: &str,
        kind: &str,
    ) -> Result<Option<T>> {
        self.load(&self.key(&[kind, server, account]))
    }
    pub fn save_scoped<T: Serialize>(
        &self,
        server: &str,
        account: &str,
        kind: &str,
        v: &T,
    ) -> Result<()> {
        self.save(&self.key(&[kind, server, account]), v)
    }
}
#[test]
fn encrypted_identity_and_recovery_survive_restart() {
    let root = std::env::temp_dir().join(format!("DorhamTest-{}", Uuid::new_v4()));
    let v = Vault::at(root.clone()).unwrap();
    let mut s = Session {
        access: "test-secret-one".into(),
        refresh: "test-secret-two".into(),
        origin: "https://example.test".into(),
        account: "one".into(),
        rotation: Some(serde_json::json!({"retryProof":"test-proof"})),
        ..Default::default()
    };
    v.commit(&s).unwrap();
    let mut snap = Snapshot::default();
    snap.me.id = "one".into();
    v.save_snapshot(&s, &snap).unwrap();
    let path = root.join("session.dpapi");
    let raw = fs::read(&path).unwrap();
    for phrase in ["test-secret", "test-proof", "example.test"] {
        assert!(!String::from_utf8_lossy(&raw).contains(phrase))
    }
    let next = Vault::at(root.clone()).unwrap();
    let restored = next.read().unwrap();
    assert_eq!(restored.refresh, s.refresh);
    assert_eq!(restored.rotation, s.rotation);
    assert!(next.snapshot(&restored).is_some());
    s.account = "other".into();
    assert!(next.snapshot(&s).is_none());
    s = restored;
    s.origin = "https://another.test".into();
    assert!(next.snapshot(&s).is_none());
    fs::write(&path, b"broken").unwrap();
    assert!(next.read().is_err());
    assert_eq!(fs::read(&path).unwrap(), b"broken");
    v.sign_out("https://example.test").unwrap();
    assert!(v.read().unwrap().refresh.is_empty());
    let _ = fs::remove_dir_all(root);
}
// The installed edition shares Dorham's Windows device credential so that
// an upgrade or rollback can resume the same partially completed rotation.
// The preview and tests never discover or open the production profile.
#[cfg(any(test, feature = "installed"))]
mod installed {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde_json::json;
    pub(super) fn document(path: &Path) -> Result<Value> {
        match fs::metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!({})),
            Ok(m) if m.len() <= 12 * 1024 * 1024 => {}
            _ => return Err(
                "Dorham could not read your Windows settings. Retrying will keep the file intact."
                    .into(),
            ),
        }
        let bytes = fs::read(path).map_err(|_| "Dorham settings are unavailable")?;
        serde_json::from_slice::<Value>(&bytes)
            .ok()
            .filter(|v| v.is_object())
            .ok_or_else(|| {
                "Dorham settings couldn’t be decoded. The original file has been kept.".into()
            })
    }
    fn unseal(value: &str) -> Result<Zeroizing<Vec<u8>>> {
        let cipher = STANDARD
            .decode(value)
            .map_err(|_| "Invalid Windows credential format")?;
        Ok(Zeroizing::new(dpapi(&cipher, false)?))
    }
    fn seal(data: &[u8]) -> Result<String> {
        Ok(STANDARD.encode(dpapi(data, true)?))
    }
    pub(super) fn read(path: &Path) -> Result<Session> {
        let settings = document(path)?;
        let server = match settings["server"].as_str() {
            Some(s) if !s.is_empty() => origin(s)?,
            _ => crate::api::ORIGIN.to_owned(),
        };
        let empty = Session {
            origin: server.clone(),
            ..Default::default()
        };
        let Some(old) = settings["secret"].as_str().filter(|s| !s.is_empty()) else {
            return Ok(empty);
        };
        let bytes = unseal(old)?;
        let credential = std::str::from_utf8(&bytes).map_err(|_| "Invalid protected session")?;
        let (refresh, rotation) = if credential.starts_with('{') {
            let parsed: Value = serde_json::from_str(credential)
                .map_err(|_| "Unable to read the pending renewal.")?;
            let proof = parsed["rotation"]["proof"]
                .as_str()
                .filter(|s| s.len() == 43)
                .ok_or("Missing renewal proof")?;
            let id = parsed["rotation"]["id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or("Missing renewal id")?;
            (
                parsed["token"].as_str().unwrap_or_default().to_owned(),
                Some(json!({"requestId":id,"retryProof":proof})),
            )
        } else {
            (credential.to_owned(), None)
        };
        if !(20..=512).contains(&refresh.len()) {
            return Err("Invalid stored session length. The credential has been kept.".into());
        }
        // Tauri may have signed out or switched users while rolled back.
        // Match the protected token AND pending proof before restoring a view.
        if let Some(record) = settings["gpuiSession"].as_str()
            && let Ok(raw) = unseal(record)
            && let Ok(s) = serde_json::from_slice::<Session>(&raw)
            && s.origin == server
            && s.refresh == refresh
            && s.rotation == rotation
        {
            return Ok(s);
        }
        Ok(Session {
            refresh,
            rotation,
            ..empty
        })
    }
    pub(super) fn commit(path: &Path, s: &Session) -> Result<()> {
        let mut settings = document(path)?;
        settings["server"] = json!(s.origin);
        if s.refresh.is_empty() || s.revoked {
            settings["secret"] = Value::Null;
            settings.as_object_mut().unwrap().remove("gpuiSession");
        } else {
            let compatibility = Zeroizing::new(if let Some(p) = &s.rotation {
                json!({"token":s.refresh,"rotation":{"id":p["requestId"],"proof":p["retryProof"]}})
                    .to_string()
            } else {
                s.refresh.clone()
            });
            settings["secret"] = json!(seal(compatibility.as_bytes())?);
            let session = Zeroizing::new(
                serde_json::to_vec(s).map_err(|_| "Unable to encode device profile")?,
            );
            settings["gpuiSession"] = json!(seal(&session)?);
        }
        Vault::atomic(
            path,
            &serde_json::to_vec(&settings).map_err(|_| "Unable to encode Dorham settings")?,
        )
    }
    #[test]
    fn tauri_upgrade_and_rollback_both_retain_rotating_login() {
        let folder = std::env::temp_dir().join(format!("DorhamTest-{}", Uuid::new_v4()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("settings.json");
        let token = Uuid::new_v4().simple().to_string();
        let settings = json!({"server":"https://example.test","voiceOverlay":{"enabled":true},"secret":seal(token.as_bytes()).unwrap()});
        fs::write(&path, settings.to_string()).unwrap();
        let mut s = read(&path).unwrap();
        assert_eq!(s.refresh, token);
        assert_eq!(s.origin, "https://example.test");
        let proof = "A".repeat(43);
        s.account = "test1".into();
        s.rotation = Some(json!({"requestId":"rotation1","retryProof":proof}));
        commit(&path, &s).unwrap();
        let mut saved = document(&path).unwrap();
        assert_eq!(saved["voiceOverlay"]["enabled"], true);
        assert!(!saved.to_string().contains(&token));
        let old: Value =
            serde_json::from_slice(&unseal(saved["secret"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(old["rotation"]["id"], "rotation1");
        assert_eq!(old["rotation"]["proof"], proof);
        assert_eq!(read(&path).unwrap().account, "test1");
        saved.as_object_mut().unwrap().remove("gpuiSession");
        fs::write(&path, saved.to_string()).unwrap();
        assert_eq!(read(&path).unwrap().rotation, s.rotation);
        s.rotation = None;
        s.refresh = Uuid::new_v4().simple().to_string();
        commit(&path, &s).unwrap();
        let raw = document(&path).unwrap();
        assert_eq!(
            unseal(raw["secret"].as_str().unwrap()).unwrap().as_slice(),
            s.refresh.as_bytes()
        );
        commit(
            &path,
            &Session {
                origin: s.origin,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(read(&path).unwrap().refresh.is_empty());
        assert!(document(&path).unwrap()["secret"].is_null());
        let _ = fs::remove_dir_all(folder);
    }
}

// Cached previews have one-way hashed paths. The index contains source IDs,
// never filesystem paths. Unrecognized or unowned files are left untouched.
static CACHE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static HISTORY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

// A newer client may add data to these documents that is not disposable.
// Be stricter when deleting a document than when opening a conversation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CachedHistory {
    messages: Vec<crate::model::Message>,
    #[serde(rename = "sequence")]
    _sequence: u64,
    #[serde(rename = "hasMore")]
    _has_more: bool,
}
pub const DEFAULT_CACHE_MIB: u64 = 96;
pub const CACHE_LIMITS: [u64; 5] = [25, 50, 100, 250, 500];
pub fn cache_limit(mib: u64) -> u64 {
    if CACHE_LIMITS.contains(&mib) {
        mib
    } else {
        DEFAULT_CACHE_MIB
    }
}

#[derive(Default, Deserialize, Serialize)]
struct PreviewIndex {
    limit: u64,
    sources: Vec<(String, u64)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CacheAction {
    Measure,
    ClearMessages,
    ClearImages,
    SetLimit(u64),
}

#[derive(Default)]
pub struct CacheUsage {
    pub messages: u64,
    pub images: u64,
    pub incomplete: bool,
}

fn regular_size(p: &Path) -> Option<u64> {
    use std::os::windows::fs::MetadataExt;
    let m = fs::symlink_metadata(p).ok()?;
    (m.is_file() && m.file_attributes() & 0x400 == 0).then_some(m.len())
}

impl Vault {
    fn preview_path(&self, server: &str, owner: &str, source: &str) -> PathBuf {
        self.key(&["picture", server, owner, source])
            .with_extension("image")
    }

    fn preview_index(&self, server: &str, owner: &str) -> Result<PreviewIndex> {
        Ok(self
            .load_scoped(server, owner, "preview-index")?
            .unwrap_or_default())
    }

    fn evict_previews(
        &self,
        server: &str,
        owner: &str,
        index: &mut PreviewIndex,
        clear: bool,
    ) -> Result<()> {
        let budget = cache_limit(index.limit) * 1024 * 1024;
        let mut total = 0u64;
        index.sources.retain(|(source, size)| {
            if clear || total.saturating_add(*size) > budget {
                let path = self.preview_path(server, owner, source);
                // Refuse to remove unreadable or substituted documents.
                if regular_size(&path) == Some(*size)
                    && *size <= 2_100_000
                    && fs::read(&path)
                        .ok()
                        .is_some_and(|data| dpapi(&data, false).is_ok())
                    && fs::remove_file(&path).is_ok()
                {
                    return false;
                }
            }
            total = total.saturating_add(*size);
            true
        });
        self.save_scoped(server, owner, "preview-index", index)
    }

    fn remember_preview(&self, server: &str, owner: &str, source: &str, size: u64) {
        let Ok(mut index) = self.preview_index(server, owner) else {
            return;
        };
        if index
            .sources
            .iter()
            .any(|(id, n)| id == source && *n == size)
        {
            return;
        }
        index.sources.retain(|(id, _)| id != source);
        index.sources.insert(0, (source.into(), size));
        let _ = self.evict_previews(server, owner, &mut index, false);
    }

    pub fn prune_images(&self, server: &str, owner: &str) {
        if origin(server).as_deref() != Ok(server) || !crate::widgets::safe_key(owner) {
            return;
        }
        let Ok(_lock) = CACHE_LOCK.lock() else { return };
        for scope in [owner, ""] {
            let Ok(mut index) = self.preview_index(server, scope) else {
                continue;
            };
            if index.sources.is_empty() {
                continue;
            }
            index.sources.retain_mut(|(source, size)| {
                let p = self.preview_path(server, scope, source);
                let Some(actual) = regular_size(&p) else {
                    return false;
                };
                if fs::metadata(&p)
                    .and_then(|m| m.modified())
                    .ok()
                    .is_some_and(|t| t.elapsed().unwrap_or_default().as_secs() > 30 * 86400)
                    && actual <= 2_100_000
                    && fs::read(&p)
                        .ok()
                        .is_some_and(|data| dpapi(&data, false).is_ok())
                    && fs::remove_file(&p).is_ok()
                {
                    return false;
                }
                *size = actual;
                true
            });
            let _ = self.evict_previews(server, scope, &mut index, false);
        }
    }

    pub fn cache_usage(
        &self,
        server: &str,
        owner: &str,
        rooms: &[String],
        action: CacheAction,
    ) -> Result<CacheUsage> {
        if origin(server).as_deref() != Ok(server) || !crate::widgets::safe_key(owner) {
            return Err("Invalid cache owner.".into());
        }
        let mut usage = CacheUsage::default();
        let mut attachments = std::collections::BTreeSet::new();
        for room in rooms.iter().collect::<std::collections::BTreeSet<_>>() {
            if !crate::widgets::safe_key(room) {
                continue;
            }
            let p = self.key(&["chat", server, owner, room]);
            let Ok(_lock) = HISTORY_LOCK.lock() else {
                return Err("Cache unavailable.".into());
            };
            let Some(size) = regular_size(&p) else {
                continue;
            };
            let Ok(Some(history)) = self.load::<CachedHistory>(&p) else {
                usage.incomplete = true;
                continue;
            };
            if history.messages.iter().any(|m| m.conversation_id != *room) {
                usage.incomplete = true;
                continue;
            }
            for file in history.messages.iter().flat_map(|m| &m.attachments) {
                if let Some(id) = file["id"].as_str().filter(|s| crate::widgets::safe_key(s)) {
                    attachments.insert(id.to_owned());
                }
            }
            if action != CacheAction::ClearMessages || fs::remove_file(&p).is_err() {
                usage.messages += size;
            }
        }
        let _lock = CACHE_LOCK.lock().map_err(|_| "Cache unavailable.")?;
        let mut index = self.preview_index(server, owner)?;
        let mut known = std::collections::HashSet::new();
        for (source, _) in &index.sources {
            known.insert(source.clone());
        }
        for source in attachments {
            if known.insert(source.clone()) {
                index.sources.push((source, 0));
            }
        }
        index.sources.retain_mut(|(source, size)| {
            let Some(n) = regular_size(&self.preview_path(server, owner, source)) else {
                return false;
            };
            *size = n;
            true
        });
        match action {
            CacheAction::SetLimit(limit) => {
                index.limit = cache_limit(limit);
                self.evict_previews(server, owner, &mut index, false)?;
            }
            CacheAction::ClearImages => self.evict_previews(server, owner, &mut index, true)?,
            CacheAction::Measure | CacheAction::ClearMessages => {}
        }
        usage.images = index.sources.iter().map(|(_, size)| *size).sum();
        Ok(usage)
    }
    pub fn thumbnail(&self, origin: &str, account: &str, source: &str) -> Option<Vec<u8>> {
        let p = self
            .key(&["picture", origin, account, source])
            .with_extension("image");
        let _lock = CACHE_LOCK.lock().ok()?;
        let size = regular_size(&p)?;
        if size > 2_100_000 {
            return None;
        }
        let bytes = dpapi(&fs::read(p).ok()?, false).ok()?;
        self.remember_preview(origin, account, source, size);
        Some(bytes)
    }
    pub fn store_thumbnail(&self, origin: &str, account: &str, source: &str, bytes: &[u8]) {
        if bytes.len() <= 2_097_152
            && let Ok(cipher) = dpapi(bytes, true)
        {
            let path = self
                .key(&["picture", origin, account, source])
                .with_extension("image");
            let Ok(_lock) = CACHE_LOCK.lock() else { return };
            if Self::atomic(&path, &cipher).is_ok() {
                self.remember_preview(origin, account, source, cipher.len() as u64);
            }
        }
    }
    pub fn paste(&self, key: &str, bytes: &[u8]) -> Result<PathBuf> {
        let p = self.key(&["paste", key]).with_extension("clip");
        if bytes.len() > MAX {
            return Err("This clipboard image is large. Attach the original file instead.".into());
        }
        Self::atomic(&p, &dpapi(bytes, true)?)?;
        Ok(p)
    }
    pub fn clear_paste(&self, key: &str) {
        let p = self.key(&["paste", key]).with_extension("clip");
        let _ = fs::remove_file(p);
    }
    pub fn read_paste(p: &Path) -> Result<Zeroizing<Vec<u8>>> {
        if p.extension().and_then(|n| n.to_str()) != Some("clip")
            || !fs::metadata(p).is_ok_and(|m| m.len() <= (MAX + 4096) as u64)
        {
            return Err("The clipboard attachment expired. Paste it again.".into());
        }
        Ok(Zeroizing::new(dpapi(
            &fs::read(p).map_err(|_| "Cannot read the pasted image.")?,
            false,
        )?))
    }
}
#[test]
fn history_clear_is_scoped_to_validated_rooms_and_preserves_every_other_document() {
    let root = std::env::temp_dir().join(format!("DorhamTest-{}", Uuid::new_v4()));
    let v = Vault::at(root.clone()).unwrap();
    let server = "https://example.test";
    let peer = "https://other.test";
    let rooms = vec![
        "a".to_string(),
        "a".into(),
        "corrupt".into(),
        "unknown".into(),
    ];
    let history = History {
        messages: vec![],
        sequence: 12,
        has_more: false,
    };
    for (host, account, room) in [
        (server, "one", "a"),
        (peer, "one", "a"),
        (server, "two", "a"),
        (server, "one", "not-listed"),
    ] {
        v.save(&v.key(&["chat", host, account, room]), &history)
            .unwrap();
    }
    let corrupt = v.key(&["chat", server, "one", "corrupt"]);
    fs::write(&corrupt, b"not readable").unwrap();
    v.save(
        &v.key(&["chat", server, "one", "unknown"]),
        &serde_json::json!({
            "messages":[], "sequence":12, "hasMore":false, "queue":["draft"]
        }),
    )
    .unwrap();
    v.save_scoped(
        server,
        "one",
        "account",
        &serde_json::json!({"pending":true,"queue":["draft"]}),
    )
    .unwrap();
    v.save_scoped(server, "one", "snapshot", &"preserve")
        .unwrap();
    v.store_thumbnail(server, "one", "preview", b"cached image");
    v.paste("draft", b"pending image").unwrap();
    let target = v.key(&["chat", server, "one", "a"]);
    let before = || {
        fs::read_dir(&root)
            .unwrap()
            .map(|item| {
                let p = item.unwrap().path();
                let bytes = fs::read(&p).unwrap();
                (p, bytes)
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let mut expected = before();
    let usage = v
        .cache_usage(server, "one", &rooms, CacheAction::Measure)
        .unwrap();
    assert_eq!(usage.messages, regular_size(&target).unwrap());
    assert!(usage.incomplete);
    assert!(before() == expected);
    assert!(
        v.cache_usage(server, "", &rooms, CacheAction::ClearMessages)
            .is_err()
    );
    let after = v
        .cache_usage(server, "one", &rooms, CacheAction::ClearMessages)
        .unwrap();
    assert!(after.incomplete && after.messages == 0);
    expected.remove(&target);
    assert!(before() == expected);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn preview_limit_and_clear_protect_other_accounts_origins_and_shared_artwork() {
    let root = std::env::temp_dir().join(format!("DorhamTest-{}", Uuid::new_v4()));
    let v = Vault::at(root.clone()).unwrap();
    let server = "https://example.test";
    let peer = "https://other.test";
    assert_eq!(cache_limit(0), 96);
    for n in CACHE_LIMITS {
        assert_eq!(cache_limit(n), n);
    }
    for (host, owner) in [(server, "two"), (peer, "one"), (server, "")] {
        v.store_thumbnail(host, owner, "picture", b"preserve");
    }
    let opaque = v.preview_path(server, "one", "opaque");
    fs::write(&opaque, b"unknown contents").unwrap();
    v.cache_usage(server, "one", &[], CacheAction::SetLimit(25))
        .unwrap();
    let block = vec![12; 2_097_152];
    for i in 0..13 {
        v.store_thumbnail(server, "one", &format!("image-{i}"), &block);
    }
    let usage = v
        .cache_usage(server, "one", &[], CacheAction::Measure)
        .unwrap();
    assert!(usage.images > 0 && usage.images <= 25 * 1024 * 1024);
    assert!(v.thumbnail(server, "one", "image-0").is_none());
    assert!(v.thumbnail(server, "one", "image-12").is_some());
    let v = Vault::at(root.clone()).unwrap();
    assert_eq!(v.preview_index(server, "one").unwrap().limit, 25);
    assert_eq!(
        v.cache_usage(server, "one", &[], CacheAction::ClearImages)
            .unwrap()
            .images,
        0
    );
    for (host, owner) in [(server, "two"), (peer, "one"), (server, "")] {
        assert_eq!(v.thumbnail(host, owner, "picture").unwrap(), b"preserve");
    }
    assert_eq!(fs::read(opaque).unwrap(), b"unknown contents");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn expired_transfer_removes_only_its_encrypted_clip() {
    let root = std::env::temp_dir().join(format!("DorhamTest-{}", Uuid::new_v4()));
    let v = Vault::at(root.clone()).unwrap();
    let mut stale = crate::transfer::Job::paste(&v, "room", b"old image").unwrap();
    let fresh = crate::transfer::Job::paste(&v, "room", b"new image").unwrap();
    stale.created = 0;
    let old = stale.file.clone();
    let new = fresh.file.clone();
    let mut files = crate::files_ui::Files::default();
    files.restore(vec![stale, fresh], Some(&v));
    assert!(!old.exists());
    assert_eq!(&**Vault::read_paste(&new).unwrap(), b"new image");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn profile_cache_budget_cannot_remove_session_or_offline_queue() {
    let root = std::env::temp_dir().join(format!("DorhamTest-{}", Uuid::new_v4()));
    let v = Vault::at(root.clone()).unwrap();
    let s = Session {
        access: "test".into(),
        account: "one".into(),
        ..Default::default()
    };
    v.commit(&s).unwrap();
    v.save_scoped("https://example.test", "one", "account", &"retained")
        .unwrap();
    v.store_thumbnail(
        "https://example.test",
        "one",
        "picture",
        b"offline thumbnail",
    );
    assert_eq!(
        v.thumbnail("https://example.test", "one", "picture")
            .unwrap(),
        b"offline thumbnail"
    );
    assert!(
        v.thumbnail("https://example.test", "two", "picture")
            .is_none()
    );
    let p = v.paste("item", b"a private image").unwrap();
    assert!(
        !fs::read(&p)
            .unwrap()
            .windows(15)
            .any(|s| s == b"a private image")
    );
    assert_eq!(&**Vault::read_paste(&p).unwrap(), b"a private image");
    assert!(Vault::read_paste(&root.join("session.dpapi")).is_err());
    let thumb = v
        .key(&["picture", "https://example.test", "one", "picture"])
        .with_extension("image");
    fs::File::options()
        .write(true)
        .open(&thumb)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    v.prune_images("https://example.test", "one");
    assert!(!thumb.exists());
    assert!(p.exists());
    v.clear_paste("item");
    assert!(!p.exists());
    assert_eq!(v.read().unwrap().account, "one");
    assert_eq!(
        v.load_scoped::<String>("https://example.test", "one", "account")
            .unwrap()
            .unwrap(),
        "retained"
    );
    fs::remove_dir_all(root).unwrap()
}

#[test]
fn migrate_only_local_folder_for_the_same_signed_in_identity() {
    let root = std::env::temp_dir().join(format!("DorhamTest-{}", Uuid::new_v4()));
    let mut store = Vault::at(root.clone()).unwrap();
    let path = root.join("settings.json");
    store.previous = Some(path.clone());
    let session = Session {
        origin: "https://example.test".into(),
        account: "first".into(),
        refresh: "Q".repeat(43),
        ..Default::default()
    };
    for (folder, expected) in [
        (r"D:\Downloads", true),
        (r"\\example.test\share", false),
        (r"\\?\D:\Downloads", false),
        (r"D:Downloads", false),
        (r"D:\Users\..\Other", false),
    ] {
        fs::write(
            &path,
            serde_json::json!({"downloadFolder":folder}).to_string(),
        )
        .unwrap();
        store.commit(&session).unwrap();
        assert_eq!(
            store
                .initial_download_folder(&session.origin, "first")
                .is_some(),
            expected
        );
        assert!(
            store
                .initial_download_folder(&session.origin, "other")
                .is_none()
        );
        assert!(
            store
                .initial_download_folder("https://other.test", "first")
                .is_none()
        );
    }
    fs::remove_dir_all(&root).unwrap();
}
