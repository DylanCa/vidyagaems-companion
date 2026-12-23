// What you see: an icon beside the clock with a dot (green: sends data, yellow: connected, nothing to send, red: not connected)
// and a menu, and one small window: the code to pair this PC, then what is sent, as it's sent.
// Drawn by Windows itself, no browser inside.
use crate::link::{self, Ask, Status};
use crate::draw::{self, rect};
use crate::sent::{self, What};
use crate::win::{self, wide};
use crate::{keep, keys, overlay, update};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{GlobalFree, COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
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
const OPEN: usize = 10;
const UNPAIR: usize = 11;
const SITE: usize = 12;
const RAW: usize = 13;
const CODE_AT: usize = 14;
const STARTS: usize = 15;
const QUIT: usize = 16;
const COPY: usize = 17;
const SETTINGS: usize = 18;
const SENDS: usize = 19;
const UPDATES: usize = 20;
const CHECK: usize = 23;
const OVERLAY_OPEN: usize = 21; // or close
const OVERLAY_DONE: usize = 27;
const OVERLAY_SKIP: usize = 28;
const OVERLAY_KEYS: usize = 29;
const OVERLAY_THROUGH: usize = 22;
const OVERLAY_BARE: usize = 24;
const OVERLAY_SOUND: usize = 25;
const OVERLAY_BIG: usize = 26;
const OVERLAY_SIZE: usize = 30; // and the next ones, as in keep::SIZES

/// The window, before the screen's scale
const WIDTH: i32 = 400;
const HEIGHT_CODE: i32 = 240;
const HEIGHT: i32 = 606;
const LINES: usize = 7;

/// Set by the connection's thread, read by the window's
static NOW: Mutex<Status> = Mutex::new(Status::Connecting);
fn now() -> Status {
    NOW.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

struct App {
    asks: Sender<Ask>,
    checks: Sender<()>,
    fonts: [HFONT; 5], // TEXT, BOLD, SMALL, TITLE, CODE
    code: HWND,
    text: HWND,
    buttons: [HWND; BUTTONS.len()], // BUTTONS
    icons: [HICON; 2],
    taskbar: u32, // said when Explorer starts again: the icon is gone then
}
const TEXT: usize = 0;
const BOLD: usize = 1;
const SMALL: usize = 2;
const TITLE_FONT: usize = 3;
const CODE: usize = 4;
/// Its number, what it says, does it go with the code; where
const BUTTONS: [(usize, &str, bool, [i32; 4]); 8] = [
    (SETTINGS, "Open Settings", true, [60, 146, 130, 32]),
    (COPY, "Copy the code", true, [210, 146, 130, 32]),
    (SENDS, "Send data", false, [16, 432, 368, 34]),
    (STARTS, "Start with Windows", false, [16, 470, 368, 34]),
    (SETTINGS, "Manage PCs on the site", false, [16, 518, 178, 32]),
    (RAW, "See everything it can send", false, [206, 518, 178, 32]),
    (CHECK, "", true, [60, 188, 280, 32]), // update.rs says what
    (CHECK, "", false, [16, 558, 368, 32]),
];
thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

unsafe fn scale(hwnd: HWND) -> impl Fn(i32) -> i32 {
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    move |n| n * dpi / 96
}
fn paired() -> bool {
    !matches!(now(), Status::Code(_)) && keep::key().is_some()
}

/// Makes the window (hidden) and the icon
pub fn start(asks: Sender<Ask>, checks: Sender<()>) -> isize {
    unsafe {
        let (class, title, inst) = (wide(CLASS), wide(TITLE), GetModuleHandleW(null()));
        let wc = WNDCLASSW { lpfnWndProc: Some(window), hInstance: inst, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, 0, 0, null_mut(), null_mut(), inst, null());
        let dark = 1i32;
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const dark).cast(), 4);
        let child = |class: &str, style: u32, id: usize, label: &str| CreateWindowExW(0, wide(class).as_ptr(), wide(label).as_ptr(), WS_CHILD | style, 0, 0, 0, 0, hwnd, id as HMENU, inst, null());
        const CENTER: u32 = 1; // SS_CENTER
        let app = App {
            asks,
            checks,
            fonts: [null_mut(); 5],
            text: child("STATIC", CENTER, 0, ""),
            code: child("STATIC", CENTER, 0, ""),
            buttons: BUTTONS.map(|(id, label, ..)| child("BUTTON", WS_TABSTOP | BS_OWNERDRAW as u32, id, label)),
            icons: [null_mut(); 2],
            taskbar: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        };
        APP.set(Some(app));
        layout(hwnd);
        fit(hwnd);
        tray(hwnd, NIM_ADD);
        hwnd as isize
    }
}

/// Fonts and places, for the scale of the screen the window is on
unsafe fn layout(hwnd: HWND) {
    let px = scale(hwnd);
    let font = |size: i32, weight: i32| CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide("Segoe UI").as_ptr());
    APP.with_borrow_mut(|a| {
        let Some(a) = a else { return };
        let old = std::mem::replace(&mut a.fonts, [font(14, 400), font(14, 600), font(12, 400), font(18, 600), font(38, 600)]);
        SendMessageW(a.text, WM_SETFONT, a.fonts[TEXT] as WPARAM, 1);
        SendMessageW(a.code, WM_SETFONT, a.fonts[CODE] as WPARAM, 1);
        for f in old {
            DeleteObject(f);
        }
        MoveWindow(a.text, px(20), px(20), px(360), px(44), 1);
        MoveWindow(a.code, px(20), px(72), px(360), px(54), 1);
        for (h, (.., [x, y, w, hh])) in a.buttons.iter().zip(BUTTONS) {
            MoveWindow(*h, px(x), px(y), px(w), px(hh), 1);
        }
    });
}
/// As high as what it shows
unsafe fn fit(hwnd: HWND) {
    let px = scale(hwnd);
    let mut size = rect(0, 0, px(WIDTH), px(if paired() { HEIGHT } else { HEIGHT_CODE }));
    AdjustWindowRectExForDpi(&mut size, GetWindowLongW(hwnd, GWL_STYLE) as u32, 0, 0, GetDpiForWindow(hwnd));
    let (w, h) = (size.right - size.left, size.bottom - size.top);
    let mut is = rect(0, 0, 0, 0);
    GetWindowRect(hwnd, &mut is);
    if (is.right - is.left, is.bottom - is.top) == (w, h) {
        return;
    }
    // Grown over the bottom of the screen: moved up
    let mut m: MONITORINFO = std::mem::zeroed();
    m.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut m);
    let (x, y) = (is.left.min(m.rcWork.right - w).max(m.rcWork.left), is.top.min(m.rcWork.bottom - h).max(m.rcWork.top));
    SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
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
fn dot() -> COLORREF {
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
    let made = [SM_CXSMICON, SM_CXICON].map(|s| draw::icon(GetSystemMetrics(s), dot()));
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
    let paired = paired();
    let (texts, buttons) = APP.with_borrow(|a| a.as_ref().map(|a| ([a.text, a.code], a.buttons))).unwrap_or(([null_mut(); 2], [null_mut(); BUTTONS.len()]));
    SetWindowTextW(texts[0], wide(text).as_ptr());
    SetWindowTextW(texts[1], wide(&code).as_ptr());
    for h in texts {
        ShowWindow(h, if paired { SW_HIDE } else { SW_SHOW });
    }
    for (h, (id, _, with_code, _)) in buttons.into_iter().zip(BUTTONS) {
        if id == CHECK {
            SetWindowTextW(h, wide(update::says()).as_ptr());
        }
        ShowWindow(h, if with_code != paired && (paired || id == CHECK || !code.is_empty()) { SW_SHOW } else { SW_HIDE });
    }
    // For screen readers: a switch says what it's set to
    for (h, name, on) in [(buttons[2], "Send data", keep::sends()), (buttons[3], "Start with Windows", win::starts_with_windows())] {
        SetWindowTextW(h, wide(&format!("{name}: {}", if on { "on" } else { "off" })).as_ptr());
    }
    fit(hwnd);
    RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
}

fn fonts() -> [HFONT; 5] {
    APP.with_borrow(|a| a.as_ref().map(|a| a.fonts)).unwrap_or([null_mut(); 5])
}

/// Everything but the buttons
unsafe fn paint(hwnd: HWND, dc: HDC) {
    let (px, fonts) = (scale(hwnd), fonts());
    let at = |x, y, w, h| rect(px(x), px(y), px(w), px(h));
    let back = CreateSolidBrush(draw::BG);
    FillRect(dc, &at(0, 0, WIDTH, HEIGHT), back);
    DeleteObject(back);
    if !paired() {
        return;
    }
    draw::round(dc, at(18, 21, 12, 12), px(6), dot(), draw::BG);
    draw::text(dc, fonts[TITLE_FONT], draw::TEXT, at(40, 12, 344, 30), DT_LEFT, line());
    sent::with(|s| {
        draw::round(dc, at(16, 52, 368, 70), px(10), draw::CARD, draw::BG);
        draw::text(dc, fonts[SMALL], draw::MUTED, at(30, 60, 340, 16), DT_LEFT, "Now playing");
        draw::text(dc, fonts[BOLD], if s.playing.is_some() { draw::TEXT } else { draw::MUTED }, at(30, 77, if s.progress.is_some() { 230 } else { 340 }, 20), DT_LEFT, &s.playing.map(|a| s.name(a)).unwrap_or("No game".into()));
        if let Some((done, total)) = s.progress.filter(|p| p.1 > 0) {
            draw::text(dc, fonts[TEXT], draw::TEXT, at(264, 77, 106, 20), DT_RIGHT, &format!("{done} of {total}"));
            draw::round(dc, at(30, 103, 340, 6), px(3), draw::LINE, draw::CARD);
            draw::round(dc, at(30, 103, (340 * done.min(total) / total) as i32, 6), px(3), draw::GREEN, draw::CARD);
        }
        let none = || "–".to_string();
        let tiles = [("Games", s.totals.map(|t| sent::thousands(t.0 as u64))), ("Played", s.totals.map(|t| sent::hours(t.1))), ("Last two weeks", s.totals.map(|t| sent::hours(t.2)))];
        for (i, (name, v)) in tiles.into_iter().enumerate() {
            let x = 16 + i as i32 * 126;
            draw::round(dc, at(x, 132, 116, 56), px(10), draw::CARD, draw::BG);
            draw::text(dc, fonts[SMALL], draw::MUTED, at(x + 12, 139, 96, 16), DT_LEFT, name);
            draw::text(dc, fonts[BOLD], draw::TEXT, at(x + 12, 158, 96, 20), DT_LEFT, &v.unwrap_or_else(none));
        }
        draw::text(dc, fonts[BOLD], draw::TEXT, at(16, 200, 368, 20), DT_LEFT, "Sent to the site");
        if s.lines.is_empty() {
            draw::text(dc, fonts[TEXT], draw::MUTED, at(16, 226, 368, 24), DT_LEFT, "Nothing yet");
        }
        for (i, l) in s.lines.iter().take(LINES).enumerate() {
            let y = 224 + i as i32 * 28;
            let colour = match l.what {
                What::Playing(_) => draw::GREEN,
                What::Stopped(_) => draw::MUTED,
                What::Playtime(..) => draw::BLUE,
                What::Changed(_) | What::Achievements(_) => draw::ACCENT,
            };
            draw::round(dc, at(20, y + 10, 8, 8), px(4), colour, draw::BG);
            let times = if l.times > 1 { format!("  ×{}", l.times) } else { String::new() };
            draw::text(dc, fonts[TEXT], draw::TEXT, at(38, y, 270, 28), DT_LEFT, &format!("{}{times}", s.say(&l.what)));
            draw::text(dc, fonts[SMALL], draw::MUTED, at(312, y, 72, 28), DT_RIGHT, &l.at);
        }
    });
}

/// A button, or one of the two switches
unsafe fn button(d: &DRAWITEMSTRUCT) {
    let (id, fonts, r, dc) = (d.CtlID as usize, fonts(), d.rcItem, d.hDC);
    let dpi = GetDpiForWindow(d.hwndItem).max(96) as i32;
    let px = |n: i32| n * dpi / 96;
    let back = CreateSolidBrush(draw::BG);
    FillRect(dc, &r, back);
    DeleteObject(back);
    let focus = d.itemState & ODS_FOCUS != 0 && d.itemState & ODS_NOFOCUSRECT == 0;
    let inside = RECT { left: r.left + px(1), top: r.top + px(1), right: r.right - px(1), bottom: r.bottom - px(1) };
    let on = match id {
        SENDS => Some(("Send data", keep::sends())),
        STARTS => Some(("Start with Windows", win::starts_with_windows())),
        _ => None,
    };
    if let Some((label, on)) = on {
        if focus {
            draw::round(dc, r, px(8), draw::LINE, draw::BG);
        }
        let under = if focus { draw::LINE } else { draw::BG };
        draw::text(dc, fonts[TEXT], draw::TEXT, RECT { left: r.left + px(6), ..r }, DT_LEFT, label);
        let (w, h) = (px(36), px(20));
        let (x, y) = (r.right - w - px(6), (r.top + r.bottom - h) / 2);
        let track = if on { draw::ACCENT } else { draw::MUTED };
        draw::round(dc, rect(x, y, w, h), h / 2, track, under);
        let knob = h - px(6);
        draw::round(dc, rect(if on { x + w - knob - px(3) } else { x + px(3) }, y + px(3), knob, knob), knob / 2, draw::BG, track);
        return;
    }
    let label = if id == CHECK { update::says() } else { BUTTONS.iter().filter(|b| b.0 == id).find(|b| b.2 != paired()).map_or("", |b| b.1) };
    draw::round(dc, r, px(8), if focus { draw::ACCENT } else { draw::LINE }, draw::BG);
    draw::round(dc, inside, px(7), if d.itemState & ODS_SELECTED != 0 { draw::LINE } else { draw::CARD }, if focus { draw::ACCENT } else { draw::LINE });
    draw::text(dc, fonts[SMALL], draw::TEXT, inside, DT_CENTER, label);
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
    update(hwnd);
    ShowWindow(hwnd, SW_SHOWNORMAL);
    SetTimer(hwnd, 1, 500, None); // while it shows: what is new
    SetForegroundWindow(hwnd);
}

unsafe fn open(what: &str) {
    ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(what).as_ptr(), null(), null(), SW_SHOWNORMAL);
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

unsafe fn chosen(hwnd: HWND, id: usize) {
    match id {
        ESC => {
            ShowWindow(hwnd, SW_HIDE);
        }
        OPEN => open_window(hwnd),
        UNPAIR => ask(Ask::Unpair),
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
        UPDATES => keep::update(!keep::updates()),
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
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_PAINT => {
            let mut p: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut p);
            let mut r = rect(0, 0, 0, 0);
            GetClientRect(hwnd, &mut r);
            let mem = CreateCompatibleDC(dc); // drawn aside first, so nothing flickers
            let bmp = CreateCompatibleBitmap(dc, r.right, r.bottom);
            let old = SelectObject(mem, bmp);
            paint(hwnd, mem);
            BitBlt(dc, 0, 0, r.right, r.bottom, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            EndPaint(hwnd, &p);
        }
        WM_ERASEBKGND => return 1,
        WM_DRAWITEM => {
            button(&*(l as *const DRAWITEMSTRUCT));
            return 1;
        }
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            SetWindowPos(hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            layout(hwnd);
            update(hwnd);
        }
        SHOW => open_window(hwnd),
        overlay::CHANGED => {
            overlay::update();
            keys::update(hwnd, paired());
        }
        WM_HOTKEY => keys::pressed(w),
        WM_COMMAND => chosen(hwnd, w & 0xffff),
        WM_CTLCOLORSTATIC => {
            SetTextColor(w as HDC, draw::TEXT);
            SetBkColor(w as HDC, draw::BG);
            SetDCBrushColor(w as HDC, draw::BG);
            return GetStockObject(DC_BRUSH) as LRESULT;
        }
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
