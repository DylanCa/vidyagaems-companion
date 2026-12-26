// Drawing with Windows itself (GDI): shapes, text, the site's fonts, and the icon with its dot. The window's colours: look.rs.
use crate::icons::Glyph;
use crate::win::wide;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Once;
use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::{self as plus, GdiplusStartupInput};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const fn rgb(c: u32) -> COLORREF {
    (c & 0xff) << 16 | c & 0xff00 | c >> 16
}
// The site's dark theme
pub const BG: COLORREF = rgb(0x111315);
pub const LINE: COLORREF = rgb(0x2a2f34);
pub const TEXT: COLORREF = rgb(0xeceeef);
pub const MUTED: COLORREF = rgb(0x9aa3aa);
pub const ACCENT: COLORREF = rgb(0xe7b84b);
pub const GREEN: COLORREF = rgb(0x5cc978);
pub const YELLOW: COLORREF = rgb(0xffe04a);
pub const RED: COLORREF = rgb(0xe5534b);

pub fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// A filled shape with round corners. Drawn three times larger, then made smaller: GDI has no smooth edges
pub unsafe fn round(dc: HDC, r: RECT, radius: i32, fill: COLORREF, behind: COLORREF) {
    const BY: i32 = 3;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return;
    }
    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, w * BY, h * BY);
    let old = SelectObject(mem, bmp);
    let (back, front) = (CreateSolidBrush(behind), CreateSolidBrush(fill));
    FillRect(mem, &rect(0, 0, w * BY, h * BY), back);
    let (b, p) = (SelectObject(mem, front), SelectObject(mem, GetStockObject(NULL_PEN)));
    RoundRect(mem, 0, 0, w * BY + 1, h * BY + 1, radius * 2 * BY, radius * 2 * BY);
    SetStretchBltMode(dc, HALFTONE);
    SetBrushOrgEx(dc, 0, 0, null_mut());
    StretchBlt(dc, r.left, r.top, w, h, mem, 0, 0, w * BY, h * BY, SRCCOPY);
    SelectObject(mem, b);
    SelectObject(mem, p);
    SelectObject(mem, old);
    DeleteObject(back);
    DeleteObject(front);
    DeleteObject(bmp);
    DeleteDC(mem);
}

/// One line of text, cut with … when it doesn't fit
pub unsafe fn text(dc: HDC, font: HFONT, colour: COLORREF, mut r: RECT, how: DRAW_TEXT_FORMAT, s: &str) {
    let old = SelectObject(dc, font);
    SetTextColor(dc, colour);
    SetBkMode(dc, TRANSPARENT as i32);
    DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, how | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
    SelectObject(dc, old);
}

/// How wide one line of text is
pub unsafe fn width(dc: HDC, font: HFONT, s: &str) -> i32 {
    let (old, mut r) = (SelectObject(dc, font), rect(0, 0, 0, 0));
    DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, DT_SINGLELINE | DT_CALCRECT | DT_NOPREFIX);
    SelectObject(dc, old);
    r.right
}

/// Text over at most `most` lines, from the top of `r`. How high it is
pub unsafe fn lines(dc: HDC, font: HFONT, colour: COLORREF, r: RECT, most: i32, s: &str) -> i32 {
    let (s, how) = (wide(s), DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS | DT_NOPREFIX);
    let old = SelectObject(dc, font);
    SetTextColor(dc, colour);
    SetBkMode(dc, TRANSPARENT as i32);
    let mut line: TEXTMETRICW = std::mem::zeroed();
    GetTextMetricsW(dc, &mut line);
    let mut need = r;
    DrawTextW(dc, s.as_ptr(), -1, &mut need, how | DT_CALCRECT);
    let high = (need.bottom - r.top).min(line.tmHeight * most);
    DrawTextW(dc, s.as_ptr(), -1, &mut RECT { bottom: r.top + high, ..r }, how);
    SelectObject(dc, old);
    high
}

/// A picture of `side` × `side` dots (red, green, blue), made to fit
pub unsafe fn icon_rgb(dc: HDC, r: RECT, rgb: &[u8], side: i32) {
    let px: Vec<[u8; 4]> = rgb.chunks_exact(3).map(|c| [c[2], c[1], c[0], 0]).collect();
    let mut head: BITMAPINFO = std::mem::zeroed();
    head.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: side, biHeight: -side, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
    SetStretchBltMode(dc, HALFTONE);
    SetBrushOrgEx(dc, 0, 0, null_mut());
    StretchDIBits(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, 0, 0, side, side, px.as_ptr().cast(), &head, DIB_RGB_COLORS, SRCCOPY);
}

/// Red, green, blue
pub type Rgb = [u8; 3];
pub fn colour(c: Rgb) -> COLORREF {
    (c[2] as u32) << 16 | (c[1] as u32) << 8 | c[0] as u32
}

// ---------- the site's fonts, inside our .exe ----------
type Font = (&'static str, [&'static [u8]; 2]);
macro_rules! font {
    ($name:literal, $file:literal) => {
        ($name, [include_bytes!(concat!("../assets/fonts/", $file, "_400Regular.ttf")), include_bytes!(concat!("../assets/fonts/", $file, "_700Bold.ttf"))])
    };
}
/// In the order of look.rs
pub const FONTS: [Font; 5] = [font!("Inter", "Inter"), font!("Nunito", "Nunito"), font!("Vidyagaems Serif", "Serif"), font!("JetBrains Mono", "JetBrainsMono"), font!("Pixelify Sans", "PixelifySans")];

/// One of FONTS. Windows has another for the letters it lacks. The caller deletes it
pub unsafe fn font(which: usize, size: i32, bold: bool) -> HFONT {
    static READY: [Once; FONTS.len()] = [const { Once::new() }; FONTS.len()];
    let (name, files) = FONTS[which];
    READY[which].call_once(|| {
        for f in files {
            let n = 0;
            AddFontMemResourceEx(f.as_ptr().cast(), f.len() as u32, null_mut(), &n); // only for us, until we stop
        }
    });
    CreateFontW(-size, 0, 0, 0, if bold { 700 } else { 400 }, 0, 0, 0, 0, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide(name).as_ptr())
}

fn blend(p: &mut [u8; 4], colour: Rgb, a: f32) {
    for (p, c) in p.iter_mut().zip([colour[2], colour[1], colour[0]]) {
        *p = (*p as f32 + (c as f32 - *p as f32) * a + 0.5) as u8;
    }
}

// ---------- a picture we draw in ourselves: smooth shapes over any background ----------
pub struct Canvas {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut [u8; 4], // blue, green, red, nothing
    pub w: i32,
    pub h: i32,
}
/// How solid: at the top, and from three fifths of the way down
#[derive(Clone, Copy)]
pub struct Fill {
    pub colour: Rgb,
    pub top: f32,
    pub low: f32,
}
impl Fill {
    pub fn solid(colour: Rgb) -> Fill {
        Fill { colour, top: 1.0, low: 1.0 }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
impl Canvas {
    pub fn new(w: i32, h: i32) -> Option<Canvas> {
        if w <= 0 || h <= 0 {
            return None;
        }
        unsafe {
            let mut head: BITMAPINFO = std::mem::zeroed();
            head.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let mut bits = null_mut();
            let dc = CreateCompatibleDC(null_mut());
            let bmp = CreateDIBSection(dc, &head, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            Some(Canvas { dc, bmp, old: SelectObject(dc, bmp), bits: bits.cast(), w, h })
        }
    }
    /// A copy of a part of it
    pub fn part(&self, r: RECT) -> Option<Canvas> {
        let c = Canvas::new(r.right - r.left, r.bottom - r.top)?;
        unsafe { BitBlt(c.dc, 0, 0, c.w, c.h, self.dc, r.left, r.top, SRCCOPY) };
        Some(c)
    }
    pub fn px(&mut self) -> &mut [[u8; 4]] {
        unsafe {
            GdiFlush(); // what Windows drew is there
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
        }
    }
    /// A filled shape with round corners
    pub fn round(&mut self, r: RECT, radius: f32, fill: Fill) {
        let high = (r.bottom - r.top) as f32 * 0.6;
        self.shape(r, radius, fill.colour, |far, down| (0.5 - far).clamp(0.0, 1.0) * (fill.top + (fill.low - fill.top) * (down / high).min(1.0)));
    }
    /// A line of `wide` just inside its edge
    pub fn ring(&mut self, r: RECT, radius: f32, wide: f32, colour: Rgb, solid: f32) {
        self.shape(r, radius, colour, |far, _| ((0.5 - far).clamp(0.0, 1.0) - (0.5 - far - wide).clamp(0.0, 1.0)) * solid);
    }
    /// An × in the middle, `reach` from its centre to each end
    pub fn cross(&mut self, reach: f32, wide: f32, colour: Rgb) {
        let (w, h) = (self.w, self.h);
        for (i, p) in self.px().iter_mut().enumerate() {
            let (x, y) = ((i as i32 % w) as f32 + 0.5 - w as f32 / 2.0, (i as i32 / w) as f32 + 0.5 - h as f32 / 2.0);
            let far = ((x - y).abs().min((x + y).abs()) * std::f32::consts::FRAC_1_SQRT_2 - wide / 2.0).max(x.abs().max(y.abs()) - reach);
            blend(p, colour, (0.5 - far).clamp(0.0, 1.0));
        }
    }
    /// A ✓ in the middle
    pub fn tick(&mut self, wide: f32, colour: Rgb) {
        let (w, h) = (self.w, self.h);
        let s = w as f32 / 20.0;
        let line = |x: f32, y: f32, a: [f32; 2], b: [f32; 2]| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t = (((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            (x - a[0] - dx * t).hypot(y - a[1] - dy * t)
        };
        for (i, p) in self.px().iter_mut().enumerate() {
            let (x, y) = (((i as i32 % w) as f32 + 0.5 - w as f32 / 2.0) / s, ((i as i32 / w) as f32 + 0.5 - h as f32 / 2.0) / s);
            let far = line(x, y, [-4.0, 0.3], [-1.2, 3.1]).min(line(x, y, [-1.2, 3.1], [4.2, -2.8])) * s - wide / 2.0;
            blend(p, colour, (0.5 - far).clamp(0.0, 1.0));
        }
    }
    /// ‹ or the like: its point `reach` from `at`, towards `to`
    pub fn arrow(&mut self, at: [f32; 2], reach: f32, wide: f32, to: [f32; 2], colour: Rgb) {
        let w = self.w;
        for (i, p) in self.px().iter_mut().enumerate() {
            let (x, y) = ((i as i32 % w) as f32 + 0.5 - at[0], (i as i32 / w) as f32 + 0.5 - at[1]);
            let (along, across) = (x * to[0] + y * to[1], (x * to[1] - y * to[0]).abs());
            // Two lines at 45 degrees that meet in the point
            let far = ((along + across - reach / 2.0).abs() * std::f32::consts::FRAC_1_SQRT_2 - wide / 2.0).max(across - reach);
            blend(p, colour, (0.5 - far).clamp(0.0, 1.0));
        }
    }
    /// A small drawing (icons.rs) that fills it
    pub fn glyph(&mut self, g: &Glyph, colour: Rgb) {
        let (w, s) = (self.w, self.w.min(self.h) as f32 / 24.0);
        let line = |[x, y]: [f32; 2], a: [f32; 2], b: [f32; 2]| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t = (((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            (x - a[0] - dx * t).hypot(y - a[1] - dy * t)
        };
        for (i, p) in self.px().iter_mut().enumerate() {
            let at = [((i as i32 % w) as f32 + 0.5) / s, ((i as i32 / w) as f32 + 0.5) / s];
            let lines = g.lines.iter().flat_map(|l| l.windows(2)).map(|l| line(at, l[0], l[1]));
            let rounds = g.rounds.iter().map(|r| ((at[0] - r[0]).hypot(at[1] - r[1]) - r[2]).abs());
            blend(p, colour, (0.5 - (lines.chain(rounds).fold(99.0, f32::min) - 1.1) * s).clamp(0.0, 1.0));
        }
    }
    /// A gear in the middle, `reach` from its centre to the end of its teeth
    pub fn gear(&mut self, reach: f32, colour: Rgb) {
        let (w, h) = (self.w, self.h);
        for (i, p) in self.px().iter_mut().enumerate() {
            let (x, y) = ((i as i32 % w) as f32 + 0.5 - w as f32 / 2.0, (i as i32 / w) as f32 + 0.5 - h as f32 / 2.0);
            let tooth = ((y.atan2(x) * 8.0).cos() * 3.0).clamp(-1.0, 1.0) * 0.12;
            let from = x.hypot(y);
            let far = (from - reach * (0.88 + tooth)).max(reach * 0.36 - from); // with a hole
            blend(p, colour, (0.5 - far).clamp(0.0, 1.0));
        }
    }
    /// A picture from a file, with round corners. Is it there?
    pub fn picture(&mut self, r: RECT, radius: f32, file: &Path) -> bool {
        let Some(mut p) = Canvas::new(r.right - r.left, r.bottom - r.top).filter(|c| unsafe { drawn(c, file) }) else { return false };
        let w = p.w;
        let px = p.px();
        self.coloured(r, radius, |x, y| { let [b, g, r, _] = px[(y * w + x) as usize]; [r, g, b] }, |far, _| (0.5 - far).clamp(0.0, 1.0));
        true
    }
    fn shape(&mut self, r: RECT, radius: f32, colour: Rgb, solid: impl Fn(f32, f32) -> f32) {
        self.coloured(r, radius, |_, _| colour, solid);
    }
    /// `colour`: of each dot, from the shape's corner. `solid`: from how far outside the shape a dot is (inside: below 0), and how far down
    fn coloured(&mut self, r: RECT, radius: f32, colour: impl Fn(i32, i32) -> Rgb, solid: impl Fn(f32, f32) -> f32) {
        let (w, h) = (self.w, self.h);
        let half = [(r.right - r.left) as f32 / 2.0, (r.bottom - r.top) as f32 / 2.0];
        let radius = radius.min(half[0]).min(half[1]).max(0.0);
        let px = self.px();
        for y in r.top.max(0)..r.bottom.min(h) {
            for x in r.left.max(0)..r.right.min(w) {
                let at = [(x - r.left) as f32 + 0.5, (y - r.top) as f32 + 0.5];
                let q = [0, 1].map(|i| (at[i] - half[i]).abs() - half[i] + radius);
                let far = q[0].max(q[1]).min(0.0) + q[0].max(0.0).hypot(q[1].max(0.0)) - radius;
                let a = solid(far, at[1]);
                if a > 0.0 {
                    blend(&mut px[(y * w + x) as usize], colour(x - r.left, y - r.top), a);
                }
            }
        }
    }
}

/// Fills it with a picture from a file (PNG, JPEG), with Windows' own reader. What doesn't fit is cut off
pub unsafe fn drawn(c: &Canvas, file: &Path) -> bool {
    static READY: Once = Once::new();
    READY.call_once(|| {
        let mut token = 0;
        plus::GdiplusStartup(&mut token, &GdiplusStartupInput { GdiplusVersion: 1, ..std::mem::zeroed() }, null_mut());
    });
    let (mut from, mut to) = (null_mut(), null_mut());
    if plus::GdipCreateBitmapFromFile(wide(&file.to_string_lossy()).as_ptr(), &mut from) != 0 {
        return false;
    }
    let mut done = plus::GdipCreateFromHDC(c.dc, &mut to) == 0;
    if done {
        plus::GdipSetInterpolationMode(to, plus::InterpolationModeHighQualityBicubic);
        plus::GdipSetPixelOffsetMode(to, plus::PixelOffsetModeHalf);
        let (mut w, mut h) = (0, 0);
        plus::GdipGetImageWidth(from.cast(), &mut w);
        plus::GdipGetImageHeight(from.cast(), &mut h);
        let by = (c.w as f32 / w.max(1) as f32).max(c.h as f32 / h.max(1) as f32);
        let (w, h) = ((w as f32 * by).ceil() as i32, (h as f32 * by).ceil() as i32);
        done = plus::GdipDrawImageRectI(to, from.cast(), (c.w - w) / 2, (c.h - h) / 2, w, h) == 0;
        plus::GdipDeleteGraphics(to);
    }
    plus::GdipDisposeImage(from.cast());
    done
}

/// Our icon (assets/icon.ico) with a dot in its corner. The caller destroys it
pub unsafe fn icon(size: i32, dot: COLORREF) -> HICON {
    let plain = LoadImageW(GetModuleHandleW(null()), 1 as *const u16, IMAGE_ICON, size, size, 0);
    let mut info: ICONINFO = std::mem::zeroed();
    if plain.is_null() || GetIconInfo(plain, &mut info) == 0 {
        return plain;
    }
    let mut head: BITMAPINFO = std::mem::zeroed();
    head.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
    let mut px = vec![[0u8; 4]; (size * size) as usize]; // blue, green, red, how solid
    let dc = GetDC(null_mut());
    GetDIBits(dc, info.hbmColor, 0, size as u32, px.as_mut_ptr().cast(), &mut head, DIB_RGB_COLORS);
    const RING: [u8; 3] = [0x15, 0x13, 0x11];
    let (r, c) = ((size as f32 * 0.33).max(5.0), [(dot >> 16) as u8, (dot >> 8) as u8, dot as u8]);
    let (at, gap) = (size as f32 - r, (size as f32 / 12.0).max(1.2));
    for (i, p) in px.iter_mut().enumerate() {
        let (x, y) = ((i as i32 % size) as f32 + 0.5 - at, (i as i32 / size) as f32 + 0.5 - at);
        let far = (x * x + y * y).sqrt();
        // A dark ring around the dot: a yellow one would be lost on our icon
        for (reach, colour) in [(r, RING), (r - gap, c)] {
            let on = (reach - far + 0.5).clamp(0.0, 1.0);
            if on > 0.0 {
                let under = p[3] as f32 / 255.0 * (1.0 - on);
                for i in 0..3 {
                    p[i] = ((colour[i] as f32 * on + p[i] as f32 * under) / (on + under)) as u8;
                }
                p[3] = ((on + under) * 255.0) as u8;
            }
        }
    }
    SetDIBits(dc, info.hbmColor, 0, size as u32, px.as_ptr().cast(), &head, DIB_RGB_COLORS);
    ReleaseDC(null_mut(), dc);
    let made = CreateIconIndirect(&info);
    DeleteObject(info.hbmColor);
    DeleteObject(info.hbmMask);
    if made.is_null() {
        return plain;
    }
    DestroyIcon(plain);
    made
}
