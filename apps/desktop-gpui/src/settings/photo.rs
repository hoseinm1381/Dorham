//! Avatar and server icon upload. Decode and center-crop on a worker; no
//! photograph, filename or metadata is written to a temporary file.
use super::*;
use ::image::{
    DynamicImage, ImageDecoder, ImageFormat as Format, ImageReader, imageops::FilterType,
};
use anyhow::{Context as _, ensure};
use reqwest::Method;
use std::{
    io::{Cursor, Read},
    path::PathBuf,
    sync::{Arc, OnceLock},
};

const MAX_INPUT: usize = 25 * 1024 * 1024;
const MAX_TEXELS: u64 = 48_000_000;
const AVATAR: &str = "/profile/avatar";
const CHOOSE: &str = "Choose a PNG, JPG or WebP image up to 25 MB.";
struct Preset {
    id: &'static str,
    title: &'static str,
    bytes: &'static [u8],
    picture: OnceLock<Arc<gpui::Image>>,
}
macro_rules! presets {
    ($(($id:literal,$name:literal)),+ $(,)?)=>{
        static PRESETS:[Preset;24]=[$(Preset{id:$id,title:$name,bytes:include_bytes!(concat!("../../../web/public/profile-pictures/",$id,".webp")),picture:OnceLock::new()}),+];
    }
}
presets!(
    ("fox", "Fox"),
    ("cat", "Cat"),
    ("panda", "Panda"),
    ("owl", "Owl"),
    ("frog", "Frog"),
    ("bear", "Bear"),
    ("rabbit", "Rabbit"),
    ("penguin", "Penguin"),
    ("robot", "Robot"),
    ("bot", "Little bot"),
    ("cyborg", "Cyborg"),
    ("retro", "Retro robot"),
    ("astronaut", "Astronaut"),
    ("alien", "Alien"),
    ("planet", "Ringed planet"),
    ("comet", "Comet"),
    ("duck", "Duck"),
    ("tiger", "Tiger"),
    ("koala", "Koala"),
    ("otter", "Otter"),
    ("red-panda", "Red panda"),
    ("axolotl", "Axolotl"),
    ("dragon", "Dragon"),
    ("jellyfish", "Jellyfish")
);
impl Preset {
    fn picture(&self) -> Arc<gpui::Image> {
        self.picture
            .get_or_init(|| {
                Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Webp,
                    self.bytes.to_vec(),
                ))
            })
            .clone()
    }
}
enum Photo {
    Bundled(&'static [u8]),
    Selected(PathBuf),
}
fn prepare(data: &[u8]) -> anyhow::Result<Vec<u8>> {
    ensure!((1..=MAX_INPUT).contains(&data.len()), CHOOSE);
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .context(CHOOSE)?;
    ensure!(
        matches!(
            reader.format(),
            Some(Format::Png | Format::Jpeg | Format::WebP)
        ),
        CHOOSE
    );
    let mut limit = ::image::Limits::default();
    limit.max_image_width = Some(16_384);
    limit.max_image_height = Some(16_384);
    limit.max_alloc = Some(192 * 1024 * 1024);
    reader.limits(limit);
    let mut decoder = reader
        .into_decoder()
        .context("Windows couldn’t read this picture. Choose a smaller image.")?;
    let (width, height) = decoder.dimensions();
    ensure!(
        width > 0 && height > 0 && (width as u64) * (height as u64) <= MAX_TEXELS,
        "Choose a picture up to 48 megapixels."
    );
    ensure!(
        decoder.total_bytes() <= 192 * 1024 * 1024,
        "Choose a picture with a smaller decoded size."
    );
    let orientation = decoder.orientation().ok();
    let mut raw =
        DynamicImage::from_decoder(decoder).context("This picture appears to be damaged.")?;
    if let Some(o) = orientation {
        raw.apply_orientation(o)
    }
    let side = raw.width().min(raw.height());
    let (left, top) = ((raw.width() - side) / 2, (raw.height() - side) / 2);
    // Crop before resizing; a tall or wide source cannot force an oversized working surface.
    let crop = raw.crop(left, top, side, side);
    drop(raw);
    let square = DynamicImage::ImageRgba8(
        crop.resize_exact(128, 128, FilterType::CatmullRom)
            .to_rgba8(),
    );
    let mut bytes = Cursor::new(Vec::new());
    square.write_to(&mut bytes, Format::Png)?;
    Ok(bytes.into_inner())
}
fn encode(photo: Photo) -> anyhow::Result<Vec<u8>> {
    match photo {
        Photo::Bundled(bytes) => prepare(bytes),
        Photo::Selected(path) => {
            let f = std::fs::File::open(path).context("Cannot open this picture.")?;
            let meta = f.metadata()?;
            ensure!(meta.is_file() && meta.len() <= MAX_INPUT as u64, CHOOSE);
            let mut input = Vec::with_capacity(meta.len() as usize);
            f.take(MAX_INPUT as u64 + 1).read_to_end(&mut input)?;
            prepare(&input)
        }
    }
}
fn multipart(image: &[u8], boundary: &str) -> Vec<u8> {
    let mut body=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"picture.png\"\r\nContent-Type: image/png\r\n\r\n").into_bytes();
    body.extend_from_slice(image);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}
fn destination(path: &str) -> bool {
    path == AVATAR
        || path
            .strip_prefix("/servers/")
            .and_then(|s| s.strip_suffix("/icon"))
            .is_some_and(safe_key)
}
async fn upload(
    endpoint: transfer::Endpoint,
    photo: Photo,
    path: String,
    unset: bool,
) -> anyhow::Result<Value> {
    ensure!(destination(&path), "Invalid image destination.");
    let image = tokio::task::spawn_blocking(move || encode(photo)).await??;
    let id = uuid::Uuid::new_v4().to_string();
    let boundary = format!("dorham-{}", uuid::Uuid::new_v4());
    let body = multipart(&image, &boundary);
    let value = endpoint
        .response(Method::POST, &path, |r| {
            r.header("X-Request-Id", &id)
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(body.clone())
        })
        .await?
        .json::<Value>()
        .await
        .context("The server did not confirm the picture. Refresh before trying again.")?;
    ensure!(
        value[if path == AVATAR { "avatar" } else { "icon" }].is_string(),
        "The server did not confirm the picture."
    );
    if unset && path == AVATAR {
        endpoint.json(Method::PUT,"/features/profile",Some(json!({"kind":"avatar","value":"","requestId":uuid::Uuid::new_v4().to_string()}))).await
            .context("Picture saved. Choose Use previous picture after reconnecting to remove the catalog avatar.")?;
    }
    Ok(value)
}
fn catalog_groups<'a>(catalog: &'a Value, kind: &str) -> Vec<(&'a str, Vec<&'a Value>)> {
    let mut groups = Vec::<(&str, Vec<&Value>)>::new();
    let mut index = std::collections::HashMap::<&str, usize>::new();
    for item in items(catalog) {
        if item["active"] != true
            || item["kind"] != kind
            || !text(item, "serverId").is_empty()
            || !safe_key(text(item, "id"))
            || (kind != "avatar" && item["usable"] != true)
        {
            continue;
        }
        let pack = if kind == "avatar" {
            text(item, "pack").trim()
        } else {
            ""
        };
        let at = *index.entry(pack).or_insert_with(|| {
            groups.push((pack, vec![]));
            groups.len() - 1
        });
        groups[at].1.push(item);
    }
    groups
}
impl Desktop {
    pub fn choose_photo(&mut self, path: String, action: &'static str, cx: &mut Context<Self>) {
        if self.panel.busy || !self.panel.active() || !destination(&path) {
            return;
        }
        let owner = self.snapshot.me.id.clone();
        let panel_id = self.panel.id.clone();
        let select = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.tr("Choose a picture").into()),
        });
        cx.spawn(async move |this, cx| {
            let selection = select.await;
            let _ = this.update(cx, |v, cx| {
                if v.panel.id != panel_id || v.snapshot.me.id != owner || v.panel.busy {
                    return;
                }
                match selection {
                    Ok(Ok(Some(files))) => {
                        if let Some(source) = files.into_iter().next() {
                            v.panel.choices["pending-picture"] = Value::Null;
                            v.upload_photo(path, action, Photo::Selected(source), cx)
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => {
                        v.panel.error = v.tr("Couldn’t open the Windows file picker.").into();
                        cx.notify()
                    }
                }
            });
        })
        .detach()
    }
    fn upload_photo(
        &mut self,
        path: String,
        action: &'static str,
        photo: Photo,
        cx: &mut Context<Self>,
    ) {
        if self.panel.busy || !self.panel.active() {
            return;
        }
        let Some(endpoint) = self.files.endpoint.clone().filter(|_| self.chat.synced) else {
            self.panel.error = self.tr("Reconnect before changing a picture.").into();
            cx.notify();
            return;
        };
        let unset = self
            .snapshot
            .me
            .avatar
            .as_ref()
            .is_some_and(|s| s.starts_with("/catalog/"));
        let tag = format!("ui/{}/{action}", self.panel.id);
        let events = self.event_sender.clone();
        self.panel.busy = true;
        self.panel.error.clear();
        self.panel.notice.clear();
        cx.notify();
        transfer::run(async move {
            let reply = upload(endpoint, photo, path, unset)
                .await
                .map_err(|e| e.to_string());
            transfer::complete(&events, Event::Result(tag, reply)).await;
        })
    }
    fn catalog_choice(
        &self,
        kind: &'static str,
        value: &str,
        active: bool,
        source: &Value,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let mut name = text(source, "label").to_owned();
        let id = value.to_owned();
        let available = source["usable"] == true;
        let compact = kind == "avatar";
        if compact && !available {
            name.push_str(" · ");
            name.push_str(self.tr("Locked"));
        }
        let mut d = column()
            .id(format!("asset-{kind}-{id}"))
            .gap_1()
            .items_center()
            .p_1()
            .w(px(if kind == "banner" { 144. } else { 90. }))
            .when(compact, |d| {
                d.relative().size(px(44.)).p(px(3.)).justify_center()
            })
            .flex_none()
            .rounded_lg()
            .border_1()
            .border_color(rgb(if active { 0x9ca5fc } else { 0x393b46 }))
            .bg(rgb(0x252731));
        if let Some(art) = self.art.get(source["url"].as_str()) {
            d = d.child(
                img(art)
                    .w(px(if kind == "banner" { 132. } else { 52. }))
                    .h(px(52.))
                    .when(compact, |img| img.size(px(36.)))
                    .object_fit(ObjectFit::Contain)
                    .rounded_md(),
            )
        } else {
            d = d.child(icon("image", if compact { 22. } else { 38. }, 0x99a3be))
        }
        d.when(!compact, |d| {
            d.child(label(name.clone()).truncate().max_w_full())
        })
        .when(!available && !compact, |d| {
            d.child(label(self.tr("Locked")))
        })
        .when(!available && compact, |d| {
            d.opacity(0.7).child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .rounded_full()
                    .bg(rgb(0x30294b))
                    .p(px(2.))
                    .child(icon("lock", 12., 0xe3d7ff)),
            )
        })
        .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(name.clone()).build(w, cx))
        .when(available, |d| {
            d.cursor_pointer()
                .hover(|d| d.bg(rgb(0x373a55)))
                .on_click(cx.listener(move |v, _, _, cx| v.update_asset(kind, id.clone(), cx)))
        })
    }
    pub(super) fn update_asset(
        &mut self,
        kind: &'static str,
        value: String,
        cx: &mut Context<Self>,
    ) {
        self.panel_request(
            "asset-saved",
            "PUT",
            "/features/profile",
            Some(json!({"kind":kind,"value":value})),
            cx,
        )
    }
    fn pack(&self, kind: &'static str, selected: Option<&str>, cx: &Context<Self>) -> Div {
        let groups = catalog_groups(&self.catalog["catalog"], kind);
        let empty = groups.is_empty();
        let mut gallery = column().gap_2();
        for (pack, group) in groups {
            if !pack.is_empty() {
                gallery = gallery.child(label(pack.to_owned()).truncate());
            }
            let mut line = row().when(kind == "avatar", |d| d.gap(px(4.))).flex_wrap();
            for item in group {
                line = line.child(self.catalog_choice(
                    kind,
                    text(item, "id"),
                    selected == item["url"].as_str(),
                    item,
                    cx,
                ));
            }
            gallery = gallery.child(line);
        }
        let clear = selected
            .is_some_and(|s| !s.is_empty() && (kind != "avatar" || s.starts_with("/catalog/")));
        if empty && !clear {
            return div();
        }
        column()
            .gap_2()
            .child(
                row()
                    .child(
                        label(self.tr(match kind {
                            "avatar" => "Profile catalog",
                            "frame" => "Frame",
                            "banner" => "Banner",
                            "badge" => "Badge",
                            _ => kind,
                        }))
                        .flex_1(),
                    )
                    .when(clear, |d| {
                        d.child(
                            chip(
                                format!("unset-{kind}"),
                                self.tr(if kind == "avatar" {
                                    "Use previous picture"
                                } else {
                                    "Clear"
                                }),
                                false,
                            )
                            .on_click(cx.listener(
                                move |v, _, _, cx| v.update_asset(kind, String::new(), cx),
                            )),
                        )
                    }),
            )
            .child(gallery)
    }
    pub(super) fn avatar_body(&self, cx: &Context<Self>) -> Div {
        let mut grid = row().gap(px(4.)).flex_wrap();
        for preset in &PRESETS {
            let selected = self.panel.choices["chosen"] == preset.id;
            let id = preset.id;
            let title = self.tr(preset.title);
            grid = grid.child(
                column()
                    .id(format!("picture-{id}"))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .size(px(44.))
                    .border_1()
                    .border_color(rgb(if selected { 0x9ca5fc } else { 0x393b46 }))
                    .rounded_lg()
                    .bg(rgb(if selected { 0x393c67 } else { 0x262831 }))
                    .hover(|d| d.bg(rgb(0x363951)))
                    .child(
                        img(preset.picture())
                            .size(px(36.))
                            .object_fit(ObjectFit::Cover)
                            .rounded_full(),
                    )
                    .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(title).build(w, cx))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if !v.panel.busy {
                            v.panel.choices["pending-picture"] = json!(id);
                            v.upload_photo(
                                AVATAR.into(),
                                "photo-saved",
                                Photo::Bundled(preset.bytes),
                                cx,
                            )
                        }
                    })),
            );
        }
        column()
            .gap_3()
            .child(
                row()
                    .child(self.portrait(&self.snapshot.me, 40., false))
                    .child(
                        column()
                            .flex_1()
                            .gap_1()
                            .child(row().child(
                                button("pick-photo", self.tr("Upload your own"), true).on_click(
                                    cx.listener(|v, _, _, cx| {
                                        v.choose_photo(AVATAR.into(), "photo-saved", cx)
                                    }),
                                ),
                            ))
                            .child(label(
                                self.tr("PNG, JPG or WebP · up to 25 MB · resized automatically"),
                            )),
                    ),
            )
            .child(separator())
            .child(label(self.tr("Choose your profile picture")))
            .child(grid)
            .child(self.pack("avatar", self.snapshot.me.avatar.as_deref(), cx))
    }
    pub(super) fn catalog_body(&self, cx: &Context<Self>) -> Div {
        let me = &self.snapshot.me;
        let mut d = column()
            .gap_2()
            .child(self.pack("badge", me.profile_badge.as_deref(), cx))
            .child(self.pack("frame", me.profile_frame.as_deref(), cx))
            .child(self.pack("banner", me.profile_banner.as_deref(), cx));
        if self.catalog["grants"].get("profilePlus").is_some() {
            let color = self.panel.value("accent", cx);
            let valid = color
                .strip_prefix('#')
                .filter(|v| v.len() == 6)
                .and_then(|v| u32::from_str_radix(v, 16).ok());
            d = d.child(
                row()
                    .items_end()
                    .child(
                        self.panel
                            .input("accent", self.tr("Profile accent"))
                            .flex_1(),
                    )
                    .child(
                        div()
                            .size(px(32.))
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(0x969caa))
                            .bg(rgb(valid.unwrap_or(0x333743))),
                    )
                    .child(
                        button("set-accent", self.tr("Save"), true).on_click(cx.listener(
                            |v, _, _, cx| {
                                let s = v.panel.value("accent", cx);
                                if !s.is_empty()
                                    && !(s.len() == 7
                                        && s.starts_with('#')
                                        && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit))
                                {
                                    v.panel.error = v.tr("Use a color such as #86e5bd.").into();
                                    cx.notify();
                                    return;
                                }
                                v.update_asset("accent", s, cx)
                            },
                        )),
                    ),
            )
        }
        if self.catalog["grants"].get("profilePlus").is_some() {
            let mut palette = row().gap_2().flex_wrap();
            for (i, hex) in [
                0x86e5bd, 0x6bb2fc, 0x7482ff, 0xa183ff, 0xf5a7df, 0xff918f, 0xf2ba78, 0xfce286,
                0x70dce3, 0xe9ebf5,
            ]
            .into_iter()
            .enumerate()
            {
                let id = format!("#{hex:06x}");
                let active = self.panel.value("accent", cx).eq_ignore_ascii_case(&id);
                palette = palette.child(
                    div()
                        .id(("accent-color", i))
                        .size(px(28.))
                        .flex_none()
                        .bg(rgb(hex))
                        .cursor_pointer()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(rgb(if active { 0xffffff } else { 0x3e4253 }))
                        .hover(|d| d.border_color(rgb(0xffffff)))
                        .when(active, |d| d.child(icon("check", 16., 0x181a24)))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if let Some(editor) = v.panel.fields.get("accent") {
                                field(editor, id.clone(), w, cx)
                            }
                            v.panel.error.clear();
                            v.panel.notice.clear();
                            cx.notify()
                        })),
                );
            }
            d = d.child(palette);
        }
        if !items(&self.catalog["voices"]).is_empty() {
            let active = self.panel.choices["voice"].as_str().unwrap_or(
                if self.catalog["plusSelected"] == true {
                    "plus"
                } else {
                    "standard"
                },
            );
            let mut voices = row().flex_wrap();
            for (id, title) in std::iter::once(("standard", self.tr("Standard"))).chain(
                items(&self.catalog["voices"])
                    .iter()
                    .map(|v| (text(v, "id"), text(v, "label"))),
            ) {
                let id = id.to_owned();
                voices = voices.child(
                    chip(format!("speech-{id}"), title.to_owned(), active == id).on_click(
                        cx.listener(move |v, _, _, cx| {
                            if !v.panel.busy {
                                v.panel.choices["proposed-voice"] = json!(id);
                                v.panel_request(
                                    "speech-saved",
                                    "PUT",
                                    "/features/speech",
                                    Some(json!({"voice":id})),
                                    cx,
                                )
                            }
                        }),
                    ),
                )
            }
            d=d.child(label(self.tr("Speech voice"))).child(muted(self.tr("TTS Plus sends the selected message text to the configured speech provider and plays AI-generated audio."))).child(voices)
        }
        d
    }
    pub(super) fn speech_voices_body(&self, cx: &Context<Self>) -> Div {
        let fa = self.snapshot.me.language.as_deref() == Some("fa-IR");
        let active = self.panel.choices["voice"]
            .as_str()
            .or_else(|| self.catalog["selectedSpeechVoice"].as_str())
            .unwrap_or(if self.catalog["plusSelected"] == true {
                "plus"
            } else {
                "khadijah"
            });
        let defaults: Vec<(String, String, String, String, bool, String)> = vec![
            (
                "female".into(),
                if fa { "زن".into() } else { "Female".into() },
                if fa {
                    "صدای طبیعی فارسی".into()
                } else {
                    "Natural Persian voice".into()
                },
                String::new(),
                false,
                "/api/v1/speech/previews/female.wav".into(),
            ),
            (
                "male".into(),
                if fa { "مرد".into() } else { "Male".into() },
                if fa {
                    "صدای مردانه و واضح فارسی".into()
                } else {
                    "Clear broadcast-style Persian voice".into()
                },
                String::new(),
                false,
                "/api/v1/speech/previews/male.wav".into(),
            ),
            (
                "khadijah".into(),
                if fa {
                    "خدیجه".into()
                } else {
                    "Khadijah".into()
                },
                if fa {
                    "صدای دوزبانه فارسی و انگلیسی".into()
                } else {
                    "Bilingual Persian & English voice".into()
                },
                if fa {
                    "پیش‌فرض · FA/EN".into()
                } else {
                    "Default · FA/EN".into()
                },
                false,
                "/api/v1/speech/previews/khadijah.wav".into(),
            ),
            (
                "seyed_mohamad".into(),
                if fa {
                    "سیدمحمد".into()
                } else {
                    "Seyed Mohamad".into()
                },
                if fa {
                    "صدای کلون‌شده دوستان · برای شوخی".into()
                } else {
                    "Cloned friend voice · just for fun".into()
                },
                "Fake".into(),
                true,
                "/api/v1/speech/previews/seyed_mohamad.wav".into(),
            ),
        ];
        let mut entries: Vec<(String, String, String, String, bool, String)> =
            if !items(&self.catalog["speechVoices"]).is_empty() {
                items(&self.catalog["speechVoices"])
                    .iter()
                    .map(|v| {
                        let id = text(v, "id").to_owned();
                        let title = if fa && !text(v, "labelFa").is_empty() {
                            text(v, "labelFa")
                        } else {
                            text(v, "label")
                        }
                        .to_owned();
                        let desc = if fa && !text(v, "descriptionFa").is_empty() {
                            text(v, "descriptionFa")
                        } else {
                            text(v, "description")
                        }
                        .to_owned();
                        let badge = if !text(v, "badge").is_empty() {
                            text(v, "badge").to_owned()
                        } else if v["default"] == true {
                            if fa {
                                "پیش‌فرض".into()
                            } else {
                                "Default".into()
                            }
                        } else {
                            String::new()
                        };
                        let badge = if v["default"] == true && !text(v, "badge").is_empty() {
                            format!("{} · {badge}", if fa { "پیش‌فرض" } else { "Default" })
                        } else {
                            badge
                        };
                        let is_fake =
                            badge.eq_ignore_ascii_case("fake") || id.contains("seyed_mohamad");
                        let preview_url = text(v, "previewUrl").to_owned();
                        (id, title, desc, badge, is_fake, preview_url)
                    })
                    .collect()
            } else {
                defaults
            };
        if items(&self.catalog["speechVoices"]).is_empty() {
            for v in items(&self.catalog["voices"]) {
                entries.push((
                    text(v, "id").to_owned(),
                    text(v, "label").to_owned(),
                    String::new(),
                    "Plus".into(),
                    false,
                    String::new(),
                ));
            }
        }
        let mut d = column()
            .gap_3()
            .child(muted(self.tr(
                "Choose how Dorham reads your /tts messages. English words inside Persian messages are automatically spoken smoothly by Khadijah.",
            )));
        let mut grid = column().gap_2();
        for (id, title, desc, badge, is_fake, preview_url) in entries {
            let selected = active == id;
            let click_id = id.clone();
            let card = column()
                .id(format!("speech-card-{id}"))
                .gap_1()
                .p_3()
                .rounded_lg()
                .cursor_pointer()
                .bg(rgb(if selected {
                    if is_fake { 0x3b2f1c } else { 0x2a3154 }
                } else {
                    0x232732
                }))
                .border_1()
                .border_color(rgb(if selected {
                    if is_fake { 0xf59e0b } else { 0x8d99ff }
                } else {
                    0x343949
                }))
                .child(
                    row()
                        .gap_2()
                        .items_center()
                        .child(label(title))
                        .when(!badge.is_empty(), |r| {
                            r.child(
                                div()
                                    .px_2()
                                    .py(px(1.))
                                    .rounded_full()
                                    .text_xs()
                                    .bg(rgb(if is_fake { 0x5c3d11 } else { 0x2e3b5c }))
                                    .text_color(rgb(if is_fake { 0xfde68a } else { 0x9ff0cc }))
                                    .child(badge),
                            )
                        })
                        .child(div().flex_1())
                        .when(selected, |r| r.child(label("✓").text_color(rgb(0x86e5bd)))),
                )
                .when(!desc.is_empty(), |c| c.child(muted(desc)))
                .on_click(cx.listener(move |v, _, _, cx| {
                    if !v.panel.busy {
                        v.panel.choices["proposed-voice"] = json!(click_id);
                        v.panel_request(
                            "speech-saved",
                            "PUT",
                            "/features/speech",
                            Some(json!({"voice": click_id})),
                            cx,
                        )
                    }
                }));
            let mut line = row().w_full().gap_2().child(card.flex_1().min_w_0());
            if preview_bytes(&id).is_some() || (!preview_url.is_empty() && id != "plus") {
                let pv_id = id.clone();
                let pv_url = preview_url.clone();
                line = line.child(
                    chip(
                        format!("preview-{id}"),
                        if fa {
                            "پخش نمونه"
                        } else {
                            "▶ Preview"
                        },
                        false,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(sample) = preview_bytes(&pv_id) {
                            if !play_preview(sample) {
                                v.panel.error = v.tr("Audio playback failed.").into();
                                cx.notify();
                            }
                            return;
                        }
                        if let Some(cached) = cached_remote_preview(&pv_id) {
                            if !play_remote_preview(cached) {
                                v.panel.error = v.tr("Audio playback failed.").into();
                                cx.notify();
                            }
                            return;
                        }
                        if let Some(endpoint) = v.files.endpoint.clone() {
                            let full_url = if pv_url.starts_with("http://")
                                || pv_url.starts_with("https://")
                            {
                                pv_url.clone()
                            } else {
                                format!("{}{}", endpoint.origin.trim_end_matches('/'), pv_url)
                            };
                            let key = pv_id.clone();
                            std::thread::spawn(move || {
                                if let Ok(resp) = reqwest::blocking::Client::builder()
                                    .timeout(std::time::Duration::from_secs(8))
                                    .build()
                                    .and_then(|c| c.get(&full_url).send())
                                    && resp.status().is_success()
                                    && let Ok(bytes) = resp.bytes()
                                    && bytes.len() > 44
                                    && bytes.len() <= 1024 * 1024
                                    && &bytes[..4] == b"RIFF"
                                    && &bytes[8..12] == b"WAVE"
                                {
                                    let static_ref = store_remote_preview(key, bytes.to_vec());
                                    let _ = play_remote_preview(static_ref);
                                }
                            });
                        }
                    })),
                );
            }
            grid = grid.child(line);
        }
        d = d.child(grid);
        if active == "plus" {
            d = d.child(muted(self.tr(
                "TTS Plus sends the selected message text to the configured speech provider and plays AI-generated audio.",
            )));
        }
        d
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn preview_cache_is_bounded_and_playing_bytes_survive_eviction() {
        let first = super::store_remote_preview("first".into(), vec![7]);
        for i in 0..80 {
            super::store_remote_preview(i.to_string(), vec![1]);
        }
        assert_eq!(
            super::REMOTE_PREVIEWS.get().unwrap().lock().unwrap().len(),
            32
        );
        assert_eq!(first[0], 7);
    }
    #[test]
    fn speech_samples_are_valid_and_local_only() {
        for name in ["female", "male", "khadijah", "seyed_mohamad"] {
            let bytes = super::preview_bytes(name).unwrap();
            assert_eq!(&bytes[..4], b"RIFF");
            assert_eq!(&bytes[8..12], b"WAVE");
        }
        assert!(super::preview_bytes("plus").is_none());
    }
    #[test]
    fn catalog_keeps_pack_order_and_excludes_private_or_unpublished_items() {
        use serde_json::json;
        let catalog = json!([
            {"id":"fox","kind":"avatar","active":true,"usable":true,"pack":"Animals"},
            {"id":"cat","kind":"avatar","active":false,"usable":true,"pack":"Animals"},
            {"id":"rover","kind":"avatar","active":true,"usable":false,"pack":"Space"},
            {"id":"dog","kind":"avatar","active":true,"usable":true,"pack":"Animals"},
            {"id":"bird","kind":"avatar","active":true,"usable":true,"serverId":"other"},
            {"id":"badge","kind":"badge","active":true,"usable":false}
        ]);
        let packs = super::catalog_groups(&catalog, "avatar");
        assert_eq!(packs.len(), 2);
        assert_eq!(packs[0].0, "Animals");
        assert_eq!(packs[0].1.len(), 2);
        assert_eq!(packs[1].0, "Space");
        assert!(super::catalog_groups(&catalog, "badge").is_empty());
    }
    #[test]
    fn picture_upload_is_scoped_and_bytes_are_bounded() {
        use super::{PRESETS, Photo, destination, encode, multipart, prepare};
        use ::image::GenericImageView;
        assert!(destination("/profile/avatar"));
        assert!(destination("/servers/server-1/icon"));
        assert!(!destination("/servers/../icon"));
        assert!(!destination("/servers/a/b/icon"));
        assert!(!destination("https://example.test/servers/foo/icon"));
        assert!(prepare(b"wrong file format").is_err());
        assert_eq!(PRESETS.len(), 24);
        for p in &PRESETS {
            let picture = encode(Photo::Bundled(p.bytes)).unwrap();
            let input = ::image::load_from_memory(&picture).unwrap();
            assert_eq!(input.dimensions(), (128, 128));
            assert!(picture.len() <= 96 * 1024);
            let payload = multipart(&picture, "boundary");
            assert!(payload.starts_with(b"--boundary\r\n"));
            assert!(payload.ends_with(b"\r\n--boundary--\r\n"));
        }
    }
}

fn preview_bytes(id: &str) -> Option<&'static [u8]> {
    Some(match id {
        "female" => include_bytes!("../../../web/public/speech-previews/female.wav"),
        "male" => include_bytes!("../../../web/public/speech-previews/male.wav"),
        "khadijah" => include_bytes!("../../../web/public/speech-previews/khadijah.wav"),
        "seyed_mohamad" => include_bytes!("../../../web/public/speech-previews/seyed_mohamad.wav"),
        _ => return None,
    })
}

type Preview = std::sync::Arc<[u8]>;
static REMOTE_PREVIEWS: OnceLock<std::sync::Mutex<HashMap<String, Preview>>> = OnceLock::new();

fn cached_remote_preview(id: &str) -> Option<Preview> {
    REMOTE_PREVIEWS.get()?.lock().ok()?.get(id).cloned()
}

fn store_remote_preview(id: String, bytes: Vec<u8>) -> Preview {
    let audio: Preview = bytes.into();
    let mut map = REMOTE_PREVIEWS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if map.len() >= 32 && !map.contains_key(&id) {
        if let Some(key) = map.keys().next().cloned() {
            map.remove(&key);
        }
    }
    map.insert(id, audio.clone());
    audio
}

// WinMM needs the buffer until playback ends or is replaced, even after eviction.
fn play_remote_preview(audio: Preview) -> bool {
    static CURRENT: std::sync::Mutex<Option<Preview>> = std::sync::Mutex::new(None);
    let mut current = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    if !unsafe { start_preview(&audio) } {
        return false;
    }
    *current = Some(audio);
    true
}

fn play_preview(bytes: &'static [u8]) -> bool {
    unsafe { start_preview(bytes) }
}

unsafe fn start_preview(bytes: &[u8]) -> bool {
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn PlaySoundW(sound: *const u8, module: usize, flags: u32) -> i32;
    }
    // Caller-owned WAV storage outlives asynchronous playback. The next preview replaces this one.
    unsafe { PlaySoundW(bytes.as_ptr(), 0, 0x0004 | 0x0001 | 0x0002) != 0 }
}
