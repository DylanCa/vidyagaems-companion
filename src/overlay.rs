// The overlay: the step of your guide you're at, in a small window that stays above the game. The site sends its text when you
// press Overlay there; × here closes it. Windows draws it over the screen: the game itself is never touched, so a game in
// exclusive fullscreen covers it. It never takes the keyboard from the game.
use crate::draw::{self, rect};
use crate::win::wide;
use crate::{keep, tray, update};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// To our main window: what the overlay shows changed
pub const CHANGED: u32 = WM_APP + 3;
const CLASS: &str = "VidyagaemsOverlay";
const WIDTH: i32 = 340;
const PAD: i32 = 12;
const ROUND: i32 = 12;
/// How solid the background is, of 255. Text is always solid
const BACK: u8 = 222;
/// An icon as the site sends it: this wide and high, red, green, blue
const ICON: i32 = 64;
const ICONS_KEPT: usize = 100;

#[derive(Debug, Clone, Default, PartialEq)]
struct Item {
    name: String,
    tip: String,
    icon: String,
}
#[derive(Debug, Clone, Default, PartialEq)]
struct View {
    name: String,
    done: u32,
    total: u32,
    /// Instead of a step: why there's none
    says: String,
    step: String,
    /// "Step 2 of 9"
    place: String,
    note: String,
    /// The step ends with "I finished the game": what the site calls it
    finish: String,
    miss: Vec<Item>,
    items: Vec<Item>,
    more: String,
    near: String,
    last: String,
}
#[derive(Default)]
struct Now {
    view: Option<View>,
    /// The page that sends the steps is closed
    asleep: bool,
    offline: bool,
    icons: HashMap<String, Vec<u8>>,
    finished: Option<String>,
}

static NOW: Mutex<Option<Now>> = Mutex::new(None);
static OWNER: AtomicIsize = AtomicIsize::new(0);
fn with<R>(f: impl FnOnce(&mut Now) -> R) -> R {
    let mut n: MutexGuard<Option<Now>> = NOW.lock().unwrap_or_else(|e| e.into_inner());
    f(n.get_or_insert_default())
}
fn changed() {
    unsafe { PostMessageW(OWNER.load(Ordering::Relaxed) as HWND, CHANGED, 0, 0) };
}

// ---------- for the connection's thread ----------
/// What the site says: { t: "overlay", view } to show it, view null to close it, asleep; { t: "icon", id, px }
pub fn hear(m: &Value) {
    with(|n| match m["t"].as_str() {
        Some("icon") => {
            let px = m["px"].as_str().and_then(update::bytes).filter(|p| p.len() == (ICON * ICON * 3) as usize);
            if let (Some(id), Some(px)) = (m["id"].as_str().filter(|i| i.len() <= 64), px) {
                if n.icons.len() >= ICONS_KEPT {
                    n.icons.clear();
                }
                n.icons.insert(id.into(), px);
            }
        }
        _ if m.get("view").is_some() => {
            n.view = View::from(&m["view"]);
            n.asleep = false;
            if n.view.is_none() {
                n.icons.clear();
            }
        }
        _ => n.asleep = m["asleep"] == true,
    });
    changed();
}
pub fn open() -> bool {
    with(|n| n.view.is_some())
}
pub fn close() {
    with(|n| *n = Now { offline: n.offline, ..Default::default() });
    changed();
}
pub fn connected(yes: bool) {
    if with(|n| std::mem::replace(&mut n.offline, !yes) == yes) {
        changed();
    }
}
/// "I finished the game" was pressed
pub fn finished() -> Option<String> {
    with(|n| n.finished.take())
}

fn text(v: &Value, most: usize) -> String {
    v.as_str().unwrap_or_default().chars().filter(|c| !c.is_control() || *c == '\n').take(most).collect()
}
impl View {
    fn from(v: &Value) -> Option<View> {
        v.as_object()?;
        let n = |k: &str| v[k].as_u64().unwrap_or(0).min(100_000) as u32;
        let list = |k: &str| v[k].as_array().into_iter().flatten().take(8).map(|i| Item { name: text(&i["name"], 200), tip: text(&i["tip"], 600), icon: text(&i["icon"], 64) }).collect();
        let t = |k: &str| text(&v[k], 600);
        Some(View {
            name: t("name"), done: n("done"), total: n("total"), says: t("says"), step: t("step"), place: t("place"), note: t("note"), finish: t("finish"),
            miss: list("miss"), items: list("items"), more: t("more"), near: t("near"), last: t("last"),
        })
    }
}

// ---------- the window, on the main window's thread ----------
#[derive(Clone, Copy)]
struct Spots {
    close: RECT,
    finish: Option<RECT>,
}
thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(null_mut()) };
    static SPOTS: RefCell<Option<Spots>> = const { RefCell::new(None) };
}

pub fn start(owner: isize) {
    OWNER.store(owner, Ordering::Relaxed);
    unsafe {
        let class = wide(CLASS);
        let wc = WNDCLASSW { lpfnWndProc: Some(window), hInstance: GetModuleHandleW(null()), hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
    }
}

/// As it should be now: opened, drawn again, or gone
pub unsafe fn update() {
    let old = WINDOW.get();
    if !open() {
        if !old.is_null() {
            WINDOW.set(null_mut());
            DestroyWindow(old);
        }
        return;
    }
    if old.is_null() {
        let style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let (class, title, at) = (wide(CLASS), wide("Vidyagaems overlay"), place());
        let hwnd = CreateWindowExW(style, class.as_ptr(), title.as_ptr(), WS_POPUP, at.x, at.y, 1, 1, null_mut(), null_mut(), GetModuleHandleW(null()), null());
        if hwnd.is_null() {
            return close();
        }
        WINDOW.set(hwnd);
        SetTimer(hwnd, 1, 2000, None); // stays above games that put themselves on top
    }
    let hwnd = WINDOW.get();
    let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & !WS_EX_TRANSPARENT;
    SetWindowLongW(hwnd, GWL_EXSTYLE, (style | if keep::overlay().through { WS_EX_TRANSPARENT } else { 0 }) as i32);
    show(hwnd, place());
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
}

/// Where it was left, else the main screen's top right corner
unsafe fn place() -> POINT {
    let o = keep::overlay();
    let dpi = GetDpiForWindow(OWNER.load(Ordering::Relaxed) as HWND).max(96) as i32;
    let (x, y) = o.at.unwrap_or_else(|| (GetSystemMetrics(SM_CXSCREEN) - WIDTH * dpi * o.size as i32 / 9600 - 24, 24));
    POINT { x, y }
}

unsafe fn show(hwnd: HWND, at: POINT) {
    let mut m: MONITORINFO = std::mem::zeroed();
    m.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut m);
    let screen = m.rcMonitor;
    let scale = GetDpiForWindow(hwnd).max(96) as i32 * keep::overlay().size as i32;
    let Some(p) = Picture::new(scale, screen.bottom - screen.top) else { return };
    // Never off the screen, also when a longer step makes it higher
    let at = POINT { x: at.x.min(screen.right - p.w).max(screen.left), y: at.y.min(screen.bottom - p.h).max(screen.top) };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    UpdateLayeredWindow(hwnd, null_mut(), &at, &SIZE { cx: p.w, cy: p.h }, p.dc, &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA);
    SPOTS.set(Some(p.spots));
}

/// The overlay drawn in memory. Its height is what the step needs
struct Picture {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
    spots: Spots,
    #[cfg(test)]
    px: Vec<[u8; 4]>,
}
impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
impl Picture {
    /// `scale`: the screen's dots per inch × our size in percent
    unsafe fn new(scale: i32, most: i32) -> Option<Picture> {
        let px = |n: i32| n * scale / 9600;
        let w = px(WIDTH);
        let mut head: BITMAPINFO = std::mem::zeroed();
        head.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -most, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
        let mut bits = null_mut();
        let dc = CreateCompatibleDC(null_mut());
        let bmp = CreateDIBSection(dc, &head, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bmp);
        let back = CreateSolidBrush(draw::BG);
        FillRect(dc, &rect(0, 0, w, most), back);
        DeleteObject(back);
        let (h, spots) = with(|n| paint(dc, n, px));
        let h = h.min(most);
        GdiFlush();
        let all = std::slice::from_raw_parts_mut(bits as *mut [u8; 4], (w * h) as usize);
        see_through(all, w, h, px(ROUND));
        Some(Picture {
            dc, bmp, old, w, h, spots,
            #[cfg(test)]
            px: all.to_vec(),
        })
    }
}

/// The background lets the game show through, what's drawn on it doesn't, and the corners are round
fn see_through(all: &mut [[u8; 4]], w: i32, h: i32, round: i32) {
    let back = [(draw::BG >> 16) as u8, (draw::BG >> 8) as u8, draw::BG as u8];
    let r = round as f32;
    for (i, p) in all.iter_mut().enumerate() {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let far = (0..3).map(|c| p[c].abs_diff(back[c])).max().unwrap_or(0);
        let mut a = BACK.saturating_add(far) as f32;
        let (dx, dy) = (x.min(w - 1 - x) as f32 + 0.5, y.min(h - 1 - y) as f32 + 0.5);
        if dx < r && dy < r {
            a *= (r - (r - dx).hypot(r - dy) + 0.5).clamp(0.0, 1.0);
        }
        for c in &mut p[..3] {
            *c = (*c as f32 * a / 255.0) as u8;
        }
        p[3] = a as u8;
    }
}

unsafe fn paint(dc: HDC, n: &Now, px: impl Fn(i32) -> i32) -> (i32, Spots) {
    let empty = View::default();
    let v = n.view.as_ref().unwrap_or(&empty);
    let font = |size: i32, weight: i32| CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, ANTIALIASED_QUALITY as u32, 0, wide("Segoe UI").as_ptr());
    let fonts = [font(13, 400), font(13, 600), font(12, 400)];
    let [normal, bold, small] = fonts;
    let (left, right) = (px(PAD), px(WIDTH - PAD));
    let mut y = px(10);
    // Some lines of text, then a gap. Nothing for no text
    let say = |y: &mut i32, x: i32, font, colour, most: i32, gap: i32, s: &str| {
        if !s.is_empty() {
            *y += draw::lines(dc, font, colour, RECT { left: x, top: *y, right, bottom: *y }, most, s) + px(gap);
        }
    };

    let close = rect(right - px(14), y, px(18), px(18));
    draw::text(dc, bold, draw::MUTED, close, DT_CENTER, "×");
    let count = if v.total > 0 { format!("{} of {}", v.done, v.total) } else { String::new() };
    draw::text(dc, small, draw::MUTED, RECT { left: right - px(100), top: y, right: right - px(22), bottom: y + px(18) }, DT_RIGHT, &count);
    draw::text(dc, bold, draw::TEXT, RECT { left, top: y, right: right - px(if v.total > 0 { 92 } else { 22 }), bottom: y + px(18) }, DT_LEFT, &v.name);
    y += px(24);
    if v.total > 0 {
        draw::round(dc, rect(left, y, right - left, px(5)), px(2), draw::LINE, draw::BG);
        draw::round(dc, rect(left, y, ((right - left) as i64 * v.done.min(v.total) as i64 / v.total as i64) as i32, px(5)), px(2), draw::GREEN, draw::BG);
        y += px(12);
    }
    say(&mut y, left, normal, draw::MUTED, 6, 6, &v.says);
    say(&mut y, left, bold, draw::TEXT, 3, 1, &v.step);
    say(&mut y, left, small, draw::MUTED, 1, 6, &v.place);
    say(&mut y, left, normal, draw::MUTED, 5, 6, &v.note);
    let mut finish = None;
    if !v.finish.is_empty() {
        let b = rect(left, y, px(150), px(28));
        draw::round(dc, b, px(8), draw::ACCENT, draw::BG);
        draw::text(dc, bold, draw::BG, b, DT_CENTER, "I finished the game");
        finish = Some(b);
        y += px(36);
    }
    if !v.miss.is_empty() {
        let top = y;
        say(&mut y, left + px(10), bold, draw::YELLOW, 1, 1, "Don't miss");
        for m in &v.miss {
            say(&mut y, left + px(10), normal, draw::TEXT, 2, 0, &m.name);
            say(&mut y, left + px(10), small, draw::MUTED, 3, 3, &m.tip);
        }
        draw::round(dc, rect(left, top, px(3), y - top), px(1), draw::YELLOW, draw::BG);
        y += px(8);
    }
    for i in &v.items {
        let top = y;
        let side = px(30);
        match n.icons.get(&i.icon) {
            Some(p) => draw::icon_rgb(dc, rect(left, top + px(1), side, side), p, ICON),
            None => draw::round(dc, rect(left, top + px(1), side, side), px(6), draw::LINE, draw::BG),
        }
        say(&mut y, left + px(39), bold, draw::TEXT, 2, 0, &i.name);
        say(&mut y, left + px(39), small, draw::MUTED, 4, 0, &i.tip);
        y = y.max(top + side) + px(7);
    }
    say(&mut y, left, small, draw::MUTED, 1, 5, &v.more);
    say(&mut y, left, small, draw::MUTED, 3, 5, &v.near);
    let foot = match n {
        Now { offline: true, .. } => "Not connected. Trying again soon",
        Now { asleep: true, .. } => "Open the Companion on the site to keep this up to date",
        _ => "",
    };
    for (colour, s) in [(draw::GREEN, v.last.as_str()), (draw::YELLOW, foot)] {
        say(&mut y, left, small, colour, 2, 5, s);
    }
    for f in fonts {
        DeleteObject(f);
    }
    (y + px(5), Spots { close, finish })
}

unsafe fn point(hwnd: HWND, l: LPARAM, on_screen: bool) -> POINT {
    let mut p = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
    if on_screen {
        ScreenToClient(hwnd, &mut p);
    }
    p
}
fn inside(r: &RECT, p: POINT) -> bool {
    (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y)
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let spots = || SPOTS.with_borrow(|s| *s);
    match msg {
        // It moves from anywhere but its two buttons
        WM_NCHITTEST => {
            let p = point(hwnd, l, true);
            let button = spots().is_some_and(|s| inside(&s.close, p) || s.finish.is_some_and(|f| inside(&f, p)));
            return if button { HTCLIENT } else { HTCAPTION } as LRESULT;
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_LBUTTONUP => {
            let p = point(hwnd, l, false);
            let Some(s) = spots() else { return 0 };
            if inside(&s.close, p) {
                close();
            } else if s.finish.is_some_and(|f| inside(&f, p)) {
                with(|n| n.finished = n.view.as_mut().map(|v| std::mem::take(&mut v.finish))); // link.rs tells the site
                changed();
            }
        }
        WM_RBUTTONUP | WM_NCRBUTTONUP => {
            PostMessageW(OWNER.load(Ordering::Relaxed) as HWND, tray::ICON, 0, WM_RBUTTONUP as LPARAM);
        }
        WM_NCLBUTTONDBLCLK | WM_NCRBUTTONDOWN => {} // else Windows waits for the button itself, and we never hear it go up
        WM_EXITSIZEMOVE => {
            let mut r = rect(0, 0, 0, 0);
            GetWindowRect(hwnd, &mut r);
            keep::set_overlay(keep::Overlay { at: Some((r.left, r.top)), ..keep::overlay() });
        }
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            show(hwnd, POINT { x: r.left, y: r.top });
        }
        WM_TIMER => {
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn takes_only_text_and_cuts_it() {
        assert_eq!(View::from(&Value::Null), None);
        let v = View::from(&json!({ "name": "Portal\u{7} 2", "done": 1, "total": "x", "step": "a".repeat(5000), "items": vec![json!({ "name": "A" }); 50] })).unwrap();
        assert_eq!((v.name.as_str(), v.done, v.total, v.step.len(), v.items.len()), ("Portal 2", 1, 0, 600, 8));
    }

    #[test]
    fn draws_as_high_as_it_needs() {
        let icon = "20c060".repeat(64 * 64);
        hear(&json!({ "t": "icon", "id": "i", "px": icon }));
        hear(&json!({ "t": "icon", "id": "short", "px": "20c060" }));
        assert!(!open());
        let draw = |v: Value| {
            hear(&json!({ "t": "overlay", "view": v }));
            unsafe { Picture::new(9600, 1000) }.unwrap()
        };
        let small = draw(json!({ "name": "Portal 2", "says": "No guide yet" }));
        let full = draw(json!({ "name": "Portal 2", "done": 1, "total": 2, "step": "Finish the story", "finish": "k", "miss": [{ "name": "Smash TV" }], "items": [{ "name": "Wake Up Call", "tip": "Survive", "icon": "i" }] }));
        assert!(open() && small.h < full.h && full.h < 1000);
        assert!(small.spots.finish.is_none() && full.spots.finish.is_some());
        let has = |p: &Picture, c: [u8; 4]| p.px.contains(&c);
        assert!(has(&full, [0x60, 0xc0, 0x20, 255]) && !has(&small, [0x60, 0xc0, 0x20, 255]), "the icon");
        assert_eq!((full.px[0][3], full.px[(full.w * 20 + 4) as usize][3]), (0, BACK), "round corner, see-through back");
        hear(&json!({ "t": "overlay", "asleep": true }));
        assert!(open());
        hear(&json!({ "t": "overlay", "view": null }));
        assert!(!open());
    }
}
