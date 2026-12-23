// What you see: an icon beside the clock with a dot (green: sends data, yellow: connected, nothing to send, red: not connected)
// with a small menu, and one small window beside it: the code to pair this PC, then what is sent, as it's sent.
// Drawn by Windows itself, no browser inside, in the look picked on the site (look.rs). It has no title bar: it moves from
// anywhere but its buttons.
use crate::link::{self, Ask, Status};
use crate::draw::{self, colour, rect, Canvas, Fill, Rgb};
use crate::look::{self, Corners, Look};
use crate::sent::{self, Line, What, KEPT};
use crate::win::{self, wide};
use crate::settings::{self, ROWS, TABS};
use crate::{details, keep, keys, overlay, update};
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
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "VidyagaemsHelper";
const TITLE: &str = concat!("Vidyagaems Helper ", env!("CARGO_PKG_VERSION"));
const SOURCE: &str = "https://github.com/DylanCa/vidyagaems-companion";
pub const ICON: u32 = WM_APP; // the mouse on our icon
const STATUS: u32 = WM_APP + 1; // another status
/// From a second start of the program: show yourself
pub const SHOW: u32 = WM_APP + 2;
const LEARNED: u32 = WM_APP + 4; // names for the details
const CF_UNICODETEXT: u32 = 13;

// Not 1 and 2: Windows sends those for Enter and Esc
const ESC: usize = 2;
const TAB: usize = 3; // and the next ones, as in settings::TABS
const GEAR: usize = 8;
const BACK_TO: usize = 9;
const OPEN: usize = 10;
pub const UNPAIR: usize = 11;
pub const SITE: usize = 12;
pub const CODE_AT: usize = 14;
pub const STARTS: usize = 15;
const QUIT: usize = 16;
const COPY: usize = 17;
const SETTINGS: usize = 18;
pub const SENDS: usize = 19;
pub const UPDATES: usize = 20;
const CHECK: usize = 23;
const OVERLAY_OPEN: usize = 21; // or close
pub const KINDS: usize = 60; // and the next ones, as in keep::KINDS
pub const KEYS: usize = 80; // and the next ones, as in keys.rs
pub const OVERLAY_SETTINGS: usize = 40;
pub const RECAPS: usize = 41;
pub const OPENS: usize = 50; // and the next ones, as in keep::OPENS
pub const OVERLAY_THROUGH: usize = 22;
pub const OVERLAY_BARE: usize = 24;
pub const OVERLAY_SOUND: usize = 25;
pub const OVERLAY_BIG: usize = 26;
pub const OVERLAY_SIZE: usize = 30; // and the next ones, as in keep::SIZES
const LINE: usize = 100; // and the next ones: the lines of what was sent
pub const LISTS: usize = 200; // and the next ones: rows with a choice on the settings page

/// The window, before the screen's scale
const WIDTH: i32 = 380;
const HEIGHT_CODE: i32 = 308;
const HEIGHT: i32 = 504;
/// The details of a line: where they scroll, and where the scroll bar is
const HELD: [i32; 4] = [14, 58, 352, 432];
const BAR: i32 = 354;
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
    lines: [HWND; KEPT],
    choices: [HWND; settings::CHOICES],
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
    /// Of a line of what was sent
    Details,
}
use Page::*;
/// Its number, what it says, on which pages, where
const BUTTONS: [(usize, &str, &[Page], [i32; 4]); 10] = [
    (SETTINGS, "Open the site", &[Code], [14, 184, 171, 34]),
    (COPY, "Copy the code", &[Code], [195, 184, 171, 34]),
    (SENDS, "Send data", &[Main], [20, 380, 340, 36]),
    (SETTINGS, "Manage PCs on the site", &[Main], [195, 430, 171, 34]),
    (OVERLAY_OPEN, "", &[Main], [14, 430, 171, 34]), // or hide it
    (CHECK, "", &[Code], [14, 270, 352, 28]), // update.rs says what
    (CHECK, "", &[Main, Settings], [14, 468, 352, 28]),
    (BACK_TO, "Back", &[Settings, Details], [12, 13, 28, 28]),
    (GEAR, "Settings", &[Code, Main], [306, 13, 28, 28]),
    (ESC, "Close", &[Code, Main, Settings, Details], [338, 13, 28, 28]),
];

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static BACK: RefCell<Option<Drawn>> = const { RefCell::new(None) };
    /// The look's fonts, as layout made them
    static WRITTEN: Cell<[usize; 2]> = const { Cell::new([0; 2]) };
    /// The tab of the settings page, while that one is open
    static TAB_ON: Cell<Option<usize>> = const { Cell::new(None) };
    /// The line whose details are open
    static OPENED: RefCell<Option<Opened>> = const { RefCell::new(None) };
    /// The button under the mouse
    static HOVER: Cell<HWND> = const { Cell::new(null_mut()) };
    /// Someone clicked "Unpair", then: once more does it
    static UNPAIRING: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Someone moved it: it stays there until the helper stops
    static MOVED: Cell<bool> = const { Cell::new(false) };
    /// When another window was clicked last: a click on our icon does that too
    static LEFT: Cell<Option<Instant>> = const { Cell::new(None) };
}
struct Opened {
    line: Line,
    rows: Vec<details::Row>,
    /// How far it's scrolled, before the screen's scale
    top: i32,
}
impl Opened {
    fn high(row: &details::Row) -> i32 {
        match row {
            details::Row::Head(_) => 32,
            details::Row::Fact(_, _, under) => if under.is_empty() { 30 } else { 46 },
        }
    }
    /// Everything, with some room above and below
    fn all(&self) -> i32 {
        self.rows.iter().map(Opened::high).sum::<i32>() + 12
    }
    fn scroll(&mut self, to: i32) {
        self.top = to.min(self.all() - HELD[3]).max(0);
    }
    /// How long the bar is, and how far down. None: all of it fits
    fn bar(&self) -> Option<(i32, i32)> {
        let (all, room) = (self.all(), HELD[3] - 16);
        let long = (room * HELD[3] / all).max(28);
        (all > HELD[3]).then(|| (long, (room - long) * self.top / (all - HELD[3])))
    }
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
    if TAB_ON.get().is_some() { Settings } else if !paired() { Code } else if OPENED.with_borrow(|o| o.is_some()) { Details } else { Main }
}
/// Where the first row is, under the tabs
const ROW_AT: i32 = 104;
fn overlay_says() -> &'static str {
    if overlay::open() { "Hide overlay" } else { "Show overlay" }
}
pub fn unpairing() -> bool {
    UNPAIRING.get().is_some_and(|at| at.elapsed() < Duration::from_secs(5))
}
/// The tab, and its rows
fn tab() -> (usize, Vec<&'static settings::Row>) {
    let on = TAB_ON.get().unwrap_or(0);
    (on, ROWS.iter().filter_map(|r| settings::find(r.id)).filter(|r| r.tab == on).collect())
}

/// The rows of the tab, and where each begins. Then where the last one ends
fn rows() -> (Vec<(&'static settings::Row, i32)>, i32) {
    let mut end = ROW_AT;
    let place = |r: &'static settings::Row| {
        let y = end;
        end += r.high();
        (r, y)
    };
    (tab().1.into_iter().map(place).collect(), end)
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
            lines: std::array::from_fn(|i| child("BUTTON", WS_TABSTOP | BS_OWNERDRAW as u32, LINE + i, "")),
            choices: settings::choices().map(|c| child("BUTTON", WS_TABSTOP | BS_OWNERDRAW as u32, c.0, c.1)).collect::<Vec<_>>().try_into().unwrap(),
            icons: [null_mut(); 2],
            taskbar: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        };
        for b in app.buttons.into_iter().chain(app.tabs).chain(app.rows).chain(app.lines).chain(app.choices) {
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
        for (i, h) in a.lines.iter().enumerate() {
            MoveWindow(*h, px(20), px(236 + i as i32 * 24), px(340), px(24), 1);
        }
    });
}
/// As high as what it shows, beside our icon unless someone moved it
unsafe fn fit(hwnd: HWND) {
    let px = scale(hwnd);
    let (w, h) = (px(WIDTH), px(if page() != Code { HEIGHT } else { HEIGHT_CODE }));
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
            if keys::waiting().is_some() && matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
                if keys::typed(m.wParam as VIRTUAL_KEY, m.lParam) {
                    keys::update(hwnd as HWND, paired());
                    update(hwnd as HWND);
                }
                continue;
            }
            if m.message == WM_KEYDOWN && scrolled(hwnd as HWND, m.wParam as VIRTUAL_KEY) {
                continue;
            }
            if IsDialogMessageW(hwnd as HWND, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}

/// Moves the details, when they're open: `to` gets where they are now
unsafe fn scroll(hwnd: HWND, to: impl FnOnce(&Opened) -> i32) {
    let moved = OPENED.with_borrow_mut(|o| o.as_mut().is_some_and(|o| {
        let was = o.top;
        o.scroll(to(o));
        o.top != was
    }));
    if moved {
        render(hwnd);
        InvalidateRect(hwnd, null(), 0);
    }
}
unsafe fn scrolled(hwnd: HWND, key: VIRTUAL_KEY) -> bool {
    let by = match key {
        VK_UP => -46,
        VK_DOWN => 46,
        VK_PRIOR => 46 - HELD[3],
        VK_NEXT => HELD[3] - 46,
        VK_HOME => -1_000_000,
        VK_END => 1_000_000,
        _ => return false,
    };
    if page() != Details {
        return false;
    }
    scroll(hwnd, |o| o.top + by);
    true
}
/// The mouse holds the bar at this height
unsafe fn dragged(hwnd: HWND, l: LPARAM) {
    let (y, scale) = ((l >> 16) as i16 as i32, scale(hwnd)(96));
    scroll(hwnd, |o| o.bar().map_or(0, |(long, _)| {
        let room = (HELD[3] - 16 - long).max(1);
        (y * 96 / scale - HELD[1] - 8 - long / 2).clamp(0, room) * (o.all() - HELD[3]) / room
    }));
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
    let Some((texts, buttons, tabs, all, lines, choices)) = APP.with_borrow(|a| a.as_ref().map(|a| ([a.text, a.code], a.buttons, a.tabs, a.rows, a.lines, a.choices))) else { return };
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
        if id == OVERLAY_OPEN {
            SetWindowTextW(h, wide(overlay_says()).as_ptr());
        }
        let here = pages.contains(&page) && (id != CHECK || page != Settings || tab().0 != settings::DATA);
        visible(h, here && (![SETTINGS, COPY].contains(&id) || page == Main || !code.is_empty()));
    }
    for h in tabs {
        visible(h, page == Settings);
    }
    let (px, rows) = (scale(hwnd), rows().0);
    for (h, r) in all.into_iter().zip(&ROWS) {
        let at = rows.iter().find(|o| o.0.id == r.id).map(|o| o.1);
        if let Some(y) = at {
            MoveWindow(h, px(20), px(y), px(340), px(r.high()), 0);
        }
        visible(h, page == Settings && at.is_some() && !matches!(r.what, settings::What::Choice(..)));
        EnableWindow(h, settings::works(r.id, paired()) as i32);
    }
    for (h, c) in choices.into_iter().zip(settings::choices()) {
        let place = rows.iter().find_map(|(r, y)| match &r.what {
            settings::What::Choice(some, on) => some.iter().position(|o| o.0 == c.0).map(|i| (*r, *y, i as i32, some.len() as i32, on() == Some(c.0))),
            _ => None,
        });
        if let Some((r, y, i, of, on)) = place {
            MoveWindow(h, px(28 + i * 324 / of), px(y + 34), px(324 / of), px(32), 0);
            EnableWindow(h, settings::works(r.id, paired()) as i32);
            SetWindowTextW(h, wide(&if on { format!("{}, chosen", c.1) } else { c.1.into() }).as_ptr());
        }
        visible(h, page == Settings && place.is_some());
    }
    let said: Vec<String> = sent::with(|s| s.lines.iter().map(|l| format!("{}, {}", s.say(&l.what), l.at)).collect());
    for (i, h) in lines.into_iter().enumerate() {
        if let Some(said) = said.get(i) {
            SetWindowTextW(h, wide(said).as_ptr());
        }
        visible(h, page == Main && i < said.len());
    }
    // For screen readers: a row says what it's set to
    for h in buttons.into_iter().chain(all) {
        if let Some(r) = settings::find(GetDlgCtrlID(h) as usize) {
            let on = r.value();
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
        let (rows, end) = rows();
        look.card(c, at(14, ROW_AT - 4, 352, end - ROW_AT + 8), px);
        for (i, (r, y)) in rows.iter().enumerate() {
            if i > 0 {
                c.round(rect(px(28), px(*y), px(324), px(1).max(1)), 0.0, Fill::solid(look.line));
            }
            if let settings::What::Choice(..) = r.what {
                draw::text(c.dc, fonts[TEXT], if settings::works(r.id, paired()) { text } else { muted }, at(28, y + 6, 324, 24), DT_LEFT, r.label);
                c.round(at(28, y + 34, 324, 32), px(look.ctl()) as f32, Fill { colour: look.text, top: 0.07, low: 0.07 });
            }
        }
        let tip = match tab().0 {
            settings::DATA => "Off: not sent from now on. Delete what was sent on the site, in Settings › Account.",
            settings::OVERLAY => "Click a shortcut, then press the keys. Backspace: off.",
            _ => "",
        };
        draw::lines(c.dc, fonts[SMALL], muted, at(22, end + if tab().0 == settings::DATA { 9 } else { 7 }, 336, 34), 2, tip);
        c.round(at(14, 58, 352, 32), px(look.ctl()) as f32, Fill { colour: look.text, top: 0.07, low: 0.07 });
        return;
    }
    if page == Details {
        OPENED.with_borrow(|o| o.as_ref().map(|o| held(c, look, px, fonts, o)));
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
        draw::lines(c.dc, fonts[SMALL], muted, at(22, 227, 336, 34), 2, "It sends what you play and what your friends do on Steam. Choose what in Settings, under Data.");
        return;
    }
    sent::with(|s| {
        look.card(c, at(14, 58, 352, 72), px);
        draw::text(c.dc, fonts[SMALL], muted, at(28, 66, 324, 17), DT_LEFT, "Now playing");
        draw::text(c.dc, fonts[BOLD], if s.playing.is_some() { text } else { muted }, at(28, 84, if s.progress.is_some() { 236 } else { 324 }, 20), DT_LEFT, &s.playing.map(|a| s.name(a)).unwrap_or(if keep::kind(keep::Kind::Game) { "No game" } else { "Not sent" }.into()));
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
    });
    look.card(c, at(14, 376, 352, 44), px);
}
/// The details of a line of what was sent
unsafe fn held(c: &mut Canvas, look: &Look, px: &dyn Fn(i32) -> i32, fonts: [HFONT; 6], o: &Opened) {
    let at = |x, y, w, h| rect(px(x), px(y), px(w), px(h));
    let [text, muted] = [look.text, look.muted].map(colour);
    let l = &o.line;
    draw::text(c.dc, fonts[BOLD], text, at(48, 9, 284, 20), DT_LEFT, &sent::with(|s| s.say(&l.what)));
    let times = if l.times > 1 { format!(", {} times", l.times) } else { String::new() };
    draw::text(c.dc, fonts[SMALL], muted, at(48, 29, 284, 18), DT_LEFT, &format!("Sent at {}{times}", l.at));
    let [x, y, w, h] = HELD;
    look.card(c, at(x, y, w, h), px);
    let (from, to) = (px(y + 2), px(y + h - 2));
    let kept = SaveDC(c.dc);
    IntersectClipRect(c.dc, px(x), from, px(x + w), to);
    let (mut y, wide) = (y + 6 - o.top, if o.bar().is_some() { 316 } else { 324 });
    for (i, row) in o.rows.iter().enumerate() {
        let high = Opened::high(row);
        if px(y + high) > from && px(y) < to {
            match row {
                details::Row::Head(s) => draw::text(c.dc, fonts[BUTTON], colour(look.accent), at(28, y + 6, wide, 24), DT_LEFT, s),
                details::Row::Fact(left, right, under) => {
                    if i > 0 && !matches!(o.rows[i - 1], details::Row::Head(_)) && px(y) > from {
                        c.round(rect(px(28), px(y), px(wide), px(1).max(1)), 0.0, Fill::solid(look.line));
                    }
                    let (top, line) = if under.is_empty() { (y, high) } else { (y + 4, 20) };
                    let taken = if right.is_empty() { 0 } else { (draw::width(c.dc, fonts[TEXT], right) + px(10)).min(px(wide * 2 / 3)) };
                    let whole = at(28, top, wide, line);
                    draw::text(c.dc, fonts[TEXT], text, RECT { right: whole.right - taken, ..whole }, DT_LEFT, left);
                    draw::text(c.dc, fonts[TEXT], muted, RECT { left: whole.right - taken, ..whole }, DT_RIGHT, right);
                    draw::text(c.dc, fonts[SMALL], muted, at(28, y + 23, wide, 18), DT_LEFT, under);
                }
            }
        }
        y += high;
    }
    RestoreDC(c.dc, kept);
    if let Some((long, down)) = o.bar() {
        c.round(at(BAR, HELD[1] + 8 + down, 5, long), px(3) as f32, Fill { colour: look.text, top: 0.3, low: 0.3 });
    }
}
/// A line of what was sent, on its button
unsafe fn sent_line(c: &mut Canvas, look: &Look, px: &dyn Fn(i32) -> i32, fonts: [HFONT; 6], i: usize) {
    let at = |x, w| rect(px(x), 0, px(w), c.h);
    let [text, muted] = [look.text, look.muted].map(colour);
    let Some((what, said, when)) = sent::with(|s| s.lines.get(i).map(|l| {
        let times = if l.times > 1 { format!("  ×{}", l.times) } else { String::new() };
        (l.what.clone(), format!("{}{times}", s.say(&l.what)), l.at.clone())
    })) else { return };
    let dot = match what {
        What::Playing(_) => look.green(),
        What::Stopped(_) => look.muted,
        What::Playtime(..) | What::Sessions(..) | What::Facts(_) | What::Lists(_) => look.blue(),
        What::Changed(_) | What::Achievements(_) | What::Friends(_) => look.accent,
    };
    draw::text(c.dc, fonts[TEXT], text, at(24, 228), DT_LEFT, &said);
    draw::text(c.dc, fonts[SMALL], muted, at(254, 64), DT_RIGHT, &when);
    c.round(rect(px(8), px(9), px(7), px(7)), px(4) as f32, Fill::solid(dot));
    c.arrow([px(328) as f32, c.h as f32 / 2.0], px(3) as f32, px(15) as f32 / 10.0, [1.0, 0.0], look.muted);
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
        let (ink, noted) = (if off { muted } else { text }, !r.note.is_empty() && page() == Settings);
        draw::text(c.dc, fonts[TEXT], ink, if noted { rect(px(8), px(4), c.w - px(60), px(19)) } else { inside(px(8), 0) }, DT_LEFT, r.label);
        if noted {
            draw::text(c.dc, fonts[SMALL], muted, rect(px(8), px(22), c.w - px(60), px(18)), DT_LEFT, r.note);
        }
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
    } else if let Some(settings::What::Link) = row.map(|r| &r.what) {
        c.arrow([(r.right - px(14)) as f32, r.bottom as f32 / 2.0], px(4) as f32, px(15) as f32 / 10.0, [1.0, 0.0], look.muted);
    } else if let Some(row) = row {
        let (value, waits) = (row.value(), id == UNPAIR && unpairing() || keys::waiting().is_some_and(|k| id == KEYS + k));
        let wide = (draw::width(c.dc, fonts[SMALL], &value) + px(20)).min(r.right - px(28) - draw::width(c.dc, fonts[TEXT], row.label));
        let at = rect(r.right - wide - px(8), px(6), wide, r.bottom - px(12));
        c.round(at, round, if waits { Fill::solid(look.accent) } else { veil(0.07 + lit) });
        draw::text(c.dc, fonts[SMALL], if waits { colour(look.on_accent()) } else { text }, at, DT_CENTER, &value);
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
            _ if settings::choices().any(|c| c.0 == id) => {
                let on = ROWS.iter().any(|r| matches!(&r.what, settings::What::Choice(_, on) if on() == Some(id)));
                if on {
                    c.round(inside(px(3), px(3)), px((look.ctl() - 2).max(2)) as f32, Fill::solid(if off { look.muted } else { look.accent }));
                }
                let name = settings::choices().find(|c| c.0 == id).map_or("", |c| c.1);
                draw::text(c.dc, fonts[BUTTON], if on { colour(look.on_accent()) } else if hover && !off { text } else { muted }, r, DT_CENTER, name);
            }
            _ if (LINE..LINE + KEPT).contains(&id) => {
                c.round(r, round, veil(lit / 2.0));
                sent_line(&mut c, &look, &px, fonts, id - LINE);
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
                draw::text(c.dc, fonts[SMALL], text, inside(px(4), 0), DT_CENTER, if id == OVERLAY_OPEN { overlay_says() } else { label });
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
        OPENED.set(None);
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

/// Of our icon: only what isn't a setting, those are in the window
unsafe fn menu(hwnd: HWND) {
    let m = CreatePopupMenu();
    let add = |id: usize, label: &str| AppendMenuW(m, MF_STRING, id, wide(label).as_ptr());
    add(OPEN, "Open");
    if paired() {
        add(OVERLAY_OPEN, overlay_says());
    }
    add(QUIT, "Quit");
    let mut at = POINT { x: 0, y: 0 };
    GetCursorPos(&mut at);
    SetForegroundWindow(hwnd); // else it stays open when you click elsewhere
    TrackPopupMenu(m, TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, null());
    DestroyMenu(m);
}

unsafe fn chosen(hwnd: HWND, id: usize) {
    let (waited, sure) = (keys::waiting(), unpairing());
    keys::wait_for(None);
    UNPAIRING.set(None);
    if waited.is_some() {
        keys::update(hwnd, paired());
    }
    match id {
        ESC => {
            ShowWindow(hwnd, SW_HIDE);
        }
        GEAR | BACK_TO => {
            OPENED.set(None);
            TAB_ON.set((id == GEAR).then_some(0));
            update(hwnd);
        }
        _ if (TAB..TAB + TABS.len()).contains(&id) => {
            TAB_ON.set(Some(id - TAB));
            update(hwnd);
        }
        _ if (LINE..LINE + KEPT).contains(&id) => {
            let Some(line) = sent::with(|s| s.lines.get(id - LINE).cloned()) else { return };
            let (rows, to) = (sent::with(|s| details::rows(&line, s)), hwnd as isize);
            OPENED.set(Some(Opened { line: line.clone(), rows, top: 0 }));
            update(hwnd);
            std::thread::spawn(move || {
                details::learn(&line);
                PostMessageW(to as HWND, LEARNED, 0, 0);
            });
        }
        OPEN => open_window(hwnd),
        UNPAIR if !sure => {
            UNPAIRING.set(Some(Instant::now()));
            update(hwnd);
        }
        UNPAIR => {
            OPENED.set(None);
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
        CODE_AT => open(SOURCE),
        STARTS => {
            win::start_with_windows(!win::starts_with_windows());
            update(hwnd);
        }
        SENDS => {
            keep::send(!keep::sends()); // link.rs sees it within two seconds
            update(hwnd);
        }
        OVERLAY_SETTINGS => {
            open_window(hwnd);
            TAB_ON.set(Some(settings::OVERLAY));
            update(hwnd);
        }
        _ if (KEYS..KEYS + 3).contains(&id) => {
            keys::wait_for(Some(id - KEYS).filter(|k| waited != Some(*k)));
            keys::update(hwnd, paired());
            update(hwnd);
        }
        _ if (KINDS..KINDS + keep::KINDS.len()).contains(&id) => {
            let k = keep::KINDS[id - KINDS].0;
            keep::set_kind(k, !keep::kind(k));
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
        OVERLAY_OPEN => {
            overlay::toggle();
            update(hwnd);
        }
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
            } else if page() == Main || UNPAIRING.get().is_some() && !unpairing() {
                UNPAIRING.set(None);
                update(hwnd);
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
        WM_ACTIVATE => {
            LEFT.set((w & 0xffff == 0).then(Instant::now));
            if w & 0xffff == 0 && keys::waiting().is_some() {
                keys::wait_for(None);
                keys::update(hwnd, paired());
                update(hwnd);
            }
        }
        WM_NCHITTEST => {
            let mut at = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
            ScreenToClient(hwnd, &mut at);
            let on_bar = at.x >= scale(hwnd)(BAR - 6) && at.y >= scale(hwnd)(HELD[1]) && OPENED.with_borrow(|o| o.as_ref().is_some_and(|o| o.bar().is_some()));
            return if on_bar && page() == Details { HTCLIENT } else { HTCAPTION } as LRESULT; // the buttons get their own clicks
        }
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            dragged(hwnd, l);
        }
        WM_MOUSEMOVE if w & 1 != 0 && GetCapture() == hwnd => dragged(hwnd, l), // 1: the left button is down
        WM_LBUTTONUP => {
            ReleaseCapture();
        }
        WM_MOUSEWHEEL => scroll(hwnd, |o| o.top - (w >> 16) as i16 as i32 * 92 / 120),
        LEARNED => {
            OPENED.with_borrow_mut(|o| {
                if let Some(o) = o {
                    o.rows = sent::with(|s| details::rows(&o.line, s));
                }
            });
            update(hwnd);
        }
        WM_NCLBUTTONDBLCLK | WM_NCRBUTTONDOWN | WM_NCRBUTTONUP => {}
        WM_MOVING => MOVED.set(true),
        WM_SETTINGCHANGE => update(hwnd), // perhaps Windows went from dark to light
        SHOW => open_window(hwnd),
        overlay::CHANGED => {
            overlay::update();
            keys::update(hwnd, paired());
        }
        WM_HOTKEY => keys::pressed(w),
        WM_COMMAND => chosen(hwnd, w & 0xffff),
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
