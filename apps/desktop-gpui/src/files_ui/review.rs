//! A single picture may be reviewed before it joins the resumable queue.
//! Keep the candidate in memory until the user chooses it. Originals are
//! opened read-only, and encrypted copies share the clipboard job lifecycle.
use super::*;
use ::image::{
    DynamicImage, ImageDecoder, ImageFormat as Format, ImageReader, codecs::jpeg::JpegEncoder,
};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};
use widgets::{column, row};

const LIMIT: usize = 2 * 1024 * 1024;
const MAX_SOURCE: u64 = 25 * 1024 * 1024;
const MAX_EDGE: u32 = 2560;

// An image element's intrinsic aspect ratio can override a percentage height
// in the scrollable GPUI sheet. Give it definite, contained dimensions instead.
fn review_size(w: u32, h: u32, viewport: Size<Pixels>) -> Size<Pixels> {
    let horizontal = (f32::from(viewport.width) - 72.).clamp(1., 552.);
    let vertical = (f32::from(viewport.height) - 290.).clamp(112., 400.);
    let factor = (horizontal / w.max(1) as f32)
        .min(vertical / h.max(1) as f32)
        .min(1.);
    size(
        px((w as f32 * factor).max(1.)),
        px((h as f32 * factor).max(1.)),
    )
}

pub(super) struct Review {
    original: Job,
    owner: String,
    origin: String,
    picture: Option<Picture>,
    saving: bool,
}

struct Picture {
    image: Arc<Image>,
    name: String,
    width: u32,
    height: u32,
}

pub(super) fn eligible(name: &str, size: u64) -> bool {
    size > LIMIT as u64
        && size <= MAX_SOURCE
        && matches!(
            Path::new(name)
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "jpeg" | "jpg" | "png" | "webp"
        )
}

fn inspect(job: &Job) -> std::io::Result<(String, Option<Picture>)> {
    let file = std::fs::File::open(&job.file)?;
    let mut bytes = Vec::with_capacity(job.size as usize);
    file.take(MAX_SOURCE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != job.size {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidData));
    }
    let hash = format!("{:x}", Sha256::digest(&bytes));
    Ok((hash, compress(&job.name, &bytes)))
}

fn compress(name: &str, bytes: &[u8]) -> Option<Picture> {
    if !eligible(name, bytes.len() as u64) {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    // Neither animation nor transparency should be lost as a side effect.
    match reader.format()? {
        Format::Jpeg => {}
        Format::Png if !bytes.windows(4).any(|chunk| chunk == b"acTL") => {}
        Format::WebP if !bytes.windows(4).any(|chunk| chunk == b"ANIM") => {}
        _ => return None,
    }
    let mut limits = ::image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > 32_000_000
        || decoder.total_bytes() > 128 * 1024 * 1024
    {
        return None;
    }
    let orientation = decoder.orientation().ok();
    let mut raw = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        raw.apply_orientation(o);
    }
    if raw.width().max(raw.height()) > MAX_EDGE {
        raw = raw.thumbnail(MAX_EDGE, MAX_EDGE);
    }
    let alpha = raw.color().has_alpha() && raw.to_rgba8().pixels().any(|p| p[3] != 255);
    let (format, ext) = if alpha {
        (gpui::ImageFormat::Png, "png")
    } else {
        (gpui::ImageFormat::Jpeg, "jpg")
    };
    let filename = Path::new(name)
        .with_extension(ext)
        .file_name()?
        .to_str()?
        .to_owned();
    if !transfer::supported(&filename) {
        return None;
    }
    if !alpha {
        raw = DynamicImage::ImageRgb8(raw.into_rgb8());
    }
    for (quality, edge) in [(90, 2560), (80, 1920), (65, 1440), (50, 1024)] {
        // PNG is lossless, so adapt its dimensions instead of JPEG quality.
        if alpha && raw.width().max(raw.height()) > edge {
            raw = raw.thumbnail(edge, edge);
        }
        let mut output = Vec::new();
        if alpha {
            raw.write_to(&mut Cursor::new(&mut output), Format::Png)
                .ok()?;
        } else {
            JpegEncoder::new_with_quality(&mut output, quality)
                .encode_image(&raw)
                .ok()?;
        }
        if !output.is_empty() && output.len() <= LIMIT && output.len() < bytes.len() {
            return Some(Picture {
                image: Arc::new(Image::from_bytes(format, output)),
                name: filename,
                width: raw.width(),
                height: raw.height(),
            });
        }
    }
    None
}

impl Files {
    #[cfg(feature = "loopback-test")]
    pub fn review_ready(&self) -> bool {
        self.review
            .as_ref()
            .is_some_and(|r| r.picture.is_some() && !r.saving)
    }
    pub fn review_active(&self) -> bool {
        self.review.is_some()
    }
    pub(super) fn review_for(&self, room: &str) -> bool {
        self.review
            .as_ref()
            .is_some_and(|r| r.original.room == room)
    }
    pub fn cancel_review(&mut self) {
        self.review = None;
    }
}

impl Desktop {
    fn review_valid(&self, key: &str) -> bool {
        self.files.review.as_ref().is_some_and(|r| {
            r.original.key == key
                && r.owner == self.snapshot.me.id
                && r.origin == self.origin
                && r.original.room == self.current
                && !self.snapshot.me.guest
                && self
                    .rooms
                    .iter()
                    .any(|room| room.id == r.original.room && room.writable)
                && self.attachment_count() <= 4
        })
    }
    pub(super) fn start_review(&mut self, job: Job, cx: &mut Context<Self>) {
        let key = job.key.clone();
        self.files.review = Some(Review {
            original: job.clone(),
            owner: self.snapshot.me.id.clone(),
            origin: self.origin.clone(),
            picture: None,
            saving: false,
        });
        cx.spawn(async move |this, cx| {
            static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
            let Ok(_guard) = SLOT.acquire().await else {
                return;
            };
            if !this
                .read_with(cx, |v, _| {
                    v.files
                        .review
                        .as_ref()
                        .is_some_and(|r| r.original.key == key)
                })
                .unwrap_or(false)
            {
                return;
            }
            let result = cx.background_spawn(async move { inspect(&job) }).await;
            let _ = this.update(cx, |v, cx| {
                let Some(review) = v.files.review.as_mut().filter(|r| r.original.key == key) else {
                    return;
                };
                match result {
                    Ok((hash, picture)) => {
                        review.original.hash = hash;
                        review.picture = picture;
                        if review.picture.is_none() {
                            v.finish_review(&key, None, cx);
                        }
                    }
                    Err(_) => {
                        v.files.cancel_review();
                        v.error = v
                            .tr("The file changed. Remove it and attach it again.")
                            .into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_review(&mut self, key: &str, copy: Option<Job>, cx: &mut Context<Self>) -> bool {
        if !self.review_valid(key) {
            if self
                .files
                .review
                .as_ref()
                .is_some_and(|r| r.original.key == key)
            {
                self.files.cancel_review();
                cx.notify();
            }
            return false;
        }
        let review = self.files.review.take().unwrap();
        self.files.queue.push(copy.unwrap_or(review.original));
        self.save_local(cx);
        self.drive_files(cx);
        cx.notify();
        true
    }
    fn choose_copy(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.review_valid(&key) {
            return;
        }
        let Some(vault) = self.local.vault.clone() else {
            return;
        };
        let review = self.files.review.as_mut().unwrap();
        if review.saving {
            return;
        }
        let Some(pic) = &review.picture else {
            return;
        };
        review.saving = true;
        let image = pic.image.clone();
        let name = pic.name.clone();
        let room = review.original.room.clone();
        cx.spawn(async move |this, cx| {
            let store = vault.clone();
            let result = cx
                .background_spawn(async move {
                    Job::paste(&store, &room, image.bytes()).map(|mut job| {
                        job.name = name;
                        job
                    })
                })
                .await;
            match result {
                Ok(job) => {
                    let id = job.key.clone();
                    if !this
                        .update(cx, |v, cx| v.finish_review(&key, Some(job), cx))
                        .unwrap_or(false)
                    {
                        vault.clear_paste(&id);
                    }
                }
                Err(e) => {
                    let _ = this.update(cx, |v, cx| {
                        if v.files
                            .review
                            .as_ref()
                            .is_some_and(|r| r.original.key == key)
                        {
                            v.files.cancel_review();
                            v.error = e.to_string();
                            cx.notify();
                        }
                    });
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub fn picture_review(&self, cx: &Context<Self>) -> Stateful<Div> {
        let r = self.files.review.as_ref().unwrap();
        let key = r.original.key.clone();
        let mut body = column()
            .w(px(584.))
            .max_w_full()
            .max_h_full()
            .bg(rgb(0x1d1e26))
            .text_color(rgb(0xf1f2fa))
            .rounded_xl()
            .p_4()
            .gap_3()
            .id("review-content")
            .overflow_y_scroll();
        let mut buttons = row().flex_wrap().justify_end().flex_none();
        if self.review_valid(&key) {
            body = body.child(div().truncate().child(r.original.name.clone()));
            if let Some(pic) = &r.picture {
                let preview = review_size(pic.width, pic.height, self.viewport);
                body = body
                    .child(
                        div()
                            .flex_none()
                            .w_full()
                            .h(preview.height)
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .bg(rgb(0x11131b))
                            .child(
                                img(pic.image.clone())
                                    .flex_none()
                                    .w(preview.width)
                                    .h(preview.height)
                                    .object_fit(ObjectFit::Contain),
                            ),
                    )
                    .child(muted(self.tr(
                        "Picture compressed on this device. Review quality before uploading.",
                    )))
                    .child(
                        row()
                            .flex_wrap()
                            .child(label(
                                self.tr("Original: {size}")
                                    .replace("{size}", &pretty(r.original.size)),
                            ))
                            .child(label(
                                self.tr("Compressed: {size}")
                                    .replace("{size}", &pretty(pic.image.bytes().len() as u64)),
                            ))
                            .child(label(format!("{} × {}", pic.width, pic.height))),
                    )
                    .child(label(pic.name.clone()).truncate());
                if r.saving {
                    body = body.child(muted(self.tr("Saving…")));
                } else {
                    let copy_key = key.clone();
                    buttons = buttons
                        .child(
                            button("review-original", self.tr("Upload original"), false).on_click(
                                cx.listener(move |v, _, _, cx| {
                                    v.finish_review(&key, None, cx);
                                }),
                            ),
                        )
                        .child(
                            button("review-copy", self.tr("Upload compressed picture"), true)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.choose_copy(copy_key.clone(), cx)
                                })),
                        );
                }
            } else {
                body = body.child(muted(self.tr("Loading…")));
            }
        } else {
            body = body.child(muted(self.tr("Channel unavailable")));
        }
        buttons = buttons.child(
            button("review-cancel", self.tr("Cancel upload"), false).on_click(cx.listener(
                |v, _, _, cx| {
                    v.files.cancel_review();
                    cx.notify();
                },
            )),
        );
        widgets::overlay("picture-review").child(body.child(buttons))
    }
}

#[cfg(test)]
mod tests {
    use super::{Files, Job, LIMIT, MAX_EDGE, MAX_SOURCE, Review, compress, eligible, inspect};
    use ::image::{DynamicImage, ImageFormat as Format};
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::io::Cursor;

    fn sample(alpha: u8) -> Vec<u8> {
        let rgba = ::image::RgbaImage::from_pixel(3200, 16, ::image::Rgba([20, 96, 214, alpha]));
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(rgba)
            .write_to(&mut bytes, Format::Png)
            .unwrap();
        let mut bytes = bytes.into_inner();
        // Simulate a large source without building a multi-megapixel test image.
        bytes.resize(LIMIT + 64, 0);
        bytes
    }

    #[test]
    fn preview_stays_inside_sheet_for_portrait_landscape_and_square_files() {
        use gpui::{px, size};
        for (w, h) in [(192, 192), (360, 1600), (2560, 1440), (3200, 16)] {
            for width in [380., 984., 1590.] {
                let result = super::review_size(w, h, size(px(width), px(611.)));
                assert!(result.width <= px((width - 72.).min(552.)));
                assert!(result.height <= px(321.));
                assert!(result.width <= px(w as f32) && result.height <= px(h as f32));
                assert!(
                    (f32::from(result.width) * h as f32 - f32::from(result.height) * w as f32)
                        .abs()
                        < 1.
                );
            }
        }
    }

    #[test]
    fn image_review_input_bounds_and_format_are_strict() {
        for name in ["a.jpg", "ب.JPEG", "a.WEBP", "a.png"] {
            assert!(!eligible(name, LIMIT as u64));
            assert!(eligible(name, LIMIT as u64 + 1));
            assert!(eligible(name, MAX_SOURCE));
            assert!(!eligible(name, MAX_SOURCE + 1));
        }
        assert!(!eligible("a.gif", MAX_SOURCE));
        assert!(!eligible("a.png.zip", MAX_SOURCE));
        assert!(compress("broken.jpg", &vec![0; LIMIT + 1]).is_none());
    }

    #[test]
    fn image_review_bounds_output_and_preserves_partial_transparency() {
        let transparent = compress("آسمان.png", &sample(91)).unwrap();
        assert_eq!(transparent.name, "آسمان.png");
        assert!(transparent.image.bytes().len() <= LIMIT);
        assert_eq!(transparent.width, MAX_EDGE);
        let decoded = ::image::load_from_memory(transparent.image.bytes()).unwrap();
        assert_eq!(decoded.height(), transparent.height);
        assert_eq!(decoded.to_rgba8().get_pixel(0, 0)[3], 91);
        let opaque = compress("photo.png", &sample(255)).unwrap();
        assert_eq!(opaque.name, "photo.jpg");
        assert_eq!(
            ::image::guess_format(opaque.image.bytes()).unwrap(),
            Format::Jpeg
        );
        assert!(opaque.image.bytes().len() <= LIMIT);
    }

    #[test]
    fn cancelling_review_leaves_queue_empty_and_source_intact() {
        let path = std::env::temp_dir().join(format!("dorham-{}.png", uuid::Uuid::new_v4()));
        let bytes = sample(255);
        fs::write(&path, &bytes).unwrap();
        let original = Job::attach("room", path.clone()).unwrap();
        let (hash, picture) = inspect(&original).unwrap();
        assert_eq!(hash, format!("{:x}", Sha256::digest(&bytes)));
        assert!(picture.is_some());
        let mut files = Files::default();
        files.review = Some(Review {
            owner: "owner".into(),
            origin: "host".into(),
            original,
            picture,
            saving: false,
        });
        assert!(
            files.preparing_update_blocker() && files.pending("room") && !files.pending("other")
        );
        files.cancel_review();
        assert!(
            !files.preparing_update_blocker() && !files.pending("room") && files.queue.is_empty()
        );
        assert!(fs::read(&path).unwrap() == bytes);
        fs::remove_file(path).unwrap();
    }
}
