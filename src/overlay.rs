// The overlay: the step of your guide you're at, in a small window that stays above the game. The site sends its text, once it's
// opened there or here (a shortcut, our window, the icon); × closes it. Windows draws it over the screen: the game itself is never touched, so a game in
// exclusive fullscreen covers it. It never takes the keyboard from the game.
// Something you unlock shows big for some seconds, in a second window. Both are only as large as what they show, also without
// their background: a window as large as the screen would cost the game more.
use crate::lang::tr;
use crate::draw::{self, rect};
use crate::win::wide;
use crate::{chime, keep, keys, look, tray, update, visit};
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
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// To our main window: what the overlay shows changed
pub const CHANGED: u32 = WM_APP + 3;
const DID: usize = 2; // the timer that takes away what a shortcut did
const CLASS: &str = "VidyagaemsOverlay";
const BIG_CLASS: &str = "VidyagaemsUnlock";
const BIG_WIDTH: i32 = 420;
const BIG_FOR: u32 = 6000;
const DID_FOR: u32 = 5000;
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
    /// The latest unlock, for the big one
    got: Item,
}
/// An unlock, shown big
#[derive(Debug, Clone, Default, PartialEq)]
struct Unlock {
    what: Item,
    title: String,
    count: String,
}
impl Unlock {
    /// When the same game has more than before, with a new latest one: what you mark as done yourself is no unlock
    fn between(old: &View, new: &View) -> Option<Unlock> {
        let more = new.done.checked_sub(old.done).filter(|m| *m > 0 && old.name == new.name && old.total == new.total && !new.got.name.is_empty() && old.got.name != new.got.name)?;
        let title = if new.done == new.total { tr!("That's 100%!").into() } else if more > 1 { tr!("{0} achievements unlocked", more) } else { tr!("Achievement unlocked").into() };
        Some(Unlock { what: new.got.clone(), title, count: tr!("{0} of {1}", new.done, new.total) })
    }
}
#[derive(Default)]
struct Now {
    view: Option<View>,
    /// The page that sends the steps is closed
    asleep: bool,
    offline: bool,
    icons: HashMap<String, Vec<u8>>,
    finished: Option<String>,
    /// A shortcut: "tick" or "skip"
    press: Option<&'static str>,
    /// What it did, says the site
    did: String,
    unlock: Option<Unlock>,
}

static NOW: Mutex<Option<Now>> = Mutex::new(None);
static OWNER: AtomicIsize = AtomicIsize::new(0);
fn with<R>(f: impl FnOnce(&mut Now) -> R) -> R {
    let mut n: MutexGuard<Option<Now>> = NOW.lock().unwrap_or_else(|e| e.into_inner());
    f(n.get_or_insert_default())
}
pub fn changed() {
    unsafe { PostMessageW(OWNER.load(Ordering::Relaxed) as HWND, CHANGED, 0, 0) };
}

// ---------- for the connection's thread ----------
/// What the site says: { t: "overlay", view } to show it, view null to close it; asleep; did, what a shortcut did; { t: "icon", id, px }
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
            let old = std::mem::replace(&mut n.view, View::from(&m["view"]));
            n.unlock = old.zip(n.view.as_ref()).and_then(|(old, new)| Unlock::between(&old, new)).or(n.unlock.take());
            n.asleep = false;
            if n.view.is_none() {
                n.icons.clear();
            }
        }
        _ if m.get("did").is_some() => n.did = text(&m["did"], 200),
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
/// "I finished the game" was pressed, or a shortcut
pub fn said() -> (Option<String>, Option<&'static str>) {
    with(|n| (n.finished.take(), n.press.take()))
}

// ---------- for any thread ----------
/// Opens it: the site hears that it's open and sends the step
pub fn show() {
    with(|n| {
        n.view.get_or_insert_with(|| View { name: "Vidyagaems".into(), says: tr!("Looking for your step…").into(), ..Default::default() });
    });
    changed();
}
pub fn toggle() {
    if open() { close() } else { show() }
}
/// Marks what's at the top: "tick" or "skip"
pub fn press(what: &'static str) {
    with(|n| n.press = n.view.as_ref().map(|_| what));
}

fn text(v: &Value, most: usize) -> String {
    v.as_str().unwrap_or_default().chars().filter(|c| !c.is_control() || *c == '\n').take(most).collect()
}
impl View {
    fn from(v: &Value) -> Option<View> {
        v.as_object()?;
        let n = |k: &str| v[k].as_u64().unwrap_or(0).min(100_000) as u32;
        let item = |i: &Value| Item { name: text(&i["name"], 200), tip: text(&i["tip"], 600), icon: text(&i["icon"], 64) };
        let list = |k: &str| v[k].as_array().into_iter().flatten().take(8).map(item).collect();
        let t = |k: &str| text(&v[k], 600);
        Some(View {
            name: t("name"), done: n("done"), total: n("total"), says: t("says"), step: t("step"), place: t("place"), note: t("note"), finish: t("finish"),
            miss: list("miss"), items: list("items"), more: t("more"), near: t("near"), last: t("last"), got: item(&v["got"]),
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
    static BIG: RefCell<Option<(HWND, Unlock)>> = const { RefCell::new(None) };
    static SPOTS: RefCell<Option<Spots>> = const { RefCell::new(None) };
}

pub fn start(owner: isize) {
    OWNER.store(owner, Ordering::Relaxed);
    unsafe {
        let class = |name: &str, does: WNDPROC| {
            let name = wide(name);
            let wc = WNDCLASSW { lpfnWndProc: does, hInstance: GetModuleHandleW(null()), hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: name.as_ptr(), ..std::mem::zeroed() };
            RegisterClassW(&wc);
        };
        class(CLASS, Some(window));
        class(BIG_CLASS, Some(big_window));
        class(visit::CLASS, Some(visit::window));
    }
}

/// As it should be now: opened, drawn again, or gone
pub unsafe fn update() {
    visit::update();
    let old = WINDOW.get();
    let o = keep::overlay();
    if let Some(u) = with(|n| n.unlock.take()) {
        if !o.quiet {
            chime::play();
        }
        if !o.small && !u.what.name.is_empty() {
            big(u);
        }
    } else if let Some((h, u)) = BIG.with_borrow(|b| b.clone()) {
        show_big(h, &u); // its icon may just have come
    }
    if !open() {
        if !old.is_null() {
            WINDOW.set(null_mut());
            DestroyWindow(old);
        }
        return;
    }
    if old.is_null() {
        let hwnd = create(CLASS, "Vidyagaems overlay", place(), 0);
        if hwnd.is_null() {
            return close();
        }
        WINDOW.set(hwnd);
        SetTimer(hwnd, 1, 2000, None); // stays above games that put themselves on top
    }
    let hwnd = WINDOW.get();
    let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & !WS_EX_TRANSPARENT;
    SetWindowLongW(hwnd, GWL_EXSTYLE, (style | if o.through { WS_EX_TRANSPARENT } else { 0 }) as i32);
    redraw(hwnd, place());
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    if with(|n| !n.did.is_empty()) {
        SetTimer(hwnd, DID, DID_FOR, None);
    }
}

pub unsafe fn create(class: &str, title: &str, at: POINT, more: WINDOW_EX_STYLE) -> HWND {
    let style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | more;
    CreateWindowExW(style, wide(class).as_ptr(), wide(title).as_ptr(), WS_POPUP, at.x, at.y, 1, 1, null_mut(), null_mut(), GetModuleHandleW(null()), null())
}

/// Shows an unlock for some seconds, on the overlay's screen. A new one takes the place of the one there
unsafe fn big(u: Unlock) {
    let old = BIG.take();
    let hwnd = old.map_or_else(|| create(BIG_CLASS, &u.title, place(), WS_EX_TRANSPARENT), |o| o.0);
    if hwnd.is_null() {
        return;
    }
    show_big(hwnd, &u);
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    SetTimer(hwnd, 1, BIG_FOR, None);
    BIG.set(Some((hwnd, u)));
}
unsafe fn show_big(hwnd: HWND, u: &Unlock) {
    let screen = screen(MonitorFromPoint(place(), MONITOR_DEFAULTTONEAREST));
    let (o, dpi) = (keep::overlay(), GetDpiForWindow(hwnd).max(96) as i32);
    let popup = look::now().popup;
    let back = match &popup {
        Some(p) => Back::Popup(p),
        None if o.bare => Back::Bare(false),
        None => Back::Dark,
    };
    let Some(p) = Picture::new(BIG_WIDTH, dpi * o.size as i32, 400, back, |dc, n, px| paint_big(dc, n, u, popup.as_ref(), px)) else { return };
    put(hwnd, &p, POINT { x: (screen.left + screen.right - p.w) / 2, y: screen.bottom - (screen.bottom - screen.top) / 7 - p.h });
}
unsafe extern "system" fn big_window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_TIMER {
        BIG.set(None);
        DestroyWindow(hwnd);
        return 0;
    }
    DefWindowProcW(hwnd, msg, w, l)
}

/// For the setup: the overlay and an unlock on `to`, as they'd look now. `scale`: the screen's dots per inch
pub unsafe fn sample(to: &draw::Canvas, scale: i32, gap: i32) {
    let o = keep::overlay();
    let scale = scale * o.size as i32 * 3 / 5;
    let item = |name: &str, tip: &str| Item { name: name.into(), tip: tip.into(), ..Default::default() };
    let view = View { name: "DOOM Eternal".into(), done: 36, total: 50, step: tr!("Weapon masteries").into(), items: vec![item("Hypersonic", tr!("Upgrade every weapon"))], ..Default::default() };
    let now = Now { view: Some(view), ..Default::default() };
    let back = |clicks| if o.bare { Back::Bare(clicks) } else { Back::Dark };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let on = |p: &Picture, x: i32, y: i32| GdiAlphaBlend(to.dc, x, y, p.w, p.h, p.dc, 0, 0, p.w, p.h, blend);
    if let Some(p) = Picture::new(WIDTH, scale, to.h, back(false), |dc, _, px| paint(dc, &now, o, px).0) {
        on(&p, to.w - p.w - gap, gap);
    }
    let unlock = Unlock { what: item("Fight Like Hell", ""), title: tr!("Achievement unlocked").into(), count: tr!("{0} of {1}", 37, 50) };
    if let Some(p) = Some(()).filter(|_| !o.small).and_then(|_| Picture::new(BIG_WIDTH, scale, to.h, back(false), |dc, _, px| paint_big(dc, &now, &unlock, None, px))) {
        on(&p, gap, to.h - p.h - gap);
    }
}

/// Where it was left, else the main screen's top right corner
pub unsafe fn place() -> POINT {
    let o = keep::overlay();
    let dpi = GetDpiForWindow(OWNER.load(Ordering::Relaxed) as HWND).max(96) as i32;
    let (x, y) = o.at.unwrap_or_else(|| (GetSystemMetrics(SM_CXSCREEN) - WIDTH * dpi * o.size as i32 / 9600 - 24, 24));
    POINT { x, y }
}

unsafe fn redraw(hwnd: HWND, at: POINT) {
    let screen = screen(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST));
    let o = keep::overlay();
    let scale = GetDpiForWindow(hwnd).max(96) as i32 * o.size as i32;
    let back = if o.bare { Back::Bare(!o.through) } else { Back::Dark };
    let mut spots = None;
    let Some(p) = Picture::new(WIDTH, scale, screen.bottom - screen.top, back, |dc, n, px| {
        let (h, s) = paint(dc, n, o, px);
        spots = Some(s);
        h
    }) else { return };
    // Never off the screen, also when a longer step makes it higher
    let at = POINT { x: at.x.min(screen.right - p.w).max(screen.left), y: at.y.min(screen.bottom - p.h).max(screen.top) };
    put(hwnd, &p, at);
    SPOTS.set(spots);
}
pub unsafe fn screen(monitor: HMONITOR) -> RECT {
    let mut m: MONITORINFO = std::mem::zeroed();
    m.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(monitor, &mut m);
    m.rcMonitor
}
unsafe fn put(hwnd: HWND, p: &Picture, at: POINT) {
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    UpdateLayeredWindow(hwnd, null_mut(), &at, &SIZE { cx: p.w, cy: p.h }, p.dc, &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA);
}

/// What a window is drawn on
enum Back<'a> {
    /// Nothing: only what's drawn, over the game. True: clicks between that are still ours
    Bare(bool),
    /// The overlay's own, which lets the game show through a little
    Dark,
    /// The one picked on the site for an unlock
    Popup(&'a look::Popup),
}

/// A window drawn in memory, as high as what's in it
struct Picture {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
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
    /// `scale`: the screen's dots per inch × our size in percent. `paint` says how high it is
    unsafe fn new(width: i32, scale: i32, most: i32, back: Back, paint: impl FnOnce(HDC, &Now, &dyn Fn(i32) -> i32) -> i32) -> Option<Picture> {
        let px = |n: i32| n * scale / 9600;
        let w = px(width);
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
        let brush = CreateSolidBrush(if let Back::Popup(p) = back { draw::colour(p.back) } else { draw::BG });
        FillRect(dc, &rect(0, 0, w, most), brush);
        DeleteObject(brush);
        let h = with(|n| paint(dc, n, &px)).min(most);
        GdiFlush();
        let all = std::slice::from_raw_parts_mut(bits as *mut [u8; 4], (w * h) as usize);
        match back {
            Back::Dark => see_through(all, w, h, px(ROUND), BACK),
            Back::Popup(p) => edged(all, w, h, px(p.corner).min(h / 2), px(p.wide), p.edge),
            Back::Bare(clicks) => {
                shadowed(all, w, h, px(2).max(1));
                if clicks {
                    all.iter_mut().for_each(|p| p[3] = p[3].max(1)); // Windows gives those on nothing at all to the game
                }
            }
        }
        Some(Picture {
            dc, bmp, old, w, h,
            #[cfg(test)]
            px: all.to_vec(),
        })
    }
}

/// How much a dot differs from the background
fn drawn(p: &[u8; 4]) -> u8 {
    let back = [(draw::BG >> 16) as u8, (draw::BG >> 8) as u8, draw::BG as u8];
    (0..3).map(|c| p[c].abs_diff(back[c])).max().unwrap_or(0)
}
/// Nothing but what's drawn, with a dark shadow around it so it reads on any game
fn shadowed(all: &mut [[u8; 4]], w: i32, h: i32, reach: i32) {
    let solid: Vec<i32> = all.iter().map(|p| (drawn(p) as i32 * 2).min(255)).collect();
    let mut shade = solid.clone();
    for step in [1, w] {
        let from = shade.clone();
        for y in 0..h {
            for x in 0..w {
                let (at, end) = if step == 1 { (x, w) } else { (y, h) };
                let near = (-reach).max(-at)..=reach.min(end - 1 - at);
                let sum: i32 = near.map(|d| from[(y * w + x + d * step) as usize]).sum();
                shade[(y * w + x) as usize] = (sum * 2 / (2 * reach + 1)).min(255);
            }
        }
    }
    for ((p, solid), shade) in all.iter_mut().zip(solid).zip(shade) {
        let a = solid.max(shade * 17 / 20);
        for c in &mut p[..3] {
            *c = (*c as i32 * a / 255) as u8;
        }
        p[3] = a as u8;
    }
}
/// The background lets the game show through, what's drawn on it doesn't, and the corners are round
fn see_through(all: &mut [[u8; 4]], w: i32, h: i32, round: i32, back: u8) {
    let r = round as f32;
    for (i, p) in all.iter_mut().enumerate() {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let mut a = back.saturating_add(drawn(p)) as f32;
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

/// Solid, with an edge of `wide` in its colour and its own corners
fn edged(all: &mut [[u8; 4]], w: i32, h: i32, round: i32, wide: i32, edge: draw::Rgb) {
    let (r, wide) = (round as f32, wide as f32);
    for (i, p) in all.iter_mut().enumerate() {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let (dx, dy) = (x.min(w - 1 - x) as f32 + 0.5, y.min(h - 1 - y) as f32 + 0.5);
        // How far inside its outline
        let deep = if dx < r && dy < r { r - (r - dx).hypot(r - dy) } else { dx.min(dy) };
        let (a, line) = ((deep + 0.5).clamp(0.0, 1.0), (wide - deep + 0.5).clamp(0.0, 1.0));
        for (c, e) in p.iter_mut().zip([edge[2], edge[1], edge[0]]) {
            *c = ((*c as f32 + (e as f32 - *c as f32) * line) * a) as u8;
        }
        p[3] = (a * 255.0) as u8;
    }
}

unsafe fn picture(dc: HDC, n: &Now, icon: &str, r: RECT, round: i32) {
    match n.icons.get(icon) {
        Some(p) => draw::icon_rgb(dc, r, p, ICON),
        None => draw::round(dc, r, round, draw::LINE, draw::BG),
    }
}

unsafe fn paint_big(dc: HDC, n: &Now, u: &Unlock, popup: Option<&look::Popup>, px: &dyn Fn(i32) -> i32) -> i32 {
    let font = |size: i32, weight: i32| CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, ANTIALIASED_QUALITY as u32, 0, wide("Segoe UI").as_ptr());
    let (small, large) = popup.map_or_else(|| (font(13, 600), font(20, 600)), |p| (draw::font(p.font, px(13), true), draw::font(p.font, px(20), true)));
    let (text, title) = popup.map_or((draw::TEXT, draw::ACCENT), |p| (draw::colour(p.text), draw::colour(p.title)));
    let side = px(56);
    picture(dc, n, &u.what.icon, rect(px(14), px(14), side, side), px(8));
    let (left, right) = (px(84), px(BIG_WIDTH - 14));
    draw::text(dc, small, text, RECT { left: right - px(90), top: px(14), right, bottom: px(32) }, DT_RIGHT, &u.count);
    draw::text(dc, small, title, RECT { left, top: px(14), right: right - px(94), bottom: px(32) }, DT_LEFT, &u.title);
    let high = draw::lines(dc, large, text, RECT { left, top: px(34), right, bottom: px(34) }, 2, &u.what.name);
    DeleteObject(small);
    DeleteObject(large);
    (px(34) + high).max(px(14) + side) + px(14)
}

unsafe fn paint(dc: HDC, n: &Now, o: keep::Overlay, px: &dyn Fn(i32) -> i32) -> (i32, Spots) {
    let empty = View::default();
    let muted = if o.bare { draw::TEXT } else { draw::MUTED }; // grey is lost on a game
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
    if !o.through {
        draw::text(dc, bold, muted, close, DT_CENTER, "×");
    }
    let count = if v.total > 0 { tr!("{0} of {1}", v.done, v.total) } else { String::new() };
    draw::text(dc, small, muted, RECT { left: right - px(100), top: y, right: right - px(22), bottom: y + px(18) }, DT_RIGHT, &count);
    draw::text(dc, bold, draw::TEXT, RECT { left, top: y, right: right - px(if v.total > 0 { 92 } else { 22 }), bottom: y + px(18) }, DT_LEFT, &v.name);
    y += px(24);
    if v.total > 0 {
        draw::round(dc, rect(left, y, right - left, px(5)), px(2), draw::LINE, draw::BG);
        draw::round(dc, rect(left, y, ((right - left) as i64 * v.done.min(v.total) as i64 / v.total as i64) as i32, px(5)), px(2), draw::GREEN, draw::BG);
        y += px(12);
    }
    say(&mut y, left, normal, muted, 6, 6, &v.says);
    say(&mut y, left, bold, draw::TEXT, 3, 1, &v.step);
    say(&mut y, left, small, muted, 1, 6, &v.place);
    say(&mut y, left, normal, muted, 5, 6, &v.note);
    let mut finish = None;
    if !v.finish.is_empty() && !o.through {
        let b = rect(left, y, px(150), px(28));
        draw::round(dc, b, px(8), draw::ACCENT, draw::BG);
        draw::text(dc, bold, draw::BG, b, DT_CENTER, tr!("I finished the game"));
        finish = Some(b);
        y += px(36);
    }
    if o.through && !v.finish.is_empty() {
        let key = keys::name(keys::DONE);
        let how = if key.is_empty() { tr!("Say so in the Companion") } else { &key };
        say(&mut y, left, normal, draw::ACCENT, 2, 6, &tr!("Finished the game? {0}", how)); // no clicks here
    }
    if !v.miss.is_empty() {
        let top = y;
        say(&mut y, left + px(10), bold, draw::YELLOW, 1, 1, tr!("Don't miss"));
        for m in &v.miss {
            say(&mut y, left + px(10), normal, draw::TEXT, 2, 0, &m.name);
            say(&mut y, left + px(10), small, muted, 3, 3, &m.tip);
        }
        draw::round(dc, rect(left, top, px(3), y - top), px(1), draw::YELLOW, draw::BG);
        y += px(8);
    }
    for i in &v.items {
        let top = y;
        let side = px(30);
        picture(dc, n, &i.icon, rect(left, top + px(1), side, side), px(6));
        say(&mut y, left + px(39), bold, draw::TEXT, 2, 0, &i.name);
        say(&mut y, left + px(39), small, muted, 4, 0, &i.tip);
        y = y.max(top + side) + px(7);
    }
    say(&mut y, left, small, muted, 1, 5, &v.more);
    say(&mut y, left, small, muted, 3, 5, &v.near);
    let foot = match n {
        Now { offline: true, .. } => tr!("Not connected. Trying again soon"),
        Now { asleep: true, .. } => tr!("Open the Companion on the site to keep this up to date"),
        _ => "",
    };
    for (colour, s) in [(draw::ACCENT, n.did.as_str()), (draw::GREEN, v.last.as_str()), (draw::YELLOW, foot)] {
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
        WM_CLOSE => close(),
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
            PostMessageW(OWNER.load(Ordering::Relaxed) as HWND, WM_COMMAND, tray::OVERLAY_SETTINGS, 0);
        }
        WM_NCLBUTTONDBLCLK | WM_NCRBUTTONDOWN => {} // else Windows waits for the button itself, and we never hear it go up
        WM_EXITSIZEMOVE => {
            let mut r = rect(0, 0, 0, 0);
            GetWindowRect(hwnd, &mut r);
            keep::set_overlay(keep::Overlay { at: Some((r.left, r.top)), ..keep::overlay() });
        }
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            redraw(hwnd, POINT { x: r.left, y: r.top });
        }
        WM_TIMER if w == DID => {
            KillTimer(hwnd, DID);
            with(|n| n.did.clear());
            changed();
        }
        WM_TIMER if !GetCapture().is_null() => {} // our menu is open: it stays above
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
        let draw = |v: Value, bare: bool, through: bool| {
            hear(&json!({ "t": "overlay", "view": v }));
            let mut spots = None;
            let p = unsafe {
                Picture::new(WIDTH, 9600, 1000, if bare { Back::Bare(!through) } else { Back::Dark }, |dc, n, px| {
                    let (h, s) = paint(dc, n, keep::Overlay { bare, through, ..keep::overlay() }, px);
                    spots = Some(s);
                    h
                })
            };
            (p.unwrap(), spots.unwrap())
        };
        let step = json!({ "name": "Portal 2", "done": 1, "total": 2, "step": "Finish the story", "finish": "k", "miss": [{ "name": "Smash TV" }], "items": [{ "name": "Wake Up Call", "tip": "Survive", "icon": "i" }] });
        let (small, none) = draw(json!({ "name": "Portal 2", "says": "No guide yet" }), false, false);
        let (full, both) = draw(step.clone(), false, false);
        assert!(open() && small.h < full.h && full.h < 1000);
        assert!(none.finish.is_none() && both.finish.is_some());
        let has = |p: &Picture, c: [u8; 4]| p.px.contains(&c);
        assert!(has(&full, [0x60, 0xc0, 0x20, 255]) && !has(&small, [0x60, 0xc0, 0x20, 255]), "the icon");
        assert_eq!((full.px[0][3], full.px[(full.w * 20 + 4) as usize][3]), (0, BACK), "round corner, see-through back");
        let (held, still) = draw(step.clone(), true, false);
        assert!(still.finish.is_some() && held.px.iter().all(|p| p[3] > 0), "clicks stay on it");
        let (bare, nothing) = draw(step, true, true);
        assert!(nothing.finish.is_none() && has(&bare, [0x60, 0xc0, 0x20, 255]));
        assert_eq!(bare.px[(bare.w * 20 + 4) as usize][3], 0, "no background");
        hear(&json!({ "t": "overlay", "asleep": true }));
        assert!(open());
        hear(&json!({ "t": "overlay", "view": null }));
        assert!(!open());
    }

    #[test]
    fn dresses_an_unlock_as_picked() {
        let u = Unlock { what: Item { name: "Smash TV".into(), ..Default::default() }, title: "Achievement unlocked".into(), count: "1 of 3".into() };
        let p = look::Popup { back: [10, 20, 30], text: [255; 3], title: [200, 0, 0], edge: [0, 255, 0], wide: 2, corner: 8, font: 0 };
        let drawn = unsafe { Picture::new(BIG_WIDTH, 9600, 400, Back::Popup(&p), |dc, n, px| paint_big(dc, n, &u, Some(&p), px)) }.unwrap();
        let at = |x: i32, y: i32| drawn.px[(y * drawn.w + x) as usize];
        assert_eq!((at(0, 0)[3], at(drawn.w / 2, 0), at(8, 20)), (0, [0, 255, 0, 255], [30, 20, 10, 255]), "its corner, edge and back");
    }

    #[test]
    fn knows_an_unlock() {
        let view = |name: &str, done| View { name: name.into(), done, total: 3, ..Default::default() };
        let got = |v: &View| View { got: Item { name: "Smash TV".into(), ..Default::default() }, ..v.clone() };
        let says = |a: &View, b: &View| Unlock::between(a, &got(b)).map(|u| (u.title, u.what.name, u.count));
        let said = |title: &str, count: &str| Some((title.to_string(), "Smash TV".to_string(), count.to_string()));
        assert_eq!(says(&view("Portal 2", 0), &view("Portal 2", 1)), said("Achievement unlocked", "1 of 3"));
        assert_eq!(says(&view("Portal 2", 0), &view("Portal 2", 2)), said("2 achievements unlocked", "2 of 3"));
        assert_eq!(says(&view("Portal 2", 2), &view("Portal 2", 3)), said("That's 100%!", "3 of 3"));
        assert_eq!(says(&view("Portal 2", 1), &view("Portal 2", 1)), None);
        assert_eq!(says(&view("Portal", 1), &view("Portal 2", 2)), None, "another game");
        assert_eq!(says(&got(&view("Portal 2", 1)), &view("Portal 2", 2)), None, "marked by hand");
    }
}
