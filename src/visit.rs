// A small picture the site sends crosses the screen once, over the overlay while that's open: { t: "visit", frames: [{ side, dots }] },
// the same picture some times over so it moves (dots as in look.rs). Clicks go through it. Nothing crosses for who turned
// Windows' animations off, or the overlay's big unlocks.
use crate::look::Tile;
use crate::{keep, overlay};
use serde_json::Value;
use std::cell::RefCell;
use std::f32::consts::PI;
use std::ptr::null_mut;
use std::sync::Mutex;
use std::time::Instant;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "VidyagaemsVisit";
const FRAMES: usize = 4;
const SIDE: usize = 96;
const LASTS: f32 = 7.0; // seconds
const FRAME: f32 = 0.12;
const TICK: u32 = 33;

struct Visit {
    hwnd: HWND,
    frames: Vec<Tile>,
    since: Instant,
    screen: RECT,
    /// How high it flies, and how large it is there
    y: i32,
    size: i32,
}
static NEXT: Mutex<Option<Vec<Tile>>> = Mutex::new(None);
thread_local! {
    static VISIT: RefCell<Option<Visit>> = const { RefCell::new(None) };
}

/// For the connection's thread
pub fn hear(m: &Value) {
    let Some(frames) = frames(m).filter(|_| overlay::open()) else { return };
    *NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(frames);
    overlay::changed();
}
fn frames(m: &Value) -> Option<Vec<Tile>> {
    let all = m["frames"].as_array().filter(|f| (1..=FRAMES).contains(&f.len()))?;
    all.iter().map(|f| Tile::from(f).filter(|t| t.side <= SIDE)).collect()
}

/// On the main window's thread: starts what came, unless one is still there
pub unsafe fn update() {
    let Some(frames) = NEXT.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let o = keep::overlay();
    if o.small || !moves() || VISIT.with_borrow(|v| v.is_some()) {
        return;
    }
    let at = overlay::place();
    let hwnd = overlay::create(CLASS, "Vidyagaems", at, WS_EX_TRANSPARENT);
    if hwnd.is_null() {
        return;
    }
    let screen = overlay::screen(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST));
    let size = frames[0].side as i32 * GetDpiForWindow(hwnd).max(96) as i32 * o.size as i32 / 9600;
    let y = (at.y + size / 2).min(screen.bottom - size * 2).max(screen.top + size / 2);
    VISIT.set(Some(Visit { hwnd, frames, since: Instant::now(), screen, y, size }));
    fly();
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    SetTimer(hwnd, 1, TICK, None);
}
/// Are animations on in Windows?
pub unsafe fn moves() -> bool {
    let mut on = 1i32;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0);
    on != 0
}

/// Where it is after `t` seconds, None once it's across
fn spot(t: f32, screen: &RECT, y: i32, size: i32) -> Option<POINT> {
    let part = t / LASTS;
    let wide = (screen.right - screen.left + size) as f32;
    (part < 1.0).then(|| POINT { x: screen.left - size + (wide * part) as i32, y: y + ((part * 5.0 * PI).sin() * size as f32 / 2.0) as i32 })
}
/// Draws it where it is now. False once it's across
unsafe fn fly() -> bool {
    VISIT.with_borrow(|v| {
        let Some(v) = v else { return false };
        let t = v.since.elapsed().as_secs_f32();
        let Some(at) = spot(t, &v.screen, v.y, v.size) else { return false };
        put(v.hwnd, &v.frames[(t / FRAME) as usize % v.frames.len()], v.size, at);
        true
    })
}
unsafe fn put(hwnd: HWND, t: &Tile, size: i32, at: POINT) {
    let mut head: BITMAPINFO = std::mem::zeroed();
    head.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
    let mut bits = null_mut();
    let dc = CreateCompatibleDC(null_mut());
    let bmp = CreateDIBSection(dc, &head, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if !bmp.is_null() && !bits.is_null() {
        let old = SelectObject(dc, bmp);
        std::slice::from_raw_parts_mut(bits as *mut [u8; 4], (size * size) as usize).copy_from_slice(&sized(t, size as usize));
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        UpdateLayeredWindow(hwnd, null_mut(), &at, &SIZE { cx: size, cy: size }, dc, &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA);
        SelectObject(dc, old);
        DeleteObject(bmp);
    }
    DeleteDC(dc);
}
/// The picture this large, as Windows wants it: blue, green, red, how solid
fn sized(t: &Tile, size: usize) -> Vec<[u8; 4]> {
    (0..size * size).map(|i| t.dots[i / size * t.side / size * t.side + i % size * t.side / size]).map(|[r, g, b, a]| [b, g, r, a]).collect()
}

pub unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_TIMER {
        if !fly() {
            VISIT.set(None);
            DestroyWindow(hwnd);
        }
        return 0;
    }
    DefWindowProcW(hwnd, msg, w, l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn takes_only_small_pictures() {
        let one = json!({ "side": 2, "dots": "000001ff8000ff" });
        assert_eq!(frames(&json!({ "frames": [one, one] })).unwrap().len(), 2);
        for bad in [json!([]), json!([one, one, one, one, one]), json!([{ "side": 500, "dots": "" }]), json!([one, 3]), json!("x")] {
            assert!(frames(&json!({ "frames": bad })).is_none());
        }
    }

    #[test]
    fn keeps_its_dots_when_larger() {
        let t = Tile::from(&json!({ "side": 2, "dots": "000001ff8000ff" })).unwrap();
        let all = sized(&t, 4);
        assert_eq!((all[0], all[1 + 4], all[2], all[8], all[1 + 12]), ([0; 4], [0; 4], [0; 4], [0, 0x80, 0xff, 255], [0, 0x80, 0xff, 255]));
    }

    #[test]
    fn crosses_once() {
        let screen = RECT { left: 100, top: 0, right: 1100, bottom: 800 };
        let at = |t: f32| spot(t, &screen, 50, 64).map(|p| p.x);
        assert_eq!((at(0.0), at(LASTS / 2.0), at(LASTS)), (Some(36), Some(568), None));
        assert!((0..70).all(|i| spot(i as f32 / 10.0, &screen, 50, 64).is_some_and(|p| (18..=82).contains(&p.y))));
    }
}
