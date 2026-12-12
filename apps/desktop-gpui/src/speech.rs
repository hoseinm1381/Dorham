//! Only download speech for the current channel epoch. Decode off the UI,
//! then mix through the same speaker, volumes and echo reference as voice.
use super::*;
use panels::text;
use serde_json::Value;
use std::collections::VecDeque;
use std::time::Duration;
use visual::label;
use voice::Action;
use widgets::{row, safe_key};

#[derive(Default)]
pub struct Speech {
    queue: VecDeque<Value>,
    active: String,
    generation: u64,
    pub disabled: bool,
    pub progress: HashMap<String, (i64, u64)>,
    pub notice: String,
}
pub struct Clip {
    pub user: String,
    pub expires: i64,
    data: Vec<u8>,
    start: usize,
    frames: usize,
    stride: usize,
    rate: usize,
    cursor: usize,
}
fn word(bytes: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(i..i + 2)?.try_into().ok()?) as usize)
}
fn size32(bytes: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?) as usize)
}
impl Clip {
    pub fn from_wav(user: String, expires: i64, data: Vec<u8>) -> Option<Self> {
        if data.get(..4)? != b"RIFF" || data.get(8..12)? != b"WAVE" || data.len() > 3_000_000 {
            return None;
        }
        let mut i = 12;
        let mut rate = 0;
        let mut stride = 0;
        while i + 8 <= data.len() {
            let key = &data[i..i + 4];
            let len = size32(&data, i + 4)?;
            i += 8;
            let block = data.get(i..i + len)?;
            match key {
                b"fmt " => {
                    if word(block, 0)? != 1 || word(block, 14)? != 16 {
                        return None;
                    }
                    rate = size32(block, 4)?;
                    stride = word(block, 2)? * 2;
                    if !matches!(stride, 2 | 4)
                        || !(8000..=96000).contains(&rate)
                        || stride != word(block, 12)?
                    {
                        return None;
                    }
                }
                b"data" if stride != 0 && len >= stride => {
                    if len % stride != 0 {
                        return None;
                    }
                    return Some(Self {
                        user,
                        expires,
                        data,
                        start: i,
                        frames: len / stride,
                        stride,
                        rate,
                        cursor: 0,
                    });
                }
                _ => {}
            }
            i += len + (len % 2);
        }
        None
    }
    fn sample(&self, index: usize) -> f32 {
        let at = self.start + index * self.stride;
        let channel =
            |i: usize| i16::from_le_bytes([self.data[i], self.data[i + 1]]) as f32 / 32768.;
        if self.stride == 4 {
            (channel(at) + channel(at + 2)) * 0.5
        } else {
            channel(at)
        }
    }
    pub fn next(&mut self) -> Option<f32> {
        let i = self.cursor / 48000;
        if i >= self.frames || self.cursor == 0 && self.expires <= vault::now() {
            return None;
        }
        let t = (self.cursor % 48000) as f32 / 48000.;
        self.cursor += self.rate;
        Some(self.sample(i) * (1. - t) + self.sample((i + 1).min(self.frames - 1)) * t)
    }
}
impl Desktop {
    pub fn stop_speech(&mut self) {
        self.speech.generation = self.speech.generation.wrapping_add(1);
        self.speech.queue.clear();
        self.speech.active.clear();
        self.speech.progress.clear();
        self.speech.notice.clear();
        self.action(Action::Speech(String::new(), None))
    }
    fn can_play(&self, v: &Value) -> bool {
        !self.speech.disabled
            && self.rt.call.connected
            && !self.rt.call.deaf()
            && !self.rt.call.epoch.is_empty()
            && v["channelId"] == self.rt.call.channel
            && v["expiresAt"].as_i64().is_some_and(|n| n > vault::now())
    }
    pub fn speech_push(&mut self, name: &str, v: Value, cx: &mut Context<Self>) {
        if name == "voice:tts-notice" {
            self.speech.notice = text(&v, "text").to_owned();
            cx.notify();
            return;
        }
        if !self.can_play(&v) {
            return;
        }
        let key = v["messageId"]
            .as_str()
            .unwrap_or_else(|| text(&v, "id"))
            .to_owned();
        if name == "voice:tts-progress" || name == "voice:tts-loading" {
            self.speech.progress.insert(
                key,
                (
                    v["expiresAt"].as_i64().unwrap_or_default(),
                    v["percent"].as_u64().unwrap_or_default().min(100),
                ),
            );
        } else if name == "voice:tts" && safe_key(text(&v, "id")) {
            self.speech.progress.remove(&key);
            if self.speech.queue.len() < 12
                && v["id"] != self.speech.active
                && !self.speech.queue.iter().any(|e| e["id"] == v["id"])
            {
                self.speech.queue.push_back(v);
                self.pump_speech()
            }
        }
        cx.notify()
    }
    fn pump_speech(&mut self) {
        if !self.speech.active.is_empty() {
            return;
        }
        let Some(net) = self.files.endpoint.clone() else {
            return;
        };
        while let Some(item) = self.speech.queue.pop_front() {
            if !self.can_play(&item) {
                continue;
            }
            let id = text(&item, "id").to_owned();
            let user = text(&item, "userId").to_owned();
            let expires = item["expiresAt"].as_i64().unwrap_or_default();
            self.speech.active = id.clone();
            let generation = self.speech.generation;
            let epoch = self.rt.call.epoch.clone();
            let events = self.event_sender.clone();
            transfer::run(async move {
                let mut clip = None;
                for pass in 0..3 {
                    if pass > 0 {
                        tokio::time::sleep(Duration::from_millis(300 * pass)).await
                    }
                    let ms = expires - vault::now();
                    if ms <= 0 {
                        break;
                    }
                    let path = format!("/voice/tts/{id}/audio");
                    if let Ok(Ok(bytes)) = tokio::time::timeout(
                        Duration::from_millis(ms as u64),
                        net.bytes(&path, 3_000_000),
                    )
                    .await
                    {
                        clip = Clip::from_wav(user, expires, bytes);
                        break;
                    }
                }
                let _ = events.try_send(Event::Speech(generation, id, epoch, clip));
            });
            break;
        }
    }
    pub fn play_speech(&mut self, generation: u64, id: String, epoch: String, clip: Option<Clip>) {
        if generation != self.speech.generation || id != self.speech.active {
            return;
        }
        self.speech.active.clear();
        if self.rt.call.connected
            && self.rt.call.epoch == epoch
            && !self.rt.call.deaf()
            && !self.speech.disabled
        {
            if let Some(c) = clip {
                if c.expires > vault::now() {
                    self.action(Action::Speech(epoch, Some(c)))
                }
            } else {
                self.speech.notice =
                    "Voice reading was interrupted. The text is still available.".into()
            }
        }
        self.pump_speech()
    }
    pub fn speech_bar(&self, cx: &Context<Self>) -> Div {
        let edit = self.chat.edits.contains_key(&self.current);
        let enabled = self.chat.speak && !edit;
        let joined = self.rt.call.connected && !self.rt.call.epoch.is_empty();
        let mut d = row().min_w_0().mb_1();
        d = d.child(
            row()
                .id("send-tts")
                .h(px(23.))
                .cursor_pointer()
                .gap_1()
                .child(visual::icon(
                    if enabled { "square-check" } else { "square" },
                    15.,
                    if enabled { 0x8d99ff } else { 0x9ba1b0 },
                ))
                .child(label(self.tr("TTS")).when(self.palette().light, |d| {
                    d.text_color(rgb(self.palette().muted))
                }))
                .when(!edit, |d| {
                    d.on_click(cx.listener(|v, _, _, cx| {
                        v.chat.speak = !v.chat.speak;
                        cx.notify()
                    }))
                }),
        );
        if !self.speech.notice.is_empty() && joined {
            d = d
                .child(label(self.speech.notice.clone()).truncate().min_w_0())
                .child(
                    call_ui::control("close-tts", "x", "Dismiss", false)
                        .size(px(19.))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.speech.notice.clear();
                            cx.notify()
                        })),
                )
        } else if enabled {
            d = d.child(
                label(if joined {
                    format!(
                        "Speaks in {}",
                        self.channel(&self.rt.call.channel)
                            .map_or("Voice", |c| &c.name)
                    )
                } else {
                    "Outside voice · text only".into()
                })
                .min_w_0()
                .truncate(),
            )
        }
        d.child(div().flex_1()).when(joined, |d| {
            d.child(
                div()
                    .id("hear-tts")
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(rgb(if self.palette().light {
                        0x414ba3
                    } else {
                        0xb7bdff
                    }))
                    .child(self.tr(if self.speech.disabled {
                        "Unmute TTS"
                    } else {
                        "Mute TTS"
                    }))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.speech.disabled = !v.speech.disabled;
                        if v.speech.disabled {
                            v.stop_speech()
                        }
                        v.save_local(cx);
                        cx.notify()
                    })),
            )
        })
    }
}
#[cfg(test)]
mod tests {
    use super::Clip;
    pub fn sample() -> Vec<u8> {
        let mut b = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        b.extend_from_slice(&24000u32.to_le_bytes());
        b.extend_from_slice(&48000u32.to_le_bytes());
        b.extend_from_slice(b"\x02\0\x10\0data\x04\0\0\0\x00\x40\x00\x20");
        b
    }
    #[test]
    fn speech_expiry_decode_and_resample() {
        let mut clip = Clip::from_wav("owner".into(), i64::MAX, sample()).unwrap();
        assert_eq!(clip.next(), Some(0.5));
        assert_eq!(clip.next(), Some(0.375));
        assert_eq!(clip.next(), Some(0.25));
        assert_eq!(clip.next(), Some(0.25));
        assert_eq!(clip.next(), None);
        assert!(
            Clip::from_wav("owner".into(), 0, sample())
                .unwrap()
                .next()
                .is_none()
        );
        let mut invalid = sample();
        invalid.pop();
        assert!(Clip::from_wav("owner".into(), 0, invalid).is_none());
    }
}
