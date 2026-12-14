//! Decode a single in-memory attachment on its own COM thread. Media Foundation
//! is optional on Windows N. Loading only system copies here keeps the rest of
//! Dorham available even if media features have never been installed.
use anyhow::{Context, Result, bail, ensure};
use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::Arc;
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{
            COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize,
            StructuredStorage::{PROPVARIANT, PropVariantToUInt64},
        },
        UI::Shell::SHCreateMemStream,
    },
    core::{GUID, HRESULT, Interface, w},
};
type Raw = *mut c_void;
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const ANY: u32 = MF_SOURCE_READER_ANY_STREAM.0 as u32;

struct Runtime {
    _platform: Library,
    _reader: Library,
    shutdown: unsafe extern "system" fn() -> HRESULT,
}
impl Runtime {
    fn start() -> Result<Self> {
        // Only these two well-known Windows DLLs and their fixed ABI exports are used.
        unsafe {
            let platform = Library::load_with_flags("mfplat.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let reader = Library::load_with_flags("mfreadwrite.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let start =
                platform.get::<unsafe extern "system" fn(u32, u32) -> HRESULT>(b"MFStartup")?;
            let shutdown = *platform.get(b"MFShutdown")?;
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(e) = start(MF_VERSION, MFSTARTUP_LITE).ok() {
                CoUninitialize();
                return Err(e.into());
            }
            Ok(Self {
                _platform: platform,
                _reader: reader,
                shutdown,
            })
        }
    }
    fn output(&self, major: &GUID, format: &GUID) -> Result<IMFMediaType> {
        unsafe {
            let create = self
                ._platform
                .get::<unsafe extern "system" fn(*mut Raw) -> HRESULT>(b"MFCreateMediaType")?;
            let mut raw = null_mut();
            create(&mut raw).ok()?;
            ensure!(!raw.is_null());
            let output = IMFMediaType::from_raw(raw);
            output.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
            output.SetGUID(&MF_MT_SUBTYPE, format)?;
            Ok(output)
        }
    }
    fn source(&self, bytes: &[u8], webm: bool) -> Result<IMFSourceReader> {
        unsafe {
            let create = self
                ._platform
                .get::<unsafe extern "system" fn(Raw, *mut Raw) -> HRESULT>(
                    b"MFCreateMFByteStreamOnStream",
                )?;
            let new_attrs = self
                ._platform
                .get::<unsafe extern "system" fn(*mut Raw, u32) -> HRESULT>(
                    b"MFCreateAttributes",
                )?;
            let read = self
                ._reader
                .get::<unsafe extern "system" fn(Raw, Raw, *mut Raw) -> HRESULT>(
                    b"MFCreateSourceReaderFromByteStream",
                )?;
            let mem = SHCreateMemStream(Some(bytes)).context("Cannot allocate video stream")?;
            let mut raw = null_mut();
            create(mem.as_raw(), &mut raw).ok()?;
            ensure!(!raw.is_null());
            let stream = IMFByteStream::from_raw(raw);
            if let Ok(metadata) = stream.cast::<IMFAttributes>() {
                metadata.SetString(
                    &MF_BYTESTREAM_CONTENT_TYPE,
                    if webm {
                        w!("video/webm")
                    } else {
                        w!("video/mp4")
                    },
                )?;
                metadata.SetString(
                    &MF_BYTESTREAM_ORIGIN_NAME,
                    if webm {
                        w!("attachment.webm")
                    } else {
                        w!("attachment.mp4")
                    },
                )?;
            }
            let mut raw = null_mut();
            new_attrs(&mut raw, 2).ok()?;
            ensure!(!raw.is_null());
            let attrs = IMFAttributes::from_raw(raw);
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            attrs.SetUINT32(&MF_READWRITE_DISABLE_CONVERTERS, 0)?;
            let mut raw = null_mut();
            read(stream.as_raw(), attrs.as_raw(), &mut raw).ok()?;
            ensure!(!raw.is_null());
            Ok(IMFSourceReader::from_raw(raw))
        }
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.shutdown)();
            CoUninitialize();
        }
    }
}

struct Locked(IMFMediaBuffer);
impl Drop for Locked {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Unlock();
        }
    }
}

fn read_buffer<T>(sample: IMFSample, max: usize, f: impl FnOnce(&[u8]) -> Result<T>) -> Result<T> {
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut ptr, mut available, mut length) = (null_mut(), 0, 0);
        buffer.Lock(&mut ptr, Some(&mut available), Some(&mut length))?;
        let _lock = Locked(buffer);
        ensure!(
            !ptr.is_null() && length <= available && length as usize <= max,
            "Invalid media buffer"
        );
        // Unlock is paired by the guard, including when f rejects this sample.
        f(std::slice::from_raw_parts(ptr, length as usize))
    }
}
fn dimensions(format: &IMFMediaType) -> Result<(u32, u32)> {
    let packed = unsafe { format.GetUINT64(&MF_MT_FRAME_SIZE)? };
    let (width, height) = ((packed >> 32) as u32, packed as u32);
    ensure!(
        (1..=4096).contains(&width) && (1..=4096).contains(&height) && width * height <= 8_847_360,
        "Video resolution exceeds preview limit"
    );
    Ok((width, height))
}
fn pixels(format: &IMFMediaType, sample: IMFSample) -> Result<Arc<gpui::RenderImage>> {
    let (w, h) = dimensions(format)?;
    let stride = unsafe { format.GetUINT32(&MF_MT_DEFAULT_STRIDE) }
        .map(|n| n as i32)
        .unwrap_or(-(w as i32) * 4);
    let pitch = stride.unsigned_abs() as usize;
    let row = w as usize * 4;
    ensure!(pitch >= row && pitch <= 32768);
    read_buffer(sample, 48 * 1024 * 1024, |bytes| {
        ensure!(
            bytes.len() >= pitch * (h as usize - 1) + row,
            "Short RGB frame"
        );
        let mut out = image::RgbaImage::new(w, h);
        let rgba: &mut [u8] = out.as_mut();
        for (i, dest) in rgba.chunks_exact_mut(row).enumerate() {
            let y = if stride < 0 { h as usize - 1 - i } else { i };
            dest.copy_from_slice(&bytes[y * pitch..y * pitch + row]);
            // RGB32 on Windows is BGRX in memory. GPUI accepts BGRA.
            for alpha in dest.iter_mut().skip(3).step_by(4) {
                *alpha = 255;
            }
        }
        Ok(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
            out,
        )])))
    })
}
fn audio(format: &IMFMediaType, sample: IMFSample) -> Result<Vec<i16>> {
    let channels = unsafe { format.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? } as usize;
    let rate = unsafe { format.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? } as usize;
    ensure!((1..=8).contains(&channels) && (8000..=192000).contains(&rate));
    ensure!(unsafe { format.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE)? } == 16);
    read_buffer(sample, 2 * 1024 * 1024, |bytes| {
        let frames = bytes.len() / (channels * 2);
        ensure!(frames <= rate);
        let mut out = Vec::with_capacity(frames * 96000 / rate);
        for n in 0..frames * 48000 / rate {
            let start = (n * rate / 48000) * channels * 2;
            for ch in [0, 1.min(channels - 1)] {
                let i = start + ch * 2;
                out.push(i16::from_le_bytes([bytes[i], bytes[i + 1]]))
            }
        }
        Ok(out)
    })
}
pub(super) enum Packet {
    Video(Arc<gpui::RenderImage>),
    Audio(Vec<i16>),
}
pub(super) struct Decoder {
    reader: IMFSourceReader,
    // COM references above must be released before MFShutdown and CoUninitialize.
    _runtime: Runtime,
    video_done: bool,
    audio_done: bool,
    pub has_audio: bool,
    pub duration: u64,
}
impl Decoder {
    pub fn open(bytes: &[u8], webm: bool) -> Result<Self> {
        ensure!(
            bytes.len() <= 100 * 1024 * 1024
                && if webm {
                    bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
                        && bytes[..bytes.len().min(1024)]
                            .windows(4)
                            .any(|p| p == b"webm")
                } else {
                    bytes.get(4..8) == Some(b"ftyp")
                },
            "Invalid video header"
        );
        let runtime = Runtime::start()?;
        let reader = runtime.source(bytes, webm)?;
        unsafe {
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(VIDEO, true)?;
            dimensions(&reader.GetNativeMediaType(VIDEO, 0)?)?;
            let output = runtime.output(&MFMediaType_Video, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(VIDEO, None, &output)?;
            let format = reader.GetCurrentMediaType(VIDEO)?;
            ensure!(format.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_RGB32);
            dimensions(&format)?;
            let has_audio = reader.GetNativeMediaType(AUDIO, 0).is_ok() && {
                let pcm = runtime.output(&MFMediaType_Audio, &MFAudioFormat_PCM)?;
                pcm.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                reader.SetStreamSelection(AUDIO, true).is_ok()
                    && reader.SetCurrentMediaType(AUDIO, None, &pcm).is_ok()
            };
            if !has_audio {
                let _ = reader.SetStreamSelection(AUDIO, false);
            }
            let duration = reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .and_then(|v| PropVariantToUInt64(&v))
                .unwrap_or_default()
                / 10_000;
            ensure!(duration <= 24 * 60 * 60 * 1000);
            Ok(Self {
                reader,
                _runtime: runtime,
                video_done: false,
                audio_done: !has_audio,
                has_audio,
                duration,
            })
        }
    }
    pub fn seek(&mut self, ms: u64) -> Result<()> {
        ensure!(ms <= self.duration);
        unsafe {
            self.reader.SetStreamSelection(VIDEO, true)?;
            if self.has_audio {
                self.reader.SetStreamSelection(AUDIO, true)?;
            }
            self.reader
                .SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from((ms * 10_000) as i64))?;
        }
        self.video_done = false;
        self.audio_done = !self.has_audio;
        Ok(())
    }
    pub fn next(&mut self) -> Result<Option<(u64, Packet)>> {
        // Synchronous mode. Bound empty samples from unsupported containers.
        for _ in 0..128 {
            if self.video_done && self.audio_done {
                return Ok(None);
            }
            let (mut index, mut flags, mut time, mut sample) = (0, 0, 0, None);
            unsafe {
                self.reader.ReadSample(
                    ANY,
                    0,
                    Some(&mut index),
                    Some(&mut flags),
                    Some(&mut time),
                    Some(&mut sample),
                )?;
                ensure!(flags & MF_SOURCE_READERF_ERROR.0 as u32 == 0);
                let format = self.reader.GetCurrentMediaType(index)?;
                let video = format.GetGUID(&MF_MT_MAJOR_TYPE)? == MFMediaType_Video;
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    if video {
                        self.video_done = true;
                    } else {
                        self.audio_done = true;
                    }
                    if !(self.video_done && self.audio_done) {
                        self.reader.SetStreamSelection(index, false)?;
                    }
                }
                if let Some(sample) = sample {
                    let ms = time.max(0) as u64 / 10_000;
                    ensure!(ms <= 24 * 60 * 60 * 1000);
                    let packet = if video {
                        ensure!(format.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_RGB32);
                        Packet::Video(pixels(&format, sample)?)
                    } else {
                        ensure!(format.GetGUID(&MF_MT_SUBTYPE)? == MFAudioFormat_PCM);
                        Packet::Audio(audio(&format, sample)?)
                    };
                    return Ok(Some((ms, packet)));
                }
            }
        }
        bail!("No playable media in attachment")
    }
}

#[cfg(test)]
mod tests {
    use super::{Decoder, Packet};
    #[test]
    fn rejects_non_video_before_loading_any_codec() {
        assert!(Decoder::open(b"#EXTM3U", false).is_err());
        assert!(Decoder::open(b"html", true).is_err());
    }
    #[test]
    fn generated_clip_decodes_and_seeks_with_system_codecs() {
        let Some(dir) = std::env::var_os("DORHAM_CLIP_FIXTURE") else {
            return;
        };
        let root = std::path::Path::new(&dir);
        for ext in ["mp4", "webm"] {
            let bytes = std::fs::read(root.join(format!("test-media.{ext}"))).unwrap();
            let mut d = Decoder::open(&bytes, ext == "webm")
                .unwrap_or_else(|e| panic!("{ext} failed to open: {e:?}"));
            assert!((1400..=1600).contains(&d.duration));
            let (mut n, mut signal) = (0, 0);
            while let Some((_, p)) = d.next().unwrap() {
                match p {
                    Packet::Video(im) => {
                        n += 1;
                        assert_eq!(u32::from(im.size(0).width), 160);
                    }
                    Packet::Audio(v) => {
                        if v.iter().any(|a| a.abs_diff(0) > 20) {
                            signal += 1;
                        }
                    }
                }
                assert!(n < 100);
            }
            assert!(n >= 16, "Missing {ext} frames: {n}");
            assert!(signal > 0, "Silent {ext}");
            d.seek(500).unwrap();
            assert!(d.next().unwrap().is_some());
        }
    }
}
