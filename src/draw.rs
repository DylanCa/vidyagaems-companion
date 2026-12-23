// Drawing with Windows itself (GDI): the window's look, and the icon with its dot.
use crate::win::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const fn rgb(c: u32) -> COLORREF {
    (c & 0xff) << 16 | c & 0xff00 | c >> 16
}
// The site's dark theme
pub const BG: COLORREF = rgb(0x111315);
pub const CARD: COLORREF = rgb(0x191c1f);
pub const LINE: COLORREF = rgb(0x2a2f34);
pub const TEXT: COLORREF = rgb(0xeceeef);
pub const MUTED: COLORREF = rgb(0x9aa3aa);
pub const ACCENT: COLORREF = rgb(0xe7b84b);
pub const GREEN: COLORREF = rgb(0x5cc978);
pub const YELLOW: COLORREF = rgb(0xffe04a);
pub const RED: COLORREF = rgb(0xe5534b);
pub const BLUE: COLORREF = rgb(0x6fb1e0);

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
