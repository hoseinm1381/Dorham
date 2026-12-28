//! Windows capture IPC. Keep the same picker, source validation, and sound
//! selection boundary as Dorham for WebView2. No capture data is cached on disk.
#[path = "../../desktop-tauri/src/capture/audio.rs"]
pub mod audio;
#[path = "../../desktop-tauri/src/capture/preview.rs"]
pub mod preview;
#[path = "../../desktop-tauri/src/capture/sources.rs"]
pub mod sources;
use anyhow::{Context, Result, bail, ensure};
use livekit::webrtc::{
    native::yuv_helper,
    video_frame::{I420Buffer, VideoBuffer},
};
pub use sources::{Kind, Source};
use std::{
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tokio::sync::watch;
const NO_CONSOLE: u32 = 0x08000000;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioScope {
    #[default]
    None,
    Application,
    System,
}
#[derive(Clone)]
pub struct Selection {
    pub source: Source,
    pub audio_scope: AudioScope,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}
impl Settings {
    pub fn quality(height: u32, fps: u32) -> Self {
        let height = match height {
            480 => 480,
            1080 => 1080,
            _ => 720,
        };
        Self {
            width: if height == 480 { 854 } else { height * 16 / 9 },
            height,
            fps: fps.clamp(1, 30),
        }
    }
    fn packet(self) -> [u8; 12] {
        let mut out = [0; 12];
        for (c, n) in out
            .chunks_exact_mut(4)
            .zip([self.width, self.height, self.fps])
        {
            c.copy_from_slice(&n.to_le_bytes());
        }
        out
    }
}
pub fn helper(name: &str) -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().context("Application directory unavailable")?;
    #[cfg(test)]
    let dir = if dir.ends_with("deps") {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    let path = dir.join("native").join(name);
    ensure!(
        path.is_file(),
        "Missing {name}. Reinstall Dorham to repair screen sharing."
    );
    Ok(path)
}
pub fn app_sound_available() -> bool {
    windows_version::OsVersion::current().build >= 20348
}
impl Selection {
    pub fn validate(&self) -> Result<()> {
        #[cfg(any(test, feature = "loopback-test"))]
        if self.source.id == "fixture" && self.source.pid == 0 && self.source.handle == 0 {
            return Ok(());
        }
        let current = sources::enumerate();
        let same = current.iter().find(|s| {
            s.same_source(&self.source)
                && s.handle == self.source.handle
                && s.pid == self.source.pid
                && s.kind == self.source.kind
        });
        let source = same.context("The selected window changed or closed. Pick a source again.")?;
        if self.audio_scope == AudioScope::Application {
            ensure!(
                source.kind == Kind::Window && app_sound_available(),
                "Application sound requires an open window on Windows 11."
            )
        }
        if source.is_minimized() {
            ensure!(
                source.restore(),
                "Restore the selected window before sharing."
            )
        }
        Ok(())
    }
    pub async fn sound(&self) -> Result<Option<audio::Audio>> {
        if self.audio_scope == AudioScope::None {
            return Ok(None);
        }
        let (audio, ready) =
            audio::Audio::start(&helper("ShareAudio.exe")?, self, std::process::id())
                .map_err(anyhow::Error::msg)?;
        ensure!(
            tokio::task::spawn_blocking(move || ready
                .recv_timeout(Duration::from_secs(5))
                .unwrap_or(false))
            .await?,
            "Windows could not capture that sound source. Check the program or choose No sound."
        );
        Ok(Some(audio))
    }
}
fn read_frame(
    source: &mut impl Read,
    settings: &Settings,
    allow_nv12: bool,
    mut buffer: Vec<u8>,
) -> io::Result<(Vec<u8>, u32, u32)> {
    let mut header = [0; 8];
    source.read_exact(&mut header)?;
    let tagged = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let nv12 = tagged & 0x80000000 != 0;
    let width = tagged & 0x7fffffff;
    let height = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    if !(1..=settings.width).contains(&width)
        || !(1..=settings.height).contains(&height)
        || (nv12 && (!allow_nv12 || width % 4 != 0 || height % 2 != 0))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid Windows capture frame",
        ));
    }
    let area = (width * height) as usize;
    buffer.resize(8 + if nv12 { area + area / 2 } else { area * 4 }, 0);
    buffer[..8].copy_from_slice(&header);
    source.read_exact(&mut buffer[8..])?;
    Ok((buffer, width, height))
}
fn decode(bytes: &[u8], w: u32, h: u32) -> I420Buffer {
    let mut out = I420Buffer::new(w, h);
    let (a, b, c) = out.strides();
    let (y, u, v) = out.data_mut();
    let src = &bytes[8..];
    if bytes[3] & 0x80 != 0 {
        let (luma, chroma) = src.split_at((w * h) as usize);
        yuv_helper::nv12_to_i420(luma, w, chroma, w, y, a, u, b, v, c, w as i32, h as i32)
    } else {
        yuv_helper::argb_to_i420(src, w * 4, y, a, u, b, v, c, w as i32, h as i32)
    }
    normalize(out)
}
fn normalize(mut b: I420Buffer) -> I420Buffer {
    let (w, h) = (b.width(), b.height());
    // WebRTC requires even dimensions. Never send a small, minimized or
    // ultrawide window as a tiny unreadable frame.
    if h >= 480 && w % 2 == 0 && h % 2 == 0 {
        return b;
    }
    let target = h.max(480) & !1;
    let width = ((w * target / h).max(2) & !1).min(1920);
    if w * target > h * 1920 {
        // Add top/bottom bars instead of stretching extra-wide surfaces.
        let inner_h = ((1920 * h / w).max(2) & !1).min(target);
        let inner = b.scale(1920, inner_h as i32);
        let mut dest = I420Buffer::new_black(1920, target);
        let (dy, du, dv) = dest.data_mut();
        let (sy, su, sv) = inner.data();
        let row = (((target - inner_h) / 2) & !1) as usize;
        for (src, out, start) in [
            (sy, dy, row * 1920),
            (su, du, row * 480),
            (sv, dv, row * 480),
        ] {
            out[start..start + src.len()].copy_from_slice(src)
        }
        dest
    } else {
        b.scale(width as i32, target as i32)
    }
}
pub struct Video {
    process: Option<Child>,
    pub frames: watch::Receiver<Option<std::sync::Arc<I420Buffer>>>,
    #[cfg(any(test, feature = "loopback-test"))]
    fixture: Option<watch::Sender<Settings>>,
}
impl Video {
    pub fn start(selection: &Selection, settings: Settings) -> Result<Self> {
        selection.validate()?;
        let (tx, frames) = watch::channel(None);
        let s = &selection.source;
        #[cfg(any(test, feature = "loopback-test"))]
        if s.id == "fixture" && s.handle == 0 && s.pid == 0 {
            let (cfg, rx) = watch::channel(settings);
            std::thread::spawn(move || {
                let mut n = 0u32;
                while !tx.is_closed() {
                    let current = *rx.borrow();
                    let mut b = I420Buffer::new_black(current.width, current.height);
                    let (y, u, v) = b.data_mut();
                    y.fill(128);
                    for row in y.chunks_exact_mut(current.width as usize) {
                        let x = (n * 12 % (current.width - 64)) as usize;
                        row[x..x + 64].fill(230);
                    }
                    u.fill(82);
                    v.fill(182);
                    n = n.wrapping_add(1);
                    if tx.send(Some(std::sync::Arc::new(b))).is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(1000 / current.fps as u64));
                }
            });
            return Ok(Self {
                process: None,
                frames,
                fixture: Some(cfg),
            });
        }
        let mut p = Command::new(helper("CaptureVideo.exe")?)
            .args([
                if s.kind == Kind::Window {
                    "window".to_owned()
                } else {
                    "monitor".to_owned()
                },
                s.handle.to_string(),
                s.pid.to_string(),
                std::process::id().to_string(),
                settings.width.to_string(),
                settings.height.to_string(),
                settings.fps.to_string(),
            ])
            .creation_flags(NO_CONSOLE)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut stdout = p
            .stdout
            .take()
            .context("Capture helper stdout unavailable")?;
        std::thread::spawn(move || {
            let max = Settings::quality(1080, 30);
            let mut data = vec![];
            while let Ok((bytes, w, h)) = read_frame(&mut stdout, &max, true, data) {
                if tx.is_closed() {
                    break;
                }
                if w >= 2
                    && h >= 2
                    && tx
                        .send(Some(std::sync::Arc::new(decode(&bytes, w, h))))
                        .is_err()
                {
                    break;
                }
                data = bytes;
            }
        });
        Ok(Self {
            process: Some(p),
            frames,
            #[cfg(any(test, feature = "loopback-test"))]
            fixture: None,
        })
    }
    pub async fn ready(&mut self) -> Result<()> {
        if self.frames.borrow().is_none() {
            tokio::time::timeout(Duration::from_secs(6), self.frames.changed())
                .await
                .context(
                    "Windows didn't produce a frame. Restore the window or choose another source.",
                )?
                .context("The window closed or blocked screen capture.")?;
        }
        Ok(())
    }
    pub fn change(&mut self, s: Settings) -> Result<()> {
        #[cfg(any(test, feature = "loopback-test"))]
        if let Some(tx) = &self.fixture {
            tx.send_replace(s);
            return Ok(());
        }
        if let Some(input) = self.process.as_mut().and_then(|p| p.stdin.as_mut()) {
            input.write_all(&s.packet())?;
            return Ok(());
        }
        bail!("The selected source stopped sharing.")
    }
}
impl Drop for Video {
    fn drop(&mut self) {
        if let Some(mut child) = self.process.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_header_and_resolution_floor() {
        let mut data = vec![];
        data.extend((4u32 | 0x8000_0000).to_le_bytes());
        data.extend(2u32.to_le_bytes());
        data.extend([128; 12]);
        let low = Settings::quality(480, 30);
        assert_eq!((low.width, low.height, low.fps), (854, 480, 30));
        assert_eq!(Settings::quality(480, 15).fps, 15);
        let s = Settings::quality(1080, 30);
        assert!(read_frame(&mut data.as_slice(), &s, false, vec![]).is_err());
        let (buf, w, h) = read_frame(&mut data.as_slice(), &s, true, vec![]).unwrap();
        let out = decode(&buf, w, h);
        assert_eq!((out.width(), out.height()), (960, 480));
        let out = normalize(I420Buffer::new_black(1900, 160));
        assert_eq!((out.width(), out.height()), (1920, 480));
        assert!(read_frame(&mut [0xffu8; 8].as_slice(), &s, true, vec![]).is_err())
    }
}
