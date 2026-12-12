//! Windows layered-window renderer, shared by the overlay and its settings
//! preview. Rasterized in physical pixels at the target monitor DPI.
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, ptr::null_mut, sync::Arc};
use windows_sys::{
    Win32::{
        Foundation::{HWND, POINT, RECT, SIZE},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Layout {
    #[default]
    Classic,
    Pills,
    Tiles,
}
impl Layout {
    fn dimensions(self) -> (f32, f32, usize) {
        match self {
            Self::Classic => (270., 38., 1),
            Self::Pills => (224., 38., 1),
            Self::Tiles => (270., 64., 2),
        }
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Corner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Avatar {
    #[default]
    Round,
    RoundedSquare,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Preferences {
    pub enabled: bool,
    pub opacity: u8,
    pub scale: u8,
    pub speakers_only: bool,
    pub layout: Layout,
    pub avatar_shape: Avatar,
    pub position: Corner,
    pub monitor: Option<usize>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: true,
            opacity: 60,
            scale: 100,
            speakers_only: false,
            layout: Layout::Classic,
            avatar_shape: Avatar::Round,
            position: Corner::TopLeft,
            monitor: None,
        }
    }
}
impl Preferences {
    pub fn clean(&mut self) {
        self.opacity = self.opacity.clamp(10, 100);
        self.scale = self.scale.clamp(75, 150);
        self.monitor = self.monitor.filter(|n| *n < 32);
    }
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Member {
    pub name: String,
    pub image: Option<Arc<gpui::Image>>,
    pub speaking: bool,
    pub muted: bool,
    pub deaf: bool,
    pub watching: bool,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Scene {
    pub pref: Preferences,
    pub members: Vec<Member>,
    pub sharing: bool,
    pub viewers: usize,
    pub fa: bool,
}
impl Scene {
    pub fn visible(&self) -> bool {
        self.pref.enabled && (self.sharing || !self.members.is_empty())
    }
    pub fn sample(pref: Preferences, fa: bool, photo: Option<Arc<gpui::Image>>) -> Self {
        let mut members = vec![
            Member {
                name: if fa { "شما" } else { "You" }.into(),
                image: photo,
                speaking: true,
                muted: false,
                deaf: false,
                watching: false,
            },
            Member {
                name: "Nika".into(),
                image: None,
                speaking: false,
                muted: true,
                deaf: false,
                watching: true,
            },
            Member {
                name: "سام".into(),
                image: None,
                speaking: true,
                muted: false,
                deaf: false,
                watching: true,
            },
            Member {
                name: "Kian".into(),
                image: None,
                speaking: false,
                muted: true,
                deaf: true,
                watching: false,
            },
        ];
        if pref.speakers_only {
            members.retain(|m| m.speaking)
        }
        Self {
            pref,
            members,
            sharing: true,
            viewers: 2,
            fa,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub dpi: f32,
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Frame {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    scale: f32,
    columns: usize,
    head: f32,
    row: f32,
    capacity: usize,
}
impl Frame {
    pub fn layout(scene: &Scene, area: Area) -> Option<Self> {
        let margin = (16. * area.dpi).round() as i32;
        let width = (area.w - 2 * margin).min(1800);
        let height = (area.h - 2 * margin).min(5400);
        if width < 64 || height < 48 {
            return None;
        }
        let (logical_w, row, columns) = scene.pref.layout.dimensions();
        let head = 20. + if scene.sharing { 24. } else { 0. };
        let scale = (scene.pref.scale.clamp(75, 150) as f32 * area.dpi / 100.)
            .min(width as f32 / logical_w)
            .min(height as f32 / (head + row + 22.));
        if !scale.is_finite() || scale <= 0. {
            return None;
        }
        let count = scene.members.len();
        let available = height as f32 / scale;
        let needed = count.div_ceil(columns).min(16);
        let full = count > needed * columns || head + row * (needed as f32) > available;
        let slots = ((available - head - if full { 22. } else { 0. }) / row)
            .floor()
            .max(1.) as usize;
        let rows = needed.min(slots);
        let w = (logical_w * scale).ceil() as i32;
        let h = ((head + rows as f32 * row + if count > rows * columns { 22. } else { 0. }) * scale)
            .ceil() as i32;
        let w = w.min(width);
        let h = h.min(height);
        let right = matches!(scene.pref.position, Corner::TopRight | Corner::BottomRight);
        let bottom = matches!(
            scene.pref.position,
            Corner::BottomRight | Corner::BottomLeft
        );
        let x = area.x + if right { area.w - w - margin } else { margin };
        let y = area.y + if bottom { area.h - h - margin } else { margin };
        Some(Self {
            x,
            y,
            w,
            h,
            scale,
            head,
            row,
            columns,
            capacity: rows * columns,
        })
    }
}
/// Owns the selected DIB and the DC in the same thread. The old object is
/// always selected back before destroying either GDI resource.
struct Bitmap {
    dc: HDC,
    image: HBITMAP,
    previous: HGDIOBJ,
    data: *mut u8,
    len: usize,
}
impl Bitmap {
    fn new(frame: Frame) -> Option<Self> {
        if frame.w <= 0 || frame.h <= 0 || frame.w > 1800 || frame.h > 5400 {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: frame.w,
                biHeight: -frame.h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bits = null_mut();
            let image = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if image.is_null() || bits.is_null() {
                if !image.is_null() {
                    DeleteObject(image);
                }
                DeleteDC(dc);
                return None;
            }
            let previous = SelectObject(dc, image);
            if previous.is_null() {
                DeleteObject(image);
                DeleteDC(dc);
                return None;
            }
            let mut bmp = Self {
                dc,
                image,
                previous,
                data: bits.cast(),
                len: (frame.w * frame.h * 4) as usize,
            };
            bmp.pixels().fill(0);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0xffffff);
            Some(bmp)
        }
    }
    fn pixels(&mut self) -> &mut [u8] {
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.data, self.len)
        }
    }
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.image);
            DeleteDC(self.dc);
        }
    }
}
pub(super) struct Layer {
    bitmap: Bitmap,
    frame: Frame,
    opacity: u8,
}
impl Layer {
    pub fn show(&self, window: HWND) -> bool {
        let f = self.frame;
        let alpha = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: self.opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            if UpdateLayeredWindow(
                window,
                null_mut(),
                &POINT { x: f.x, y: f.y },
                &SIZE { cx: f.w, cy: f.h },
                self.bitmap.dc,
                &POINT { x: 0, y: 0 },
                0,
                &alpha,
                ULW_ALPHA,
            ) == 0
            {
                return false;
            }
            SetWindowPos(
                window,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            ) != 0
        }
    }
    fn png(mut self) -> Option<Arc<gpui::Image>> {
        let mut rgba = self.bitmap.pixels().to_vec();
        for p in rgba.chunks_exact_mut(4) {
            p.swap(0, 2);
            let alpha = p[3] as u32;
            if alpha > 0 {
                for channel in p.iter_mut().take(3) {
                    *channel = ((*channel as u32 * 255 + alpha / 2) / alpha).min(255) as u8
                }
                p[3] = ((alpha * self.opacity as u32 + 127) / 255) as u8;
            }
        }
        let im = image::RgbaImage::from_raw(self.frame.w as u32, self.frame.h as u32, rgba)?;
        let mut out = std::io::Cursor::new(Vec::new());
        im.write_to(&mut out, image::ImageFormat::Png).ok()?;
        Some(Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            out.into_inner(),
        )))
    }
}
type Color = u32;
const WHITE: Color = 0xf0efff;
const LIVE: Color = 0x79e3be;
const MUTED: Color = 0xff9ba7;
const NEUTRAL: Color = 0xd4d8e3;
struct Canvas {
    frame: Frame,
    mask: Bitmap,
    pixels: Vec<u8>,
}
fn blend(dest: &mut [u8], color: Color, alpha: u8) {
    let a = alpha as u32;
    let over = 255 - a;
    for (i, p) in dest.iter_mut().enumerate().take(3) {
        *p = (((*p as u32) * over + ((color >> (8 * i)) & 255) * a + 127) / 255) as u8;
    }
    dest[3] = (a + ((dest[3] as u32) * over + 127) / 255) as u8;
}
fn coverage(distance: f32) -> u8 {
    ((0.5 - distance).clamp(0., 1.) * 255.) as u8
}
/// Signed distance from the edge of a rounded rectangle, in physical pixels.
fn rect_distance(x: f32, y: f32, w: f32, h: f32, radius: f32) -> f32 {
    let dx = (x - w * 0.5).abs() - w * 0.5 + radius;
    let dy = (y - h * 0.5).abs() - h * 0.5 + radius;
    dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - radius
}
#[derive(Clone, Copy)]
struct Rect(f32, f32, f32, f32);
impl Canvas {
    fn new(frame: Frame) -> Option<Self> {
        let mask = Bitmap::new(frame)?;
        Some(Self {
            frame,
            pixels: vec![0; mask.len],
            mask,
        })
    }
    fn physical(&self, r: Rect) -> RECT {
        let Rect(x, y, w, h) = r;
        let z = self.frame.scale;
        RECT {
            left: ((x * z).round() as i32).clamp(0, self.frame.w),
            top: ((y * z).round() as i32).clamp(0, self.frame.h),
            right: (((x + w) * z).round() as i32).clamp(0, self.frame.w),
            bottom: (((y + h) * z).round() as i32).clamp(0, self.frame.h),
        }
    }
    fn shape(&mut self, r: Rect, radius: f32, color: Color) {
        let bounds = self.physical(r);
        let w = (bounds.right - bounds.left) as f32;
        let h = (bounds.bottom - bounds.top) as f32;
        let radius = (radius * self.frame.scale).min(w / 2.).min(h / 2.);
        for y in bounds.top..bounds.bottom {
            for x in bounds.left..bounds.right {
                let i = ((y * self.frame.w + x) * 4) as usize;
                let alpha = coverage(rect_distance(
                    (x - bounds.left) as f32 + 0.5,
                    (y - bounds.top) as f32 + 0.5,
                    w,
                    h,
                    radius,
                ));
                if alpha != 0 {
                    blend(&mut self.pixels[i..i + 4], color, alpha)
                }
            }
        }
    }
    fn stroke(&mut self, start: (f32, f32), end: (f32, f32), width: f32, color: Color) {
        let z = self.frame.scale;
        let x0 = start.0 * z;
        let y0 = start.1 * z;
        let dx = end.0 * z - x0;
        let dy = end.1 * z - y0;
        let radius = width * z / 2.;
        let dist = (dx * dx + dy * dy).max(0.01);
        let x1 = ((x0.min(x0 + dx) - radius - 1.).floor() as i32).max(0);
        let x2 = ((x0.max(x0 + dx) + radius + 1.).ceil() as i32).min(self.frame.w);
        let y1 = ((y0.min(y0 + dy) - radius - 1.).floor() as i32).max(0);
        let y2 = ((y0.max(y0 + dy) + radius + 1.).ceil() as i32).min(self.frame.h);
        for y in y1..y2 {
            for x in x1..x2 {
                let u = x as f32 + 0.5 - x0;
                let v = y as f32 + 0.5 - y0;
                let t = ((u * dx + v * dy) / dist).clamp(0., 1.);
                let alpha = coverage((u - dx * t).hypot(v - dy * t) - radius);
                if alpha > 0 {
                    let i = ((y * self.frame.w + x) * 4) as usize;
                    blend(&mut self.pixels[i..i + 4], color, alpha)
                }
            }
        }
    }
    fn arc(&mut self, x: f32, y: f32, r: (f32, f32), range: (f32, f32), color: Color) {
        let p = |i: usize| {
            let t = std::f32::consts::PI * (range.0 + (range.1 - range.0) * i as f32 / 16.);
            (x + r.0 * t.cos(), y + r.1 * t.sin())
        };
        for n in 0..16 {
            self.stroke(p(n), p(n + 1), 1.45, color);
        }
    }
    /// GDI renders shaped Segoe UI text to a separate mask. Its antialiasing
    /// feeds our premultiplied surface and never clears the backing alpha.
    fn text(&mut self, box_: Rect, text: &str, px: f32, color: Color, center: bool, bold: bool) {
        let mut bounds = self.physical(box_);
        if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
            return;
        }
        let content: Vec<u16> = text.encode_utf16().take(192).collect();
        let rtl = text
            .chars()
            .find(|c| c.is_alphabetic())
            .is_some_and(|c| ('\u{590}'..='\u{8ff}').contains(&c));
        let flags = DT_SINGLELINE
            | DT_END_ELLIPSIS
            | DT_NOPREFIX
            | DT_VCENTER
            | if center {
                DT_CENTER
            } else if rtl {
                DT_RIGHT | DT_RTLREADING
            } else {
                DT_LEFT
            };
        unsafe {
            let font = CreateFontW(
                -((px * self.frame.scale).round() as i32).max(5),
                0,
                0,
                0,
                if bold { 600 } else { 500 },
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                ANTIALIASED_QUALITY as u32,
                0,
                w!("Segoe UI"),
            );
            if font.is_null() {
                return;
            }
            let old = SelectObject(self.mask.dc, font);
            DrawTextW(
                self.mask.dc,
                content.as_ptr(),
                content.len() as i32,
                &mut bounds,
                flags,
            );
            SelectObject(self.mask.dc, old);
            DeleteObject(font);
        }
        let mask = self.mask.pixels();
        for shadow in [true, false] {
            for y in bounds.top..bounds.bottom {
                for x in bounds.left..bounds.right {
                    let i = ((y * self.frame.w + x) * 4) as usize;
                    let alpha = mask[i];
                    if alpha == 0 {
                        continue;
                    }
                    if shadow {
                        if y + 1 < self.frame.h {
                            let j = i + self.frame.w as usize * 4;
                            blend(&mut self.pixels[j..j + 4], 0, alpha);
                        }
                    } else {
                        blend(&mut self.pixels[i..i + 4], color, alpha);
                        mask[i..i + 4].fill(0)
                    }
                }
            }
        }
    }
    fn icon(&mut self, x: f32, y: f32, kind: u8, flag: bool, live: bool) {
        let color = if flag && kind != 2 {
            MUTED
        } else if live || kind == 2 {
            LIVE
        } else {
            NEUTRAL
        };
        match kind {
            0 => {
                self.shape(Rect(x - 2.25, y - 7., 4.5, 9.), 2.2, color);
                self.arc(x, y - 1., (5., 5.), (0., 1.), color);
                self.stroke((x, y + 4.), (x, y + 7.), 1.45, color);
                self.stroke((x - 2., y + 7.), (x + 2., y + 7.), 1.45, color);
            }
            1 => {
                self.arc(x, y, (6., 6.), (1., 2.), color);
                self.shape(Rect(x - 6.7, y - 0.8, 3.8, 6.6), 1.6, color);
                self.shape(Rect(x + 2.9, y - 0.8, 3.8, 6.6), 1.6, color);
            }
            _ => {
                self.arc(x, y, (7., 5.), (0., 2.), color);
                self.shape(Rect(x - 2.5, y - 2.5, 5., 5.), 3., color);
            }
        }
        if flag && kind != 2 {
            self.stroke((x - 6., y - 7.), (x + 7., y + 6.), 3., 0x191c25);
            self.stroke((x - 7., y - 7.), (x + 6., y + 6.), 1.6, color);
        }
    }

    fn avatar(&mut self, cache: &mut Portraits, person: &Member, rect: Rect, square: bool) {
        let Rect(x, y, w, h) = rect;
        let radius = if square { w * 0.26 } else { w * 0.5 };
        if person.speaking {
            self.shape(Rect(x - 2., y - 2., w + 4., h + 4.), radius + 2., LIVE)
        }
        self.shape(rect, radius, 0x55486d);
        let b = self.physical(rect);
        let width = (b.right - b.left) as u32;
        let height = (b.bottom - b.top) as u32;
        if let Some(photo) = &person.image
            && let Some(rgba) = cache.get(photo, width, height)
        {
            let radius = radius * self.frame.scale;
            for dy in 0..height {
                for dx in 0..width {
                    let p = rgba.get_pixel(dx, dy).0;
                    let coverage = coverage(rect_distance(
                        dx as f32 + 0.5,
                        dy as f32 + 0.5,
                        width as f32,
                        height as f32,
                        radius,
                    ));
                    let alpha = ((p[3] as u32 * coverage as u32 + 127) / 255) as u8;
                    let color = ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32;
                    let i =
                        (((b.top + dy as i32) * self.frame.w + b.left + dx as i32) * 4) as usize;
                    blend(&mut self.pixels[i..i + 4], color, alpha);
                }
            }
        } else {
            let initials = person
                .name
                .split_whitespace()
                .filter_map(|s| s.chars().next())
                .take(2)
                .collect::<String>()
                .to_uppercase();
            self.text(rect, &initials, 11., WHITE, true, true)
        }
    }
    fn finish(mut self, opacity: u8) -> Layer {
        self.mask.pixels().copy_from_slice(&self.pixels);
        Layer {
            bitmap: self.mask,
            frame: self.frame,
            opacity: ((opacity.clamp(10, 100) as u16 * 255 + 50) / 100) as u8,
        }
    }
}
#[derive(Default)]
pub(super) struct Portraits {
    items: HashMap<(u64, u32, u32), image::RgbaImage>,
}
impl Portraits {
    fn get(&mut self, photo: &gpui::Image, w: u32, h: u32) -> Option<&image::RgbaImage> {
        if w == 0 || h == 0 || w > 300 || h > 300 || photo.bytes().len() > 1024 * 1024 {
            return None;
        }
        let key = (photo.id, w, h);
        if self.items.len() > 96 {
            self.items.clear()
        }
        if let std::collections::hash_map::Entry::Vacant(entry) = self.items.entry(key) {
            let decoded =
                image::load_from_memory_with_format(photo.bytes(), image::ImageFormat::Png).ok()?;
            entry.insert(
                decoded
                    .resize_to_fill(w, h, image::imageops::FilterType::Triangle)
                    .into_rgba8(),
            );
        }
        self.items.get(&key)
    }
}
pub(super) fn render(scene: &Scene, f: Frame, cache: &mut Portraits) -> Option<Layer> {
    let mut surface = Canvas::new(f)?;
    let (width, _, _) = scene.pref.layout.dimensions();
    let tile = scene.pref.layout == Layout::Tiles;
    let pills = scene.pref.layout == Layout::Pills;
    let gap = if tile { 5. } else { 0. };
    let card_w = (width - 20. - gap) / f.columns as f32;
    if scene.sharing {
        surface.icon(
            if scene.fa { width - 18. } else { 18. },
            21.,
            2,
            false,
            true,
        );
        let text = if scene.fa {
            format!("{} بیننده", scene.viewers)
        } else {
            format!(
                "LIVE    {} viewer{}",
                scene.viewers,
                if scene.viewers == 1 { "" } else { "s" }
            )
        };
        surface.text(
            Rect(if scene.fa { 10. } else { 34. }, 8., width - 44., 24.),
            &text,
            13.,
            0xb5f2df,
            false,
            true,
        );
    }
    for (index, p) in scene.members.iter().take(f.capacity).enumerate() {
        let x = 10. + (index % f.columns) as f32 * (card_w + gap);
        let y = f.head - 10. + (index / f.columns) as f32 * f.row;
        if tile || pills {
            let r = if pills { 17. } else { 10. };
            surface.shape(
                Rect(x, y + 2., card_w, f.row - 4.),
                r,
                if p.speaking { 0x69beaa } else { 0x454954 },
            );
            surface.shape(
                Rect(x + 1., y + 3., card_w - 2., f.row - 6.),
                r - 1.,
                if p.speaking { 0x202d32 } else { 0x1c202b },
            );
        }
        let avatar = if tile {
            26.
        } else if pills {
            24.
        } else {
            30.
        };
        let ax = x + if tile {
            10.
        } else if pills {
            8.
        } else {
            0.
        };
        let cy = y + if tile { 22. } else { 19. };
        surface.avatar(
            cache,
            p,
            Rect(ax, cy - avatar / 2., avatar, avatar),
            scene.pref.avatar_shape == Avatar::RoundedSquare,
        );
        let count = if p.watching { 3 } else { 2 };
        let step = if pills || tile { 20. } else { 23. };
        let ico_x = if tile {
            x + card_w / 2. - (count - 1) as f32 * step / 2.
        } else {
            x + card_w - (if pills { 15. } else { 8. }) - (count - 1) as f32 * step
        };
        let ico_y = if tile { y + 49. } else { cy };
        for n in 0..count {
            surface.icon(
                ico_x + n as f32 * step,
                ico_y,
                n,
                match n {
                    0 => p.muted,
                    1 => p.deaf,
                    _ => false,
                },
                p.speaking,
            )
        }
        let tx = ax + avatar + 8.;
        let tw = if tile {
            x + card_w - 7. - tx
        } else {
            ico_x - 14. - tx
        };
        surface.text(
            Rect(tx, cy - 12., tw, 24.),
            &p.name,
            13.,
            WHITE,
            false,
            p.speaking,
        );
    }
    if scene.members.len() > f.capacity {
        let overflow = scene.members.len() - f.capacity;
        let suffix = if scene.fa {
            format!("+{overflow} نفر دیگر")
        } else {
            format!("+{overflow} more")
        };
        surface.text(
            Rect(
                18.,
                f.head - 8. + (f.capacity / f.columns) as f32 * f.row,
                width - 36.,
                21.,
            ),
            &suffix,
            11.,
            0xe4e6ef,
            false,
            false,
        );
    }
    Some(surface.finish(scene.pref.opacity))
}
pub(super) fn preview(scene: &Scene) -> Option<(Arc<gpui::Image>, f32, f32)> {
    let area = Area {
        x: 0,
        y: 0,
        w: 1100,
        h: 1100,
        dpi: 2.,
    };
    let frame = Frame::layout(scene, area)?;
    let layer = render(scene, frame, &mut Portraits::default())?;
    Some((
        layer.png()?,
        frame.w as f32 / area.dpi,
        frame.h as f32 / area.dpi,
    ))
}

#[cfg(test)]
mod tests {
    use super::{Area, Avatar, Corner, Frame, Layout, Portraits, Preferences, Scene, render};
    use std::{fs, path::PathBuf, sync::Arc};

    #[test]
    fn optional_overlay_image_fixtures() {
        let Some(dir) = std::env::var_os("DORHAM_OVERLAY_FIXTURE") else {
            return;
        };
        let dir = PathBuf::from(dir);
        assert!(dir.is_absolute());
        fs::create_dir_all(&dir).unwrap();
        let logo = Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            include_bytes!("../../../web/public/icon-192.png").to_vec(),
        ));
        for (layout, name) in [
            (Layout::Classic, "classic"),
            (Layout::Pills, "pills"),
            (Layout::Tiles, "tiles"),
        ] {
            for (avatar_shape, suffix, fa) in [
                (Avatar::Round, "round", false),
                (Avatar::RoundedSquare, "square", true),
            ] {
                let scene = Scene::sample(
                    Preferences {
                        layout,
                        avatar_shape,
                        ..Default::default()
                    },
                    fa,
                    Some(logo.clone()),
                );
                let (image, width, height) = super::preview(&scene).unwrap();
                let decoded =
                    image::load_from_memory_with_format(image.bytes(), image::ImageFormat::Png)
                        .unwrap()
                        .to_rgba8();
                assert_eq!(
                    decoded.dimensions(),
                    ((width * 2.) as u32, (height * 2.) as u32)
                );
                assert_eq!(decoded.pixels().map(|p| p[3]).max(), Some(153));
                fs::write(
                    dir.join(format!("overlay-{name}-{suffix}.png")),
                    image.bytes(),
                )
                .unwrap();
            }
        }
    }
    #[test]
    fn overflow_and_dpi_fit_nonprimary_displays() {
        for layout in [Layout::Classic, Layout::Tiles, Layout::Pills] {
            for position in [
                Corner::TopLeft,
                Corner::TopRight,
                Corner::BottomLeft,
                Corner::BottomRight,
            ] {
                for dpi in [1., 1.25, 2., 3.] {
                    for scale in [75, 100, 150] {
                        let area = Area {
                            x: -1280,
                            y: -680,
                            w: 1280,
                            h: 680,
                            dpi,
                        };
                        let mut scene = Scene::sample(
                            Preferences {
                                layout,
                                position,
                                scale,
                                ..Default::default()
                            },
                            false,
                            None,
                        );
                        scene.members.resize(64, scene.members[0].clone());
                        let f = Frame::layout(&scene, area).unwrap();
                        assert!(f.x >= area.x && f.y >= area.y && f.x + f.w <= 0 && f.y + f.h <= 0);
                        assert_eq!(f.columns, if layout == Layout::Tiles { 2 } else { 1 });
                        assert!(f.capacity > 0 && f.capacity <= 32);
                        let logical = f.head + f.row * (f.capacity / f.columns) as f32 + 22.;
                        assert!(logical * f.scale <= f.h as f32 + 1.);
                    }
                }
            }
        }
    }
    #[test]
    fn render_overlay_offscreen_and_validate_premultiplied_alpha() {
        for layout in [Layout::Classic, Layout::Tiles, Layout::Pills] {
            for avatar_shape in [Avatar::Round, Avatar::RoundedSquare] {
                let scene = Scene::sample(
                    Preferences {
                        layout,
                        avatar_shape,
                        ..Default::default()
                    },
                    true,
                    None,
                );
                let frame = Frame::layout(
                    &scene,
                    Area {
                        x: 0,
                        y: 0,
                        w: 1920,
                        h: 1080,
                        dpi: 1.25,
                    },
                )
                .unwrap();
                let mut layer = render(&scene, frame, &mut Portraits::default()).unwrap();
                let pixels = layer.bitmap.pixels();
                assert!(
                    pixels
                        .chunks_exact(4)
                        .all(|p| p.iter().take(3).all(|v| *v <= p[3]))
                );
                assert!(pixels.chunks_exact(4).filter(|p| p[3] == 255).count() > 1500);
                assert!(pixels.chunks_exact(4).any(|p| p[3] == 0));
                assert!(layer.png().unwrap().bytes().starts_with(b"\x89PNG"));
            }
        }
    }
}
