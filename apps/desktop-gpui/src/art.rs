//! Same-origin profile artwork. Decode off the render and call-control threads.
use super::*;
use crate::vault::Vault;
use reqwest::blocking::Client;
use std::{
    cell::RefCell,
    io::{Cursor, Read},
    sync::Arc,
    time::{Duration, Instant},
};
type Picture = Arc<gpui::Image>;
struct Entry {
    image: Option<Picture>,
    attempted: Instant,
}
#[derive(Default)]
pub struct Art {
    queue: Option<async_channel::Sender<String>>,
    entries: RefCell<HashMap<String, Entry>>,
}
fn valid(path: &str) -> bool {
    path.len() <= 300
        && ["/avatars/", "/catalog/", "/profile-pictures/"]
            .iter()
            .any(|base| path.starts_with(base))
        && !path.contains("..")
        && !path.contains("//")
        && path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_/.".contains(&c))
}
pub fn decode(bytes: &[u8], edge: u32) -> Option<Picture> {
    let mut decoder = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    decoder.limits(limits);
    let mut raw = decoder.decode().ok()?;
    if raw.width() > edge || raw.height() > edge {
        raw = raw.thumbnail(edge, edge);
    }
    let mut out = Cursor::new(Vec::new());
    raw.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        out.into_inner(),
    )))
}
fn fetch(client: &Client, origin: &str, path: &str) -> Option<Picture> {
    if !valid(path) {
        return None;
    }
    let mut bytes = Vec::new();
    client
        .get(format!("{origin}{path}"))
        .send()
        .ok()?
        .error_for_status()
        .ok()?
        .take(4_194_305)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 4_194_304 {
        return None;
    }
    decode(&bytes, 192)
}
impl Art {
    pub fn shutdown(&mut self) {
        self.queue.take();
        self.entries.borrow_mut().clear();
    }
    pub fn start(
        client: Option<&Client>,
        origin: &str,
        vault: Vault,
        events: &async_channel::Sender<Event>,
    ) -> Self {
        let (send, recv) = async_channel::bounded::<String>(512);
        for _ in 0..3 {
            let (rx, client, origin, out, vault) = (
                recv.clone(),
                client.cloned(),
                origin.to_owned(),
                events.clone(),
                vault.clone(),
            );
            std::thread::spawn(move || {
                while let Ok(path) = rx.recv_blocking() {
                    let stored = vault
                        .thumbnail(&origin, "", &path)
                        .and_then(|b| decode(&b, 192));
                    let image = stored.or_else(|| {
                        let image = fetch(client.as_ref()?, &origin, &path)?;
                        vault.store_thumbnail(&origin, "", &path, image.bytes());
                        Some(image)
                    });
                    if out
                        .send_blocking(Event::Artwork(origin.clone(), path, image))
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
        Self {
            queue: Some(send),
            ..Default::default()
        }
    }
    pub fn accept(&self, path: &str, image: Option<Picture>) -> bool {
        let loaded = image.is_some();
        if let Some(slot) = self.entries.borrow_mut().get_mut(path) {
            if loaded || slot.image.is_none() {
                slot.image = image;
                return loaded;
            }
        }
        false
    }
    pub fn get(&self, source: Option<&str>) -> Option<Picture> {
        let path = source.filter(|s| valid(s))?;
        let mut entries = self.entries.borrow_mut();
        if let Some(slot) = entries.get_mut(path) {
            if slot.image.is_some() {
                slot.attempted = Instant::now();
                return slot.image.clone();
            }
            if slot.attempted.elapsed() < Duration::from_secs(30) {
                return None;
            }
        }
        if entries.len() >= 1024 {
            let old = entries
                .iter()
                .min_by_key(|(_, s)| s.attempted)
                .map(|(k, _)| k.clone())?;
            entries.remove(&old);
        }
        self.queue.as_ref()?.try_send(path.to_owned()).ok()?;
        entries.insert(
            path.to_owned(),
            Entry {
                attempted: Instant::now(),
                image: None,
            },
        );
        None
    }
    pub fn portrait(&self, user: &User, size: f32, online: bool, legacy: bool) -> Div {
        let radius = px(if legacy {
            (size * 0.32).min(16.)
        } else {
            size / 2.
        });
        let hue = user.id.encode_utf16().map(|n| n as u32).sum::<u32>() % 360;
        let mut d = div()
            .relative()
            .size(px(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(hue as f32 / 360., 0.26, 0.35, 1.))
            .text_color(rgb(0xf7f8ff))
            .rounded(radius)
            .font_weight(FontWeight::BOLD)
            .text_size(px((size * 0.35).clamp(10., 22.)));
        if let Some(pic) = self.get(user.avatar.as_deref()) {
            d = d.child(
                img(pic)
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded(radius),
            );
        } else {
            d = d.child(
                user.display_name
                    .chars()
                    .take(2)
                    .collect::<String>()
                    .to_uppercase(),
            );
        }
        if let Some(frame) = self.get(user.profile_frame.as_deref()) {
            d = d.child(
                img(frame)
                    .absolute()
                    .top(px(-size * 0.1))
                    .left(px(-size * 0.1))
                    .size(px(size * 1.2)),
            );
        }
        if let Some(badge) = self.get(user.profile_badge.as_deref()) {
            d = d.child(
                img(badge)
                    .absolute()
                    .top(px(-2.))
                    .right(px(-2.))
                    .size(px(size * 0.43)),
            );
        }
        if online {
            d = d.child(
                div()
                    .absolute()
                    .bottom(px(-1.))
                    .right(px(-1.))
                    .size(px((size * 0.32).max(10.)))
                    .rounded_full()
                    .border_2()
                    .border_color(rgb(0x17181c))
                    .bg(rgb(match user.status.as_str() {
                        "offline" => 0x8c93a2,
                        "idle" => 0xffbc48,
                        "busy" => 0xf65358,
                        _ => {
                            if legacy {
                                0x7ce3bf
                            } else {
                                0x22a95b
                            }
                        }
                    })),
            );
        }
        d
    }
}
#[cfg(test)]
mod tests {
    use super::{decode, valid};
    #[test]
    fn confined_to_dorham_assets() {
        assert!(valid("/avatars/abc-def.webp"));
        assert!(valid("/catalog/abc/123"));
        for bad in [
            "//outside.test/a.png",
            "/avatars/../api",
            "/avatars/%2e%2e/h",
            "/avatars/\\a",
            "/other",
            "https://example.com/a",
        ] {
            assert!(!valid(bad));
        }
        assert!(decode(b"not an image", 192).is_none());
        assert!(decode(include_bytes!("../../web/public/icon-192.png"), 96).is_some());
    }

    #[test]
    fn shutdown_closes_queue_and_clears_entries() {
        let (tx, rx) = async_channel::bounded(8);
        let mut art = super::Art {
            queue: Some(tx),
            ..Default::default()
        };
        assert!(!rx.is_closed());
        art.shutdown();
        assert!(rx.is_closed());
        assert!(art.entries.borrow().is_empty());
    }
}
