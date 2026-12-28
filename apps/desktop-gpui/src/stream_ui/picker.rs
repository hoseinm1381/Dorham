//! Windows screen and window capture source picker state and live preview batch.
use crate::capture::{self, AudioScope, Kind, Settings, Source, preview::Batch};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{App, RenderImage, Window};
use std::{collections::HashMap, sync::Arc};

pub(super) struct Picker {
    pub(super) advanced: bool,
    pub(super) window_sound: AudioScope,
    pub(super) items: Vec<Source>,
    pub(super) tab: Kind,
    pub(super) page: usize,
    pub(super) chosen: Option<Source>,
    pub(super) quality: Settings,
    pub(super) bandwidth: u64,
    pub(super) sound: AudioScope,
    pub(super) batch: Option<Batch>,
    pub(super) images: HashMap<String, Arc<RenderImage>>,
    pub(super) error: String,
    pub(super) still: bool,
}

impl Picker {
    pub(super) fn page_items(&self) -> Vec<&Source> {
        self.items
            .iter()
            .filter(|s| s.kind == self.tab)
            .skip(self.page * capture::preview::MAX_SOURCES)
            .take(capture::preview::MAX_SOURCES)
            .collect()
    }

    pub(super) fn drop_images(&mut self, w: &mut Window, cx: &mut App) {
        self.batch.take();
        for (_, frame) in self.images.drain() {
            cx.drop_image(frame, Some(w));
        }
    }

    pub(super) fn reset(&mut self, cx: &mut App, w: &mut Window) {
        self.drop_images(w, cx);
        self.error.clear();
        let sources = self.page_items();
        if sources.is_empty() {
            return;
        }
        let result = capture::helper("CaptureVideo.exe")
            .and_then(|exe| Ok(Batch::start(&exe, &sources, 0)?));
        match result {
            Ok(b) => self.batch = Some(b),
            Err(e) => self.error = e.to_string(),
        }
    }

    pub(super) fn tick(&mut self, w: &mut Window, cx: &mut App) -> bool {
        let Some(batch) = &self.batch else {
            return false;
        };
        if !batch.matches(&self.page_items(), 0) {
            return false;
        }
        let mut changed = false;
        for (id, url) in batch.frames() {
            let Some(url) = url else { continue };
            let Some((_, body)) = url.split_once(',') else {
                continue;
            };
            let Ok(bytes) = STANDARD.decode(body) else {
                continue;
            };
            if bytes.len() < 54 || &bytes[..2] != b"BM" {
                continue;
            }
            let width = u32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]);
            let height =
                i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
            if width > 192 || height > 108 {
                continue;
            }
            if let Some(mut buf) = image::RgbaImage::from_raw(width, height, bytes[54..].to_vec()) {
                for p in buf.pixels_mut() {
                    p[3] = 255;
                }
                let image = Arc::new(RenderImage::new(vec![image::Frame::new(buf)]));
                if let Some(old) = self.images.insert(id, image) {
                    cx.drop_image(old, Some(w));
                }
                changed = true;
            }
        }
        changed
    }
}
