use super::*;
use crate::{
    transfer::{self, Endpoint, Intent, Job, Stage, pretty},
    visual::{icon, label},
};
use gpui_component::tooltip::Tooltip;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::watch;
mod review;

#[derive(Default)]
pub struct Files {
    review: Option<review::Review>,
    preparing: HashMap<String, usize>,
    pub queue: Vec<Job>,
    active: HashMap<String, watch::Sender<Intent>>,
    pub endpoint: Option<Endpoint>,
    pub usage: Value,
    pub images: HashMap<String, Option<Arc<Image>>>,
    pub viewer: Option<(String, String, Option<Arc<Image>>)>,
    pub video: Option<video::Current>,
    pub open: bool,
    pub folder: Option<PathBuf>,
}
impl Drop for Files {
    fn drop(&mut self) {
        for h in self.active.values() {
            h.send_replace(Intent::Pause);
        }
    }
}
impl Files {
    pub fn preparing_update_blocker(&self) -> bool {
        self.review_active() || self.preparing.values().any(|count| *count > 0)
    }
    pub fn running(&self) -> bool {
        !self.active.is_empty()
    }
    pub fn pending(&self, room: &str) -> bool {
        self.review_for(room)
            || self.preparing.get(room).is_some_and(|n| *n > 0)
            || self.queue.iter().any(|j| {
                !j.download
                    && j.room == room
                    && j.state != Stage::Ready
                    && j.state != Stage::CancelPending
            })
    }
    pub fn attachments(&self, room: &str) -> Vec<String> {
        self.queue
            .iter()
            .filter(|j| !j.download && j.room == room && j.state == Stage::Ready)
            .map(|j| j.remote.clone())
            .collect()
    }
    pub fn restore(&mut self, mut queue: Vec<Job>, vault: Option<&vault::Vault>) {
        let cutoff = vault::now() - 7 * 86400000;
        queue.retain(|j| {
            if j.state != Stage::Cancelled && j.created > cutoff {
                return true;
            }
            if j.download {
                // Never delete the selected destination, even for an expired job.
                let _ = j.discard_partial();
            } else if j.paste
                && let Some(v) = vault
            {
                v.clear_paste(&j.key);
            }
            false
        });
        for j in &mut queue {
            if matches!(j.state, Stage::Running | Stage::Queued) {
                j.state = Stage::Paused
            }
        }
        self.queue = queue;
    }
}
fn file_icon(name: &str) -> &'static str {
    match Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase()
        .as_str()
    {
        "png" | "jpg" | "jpeg" | "gif" | "webp" => "image",
        "mp3" | "ogg" | "wav" => "file-music",
        "mp4" | "webm" => "file-video-camera",
        "7z" | "zip" => "file-archive",
        _ => "file-text",
    }
}
// Only explicit clicks on completed, user-saved media may launch the local
// player. Never pass a remote URL, an unfinished transfer or arbitrary files.
fn playable_path(job: &Job) -> Option<&str> {
    let path = &job.file;
    let name = path.file_name()?.to_str()?;
    if job.download
        && job.state == Stage::Saved
        && path.is_absolute()
        && matches!(path.components().next(),Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_)))
        && transfer::supported(name)
        && matches!(file_icon(name), "file-video-camera" | "file-music")
        && Path::new(&job.name)
            .extension()?
            .eq_ignore_ascii_case(path.extension()?)
    {
        path.to_str()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Job, PathBuf, Stage, playable_path};
    #[test]
    fn expiry_removes_only_the_associated_temporary_download() {
        let root = std::env::temp_dir().join(format!("DorhamTest-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let saved = root.join("original.png");
        let mut job = Job::download("room", saved.clone(), "original.png", "id", 1).unwrap();
        job.started = true;
        job.created = 0;
        let partial = root.join(format!(".dorham-{}.part", job.key));
        let mut active = Job::download("room", root.join("next.png"), "next.png", "id", 1).unwrap();
        active.started = true;
        let other = root.join(format!(".dorham-{}.part", active.key));
        for path in [&saved, &partial, &other] {
            std::fs::write(path, b"x").unwrap();
        }
        let mut files = super::Files::default();
        files.restore(vec![job, active], None);
        assert!(!partial.exists() && saved.exists() && other.exists());
        assert_eq!(files.queue.len(), 1);
        assert_eq!(files.queue[0].state, Stage::Paused);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn playback_requires_completed_local_media_with_the_original_extension() {
        let mut job = Job::download(
            "room",
            PathBuf::from(r"C:\Dorham-playback-test\movie.MP4"),
            "clip.mp4",
            "id",
            10,
        )
        .unwrap();
        assert_eq!(playable_path(&job), None);
        job.state = Stage::Saved;
        assert_eq!(playable_path(&job), job.file.to_str());
        job.download = false;
        assert_eq!(playable_path(&job), None);
        job.download = true;
        for path in [
            r"C:\media\movie.mp4.exe",
            r"C:\media\movie.wav",
            r"\\server\share\movie.mp4",
            "https://example.com/movie.mp4",
            "movie.mp4",
        ] {
            job.file = PathBuf::from(path);
            assert_eq!(playable_path(&job), None);
        }
    }
}

fn status(job: &Job) -> String {
    let bytes = pretty(job.size);
    match job.state {
        Stage::Queued => "Queued".into(),
        Stage::Running => format!("{} / {bytes}", pretty(job.done)),
        Stage::Ready => format!("Ready · {bytes}"),
        Stage::Saved => format!("Downloaded · {bytes}"),
        Stage::Failed => job.error.clone(),
        Stage::Paused => format!("Paused · {} / {bytes}", pretty(job.done)),
        Stage::Cancelled => "Cancelled".into(),
        Stage::CancelPending => "Waiting to cancel on the server".into(),
    }
}
impl Desktop {
    pub fn connect_files(&mut self, cx: &mut Context<Self>) {
        let Some(h) = &self.rt.live else { return };
        match Endpoint::from_live(
            &self.origin,
            h,
            self.route == crate::connection::BACKUP,
            self.tx.clone(),
        ) {
            Ok(net) => {
                self.files.images.retain(|_, v| v.is_some());
                self.files.endpoint = Some(net);
                self.request("allowance", "GET", "/uploads/usage", None);
                self.resume_files(cx);
            }
            Err(e) => self.error = e.to_string(),
        }
    }
    pub fn resume_files(&mut self, cx: &mut Context<Self>) {
        if self.files.endpoint.is_none() {
            return;
        }
        let pending: Vec<_> = self
            .files
            .queue
            .iter()
            .filter(|j| j.state == Stage::CancelPending && !self.files.active.contains_key(&j.key))
            .map(|j| j.key.clone())
            .collect();
        for k in pending {
            self.transfer_action(&k, Intent::Cancel, cx)
        }
        self.drive_files(cx);
        self.fetch_thumbs();
    }
    pub fn drive_files(&mut self, cx: &mut Context<Self>) {
        if self.route == "Offline" || self.me.is_none() {
            return;
        }
        let Some(endpoint) = &self.files.endpoint else {
            return;
        };
        let running = self.files.queue.iter().any(|f| {
            !f.download
                && (self.files.active.contains_key(&f.key) || f.state == Stage::Paused && f.started)
        });
        for download in [false, true] {
            if (!download && running)
                || self
                    .files
                    .queue
                    .iter()
                    .any(|j| j.download == download && self.files.active.contains_key(&j.key))
            {
                continue;
            }
            let Some(job) = self
                .files
                .queue
                .iter_mut()
                .find(|f| f.download == download && f.state == Stage::Queued)
            else {
                continue;
            };
            let net = endpoint.clone();
            job.state = Stage::Running;
            let (tx, rx) = watch::channel(Intent::Run);
            self.files.active.insert(job.key.clone(), tx);
            let pipe = self.event_sender.clone();
            let orig = job.clone();
            let slow = self.rt.call.active();
            transfer::run(async move {
                let tick = |j: &Job| {
                    let _ = pipe.try_send(Event::Transfer(j.clone()));
                };
                let finished = orig.execute(&net, rx, slow, tick).await;
                transfer::complete(&pipe, Event::Transfer(finished)).await
            });
        }
        cx.notify()
    }
    pub fn file_event(&mut self, next: Job, cx: &mut Context<Self>) {
        if !self.files.active.contains_key(&next.key) {
            return;
        }
        let Some(item) = self.files.queue.iter_mut().find(|j| j.key == next.key) else {
            return;
        };
        let settled = next.state != Stage::Running;
        let checkpoint =
            item.remote != next.remote || item.hash != next.hash || item.started != next.started;
        let key = next.key.clone();
        let state = next.state;
        *item = next;
        if settled {
            self.files.active.remove(&key);
            if matches!(state, Stage::Ready | Stage::Cancelled)
                && item.paste
                && let Some(v) = &self.local.vault
            {
                v.clear_paste(&key)
            }
            if state == Stage::Cancelled {
                self.files.queue.retain(|j| j.key != key)
            }
            if matches!(state, Stage::Ready | Stage::Cancelled) {
                self.request("allowance", "GET", "/uploads/usage", None)
            }
            self.drive_files(cx)
        }
        if settled || checkpoint {
            self.save_local(cx)
        }
        cx.notify();
    }
    fn transfer_action(&mut self, key: &str, action: Intent, cx: &mut Context<Self>) {
        if let Some(tx) = self.files.active.get(key) {
            tx.send_replace(action);
            cx.notify();
            return;
        }
        let Some(job) = self.files.queue.iter_mut().find(|j| j.key == key) else {
            return;
        };
        if self
            .chat
            .queue
            .iter()
            .any(|p| !job.download && p.files.contains(&job.remote))
        {
            self.error =
                "This file belongs to a pending message. Resolve that message first.".into();
            cx.notify();
            return;
        }
        if action == Intent::Pause {
            if job.state == Stage::Queued {
                job.state = Stage::Paused;
            }
        } else if action == Intent::Run {
            job.state = Stage::Queued;
            self.drive_files(cx);
        } else if action == Intent::Cancel && job.started && job.state != Stage::Saved {
            let Some(net) = self.files.endpoint.clone() else {
                job.state = Stage::CancelPending;
                self.save_local(cx);
                cx.notify();
                return;
            };
            let (tx, rx) = watch::channel(Intent::Cancel);
            self.files.active.insert(key.to_string(), tx);
            job.state = Stage::CancelPending;
            let job = job.clone();
            let pipe = self.event_sender.clone();
            transfer::run(async move {
                let finished = job.execute(&net, rx, false, |_| {}).await;
                transfer::complete(&pipe, Event::Transfer(finished)).await;
            });
        } else {
            if job.paste
                && let Some(v) = &self.local.vault
            {
                v.clear_paste(key)
            }
            self.files.queue.retain(|f| f.key != key);
            self.drive_files(cx);
        }
        self.save_local(cx);
        cx.notify()
    }
    pub fn stage_files(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if self.files.review_active() {
            return;
        }
        if !self
            .rooms
            .iter()
            .any(|r| r.id == self.current && r.writable)
            || self.snapshot.me.guest
        {
            self.error = "Choose a writable conversation with an account that can upload.".into();
            cx.notify();
            return;
        }
        if self.rt.stage {
            self.rt.chat = true
        }
        self.error.clear();
        for path in paths {
            if self.attachment_count() >= 4 {
                self.error = "Attach up to four files per message.".into();
                break;
            }
            if self
                .files
                .queue
                .iter()
                .any(|j| !j.download && j.room == self.current && j.file == *path)
            {
                continue;
            }
            match Job::attach(&self.current, path.clone()) {
                Ok(job)
                    if paths.len() == 1
                        && self.local.vault.is_some()
                        && review::eligible(&job.name, job.size) =>
                {
                    self.start_review(job, cx);
                    return;
                }
                Ok(job) => self.files.queue.push(job),
                Err(e) => self.error = e.to_string(),
            }
        }
        self.save_local(cx);
        self.drive_files(cx);
        cx.notify()
    }
    pub fn choose_files(&self, cx: &mut Context<Self>) {
        let target = (self.current.clone(), self.snapshot.me.id.clone());
        let select = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach to Dorham".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(files))) = select.await {
                let _ = this.update(cx, |v, cx| {
                    if v.current == target.0 && v.snapshot.me.id == target.1 {
                        v.stage_files(&files, cx)
                    }
                });
            }
        })
        .detach()
    }
    pub fn choose_folder(&self, cx: &mut Context<Self>) {
        let select = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose download folder".into()),
        });
        let id = self.snapshot.me.id.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(files))) = select.await {
                let _ = this.update(cx, |v, cx| {
                    if v.snapshot.me.id == id {
                        v.files.folder = files.into_iter().next();
                        v.save_local(cx);
                        cx.notify()
                    }
                });
            }
        })
        .detach()
    }
    fn schedule_download(
        &mut self,
        path: PathBuf,
        name: &str,
        id: &str,
        size: u64,
        room: &str,
        cx: &mut Context<Self>,
    ) {
        match Job::download(room, path, name, id, size) {
            Ok(job) => {
                self.files.queue.push(job);
                self.drive_files(cx);
                self.save_local(cx);
            }
            Err(e) => self.error = e.to_string(),
        }
        cx.notify()
    }
    fn download(&mut self, file: &Value, cx: &mut Context<Self>) {
        let name = file["name"].as_str().unwrap_or_default().to_owned();
        if !transfer::supported(&name) {
            self.error = "Choose a supported attachment.".into();
            cx.notify();
            return;
        }
        let room = self.current.clone();
        let owner = self.snapshot.me.id.clone();
        let id = file["id"].as_str().unwrap_or_default().to_owned();
        let size = file["size"].as_u64().unwrap_or_default();
        if let Some(job) = self
            .files
            .queue
            .iter()
            .find(|j| j.download && j.remote == id && j.state != Stage::Saved)
        {
            self.transfer_action(&job.key.clone(), Intent::Run, cx);
            return;
        }
        if let Some(dir) = self.files.folder.as_ref().filter(|p| p.is_dir())
            && matches!(
                std::path::Path::new(&name)
                    .extension()
                    .and_then(|v| v.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .as_str(),
                "png"
                    | "jpg"
                    | "jpeg"
                    | "webp"
                    | "gif"
                    | "mp4"
                    | "webm"
                    | "ogg"
                    | "mp3"
                    | "wav"
                    | "pdf"
                    | "txt"
                    | "md"
                    | "json"
                    | "csv"
                    | "zip"
                    | "7z"
            )
            && !dir.join(&name).exists()
        {
            self.schedule_download(dir.join(&name), &name, &id, size, &room, cx);
            return;
        }
        let dir = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join("Downloads");
        let save = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = save.await {
                let _ = this.update(cx, |v, cx| {
                    if v.snapshot.me.id == owner {
                        v.schedule_download(path, &name, &id, size, &room, cx)
                    }
                });
            }
        })
        .detach()
    }
    pub fn fetch_thumbs(&mut self) {
        if self.preferences.data_saver {
            return;
        }
        let Some(vault) = self.local.vault.as_ref() else {
            return;
        };
        let net = self
            .files
            .endpoint
            .as_ref()
            .filter(|_| self.route != "Offline");
        let ids = self
            .feed
            .rows
            .iter()
            .rev()
            .flat_map(|m| &m.attachments)
            .filter(|f| {
                f["available"] != false
                    && file_icon(f["name"].as_str().unwrap_or_default()) == "image"
            })
            .filter_map(|f| f["id"].as_str())
            .take(36)
            .map(str::to_owned)
            .collect::<Vec<_>>();
        self.files.images.retain(|k, _| ids.contains(k));
        for id in ids {
            if self.files.images.contains_key(&id) {
                continue;
            }
            self.files.images.insert(id.clone(), None);
            let pipe = self.event_sender.clone();
            let net = net.cloned();
            let account = self.snapshot.me.id.clone();
            let origin = self.origin.clone();
            let vault = vault.clone();
            transfer::run(async move {
                static PERMITS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
                let Ok(_permit) = PERMITS.acquire().await else {
                    return;
                };
                let im = if let Some(im) = vault
                    .thumbnail(&origin, &account, &id)
                    .and_then(|b| art::decode(&b, 480))
                {
                    Some(im)
                } else if let Some(net) = net
                    && let Ok(bytes) = net
                        .bytes(&format!("/attachments/{id}/media?thumbnail=1"), MIB)
                        .await
                    && let Some(im) = art::decode(&bytes, 480)
                {
                    vault.store_thumbnail(&origin, &account, &id, im.bytes());
                    Some(im)
                } else {
                    None
                };
                transfer::complete(&pipe, Event::Picture(account, id, false, im)).await;
            });
        }
    }
    pub fn fetch_picture(&mut self, id: String, name: String, cx: &mut Context<Self>) {
        self.files.viewer = Some((
            id.clone(),
            name,
            self.files.images.get(&id).cloned().flatten(),
        ));
        let Some(net) = self
            .files
            .endpoint
            .clone()
            .filter(|_| self.route != "Offline")
        else {
            cx.notify();
            return;
        };
        let pipe = self.event_sender.clone();
        let account = self.snapshot.me.id.clone();
        transfer::run(async move {
            let im = net
                .bytes(&format!("/attachments/{id}/media"), 16 * MIB)
                .await
                .ok()
                .and_then(|b| art::decode(&b, 2560));
            transfer::complete(&pipe, Event::Picture(account, id, true, im)).await;
        });
        cx.notify()
    }
    pub fn picture_view(&self, cx: &Context<Self>) -> Stateful<Div> {
        let Some((id, name, image)) = self.files.viewer.as_ref() else {
            return div().id("view-image");
        };
        let file = self
            .feed
            .rows
            .iter()
            .chain(self.chat.browse.results.iter())
            .filter(|m| !m.deleted && m.conversation_id == self.current)
            .flat_map(|m| &m.attachments)
            .find(|f| f["id"] == *id && f["available"] != false);
        let mut d = div()
            .id("view-image")
            .absolute()
            .inset_0()
            .bg(rgba(0x040609ea))
            .occlude()
            .flex()
            .flex_col()
            .p_5()
            .items_center()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .mb_2()
                    .child(div().truncate().flex_1().child(name.clone()))
                    .when_some(file, |d, file| d.child(self.download_control(file, cx)))
                    .child(
                        call_ui::control("close-image", "x", self.tr("Close"), false).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.files.viewer = None;
                                cx.notify()
                            }),
                        ),
                    ),
            );
        if let Some(im) = image {
            d = d.child(
                img(im.clone())
                    .w_full()
                    .min_h_0()
                    .flex_1()
                    .object_fit(ObjectFit::Contain),
            )
        } else {
            d = d.child(muted(self.tr(
                if self.route == "Offline" || self.files.endpoint.is_none() {
                    "Preview unavailable. Download the file to view it."
                } else {
                    "Loading preview…"
                },
            )))
        }
        d
    }
    fn play_saved(&self, job: &Job, cx: &Context<Self>) -> Stateful<Div> {
        let key = job.key.clone();
        call_ui::control("play-saved", "play", self.tr("Play in default app"), false).on_click(
            cx.listener(move |v, _, _, cx| {
                if let Some(job) = v.files.queue.iter().find(|j| j.key == key)
                    && let Some(path) = playable_path(job)
                    && job
                        .file
                        .symlink_metadata()
                        .is_ok_and(|m| m.is_file() && m.len() == job.size)
                {
                    cx.open_url(path);
                } else {
                    v.error = v.tr("Saved file unavailable. Download it again.").into();
                    cx.notify();
                }
            }),
        )
    }

    fn download_control(&self, file: &Value, cx: &Context<Self>) -> Stateful<Div> {
        let job = self.files.queue.iter().rev().find(|j| {
            j.download
                && j.room == self.current
                && file["id"] == j.remote
                && j.state != Stage::Saved
        });
        if let Some(job) = job {
            let key = job.key.clone();
            if job.state == Stage::CancelPending
                || self
                    .files
                    .active
                    .get(&key)
                    .is_some_and(|h| *h.borrow() == Intent::Cancel)
            {
                return call_ui::control(
                    "download",
                    "x",
                    self.tr("Waiting to cancel on the server"),
                    false,
                )
                .opacity(0.5);
            }
            let active = matches!(job.state, Stage::Running | Stage::Queued);
            return call_ui::control(
                "download",
                if active { "pause" } else { "play" },
                self.tr(if active { "Pause download" } else { "Resume" }),
                false,
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.transfer_action(&key, if active { Intent::Pause } else { Intent::Run }, cx)
            }));
        }
        let metadata = file.clone();
        call_ui::control("download", "download", self.tr("Save attachment"), false)
            .on_click(cx.listener(move |v, _, _, cx| v.download(&metadata, cx)))
    }

    pub fn attachment(&self, file: &Value, cx: &Context<Self>) -> Div {
        let name = file["name"].as_str().unwrap_or("Attachment").to_owned();
        let available = file["available"] != false;
        let key = file["id"].as_str().unwrap_or_default().to_owned();
        let size = pretty(file["size"].as_u64().unwrap_or(0));
        let symbol = file_icon(&name);
        let preview =
            available && symbol == "image" && !matches!(self.files.images.get(&key), Some(Some(_)));
        let preview_key = key.clone();
        let preview_title = name.clone();
        let is_video = available && symbol == "file-video-camera";
        let webm = name.to_ascii_lowercase().ends_with(".webm");
        let player = self.files.video.as_ref().filter(|v| v.id == key);
        let video_id = key.clone();
        let mut d = div()
            .flex()
            .flex_col()
            .max_w(px(400.))
            .min_w_0()
            .gap_1()
            .rounded_lg()
            .border_1()
            .border_color(rgb(0x393b46))
            .bg(rgb(0x1b1c22))
            .p_2();
        if let Some(Some(im)) = self.files.images.get(&key)
            && available
        {
            let title = name.clone();
            d = d.child(
                div()
                    .id("thumbnail")
                    .cursor_pointer()
                    .rounded_md()
                    .overflow_hidden()
                    .h(px(182.))
                    .bg(rgb(0x101115))
                    .flex()
                    .justify_center()
                    .items_center()
                    .child(
                        img(im.clone())
                            .h(px(182.))
                            .max_w_full()
                            .object_fit(ObjectFit::Contain),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.fetch_picture(key.clone(), title.clone(), cx)
                    })),
            );
        }
        if is_video
            && let Some(v) = player
            && !v.expanded
        {
            d = d.child(div().h(px(248.)).w_full().flex_none().child(v.view.clone()));
        }
        let saved = self.files.queue.iter().rev().find(|j| {
            j.room == self.current && file["id"] == j.remote && playable_path(j).is_some()
        });
        d.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(icon(symbol, 25., 0x9ca5fc))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().text_size(px(13.)).child(name))
                        .child(label(if available {
                            size
                        } else {
                            self.tr("Expired or unavailable").into()
                        })),
                )
                .when(preview, |d| {
                    d.child(
                        call_ui::control("view-file", "eye", self.tr("Preview image"), false)
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.fetch_picture(preview_key.clone(), preview_title.clone(), cx)
                            })),
                    )
                })
                .when(is_video && player.is_none(), |d| {
                    d.child(
                        call_ui::control("inline-play", "play", self.tr("Play video"), false)
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.start_video(video_id.clone(), webm, w, cx)
                            })),
                    )
                })
                .when_some(saved, |d, j| d.child(self.play_saved(j, cx)))
                .when(available, |d| d.child(self.download_control(file, cx))),
        )
    }
    pub fn job_view(&self, j: &Job, cx: &Context<Self>) -> Stateful<Div> {
        let busy = self.files.active.get(&j.key).map(|h| *h.borrow());
        let key = j.key.clone();
        let cancel = key.clone();
        let reveal = j.file.clone();
        let state = status(j);
        let saved = j.state == Stage::Saved;
        let ready = j.state == Stage::Ready;
        let failed = j.state == Stage::Failed;
        let pending = self
            .chat
            .queue
            .iter()
            .any(|p| !j.download && p.files.contains(&j.remote));
        let home = j.room.clone();
        div()
            .id(format!("job-{}", j.key))
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .bg(rgb(0x191b22))
            .px_2()
            .py_1()
            .child(icon(
                if j.download {
                    "download"
                } else {
                    file_icon(&j.name)
                },
                18.,
                if failed {
                    0xff797f
                } else if saved || ready {
                    0x79dfb4
                } else {
                    0xb3b6ff
                },
            ))
            .child(
                div()
                    .id("job-location")
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(j.name.clone()),
                    )
                    .child(
                        label(state.clone())
                            .truncate()
                            .text_size(px(11.))
                            .when(failed, |d| d.text_color(rgb(0xff9a94))),
                    )
                    .when(j.state == Stage::Running, |d| {
                        d.child(
                            div()
                                .mt_1()
                                .h(px(3.))
                                .w_full()
                                .rounded_full()
                                .bg(rgb(0x35384a))
                                .child(
                                    div()
                                        .rounded_full()
                                        .h_full()
                                        .bg(rgb(0x8992ff))
                                        .w(relative(j.done as f32 / j.size.max(1) as f32)),
                                ),
                        )
                    })
                    .tooltip(move |w, cx| Tooltip::new(state.clone()).build(w, cx))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if v.current != home && v.rooms.iter().any(|r| r.id == home) {
                            v.open(home.clone(), w, cx);
                        }
                        v.files.open = false;
                        cx.notify()
                    })),
            )
            .when(!pending && busy != Some(Intent::Cancel), |d| {
                d.when(playable_path(j).is_some(), |d| {
                    d.child(self.play_saved(j, cx))
                })
                .when(saved, |d| {
                    d.child(
                        call_ui::control("reveal-file", "folder-open", "Show in folder", false)
                            .on_click(move |_, _, cx| cx.reveal_path(&reveal)),
                    )
                })
                .when(
                    !saved && !ready && j.state != Stage::CancelPending && j.state != Stage::Queued,
                    |d| {
                        let active = busy.is_some();
                        d.child(
                            call_ui::control(
                                "pause-file",
                                if active { "pause" } else { "play" },
                                if active { "Pause" } else { "Resume" },
                                false,
                            )
                            .on_click(cx.listener(
                                move |v, _, _, cx| {
                                    v.transfer_action(
                                        &key,
                                        if active { Intent::Pause } else { Intent::Run },
                                        cx,
                                    )
                                },
                            )),
                        )
                    },
                )
                .child(
                    call_ui::control(
                        "cancel-file",
                        "x",
                        if saved { "Dismiss" } else { "Cancel transfer" },
                        false,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.transfer_action(&cancel, Intent::Cancel, cx)
                    })),
                )
            })
    }
    pub fn transfers_bar(&self, cx: &Context<Self>) -> Div {
        let mut bar = div().flex().flex_col().gap_1();
        if self
            .files
            .preparing
            .get(&self.current)
            .is_some_and(|n| *n > 0)
        {
            bar = bar.child(muted("Preparing clipboard image…"))
        }
        let relevant: Vec<_> = self
            .files
            .queue
            .iter()
            .filter(|j| j.room == self.current && (j.download || !self.chat.has_file(&j.remote)))
            .collect();
        if !relevant.is_empty() {
            let mut rows = div()
                .id("attach-list")
                .max_h(px(116.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_1();
            for job in relevant {
                rows = rows.child(self.job_view(job, cx).flex_none())
            }
            bar = bar.child(rows)
        }
        let bytes = self.files.usage["usedBytes"].as_u64().unwrap_or_default();
        let limit = self.files.usage["limitBytes"].as_u64().unwrap_or_default();
        let compact = self.viewport.width < px(890.)
            || (self.show_members
                && self.viewport.width >= px(1080.)
                && self.viewport.width < px(1140.));
        let meter = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_none()
            .min_w_0()
            .child(
                call_ui::control("paperclip", "paperclip", self.tr("Attach files"), false)
                    .on_click(cx.listener(|v, _, _, cx| v.choose_files(cx))),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(0x9095a8))
                    .min_w_0()
                    .truncate()
                    .child(self.tr("Drop files in this chat"))
                    .when(self.palette().light, |d| {
                        d.text_color(rgb(self.palette().muted))
                    }),
            )
            .when(limit > 0, |d| {
                d.when(!compact, |d| {
                    d.child(
                        label(self.tr("Daily uploads"))
                            .truncate()
                            .when(self.palette().light, |d| {
                                d.text_color(rgb(self.palette().muted))
                            }),
                    )
                })
                .child(
                    div()
                        .min_w(px(12.))
                        .w(px(if compact { 48. } else { 100. }))
                        .h(px(4.))
                        .rounded_full()
                        .bg(rgb(0x3c3e4b))
                        .child(
                            div()
                                .w(relative((bytes as f32 / limit as f32).min(1.)))
                                .h_full()
                                .rounded_full()
                                .bg(rgb(0x828afb)),
                        ),
                )
                .child(
                    label(format!("{} / {}", pretty(bytes), pretty(limit)))
                        .flex_none()
                        .when(self.palette().light, |d| {
                            d.text_color(rgb(self.palette().muted))
                        }),
                )
            })
            .child(
                call_ui::control(
                    "all-transfers",
                    "info",
                    self.tr("View transfers and limits"),
                    false,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.files.open = true;
                    cx.notify()
                })),
            );
        bar.child(meter)
    }
    pub fn transfers_panel(&self, cx: &Context<Self>) -> Stateful<Div> {
        let mut d=div().id("transfers-list").max_h_full().w(px(510.)).max_w_full().rounded_xl().bg(rgb(0x1b1d24)).border_1().border_color(rgb(0x373944))
            .flex().flex_col().p_4().gap_2().overflow_y_scroll().child(div().flex().items_center().gap_2()
              .child(icon("arrow-down-up",19.,0x9aa3fc)).child(div().flex_1().font_weight(FontWeight::BOLD).text_size(px(18.)).child("Transfers"))
              .child(call_ui::control("close-jobs","x","Close",false).on_click(cx.listener(|v,_,_,cx|{v.files.open=false;cx.notify()}))))
            .child(muted("Up to four files per message and 100 MiB per file. Pause and resume an upload within six hours."))
            .child(div().flex().items_center().gap_2()
                .child(label(self.files.folder.as_ref().map(|p|p.display().to_string()).unwrap_or_else(||"Ask where to save".into())).flex_1().truncate())
                .child(button("set-folder","Choose folder",false).on_click(cx.listener(|v,_,_,cx|v.choose_folder(cx))))
                .when(self.files.folder.is_some(),|d|d.child(button("reset-folder","Reset",false).on_click(cx.listener(|v,_,_,cx|{v.files.folder=None;v.save_local(cx);cx.notify()})))));
        if self.files.queue.is_empty() {
            d = d.child(label("No transfers yet").mt_4().mb_2())
        }
        for j in self.files.queue.iter().rev() {
            d = d.child(self.job_view(j, cx).flex_none())
        }
        div()
            .id("transfer-dialog")
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x07080dbb))
            .p_4()
            .flex()
            .items_center()
            .justify_center()
            .child(d)
    }
}
const MIB: usize = 1024 * 1024;

impl Desktop {
    pub fn chat_input(&self, cx: &Context<Self>) -> Textarea {
        let this = cx.entity().downgrade();
        let account = self.snapshot.me.id.clone();
        let conversation = self.current.clone();
        Textarea::new(&self.composer)
            .appearance(false)
            .text_color(rgb(self.palette().text))
            .aria_label(self.tr("Message"))
            .on_paste(move |item, _, cx| {
                if !item.entries().iter().any(|e| {
                    matches!(
                        e,
                        ClipboardEntry::ExternalPaths(_) | ClipboardEntry::Image(_)
                    )
                }) {
                    return false;
                }
                // Wait until GPUI releases the text editor. Saving a draft also reads it.
                let (this, target, owner, entries) = (
                    this.clone(),
                    conversation.clone(),
                    account.clone(),
                    item.entries().to_vec(),
                );
                cx.defer(move |cx| {
                    let _ = this.update(cx, |v, cx| {
                        if v.current != target || v.snapshot.me.id != owner {
                            return;
                        }
                        let paths = entries
                            .iter()
                            .filter_map(|e| {
                                if let ClipboardEntry::ExternalPaths(p) = e {
                                    Some(p.paths())
                                } else {
                                    None
                                }
                            })
                            .flatten()
                            .cloned()
                            .collect::<Vec<_>>();
                        if !paths.is_empty() {
                            v.stage_files(&paths, cx);
                            return;
                        }
                        for e in entries {
                            if let ClipboardEntry::Image(im) = e {
                                v.paste_image(im, cx)
                            }
                        }
                    });
                });
                true
            })
    }
    fn paste_image(&mut self, im: Image, cx: &mut Context<Self>) {
        if self.files.review_active() {
            return;
        }
        if self.snapshot.me.guest
            || !self
                .rooms
                .iter()
                .any(|r| r.id == self.current && r.writable)
        {
            self.error = "This account can’t upload files to this chat.".into();
            cx.notify();
            return;
        }
        let Some(v) = self.local.vault.clone() else {
            return;
        };
        if self.attachment_count() >= 4 {
            self.error = "Attach up to four files per message.".into();
            cx.notify();
            return;
        }
        let user = self.snapshot.me.id.clone();
        let room = self.current.clone();
        let events = self.event_sender.clone();
        *self.files.preparing.entry(room.clone()).or_default() += 1;
        transfer::run(async move {
            let outcome = art::decode(&im.bytes, 4096)
                .ok_or_else(|| {
                    "This clipboard image couldn’t be read. Attach the original file.".to_owned()
                })
                .and_then(|picture| {
                    Job::paste(&v, &room, picture.bytes()).map_err(|e| e.to_string())
                });
            transfer::complete(&events, Event::Pasted(user, room, outcome)).await;
        });
        cx.notify();
    }
    fn attachment_count(&self) -> usize {
        usize::from(self.files.review_for(&self.current))
            + self
                .files
                .queue
                .iter()
                .filter(|j| !j.download && j.room == self.current && !self.chat.has_file(&j.remote))
                .count()
            + self
                .files
                .preparing
                .get(&self.current)
                .copied()
                .unwrap_or_default()
    }
    pub fn pasted(&mut self, room: &str, outcome: Result<Job, String>, cx: &mut Context<Self>) {
        if let Some(n) = self.files.preparing.get_mut(room) {
            *n = n.saturating_sub(1)
        }
        match outcome {
            Ok(j) => {
                if !self.rooms.iter().any(|r| r.id == j.room && r.writable) {
                    if let Some(v) = &self.local.vault {
                        v.clear_paste(&j.key)
                    }
                    return;
                }
                self.files.queue.push(j);
                self.save_local(cx);
                self.drive_files(cx)
            }
            Err(e) => self.error = e,
        }
        cx.notify();
    }
}
