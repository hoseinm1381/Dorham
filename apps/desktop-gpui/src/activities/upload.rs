//! GPUI's Windows file picker is the only source of a local path. Keep the
//! choice out of serialized panel data, and ask for an explicit submission.
use super::*;
use anyhow::{Context as _, ensure};
use reqwest::Method;
use std::{io::Read, path::PathBuf};

const CLIP_MAX: u64 = 65536;
const SONG_MAX: u64 = 30_000_000;
pub(super) const CLIP_GUIDE: &str =
    "Choose a mono 16-bit PCM WAV file, 8–24 kHz, up to 3 seconds and 64 KiB.";
const SONG_GUIDE: &str = "Choose an audio file up to 30 MB, from 1 second to 10 minutes.";
const EXPLICIT_DISABLED: &str = "Explicit tracks are disabled. Choose a different file.";
fn explicit_flag(policy: &Value, marked: bool) -> Result<&'static str, &'static str> {
    if !marked {
        Ok("no")
    } else if policy["allowExplicit"] == true {
        Ok("yes")
    } else {
        Err(EXPLICIT_DISABLED)
    }
}
fn audio_file(path: PathBuf, clip: bool) -> anyhow::Result<Vec<u8>> {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let (max, guide) = if clip {
        (CLIP_MAX, CLIP_GUIDE)
    } else {
        (SONG_MAX, SONG_GUIDE)
    };
    ensure!(
        extension == "wav"
            || !clip
                && matches!(
                    extension.as_str(),
                    "mp3" | "aac" | "m4a" | "ogg" | "opus" | "flac" | "webm" | "mp4" | "mka"
                ),
        guide
    );
    let source = std::fs::File::open(path).context("Windows could not open this audio file.")?;
    let attributes = source.metadata().context(guide)?;
    ensure!(
        attributes.is_file() && (1..=max).contains(&attributes.len()),
        guide
    );
    let mut buffer = Vec::with_capacity(attributes.len() as usize);
    source
        .take(max + 1)
        .read_to_end(&mut buffer)
        .context("Could not read the selected audio file.")?;
    ensure!(
        (1..=max as usize).contains(&buffer.len()) && (!clip || super::player::valid_clip(&buffer)),
        guide
    );
    Ok(buffer)
}
fn clip_form(name: &str, wav: &[u8]) -> (String, Vec<u8>) {
    let boundary = format!("Dorham{}", uuid::Uuid::new_v4().simple());
    let mut body=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"label\"\r\n\r\n{name}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"sound.wav\"\r\nContent-Type: audio/wav\r\n\r\n").into_bytes();
    body.extend_from_slice(wav);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}
async fn upload(
    endpoint: transfer::Endpoint,
    file: PathBuf,
    path: String,
    name: String,
    clip: bool,
) -> anyhow::Result<Value> {
    let bytes = tokio::task::spawn_blocking(move || audio_file(file, clip))
        .await
        .context("Could not read this file.")??;
    let (mime, body) = if clip {
        clip_form(&name, &bytes)
    } else {
        ("application/octet-stream".to_owned(), bytes)
    };
    endpoint
        .response(Method::POST, &path, |r| {
            r.header(reqwest::header::CONTENT_TYPE, &mime)
                .body(body.clone())
        })
        .await?
        .json()
        .await
        .context(
            "The server returned an incomplete upload response. Check whether the track appeared.",
        )
}
impl Desktop {
    fn pick_activity_file(&mut self, cx: &mut Context<Self>) {
        if self.panel.busy || !self.activity_in_room() {
            return;
        }
        let panel_id = self.panel.id.clone();
        let owner = self.snapshot.me.id.clone();
        let select = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose audio".into()),
        });
        cx.spawn(async move |this, cx| {
            let selection = select.await;
            let _ = this.update(cx, |v, cx| {
                if v.panel.id != panel_id
                    || v.snapshot.me.id != owner
                    || v.panel.busy
                    || !v.activity_in_room()
                {
                    return;
                }
                match selection {
                    Ok(Ok(Some(files))) => {
                        if let Some(source) = files.into_iter().next() {
                            if v.activity.upload.as_ref() != Some(&source) {
                                v.panel.choices["explicit"] = json!(false);
                            }
                            v.activity.upload = Some(source);
                            v.panel.choices["rights"] = json!(false);
                            v.panel.error.clear();
                            v.panel.notice.clear()
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => v.panel.error = "Couldn’t open the file picker.".into(),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn activity_file_form(&self, clip: bool, cx: &Context<Self>) -> Div {
        let p = &self.panel;
        let selection = self
            .activity
            .upload
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "No file selected".into());
        pane()
            .child(muted(if clip { CLIP_GUIDE } else { SONG_GUIDE }))
            .child(
                row()
                    .child(
                        chip("choose-audio", "Choose file…", false)
                            .on_click(cx.listener(|v, _, _, cx| v.pick_activity_file(cx))),
                    )
                    .child(label(selection).min_w_0().flex_1().truncate()),
            )
            .child(p.input(
                "audio-name",
                if clip {
                    self.tr("Sound name")
                } else {
                    self.tr("Track title")
                },
            ))
            .when(!clip, |d| {
                let policy = &p.data["state"]["policy"];
                d.when(policy["allowExplicit"] == true, |d| {
                    d.child(p.toggle("explicit", self.tr("Explicit audio"), cx))
                })
                .when(
                    explicit_flag(policy, p.choices["explicit"] == true).is_err(),
                    |d| d.child(muted(self.tr(EXPLICIT_DISABLED))),
                )
                .child(p.toggle(
                    "rights",
                    self.tr("I have permission to share this audio publicly."),
                    cx,
                ))
            })
            .child(p.submit(
                if clip && p.choices["manage-clips"] == true {
                    "Add to server"
                } else if clip {
                    "Submit sound for approval"
                } else {
                    "Upload track"
                },
                cx,
            ))
    }
    pub(super) fn clear_activity_upload(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.activity.upload = None;
        if let Some(e) = self.panel.fields.get("audio-name") {
            field(e, String::new(), w, cx)
        }
        self.panel.choices["rights"] = json!(false);
        self.panel.choices["explicit"] = json!(false)
    }
    pub(super) fn submit_clip(&mut self, cx: &mut Context<Self>) {
        if self.panel.choices["manage-clips"] == true
            && self.panel.data["manageSounds"] == true
            && self.panel.data["serverId"] == self.activity_server()
            || self.panel.choices["manage-clips"] != true
                && self.panel.choices["upload"] == true
                && self.catalog["grants"].get("soundboardPlus").is_some()
        {
            self.submit_activity_audio(None, cx);
        }
    }
    pub(super) fn submit_activity_audio(&mut self, list: Option<&str>, cx: &mut Context<Self>) {
        if self.panel.busy || !self.activity_in_room() {
            return;
        }
        let Some(endpoint) = self.files.endpoint.clone() else {
            self.panel.error = "Reconnect before uploading audio.".into();
            cx.notify();
            return;
        };
        let Some(file) = self.activity.upload.clone() else {
            self.panel.error = "Choose a file first.".into();
            cx.notify();
            return;
        };
        let clip = list.is_none();
        let name = self.panel.value("audio-name", cx);
        let max = if clip { 60 } else { 100 };
        if name.is_empty() || name.chars().count() > max || name.chars().any(|c| c.is_control()) {
            self.panel.error = format!("Enter a title between 1 and {max} characters.");
            cx.notify();
            return;
        }
        let (tag, path) = if let Some(id) = list {
            if !safe_key(id) || self.panel.choices["rights"] != true {
                self.panel.error =
                    "Select a public playlist and confirm you can share this audio.".into();
                cx.notify();
                return;
            }
            let explicit = match explicit_flag(
                &self.panel.data["state"]["policy"],
                self.panel.choices["explicit"] == true,
            ) {
                Ok(flag) => flag,
                Err(message) => {
                    self.panel.error = self.tr(message).into();
                    cx.notify();
                    return;
                }
            };
            (
                "act-music-upload",
                format!(
                    "{}/upload?list={id}&name={}&explicit={explicit}&rights=yes",
                    music_path(&self.rt.call.channel),
                    widgets::encoded(&name)
                ),
            )
        } else {
            if self.panel.choices["manage-clips"] == true {
                (
                    "act-server-upload",
                    format!("/features/servers/{}/sounds", self.activity_server()),
                )
            } else {
                ("act-clip-upload", "/features/sounds".to_owned())
            }
        };
        let tag = format!("ui/{}/{tag}", self.panel.id);
        let events = self.event_sender.clone();
        self.panel.busy = true;
        self.panel.error.clear();
        self.panel.notice = "Uploading audio…".into();
        cx.notify();
        transfer::run(async move {
            let reply = upload(endpoint, file, path, name, clip)
                .await
                .map_err(|e| e.to_string());
            let _ = events.try_send(Event::Result(tag, reply));
        })
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn explicitly_marked_uploads_cannot_be_relabelled_on_policy_change() {
        use super::{explicit_flag, json};
        assert_eq!(
            explicit_flag(&json!({"allowExplicit":true}), true),
            Ok("yes")
        );
        for policy in [json!({"allowExplicit":false}), json!({})] {
            assert!(explicit_flag(&policy, true).is_err());
            assert_eq!(explicit_flag(&policy, false), Ok("no"));
        }
    }
    #[test]
    fn request_uses_form_data_for_sounds_only() {
        let (mime, body) = super::clip_form("صدای من", b"clip");
        let boundary = mime.split_once("boundary=").unwrap().1;
        let body = String::from_utf8(body).unwrap();
        assert!(body.contains("name=\"label\"\r\n\r\nصدای من"));
        assert!(body.contains("name=\"file\"; filename=\"sound.wav\""));
        assert!(body.ends_with(&format!("clip\r\n--{boundary}--\r\n")));
    }
}
