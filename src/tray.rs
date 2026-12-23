// What you see: an icon beside the clock with a dot (green: sends data, yellow: connected, nothing to send, red: not connected)
// and a menu, and one small window beside it: the code to pair this PC, then what is sent, as it's sent.
// Drawn by Windows itself, no browser inside, in the look picked on the site (look.rs). It has no title bar: it moves from
// anywhere but its buttons.
use crate::link::{self, Ask, Status};
use crate::draw::{self, colour, rect, Canvas, Fill, Rgb};
use crate::look::{self, Corners, Look};
use crate::sent::{self, What};
use crate::win::{self, wide};
use crate::settings::{self, ROWS, TABS};
use crate::{keep, keys, overlay, update};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{GlobalFree, COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Controls::{WM_MOUSELEAVE, DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "VidyagaemsHelper";
const TITLE: &str = concat!("Vidyagaems Helper ", env!("CARGO_PKG_VERSION"));
const SOURCE: &str = "https://github.com/DylanCa/vidyagaems-companion";
pub const ICON: u32 = WM_APP; // the mouse on our icon
const STATUS: u32 = WM_APP + 1; // another status
/// From a second start of the program: show yourself
pub const SHOW: u32 = WM_APP + 2;
const CF_UNICODETEXT: u32 = 13;

// Not 1 and 2: Windows sends those for Enter and Esc
const ESC: usize = 2;
const TAB: usize = 3; // and the next ones, as in settings::TABS
const GEAR: usize = 8;
const BACK_TO: usize = 9;
const OPEN: usize = 10;
pub const UNPAIR: usize = 11;
const SITE: usize = 12;
const RAW: usize = 13;
const CODE_AT: usize = 14;
pub const STARTS: usize = 15;
const QUIT: usize = 16;
const COPY: usize = 17;
const SETTINGS: usize = 18;
pub const SENDS: usize = 19;
pub const UPDATES: usize = 20;
const CHECK: usize = 23;
const OVERLAY_OPEN: usize = 21; // or close
const OVERLAY_DONE: usize = 27;
const OVERLAY_SKIP: usize = 28;
pub const OVERLAY_KEYS: usize = 29;
pub const FRIENDS: usize = 40;
pub const RECAPS: usize = 41;
pub const OPENS: usize = 50; // and the next ones, as in keep::OPENS
pub const OVERLAY_THROUGH: usize = 22;
pub const OVERLAY_BARE: usize = 24;
pub const OVERLAY_SOUND: usize = 25;
pub const OVERLAY_BIG: usize = 26;
pub const OVERLAY_SIZE: usize = 30; // and the next ones, as in keep::SIZES
pub const LISTS: usize = 200; // and the next ones: what opens a list on the settings page

/// The window, before the screen's scale
const WIDTH: i32 = 380;
const HEIGHT_CODE: i32 = 268;
const HEIGHT: i32 = 504;
const LINES: usize = 5;
/// From the edges of the screen, when it opens beside the clock
const GAP: i32 = 12;

/// Set by the connection's thread, read by the window's
static NOW: Mutex<Status> = Mutex::new(Status::Connecting);
fn now() -> Status {
    NOW.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

struct App {
    asks: Sender<Ask>,
    checks: Sender<()>,
    fonts: [HFONT; 6], // TEXT, BOLD, SMALL, BUTTON, CODE, TITLE_FONT
    code: HWND,
    text: HWND,
    buttons: [HWND; BUTTONS.len()],
    tabs: [HWND; TABS.len()],
    rows: [HWND; ROWS.len()],
    icons: [HICON; 2],
    taskbar: u32, // said when Explorer starts again: the icon is gone then
}
const TEXT: usize = 0;
const BOLD: usize = 1;
const SMALL: usize = 2;
const BUTTON: usize = 3;
const CODE: usize = 4;
const TITLE_FONT: usize = 5;
#[derive(Debug, Clone, Copy, PartialEq)]
enum Page {
    /// Not paired: the code
    Code,
    Main,
    Settings,
}
use Page::*;
/// Its number, what it says, on which pages, where
const BUTTONS: [(usize, &str, &[Page], [i32; 4]); 10] = [
    (SETTINGS, "Open the site", &[Code], [14, 184, 171, 34]),
    (COPY, "Copy the code", &[Code], [195, 184, 171, 34]),
    (SENDS, "Send data", &[Main], [20, 380, 340, 36]),
    (SETTINGS, "Manage PCs on the site", &[Main], [14, 430, 171, 34]),
    (RAW, "See all it can send", &[Main], [195, 430, 171, 34]),
    (CHECK, "", &[Code, Settings], [14, 230, 352, 28]), // update.rs says what
    (CHECK, "", &[Main, Settings], [14, 468, 352, 28]),
    (BACK_TO, "Back", &[Settings], [12, 13, 28, 28]),
    (GEAR, "Settings", &[Code, Main], [306, 13, 28, 28]),
    (ESC, "Close", &[Code, Main, Settings], [338, 13, 28, 28]),
];
/// How high a row of the settings page is
const ROW: i32 = 38;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static BACK: RefCell<Option<Drawn>> = const { RefCell::new(None) };
    /// The look's fonts, as layout made them
    static WRITTEN: Cell<[usize; 2]> = const { Cell::new([0; 2]) };
    /// The tab of the settings page, while that one is open
    static TAB_ON: Cell<Option<usize>> = const { Cell::new(None) };
    /// The button under the mouse
    static HOVER: Cell<HWND> = const { Cell::new(null_mut()) };
    /// Someone moved it: it stays there until the helper stops
    static MOVED: Cell<bool> = const { Cell::new(false) };
    /// When another window was clicked last: a click on our icon does that too
    static LEFT: Cell<Option<Instant>> = const { Cell::new(None) };
}
/// Kept, as the background takes the longest to draw
struct Drawn {
    look: Look,
    dpi: i32,
    /// Only the background, then everything but the buttons
    back: Canvas,
    all: Canvas,
}

unsafe fn scale(hwnd: HWND) -> impl Fn(i32) -> i32 {
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    move |n| n * dpi / 96
}
fn paired() -> bool {
    !matches!(now(), Status::Code(_)) && keep::key().is_some()
}

fn page() -> Page {
    if TAB_ON.get().is_some() { Settings } else if paired() { Main } else { Code }
}
/// Where the first row is: under the tabs, which are for a paired PC
fn row_at() -> i32 {
    if paired() { 104 } else { 62 }
}
/// The tab, and its rows
fn tab() -> (usize, Vec<&'static settings::Row>) {
    let on = TAB_ON.get().filter(|_| paired()).unwrap_or(0);
    (on, ROWS.iter().filter_map(|r| settings::find(r.id)).filter(|r| r.tab == on && (paired() || settings::works(r.id, false))).collect())
}

/// Makes the window (hidden) and the icon
pub fn start(asks: Sender<Ask>, checks: Sender<()>) -> isize {
    unsafe {
        let (class, title, inst) = (wide(CLASS), wide(TITLE), GetModuleHandleW(null()));
        let wc = WNDCLASSW { lpfnWndProc: Some(window), hInstance: inst, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        // Like what opens beside the clock in Windows itself: no title bar, and not in the taskbar
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), title.as_ptr(), WS_POPUP | WS_SYSMENU | WS_CLIPCHILDREN, 0, 0, 0, 0, null_mut(), null_mut(), inst, null());
        let child = |class: &str, style: u32, id: usize, label: &str| CreateWindowExW(0, wide(class).as_ptr(), wide(label).as_ptr(), WS_CHILD | style, 0, 0, 0, 0, hwnd, id as HMENU, inst, null());
        const OWN: u32 = 13; // SS_OWNERDRAW
        let app = App {
            asks,
            checks,
            fonts: [null_mut(); 6],
            text: child("STATIC", OWN, 0, ""),
            code: child("STATIC", OWN, 0, ""),
            buttons: BUTTONS.map(|(id, label, ..)| child("BUTTON", WS_TABSTOP | BS_OWNERDRAW as u32, id, label)),
            tabs: std::array::from_fn(|i| child("BUTTON", WS_TABSTOP | BS_OWNERDRAW as u32, TAB + i, TABS[i])),
            rows: ROWS.map(|r| child("BUTTON", WS_TABSTOP | BS_OWNERDRAW as u32, r.id, r.label)),
            icons: [null_mut(); 2],
            taskbar: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        };
        for b in app.buttons.into_iter().chain(app.tabs).chain(app.rows) {
            SetWindowSubclass(b, Some(hovered), 1, 0);
        }
        APP.set(Some(app));
        layout(hwnd);
        fit(hwnd);
        tray(hwnd, NIM_ADD);
        hwnd as isize
    }
}

/// Fonts and places, for the scale of the screen the window is on, and its look
unsafe fn layout(hwnd: HWND) {
    let (px, look) = (scale(hwnd), look::now());
    WRITTEN.set(look.fonts);
    let font = |size: i32, bold: bool| draw::font(look.fonts[1], px(size), bold);
    let title = draw::font(look.fonts[0], px(if look.fonts[0] == look.fonts[1] { 14 } else { 18 }), true); // the pixel font is small
    let new = [font(13, false), font(14, true), font(12, false), font(12, true), font(32, true), title];
    APP.with_borrow_mut(|a| {
        let Some(a) = a else { return };
        for f in std::mem::replace(&mut a.fonts, new) {
            DeleteObject(f);
        }
        MoveWindow(a.text, px(14), px(62), px(352), px(40), 1);
        MoveWindow(a.code, px(14), px(110), px(352), px(60), 1);
        for (h, (.., [x, y, w, hh])) in a.buttons.iter().zip(BUTTONS) {
            MoveWindow(*h, px(x), px(y), px(w), px(hh), 1);
        }
        let wide = 352 / TABS.len() as i32;
        for (i, h) in a.tabs.iter().enumerate() {
            MoveWindow(*h, px(14 + i as i32 * wide), px(58), px(wide), px(32), 1);
        }
    });
}
/// As high as what it shows, beside our icon unless someone moved it
unsafe fn fit(hwnd: HWND) {
    let px = scale(hwnd);
    let (w, h) = (px(WIDTH), px(if paired() { HEIGHT } else { HEIGHT_CODE }));
    let (mut is, mut icon) = (rect(0, 0, 0, 0), rect(0, 0, 0, 0));
    GetWindowRect(hwnd, &mut is);
    let known = Shell_NotifyIconGetRect(&NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: hwnd, uID: 1, guidItem: std::mem::zeroed() }, &mut icon) == 0;
    let moved = MOVED.get();
    let monitor = if moved { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) } else { MonitorFromPoint(POINT { x: icon.left, y: icon.top }, MONITOR_DEFAULTTOPRIMARY) };
    let mut m: MONITORINFO = std::mem::zeroed();
    m.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(monitor, &mut m);
    let (all, free, gap) = (m.rcMonitor, m.rcWork, if moved { 0 } else { px(GAP) });
    let (x, y) = if moved {
        (is.left, is.top)
    } else if known {
        // The taskbar can also be on top
        ((icon.left + icon.right - w) / 2, if icon.top < (all.top + all.bottom) / 2 { free.top } else { free.bottom })
    } else {
        (free.right, free.bottom)
    };
    let (x, y) = (x.min(free.right - w - gap).max(free.left + gap), y.min(free.bottom - h - gap).max(free.top + gap));
    if (is.left, is.top, is.right - is.left, is.bottom - is.top) != (x, y, w, h) {
        SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    corners(hwnd, w, h);
}
/// Round where Windows does it (11), else cut out by us
unsafe fn corners(hwnd: HWND, w: i32, h: i32) {
    let (px, look) = (scale(hwnd), look::now());
    let sharp = look.corners == Corners::Sharp;
    let how = if sharp { DWMWCP_DONOTROUND } else { DWMWCP_ROUND };
    if DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&raw const how).cast(), 4) == 0 {
        let edge = colour(look.line);
        DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, (&raw const edge).cast(), 4);
    } else {
        let r = px(if sharp { 0 } else { 16 });
        SetWindowRgn(hwnd, CreateRoundRectRgn(0, 0, w + 1, h + 1, r, r), 1); // Windows keeps it
    }
}

/// Until Quit
pub fn wait(hwnd: isize) {
    unsafe {
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(hwnd as HWND, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}

/// From the connection's thread
pub fn show(hwnd: isize, status: Status) {
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = status;
    unsafe { PostMessageW(hwnd as HWND, STATUS, 0, 0) };
}

/// From the updates' thread: its button says something else
pub fn changed(hwnd: isize) {
    unsafe { PostMessageW(hwnd as HWND, STATUS, 0, 0) };
}
pub fn quit(hwnd: isize) {
    unsafe { PostMessageW(hwnd as HWND, WM_COMMAND, QUIT, 0) };
}

pub fn visible(hwnd: isize) -> bool {
    unsafe { IsWindowVisible(hwnd as HWND) != 0 }
}

fn line() -> &'static str {
    match now() {
        Status::Connecting => "Connecting…",
        Status::Code(_) => "Not paired yet",
        Status::Sending => "Sending data",
        Status::Idle => "Connected, nothing to send",
        Status::NoSteam => "Connected, waiting for Steam",
        Status::Paused => "Connected, sending is off",
        Status::OtherAccount => "Connected, Steam has another account",
        Status::Offline => "Not connected. Trying again soon",
    }
}
fn dot(look: &Look) -> Rgb {
    match now() {
        Status::Sending => look.green(),
        Status::Idle | Status::NoSteam | Status::Paused | Status::OtherAccount => look.yellow(),
        Status::Connecting | Status::Code(_) | Status::Offline => look.red(),
    }
}
/// On our icon, whatever the look
fn icon_dot() -> COLORREF {
    match now() {
        Status::Sending => draw::GREEN,
        Status::Idle | Status::NoSteam | Status::Paused | Status::OtherAccount => draw::YELLOW,
        Status::Connecting | Status::Code(_) | Status::Offline => draw::RED,
    }
}

unsafe fn tray(hwnd: HWND, what: NOTIFY_ICON_MESSAGE) {
    let mut n: NOTIFYICONDATAW = std::mem::zeroed();
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = hwnd;
    n.uID = 1;
    n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    n.uCallbackMessage = ICON;
    let made = [SM_CXSMICON, SM_CXICON].map(|s| draw::icon(GetSystemMetrics(s), icon_dot()));
    n.hIcon = made[0];
    let tip = wide(&format!("{TITLE}: {}", line()));
    n.szTip[..tip.len()].copy_from_slice(&tip);
    Shell_NotifyIconW(what, &n);
    SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, made[0] as LPARAM);
    SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, made[1] as LPARAM);
    let old = APP.with_borrow_mut(|a| a.as_mut().map(|a| std::mem::replace(&mut a.icons, made)));
    for i in old.into_iter().flatten().filter(|i| !i.is_null()) {
        DestroyIcon(i);
    }
}

/// The window, as things are now
unsafe fn update(hwnd: HWND) {
    let (text, code) = match now() {
        Status::Code(Some(c)) => ("To pair this PC, type this code on the site,\nin Settings › Account:", c),
        Status::Code(None) | Status::Connecting => ("Getting a code…", String::new()),
        _ => ("Can't reach the site. Trying again soon.", String::new()),
    };
    let page = page();
    let Some((texts, buttons, tabs, all)) = APP.with_borrow(|a| a.as_ref().map(|a| ([a.text, a.code], a.buttons, a.tabs, a.rows))) else { return };
    let visible = |h: HWND, yes: bool| ShowWindow(h, if yes { SW_SHOWNA } else { SW_HIDE });
    SetWindowTextW(texts[0], wide(text).as_ptr());
    SetWindowTextW(texts[1], wide(&code).as_ptr());
    for h in texts {
        visible(h, page == Code);
    }
    for (h, (id, _, pages, _)) in buttons.into_iter().zip(BUTTONS) {
        if id == CHECK {
            SetWindowTextW(h, wide(update::says()).as_ptr());
        }
        let here = pages.contains(&page) && (id != CHECK || pages.contains(&Main) == paired()); // there are two of that one
        visible(h, here && (![SETTINGS, COPY].contains(&id) || page == Main || !code.is_empty()));
    }
    for h in tabs {
        visible(h, page == Settings && paired());
    }
    let (px, rows) = (scale(hwnd), tab().1);
    for (h, r) in all.into_iter().zip(&ROWS) {
        let at = rows.iter().position(|o| o.id == r.id);
        if let Some(i) = at {
            MoveWindow(h, px(20), px(row_at() + i as i32 * ROW), px(340), px(ROW), 0);
        }
        visible(h, page == Settings && at.is_some());
        EnableWindow(h, settings::works(r.id, paired()) as i32);
    }
    // For screen readers: a row says what it's set to
    for h in buttons.into_iter().chain(all) {
        if let Some(r) = settings::find(GetDlgCtrlID(h) as usize) {
            let on = match r.what {
                settings::What::Switch(on) => if on() { "on".into() } else { "off".into() },
                _ => r.value(),
            };
            SetWindowTextW(h, wide(&format!("{}: {on}", r.label)).as_ptr());
        }
    }
    if WRITTEN.get() != look::now().fonts {
        layout(hwnd);
    }
    fit(hwnd);
    render(hwnd);
    RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
}

fn fonts() -> [HFONT; 6] {
    APP.with_borrow(|a| a.as_ref().map(|a| a.fonts)).unwrap_or([null_mut(); 6])
}

/// Draws everything but the buttons, which take what's under them from it
unsafe fn render(hwnd: HWND) {
    let (look, dpi) = (look::now(), GetDpiForWindow(hwnd).max(96) as i32);
    let mut r = rect(0, 0, 0, 0);
    GetClientRect(hwnd, &mut r);
    let kept = BACK.take().filter(|b| b.look == look && b.dpi == dpi && (b.back.w, b.back.h) == (r.right, r.bottom));
    let back = kept.map(|b| b.back).or_else(|| {
        let mut c = Canvas::new(r.right, r.bottom)?;
        look::background(&mut c, &look, dpi as f32 / 96.0);
        Some(c)
    });
    let Some((back, mut all)) = back.and_then(|b| Some((b.part(r)?, b))) else { return };
    paint(&mut all, &look, &scale(hwnd));
    BACK.set(Some(Drawn { look, dpi, back, all }));
}
unsafe fn paint(c: &mut Canvas, look: &Look, px: &dyn Fn(i32) -> i32) {
    let fonts = fonts();
    let at = |x, y, w, h| rect(px(x), px(y), px(w), px(h));
    let [text, muted] = [look.text, look.muted].map(colour);
    let dot = dot(look);
    let page = page();
    if page == Settings {
        draw::text(c.dc, fonts[TITLE_FONT], text, at(48, 13, 280, 28), DT_LEFT, "Settings");
        let rows = tab().1.len() as i32;
        look.card(c, at(14, row_at() - 4, 352, rows * ROW + 8), px);
        for i in 1..rows {
            c.round(rect(px(28), px(row_at() + i * ROW), px(324), px(1).max(1)), 0.0, Fill::solid(look.line));
        }
        if paired() {
            c.round(at(14, 58, 352, 32), px(look.ctl()) as f32, Fill { colour: look.text, top: 0.07, low: 0.07 });
        }
        return;
    }
    let icon = LoadImageW(GetModuleHandleW(null()), 1 as *const u16, IMAGE_ICON, px(30), px(30), 0);
    DrawIconEx(c.dc, px(14), px(12), icon, px(30), px(30), 0, null_mut(), DI_NORMAL);
    DestroyIcon(icon);
    draw::text(c.dc, fonts[TITLE_FONT], text, at(54, 9, 246, 20), DT_LEFT, "Vidyagaems Helper");
    c.round(at(54, 34, 8, 8), px(4) as f32, Fill::solid(dot));
    draw::text(c.dc, fonts[SMALL], muted, at(68, 29, 234, 18), DT_LEFT, line());
    if page == Code {
        look.card(c, at(14, 110, 352, 60), px);
        return;
    }
    sent::with(|s| {
        look.card(c, at(14, 58, 352, 72), px);
        draw::text(c.dc, fonts[SMALL], muted, at(28, 66, 324, 17), DT_LEFT, "Now playing");
        draw::text(c.dc, fonts[BOLD], if s.playing.is_some() { text } else { muted }, at(28, 84, if s.progress.is_some() { 236 } else { 324 }, 20), DT_LEFT, &s.playing.map(|a| s.name(a)).unwrap_or("No game".into()));
        if let Some((done, total)) = s.progress.filter(|p| p.1 > 0) {
            draw::text(c.dc, fonts[TEXT], muted, at(268, 84, 84, 20), DT_RIGHT, &format!("{done} of {total}"));
            c.round(at(28, 111, 324, 6), px(3) as f32, Fill::solid(look.track));
            c.round(at(28, 111, (324 * done.min(total) / total) as i32, 6), px(3) as f32, Fill::solid(look.accent));
        }
        let none = || "–".to_string();
        let tiles = [("Games", s.totals.map(|t| sent::thousands(t.0 as u64))), ("Played", s.totals.map(|t| sent::hours(t.1))), ("Last 2 weeks", s.totals.map(|t| sent::hours(t.2)))];
        for (i, (name, v)) in tiles.into_iter().enumerate() {
            let x = 14 + i as i32 * 121;
            look.card(c, at(x, 140, 110, 54), px);
            draw::text(c.dc, fonts[BOLD], text, at(x + 12, 148, 90, 20), DT_LEFT, &v.unwrap_or_else(none));
            draw::text(c.dc, fonts[SMALL], muted, at(x + 12, 168, 94, 17), DT_LEFT, name);
        }
        look.card(c, at(14, 204, 352, 162), px);
        draw::text(c.dc, fonts[TITLE_FONT], text, at(28, 212, 324, 20), DT_LEFT, "Sent to the site");
        if s.lines.is_empty() {
            draw::text(c.dc, fonts[TEXT], muted, at(28, 236, 324, 24), DT_LEFT, "Nothing yet");
        }
        for (i, l) in s.lines.iter().take(LINES).enumerate() {
            let y = 236 + i as i32 * 24;
            let dot = match l.what {
                What::Playing(_) => look.green(),
                What::Stopped(_) => look.muted,
                What::Playtime(..) | What::Sessions(..) | What::Facts(_) => look.blue(),
                What::Changed(_) | What::Achievements(_) | What::Friends(_) => look.accent,
            };
            c.round(at(28, y + 9, 7, 7), px(4) as f32, Fill::solid(dot));
            let times = if l.times > 1 { format!("  ×{}", l.times) } else { String::new() };
            draw::text(c.dc, fonts[TEXT], text, at(44, y, 240, 24), DT_LEFT, &format!("{}{times}", s.say(&l.what)));
            draw::text(c.dc, fonts[SMALL], muted, at(284, y, 68, 24), DT_RIGHT, &l.at);
        }
    });
    look.card(c, at(14, 376, 352, 44), px);
}

/// A button, one of the switches, or the text with the code
unsafe fn button(hwnd: HWND, d: &DRAWITEMSTRUCT) {
    let (id, fonts, look, px) = (d.CtlID as usize, fonts(), look::now(), scale(hwnd));
    let mut on = d.rcItem; // where it is in the window
    MapWindowPoints(d.hwndItem, hwnd, (&raw mut on).cast(), 2);
    let Some(mut c) = BACK.with_borrow(|b| b.as_ref().and_then(|b| b.all.part(on))) else { return };
    let r = rect(0, 0, c.w, c.h);
    let inside = |x: i32, y: i32| RECT { left: x, top: y, right: r.right - x, bottom: r.bottom - y };
    let [text, muted] = [look.text, look.muted].map(colour);
    let (hover, pressed) = (HOVER.get() == d.hwndItem, d.itemState & ODS_SELECTED != 0);
    let focus = d.itemState & ODS_FOCUS != 0 && d.itemState & ODS_NOFOCUSRECT == 0;
    let round = px(look.ctl()) as f32;
    // Over any background: a little of the text's colour
    let veil = |much: f32| Fill { colour: look.text, top: much, low: much };
    let lit = if pressed { 0.16 } else if hover { 0.1 } else { 0.0 };
    let mut says = [0u16; 200];
    let n = GetWindowTextW(d.hwndItem, says.as_mut_ptr(), says.len() as i32);
    let says = String::from_utf16_lossy(&says[..n.max(0) as usize]);
    let label = BUTTONS.iter().find(|b| b.0 == id && b.2.contains(&page())).map_or("", |b| b.1);
    let row = settings::find(id);
    let off = d.itemState & ODS_DISABLED != 0;
    if let Some(r) = row {
        c.round(inside(0, px(1)), round, veil(lit / 2.0));
        draw::text(c.dc, fonts[TEXT], if off { muted } else { text }, inside(px(8), 0), DT_LEFT, r.label);
    }
    if let Some(settings::What::Switch(on)) = row.map(|r| &r.what) {
        let on = on();
        let (w, h) = (px(36), px(20));
        let (x, y) = (r.right - w - px(8), (r.bottom - h) / 2);
        let (back, front) = if on && !off { (look.accent, look.on_accent()) } else { (look.muted, look.bg) };
        let track = if look.corners == Corners::Sharp { px(2) } else { h / 2 } as f32;
        c.round(rect(x, y, w, h), track, Fill::solid(back));
        let knob = h - px(6);
        c.round(rect(if on { x + w - knob - px(3) } else { x + px(3) }, y + px(3), knob, knob), track, Fill::solid(front));
    } else if let Some(row) = row {
        draw::text(c.dc, fonts[TEXT], muted, RECT { left: px(16) + draw::width(c.dc, fonts[TEXT], row.label), top: 0, right: r.right - px(26), bottom: r.bottom }, DT_RIGHT, &row.value());
        let down = matches!(row.what, settings::What::List(..));
        c.arrow([(r.right - px(14)) as f32, r.bottom as f32 / 2.0], px(4) as f32, px(15) as f32 / 10.0, if down { [0.0, 1.0] } else { [1.0, 0.0] }, look.muted);
    } else {
        match id {
            0 if d.hwndItem == APP.with_borrow(|a| a.as_ref().map_or(null_mut(), |a| a.code)) => draw::text(c.dc, fonts[CODE], text, r, DT_CENTER, &says),
            0 => {
                draw::lines(c.dc, fonts[TEXT], text, r, 2, &says);
            }
            ESC | GEAR | BACK_TO => {
                c.round(r, round, veil(lit));
                let ink = if hover { look.text } else { look.muted };
                let (middle, wide) = ([r.right as f32 / 2.0, r.bottom as f32 / 2.0], px(15) as f32 / 10.0);
                match id {
                    GEAR => c.gear(px(8) as f32, ink),
                    BACK_TO => c.arrow(middle, px(5) as f32, wide, [-1.0, 0.0], ink),
                    _ => c.cross(px(5) as f32, wide, ink),
                }
            }
            _ if (TAB..TAB + TABS.len()).contains(&id) => {
                let on = TAB_ON.get() == Some(id - TAB);
                if on {
                    c.round(inside(px(3), px(3)), px((look.ctl() - 2).max(2)) as f32, Fill::solid(look.accent));
                }
                draw::text(c.dc, fonts[BUTTON], if on { colour(look.on_accent()) } else if hover { text } else { muted }, r, DT_CENTER, TABS[id - TAB]);
            }
            CHECK => {
                c.round(r, round, veil(lit / 2.0));
                draw::text(c.dc, fonts[SMALL], if hover { text } else { muted }, inside(px(6), 0), DT_CENTER, &format!("{} · {says}", env!("CARGO_PKG_VERSION")));
            }
            _ if id == SETTINGS && page() == Code => {
                c.round(r, round, Fill::solid(look.accent));
                c.round(r, round, Fill { colour: look.on_accent(), top: lit, low: lit });
                draw::text(c.dc, fonts[BUTTON], colour(look.on_accent()), r, DT_CENTER, label);
            }
            _ => {
                c.round(r, round, veil(0.07 + lit));
                c.ring(r, round, px(1) as f32, look.text, 0.1);
                draw::text(c.dc, fonts[SMALL], text, inside(px(4), 0), DT_CENTER, label);
            }
        }
    }
    if focus {
        c.ring(r, round, px(2) as f32, look.accent, 1.0);
    }
    BitBlt(d.hDC, d.rcItem.left, d.rcItem.top, c.w, c.h, c.dc, 0, 0, SRCCOPY);
}

/// Before the button itself: lights up under the mouse
unsafe extern "system" fn hovered(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    match msg {
        WM_MOUSEMOVE if HOVER.get() != hwnd => {
            HOVER.set(hwnd);
            TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 });
            InvalidateRect(hwnd, null(), 0);
        }
        WM_MOUSELEAVE => {
            if HOVER.get() == hwnd {
                HOVER.set(null_mut());
            }
            InvalidateRect(hwnd, null(), 0);
        }
        WM_ERASEBKGND => return 1,
        _ => {}
    }
    DefSubclassProc(hwnd, msg, w, l)
}

fn ask(what: Ask) {
    APP.with_borrow(|a| {
        if let Some(a) = a {
            let _ = a.asks.send(what);
        }
    });
}

unsafe fn open_window(hwnd: HWND) {
    if now() == Status::Code(None) {
        ask(Ask::Pair);
    }
    if IsWindowVisible(hwnd) == 0 {
        TAB_ON.set(None);
    }
    update(hwnd);
    ShowWindow(hwnd, SW_SHOWNORMAL);
    SetTimer(hwnd, 1, 500, None); // while it shows: what is new
    SetForegroundWindow(hwnd);
}

unsafe fn open(what: &str) {
    ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(what).as_ptr(), null(), null(), SW_SHOWNORMAL);
}

/// From any thread: a page of the site
pub fn browse(url: &str) {
    unsafe { open(url) };
}

unsafe fn copy(hwnd: HWND, text: &str) {
    let text = wide(text);
    if OpenClipboard(hwnd) == 0 {
        return;
    }
    EmptyClipboard();
    let mem = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
    let to = GlobalLock(mem) as *mut u16;
    if !to.is_null() {
        std::ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
        GlobalUnlock(mem);
        if SetClipboardData(CF_UNICODETEXT, mem).is_null() {
            GlobalFree(mem);
        }
    }
    CloseClipboard();
}

unsafe fn menu(hwnd: HWND) {
    let m = CreatePopupMenu();
    let add = |flags: u32, id: usize, label: &str| AppendMenuW(m, flags, id, wide(label).as_ptr());
    let paired = paired();
    let tick = |on: bool| if on { MF_CHECKED } else { MF_STRING };
    add(MF_GRAYED, 0, line());
    add(MF_SEPARATOR, 0, "");
    add(MF_STRING, SITE, "Open Vidyagaems");
    add(MF_STRING, OPEN, if paired { "See what it sends" } else { "Pair this PC…" });
    add(MF_SEPARATOR, 0, "");
    if paired {
        add(tick(keep::sends()), SENDS, "Send data");
        add(tick(keep::friends()), FRIENDS, "Send friends' activity");
    }
    add(tick(win::starts_with_windows()), STARTS, "Start with Windows");
    add(tick(keep::updates()), UPDATES, "Update by itself");
    add(MF_STRING, CHECK, "Check for updates");
    if paired {
        let (o, sub) = (keep::overlay(), CreatePopupMenu()); // goes with the menu
        let into = |flags: u32, id: usize, label: &str| AppendMenuW(sub, flags, id, wide(label).as_ptr());
        let open = overlay::open();
        let with_key = |label: &str, key: usize| format!("{label}\t{}", keys::name(key));
        into(MF_STRING, OVERLAY_OPEN, &with_key(if open { "Close" } else { "Show" }, keys::SHOW));
        let on = if open { MF_STRING } else { MF_GRAYED };
        into(on, OVERLAY_DONE, &with_key("Mark what's at the top as done", keys::DONE));
        into(on, OVERLAY_SKIP, &with_key("Skip what's at the top", keys::SKIP));
        into(MF_STRING, OVERLAY_KEYS, "Shortcuts…");
        into(MF_SEPARATOR, 0, "");
        into(tick(o.bare), OVERLAY_BARE, "Straight on the game, no window");
        into(if o.bare { MF_CHECKED | MF_GRAYED } else { tick(o.through) }, OVERLAY_THROUGH, "Let clicks through to the game");
        into(MF_SEPARATOR, 0, "");
        into(tick(!o.quiet), OVERLAY_SOUND, "Sound when you unlock something");
        into(tick(!o.small), OVERLAY_BIG, "Show unlocks big");
        into(MF_SEPARATOR, 0, "");
        for (i, (size, name)) in keep::SIZES.iter().enumerate() {
            into(tick(o.size == *size), OVERLAY_SIZE + i, name);
        }
        add(MF_POPUP, sub as usize, "Overlay");
        let starts = CreatePopupMenu();
        for (i, (what, name)) in keep::OPENS.iter().enumerate() {
            AppendMenuW(starts, tick(keep::opens() == *what), OPENS + i, wide(name).as_ptr());
        }
        add(MF_POPUP, starts as usize, "When a game with a guide starts");
        add(tick(keep::recaps()), RECAPS, "Recap when a game closes");
        add(MF_STRING, UNPAIR, "Unpair this PC");
    }
    add(MF_SEPARATOR, 0, "");
    add(MF_STRING, RAW, "Everything it can send, as text");
    add(MF_STRING, CODE_AT, "Source code");
    add(MF_SEPARATOR, 0, "");
    add(MF_STRING, QUIT, "Quit");
    let mut at = POINT { x: 0, y: 0 };
    GetCursorPos(&mut at);
    SetForegroundWindow(hwnd); // else it stays open when you click elsewhere
    TrackPopupMenu(m, TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, null());
    DestroyMenu(m);
}

/// The choices of a row of the settings page, under it
unsafe fn list(hwnd: HWND, row: HWND, all: &[(usize, &str)], on: Option<usize>) {
    let m = CreatePopupMenu();
    for (id, label) in all {
        AppendMenuW(m, if on == Some(*id) { MF_CHECKED } else { MF_STRING }, *id, wide(label).as_ptr());
    }
    let mut r = rect(0, 0, 0, 0);
    GetWindowRect(row, &mut r);
    TrackPopupMenu(m, TPM_RIGHTALIGN, r.right, r.bottom, 0, hwnd, null());
    DestroyMenu(m);
}

unsafe fn chosen(hwnd: HWND, id: usize) {
    match id {
        ESC => {
            ShowWindow(hwnd, SW_HIDE);
        }
        GEAR | BACK_TO => {
            TAB_ON.set((id == GEAR).then_some(0));
            update(hwnd);
        }
        _ if (TAB..TAB + TABS.len()).contains(&id) => {
            TAB_ON.set(Some(id - TAB));
            update(hwnd);
        }
        OPEN => open_window(hwnd),
        UNPAIR => {
            TAB_ON.set(None); // the next thing to see is a code
            ask(Ask::Unpair);
            if IsWindowVisible(hwnd) != 0 {
                ask(Ask::Pair);
            }
        }
        SITE => open(&link::site()),
        SETTINGS => open(&format!("{}/settings#helper", link::site())),
        COPY => {
            if let Status::Code(Some(c)) = now() {
                copy(hwnd, &c)
            }
        }
        RAW => {
            let file = std::env::temp_dir().join("vidyagaems-helper-sends.txt");
            if std::fs::write(&file, link::everything()).is_ok() {
                open(&file.to_string_lossy());
            }
        }
        CODE_AT => open(SOURCE),
        STARTS => {
            win::start_with_windows(!win::starts_with_windows());
            update(hwnd);
        }
        SENDS => {
            keep::send(!keep::sends()); // link.rs sees it within two seconds
            update(hwnd);
        }
        FRIENDS => {
            keep::set_friends(!keep::friends());
            update(hwnd);
        }
        RECAPS => {
            keep::set_recaps(!keep::recaps());
            update(hwnd);
        }
        OPENS.. => {
            keep::set_opens(keep::OPENS.get(id - OPENS).map_or(keep::Opens::Nothing, |o| o.0));
            update(hwnd);
        }
        UPDATES => {
            keep::update(!keep::updates());
            update(hwnd);
        }
        CHECK => {
            APP.with_borrow(|a| a.as_ref().map(|a| a.checks.send(())));
            open_window(hwnd); // it says how it goes
        }
        OVERLAY_OPEN => overlay::toggle(),
        OVERLAY_DONE => overlay::press("tick"),
        OVERLAY_SKIP => overlay::press("skip"),
        OVERLAY_KEYS => keys::open(hwnd),
        OVERLAY_THROUGH | OVERLAY_BARE | OVERLAY_SOUND | OVERLAY_BIG | OVERLAY_SIZE.. => {
            let mut o = keep::overlay();
            match id {
                OVERLAY_THROUGH => o.through = !o.through,
                OVERLAY_BARE => o.bare = !o.bare,
                OVERLAY_SOUND => o.quiet = !o.quiet,
                OVERLAY_BIG => o.small = !o.small,
                _ => o.size = keep::SIZES.get(id - OVERLAY_SIZE).map_or(o.size, |s| s.0),
            }
            keep::set_overlay(o);
            overlay::update();
            update(hwnd);
        }
        QUIT => {
            DestroyWindow(hwnd);
        }
        _ => {}
    }
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        ICON => match l as u32 {
            WM_RBUTTONUP => menu(hwnd),
            // It was in front until this click: the click closes it
            WM_LBUTTONUP if IsWindowVisible(hwnd) != 0 && (GetForegroundWindow() == hwnd || LEFT.get().is_some_and(|l| l.elapsed() < Duration::from_millis(500))) => {
                ShowWindow(hwnd, SW_HIDE);
            }
            WM_LBUTTONUP => open_window(hwnd),
            _ => {}
        },
        STATUS => {
            tray(hwnd, NIM_MODIFY);
            update(hwnd);
            keys::update(hwnd, paired());
        }
        WM_TIMER => {
            if IsWindowVisible(hwnd) == 0 {
                KillTimer(hwnd, 1);
            } else if paired() {
                render(hwnd);
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_PAINT => {
            let mut p: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut p);
            if BACK.with_borrow(|b| b.is_none()) {
                render(hwnd);
            }
            BACK.with_borrow(|b| b.as_ref().map(|b| BitBlt(dc, 0, 0, b.all.w, b.all.h, b.all.dc, 0, 0, SRCCOPY)));
            EndPaint(hwnd, &p);
        }
        WM_ERASEBKGND => return 1,
        WM_DRAWITEM => {
            button(hwnd, &*(l as *const DRAWITEMSTRUCT));
            return 1;
        }
        WM_DPICHANGED => {
            layout(hwnd);
            update(hwnd);
        }
        WM_ACTIVATE => LEFT.set((w & 0xffff == 0).then(Instant::now)),
        WM_NCHITTEST => return HTCAPTION as LRESULT, // the buttons get their own clicks
        WM_NCLBUTTONDBLCLK | WM_NCRBUTTONDOWN => {}
        WM_NCRBUTTONUP => menu(hwnd),
        WM_MOVING => MOVED.set(true),
        WM_SETTINGCHANGE => update(hwnd), // perhaps Windows went from dark to light
        SHOW => open_window(hwnd),
        overlay::CHANGED => {
            overlay::update();
            keys::update(hwnd, paired());
        }
        WM_HOTKEY => keys::pressed(w),
        WM_COMMAND => match settings::find(w & 0xffff).map(|r| &r.what) {
            Some(settings::What::List(all, on)) => list(hwnd, l as HWND, all, on()),
            _ => chosen(hwnd, w & 0xffff),
        },
        WM_CLOSE => {
            ShowWindow(hwnd, SW_HIDE);
        }
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            tray(hwnd, NIM_DELETE);
            PostQuitMessage(0);
        }
        _ => {
            if APP.with_borrow(|a| a.as_ref().is_some_and(|a| a.taskbar == msg)) {
                tray(hwnd, NIM_ADD);
            }
            return DefWindowProcW(hwnd, msg, w, l);
        }
    }
    0
}
