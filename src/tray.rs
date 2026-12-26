// What you see: an icon beside the clock with a dot (green: sends data, yellow: connected, nothing to send, red: not connected)
// with a small menu, and one small window: the code to pair this PC, then its pages (pages.rs), a page for each thing you open there,
// and the settings.
// Drawn by Windows itself, no browser inside, in the look picked on the site (look.rs). It has no title bar: it moves from
// anywhere but its buttons.
use crate::lang::{self, tr};
use crate::link::{self, Ask, Pairing, Status};
use crate::draw::{self, colour, rect, Canvas, Fill, Rgb};
use crate::look::{self, Corners, Look};
use crate::pages::{self, Of, View};
use crate::win::{self, wide};
use crate::settings::{self, ROWS, TABS};
use crate::parts::{self, faint};
use crate::{details, guest, icons, keep, mine, keys, overlay, setup, traffic, update};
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
use windows_sys::Win32::UI::Controls::{WM_MOUSELEAVE, DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODT_MENU, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED};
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
const RECAP: u32 = WM_APP + 5; // a game closed: the game, when it began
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
pub const MANAGE: usize = 13;
pub const UPDATES: usize = 20;
const CHECK: usize = 23;
const NEXT: usize = 27; // in the setup
const RECAP_ON_SITE: usize = 28;
const OVERLAY_OPEN: usize = 21; // or close
pub const GROUPS: usize = 60; // and the next ones, as in keep::GROUPS
pub const SENDS: usize = 70; // and the next ones, as in keep::Data
pub const KEYS: usize = 80; // and the next ones, as in keys.rs
pub const OVERLAY_SETTINGS: usize = 40;
pub const RECAPS: usize = 41;
pub const OPENS: usize = 50; // and the next ones, as in keep::OPENS
pub const OVERLAY_THROUGH: usize = 22;
pub const OVERLAY_BARE: usize = 24;
pub const OVERLAY_SOUND: usize = 25;
pub const OVERLAY_BIG: usize = 26;
pub const OVERLAY_SIZE: usize = 30; // and the next ones, as in keep::SIZES
const LATEST: usize = 100; // the cards of Home that open something
const DATA_USE: usize = 101;
pub const LANGUAGES: usize = 120; // and the next ones, as in keep::LANGUAGES
pub const LISTS: usize = 200; // and the next ones: rows with a choice on the settings page

/// The tabs of the settings
const TABS_AT: [i32; 4] = [46, 11, 284, 32];
/// The window, before the screen's scale
const WIDTH: i32 = 380;
pub const HEIGHT: i32 = 568;
/// From the edges of the screen, when it opens beside the clock
const GAP: i32 = 12;
/// A recap that opened by itself goes away after this, unless the mouse is on it
const PASSES: Duration = Duration::from_secs(20);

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
    cards: [HWND; 2],
    choices: [HWND; settings::CHOICES],
    icons: [HICON; 2],
    taskbar: u32, // said when Explorer starts again: the icon is gone then
}
pub const TEXT: usize = 0;
pub const BOLD: usize = 1;
pub const SMALL: usize = 2;
pub const BUTTON: usize = 3;
pub const CODE: usize = 4;
pub const TITLE_FONT: usize = 5;
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Page {
    /// One of the screens of setup.rs
    Setup,
    /// Not paired: the code
    Code,
    Home,
    Settings,
    /// Of what was opened in one of those
    Details,
}
use Page::*;
/// Its number, what it says, on which pages, where
pub const BUTTONS: [(usize, &str, &[Page], [i32; 4]); 10] = [
    (SETTINGS, "Open the site", &[Code], [14, 520, 352, 34]),
    (COPY, "Copy the code", &[Code], [14, 476, 352, 34]),
    (SITE, "Open Vidyagaems", &[Home], [195, 520, 171, 34]),
    (OVERLAY_OPEN, "", &[Home], [14, 520, 171, 34]), // or hide it
    (CHECK, "", &[Settings], [14, 528, 352, 28]), // update.rs says what
    (NEXT, "", &[Setup], [14, 520, 352, 34]), // or done
    (RECAP_ON_SITE, "Open on Vidyagaems", &[Details], [14, 520, 352, 34]),
    (BACK_TO, "Back", &[Setup, Settings, Details], [12, 13, 28, 28]),
    (GEAR, "Settings", &[Code, Home], [306, 13, 28, 28]),
    (ESC, "Close", &[Setup, Code, Home, Settings, Details], [338, 13, 28, 28]),
];

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static BACK: RefCell<Option<Drawn>> = const { RefCell::new(None) };
    /// The look's fonts, as layout made them
    static WRITTEN: Cell<[usize; 2]> = const { Cell::new([0; 2]) };
    /// The tab of the settings page, while that one is open
    static TAB_ON: Cell<Option<usize>> = const { Cell::new(None) };
    /// Which of the screens left of the setup
    static SCREEN: Cell<usize> = const { Cell::new(0) };
    /// What was sent, on Home
    static LOG: RefCell<Option<View>> = const { RefCell::new(None) };
    /// What was opened, over Home
    static OPENED: RefCell<Option<View>> = const { RefCell::new(None) };
    /// A recap opened by itself: since when the mouse isn't on it
    static HOSTS: Cell<bool> = const { Cell::new(false) };
    static PASSING: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The button under the mouse
    static HOVER: Cell<HWND> = const { Cell::new(null_mut()) };
    /// Someone clicked "Unpair", then: once more does it
    static UNPAIRING: Cell<Option<Instant>> = const { Cell::new(None) };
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
    if TAB_ON.get().is_some() { Settings } else if paired() && OPENED.with_borrow(|o| o.is_some()) { Details } else if screen().is_some() { Setup } else if !paired() { Code } else { Home }
}
/// The one of the setup that's next: which, whether it's the first and the last
fn screen() -> Option<(usize, bool, bool)> {
    let (left, at) = (setup::left(), SCREEN.get());
    left.get(at).map(|s| (*s, at == 0, at + 1 == left.len()))
}
/// The list that shows now, if one does
fn view<R>(f: impl FnOnce(&mut View) -> R) -> Option<R> {
    match page() {
        Details => OPENED.with_borrow_mut(|v| v.as_mut().map(f)),
        Home => LOG.with_borrow_mut(|v| Some(f(v.get_or_insert_with(|| View::new(Of::Log))))),
        _ => None,
    }
}
fn overlay_says() -> &'static str {
    if overlay::open() { tr!("Hide overlay") } else { tr!("Show overlay") }
}
pub fn unpairing() -> bool {
    UNPAIRING.get().is_some_and(|at| at.elapsed() < Duration::from_secs(5))
}
/// The settings that show: whose picture is over them (setup.rs), and where that is
fn listed() -> Option<(usize, Vec<&'static settings::Row>, [i32; 4])> {
    let (on, all, end) = match page() {
        Setup => screen().map(|s| (s.0, setup::rows(s.0), HEIGHT - 56))?,
        Settings => {
            let on = TAB_ON.get().unwrap_or(0);
            (on, ROWS.iter().filter_map(|r| settings::find(r.id)).filter(|r| r.tab == on && settings::shown(r.id)).collect(), settings::end(on))
        }
        _ => return None,
    };
    let picture = setup::picture(&all, end);
    Some((on, all, picture))
}
/// Those rows, and where each one begins. Then where the last one ends
fn rows() -> (Vec<(&'static settings::Row, i32)>, i32) {
    let Some((_, all, [_, y, _, h])) = listed() else { return (vec![], 0) };
    let (mut y, mut end) = (0, y + h + 14);
    let place = |r: &'static settings::Row| {
        if r.high() > 0 {
            (y, end) = (end, end + r.high());
        }
        (r, y)
    };
    (all.into_iter().map(place).collect(), end)
}

/// Makes the window (hidden) and the icon
pub fn start(asks: Sender<Ask>, checks: Sender<()>) -> isize {
    unsafe {
        let (class, title, inst) = (wide(CLASS), wide(TITLE), GetModuleHandleW(null()));
        let wc = WNDCLASSW { lpfnWndProc: Some(window), hInstance: inst, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        // No title bar. In the taskbar while it shows
        let hwnd = CreateWindowExW(WS_EX_APPWINDOW, class.as_ptr(), title.as_ptr(), WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN, 0, 0, 0, 0, null_mut(), null_mut(), inst, null());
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
            cards: std::array::from_fn(|i| child("BUTTON", WS_TABSTOP | BS_OWNERDRAW as u32, LATEST + i, "")),
            choices: settings::choices().map(|c| child("BUTTON", WS_TABSTOP | BS_OWNERDRAW as u32, c.0, c.1)).collect::<Vec<_>>().try_into().unwrap(),
            icons: [null_mut(); 2],
            taskbar: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        };
        for b in app.buttons.into_iter().chain(app.tabs).chain(app.rows).chain(app.cards).chain(app.choices) {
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
    let title = draw::font(look.fonts[0], px(if look.fonts[0] == look.fonts[1] { 16 } else { 20 }), true); // the pixel font is small
    let new = [font(13, false), font(14, true), font(12, false), font(12, true), font(25, true), title];
    APP.with_borrow_mut(|a| {
        let Some(a) = a else { return };
        for f in std::mem::replace(&mut a.fonts, new) {
            DeleteObject(f);
        }
        MoveWindow(a.text, px(18), px(426), px(344), px(38), 1);
        let [x, y, w, h] = setup::CODE_AT;
        MoveWindow(a.code, px(x), px(y), px(w), px(h), 1);
        for (h, (.., [x, y, w, hh])) in a.buttons.iter().zip(BUTTONS) {
            MoveWindow(*h, px(x), px(y), px(w), px(hh), 1);
        }
        let [left, y, wide, high] = TABS_AT;
        let wide = wide / TABS.len() as i32;
        for (i, h) in a.tabs.iter().enumerate() {
            MoveWindow(*h, px(left + i as i32 * wide), px(y), px(wide), px(high), 1);
        }
        for (h, [x, y, w, hh]) in a.cards.iter().zip([pages::LATEST, pages::DATA_USE]) {
            MoveWindow(*h, px(x), px(y), px(w), px(hh), 1);
        }
    });
}
/// Beside our icon unless someone moved it
unsafe fn fit(hwnd: HWND) {
    if IsIconic(hwnd) != 0 {
        return;
    }
    let px = scale(hwnd);
    let (w, h) = (px(WIDTH), px(HEIGHT));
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

/// Changes the list that shows; draws it again when `with` says so
unsafe fn moved(hwnd: HWND, with: impl FnOnce(&mut View) -> bool) {
    if view(with) == Some(true) {
        render(hwnd);
        InvalidateRect(hwnd, null(), 0);
    }
}
unsafe fn scroll(hwnd: HWND, to: impl FnOnce(&View) -> i32) {
    moved(hwnd, |v| {
        let was = v.top;
        v.scroll(to(v));
        v.top != was
    });
}
unsafe fn scrolled(hwnd: HWND, key: VIRTUAL_KEY) -> bool {
    let Some(high) = view(|v| v.area()[3]) else { return false };
    let by = match key {
        VK_RETURN if view(|v| v.on.is_some()) == Some(true) => {
            open_row(hwnd);
            return true;
        }
        VK_UP | VK_DOWN => {
            let by = if key == VK_DOWN { 46 } else { -46 };
            moved(hwnd, |v| {
                if !v.step(by > 0) {
                    v.scroll(v.top + by);
                }
                true
            });
            return true;
        }
        VK_PRIOR => 46 - high,
        VK_NEXT => high - 46,
        VK_HOME => -1_000_000,
        VK_END => 1_000_000,
        _ => return false,
    };
    scroll(hwnd, |v| v.top + by);
    true
}
/// Where the mouse is, before the screen's scale
unsafe fn mouse(hwnd: HWND, l: LPARAM) -> (i32, i32) {
    let scale = scale(hwnd)(96);
    (l as i16 as i32 * 96 / scale, (l >> 16) as i16 as i32 * 96 / scale)
}
unsafe fn open_row(hwnd: HWND) {
    if let Some(of) = view(|v| v.open()).flatten() {
        open_view(hwnd, of);
    }
}
unsafe fn open_view(hwnd: HWND, of: Of) {
    OPENED.set(Some(View::new(of.clone())));
    update(hwnd);
    if let Of::Line(line) = of {
        let to = hwnd as isize;
        std::thread::spawn(move || {
            details::learn(&line);
            PostMessageW(to as HWND, LEARNED, 0, 0);
        });
    }
}

/// From the connection's thread
pub fn show(hwnd: isize, status: Status) {
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = status;
    unsafe { PostMessageW(hwnd as HWND, STATUS, 0, 0) };
}

/// From mine.rs: a game closed, its recap opens
pub fn recap(hwnd: isize, app: u32, start: u64) {
    unsafe { PostMessageW(hwnd as HWND, RECAP, app as WPARAM, start as LPARAM) };
}
unsafe fn show_recap(hwnd: HWND, app: u32, start: u64) {
    let shown = visible(hwnd as isize);
    if !paired() || shown && matches!(page(), Setup | Settings) {
        return;
    }
    TAB_ON.set(None);
    open_view(hwnd, Of::Session(app, start));
    if !shown {
        // Above the others, but whatever you're typing in keeps the keyboard
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, how);
        SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, how);
        PASSING.set(Some(Instant::now()));
        SetTimer(hwnd, 1, 500, None);
    }
}

/// From any thread: perhaps in another language now
pub fn speak(hwnd: isize) {
    lang::start();
    mine::with(|m| m.count += 1); // the lists are written again
    changed(hwnd);
    unsafe { PostMessageW(hwnd as HWND, overlay::CHANGED, 0, 0) };
}

/// From the updates' thread: its button says something else
pub fn changed(hwnd: isize) {
    unsafe { PostMessageW(hwnd as HWND, STATUS, 0, 0) };
}
pub fn quit(hwnd: isize) {
    unsafe { PostMessageW(hwnd as HWND, WM_COMMAND, QUIT, 0) };
}

pub fn visible(hwnd: isize) -> bool {
    unsafe { IsWindowVisible(hwnd as HWND) != 0 && IsIconic(hwnd as HWND) == 0 }
}

/// Someone walks on the two buttons (guest.rs), in front of the log: only while that page shows
const GUEST: usize = 2;
fn welcomes(hwnd: HWND) -> bool {
    visible(hwnd as isize) && page() == Home && matches!(now(), Status::Sending | Status::Idle)
}
unsafe fn guest_area(hwnd: HWND) -> RECT {
    let ([x, y, w, h], px) = (guest::AREA, scale(hwnd));
    rect(px(x), px(y), px(w), px(h))
}
unsafe fn guest_at(hwnd: HWND, at: POINT) -> bool {
    let r = guest_area(hwnd);
    HOSTS.get() && guest::is_at(at.x - r.left, at.y - r.top, [r.right - r.left, r.bottom - r.top], scale(hwnd)(96))
}
unsafe fn hosts(hwnd: HWND, on: bool) {
    HOSTS.set(on);
    render(hwnd);
    InvalidateRect(hwnd, null(), 0);
}
unsafe fn guest_moves(hwnd: HWND) {
    match guest::next().filter(|_| welcomes(hwnd)) {
        Some(ms) => {
            SetTimer(hwnd, GUEST, ms, None);
        }
        None => {
            hosts(hwnd, false);
            KillTimer(hwnd, GUEST);
        }
    }
    InvalidateRect(hwnd, &guest_area(hwnd), 0);
}
unsafe fn paint_guest(hwnd: HWND, dc: HDC, all: &Canvas) {
    let (r, look, font, px) = (guest_area(hwnd), look::now(), fonts()[SMALL], scale(hwnd));
    let Some(mut c) = all.part(r) else { return };
    guest::paint(&mut c, px(96), |c, name, room, left| {
        let (wide, high) = (draw::width(c.dc, font, name) + px(16), px(20));
        let tag = rect(if left { room.right - wide } else { room.left }, (room.top + room.bottom - high) / 2, wide, high);
        c.round(tag, px(10) as f32, Fill::solid(look.text)); // the log is behind it
        draw::text(c.dc, font, colour(look.bg), tag, DT_CENTER, name);
    });
    BitBlt(dc, r.left, r.top, c.w, c.h, c.dc, 0, 0, SRCCOPY);
    ExcludeClipRect(dc, r.left, r.top, r.right, r.bottom);
}

fn line() -> &'static str {
    match now() {
        Status::Connecting => tr!("Connecting…"),
        Status::Code(_) => tr!("Not paired yet"),
        Status::Sending => tr!("Sending data"),
        Status::Idle => tr!("Connected, nothing to send"),
        Status::NoSteam => tr!("Connected, waiting for Steam"),
        Status::Paused => tr!("Connected, sending is off"),
        Status::OtherAccount => tr!("Connected, Steam has another account"),
        Status::Offline => tr!("Not connected. Trying again soon"),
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
        Status::Code(Some(p)) => (if p.who.is_some() { tr!("Same name and code on the site? Press Yes there.") } else { tr!("Same code on the site? Press Yes there.") }, p.code),
        Status::Code(None) | Status::Connecting => (tr!("Getting a code…"), String::new()),
        _ => (tr!("Can't reach the site. Trying again soon."), String::new()),
    };
    let page = page();
    let screen = screen();
    view(|v| v.refresh());
    let Some((texts, buttons, tabs, all, cards, choices)) = APP.with_borrow(|a| a.as_ref().map(|a| ([a.text, a.code], a.buttons, a.tabs, a.rows, a.cards, a.choices))) else { return };
    let visible = |h: HWND, yes: bool| ShowWindow(h, if yes { SW_SHOWNA } else { SW_HIDE });
    SetWindowTextW(texts[0], wide(text).as_ptr());
    SetWindowTextW(texts[1], wide(&code).as_ptr());
    for h in texts {
        visible(h, page == Code);
    }
    for (h, (id, label, pages, _)) in buttons.into_iter().zip(BUTTONS) {
        SetWindowTextW(h, wide(lang::of(label)).as_ptr()); // the language may be another one now
        if id == CHECK {
            SetWindowTextW(h, wide(update::says()).as_ptr());
        }
        if id == OVERLAY_OPEN {
            SetWindowTextW(h, wide(overlay_says()).as_ptr());
        }
        if id == NEXT {
            SetWindowTextW(h, wide(next_says()).as_ptr());
        }
        let here = pages.contains(&page) && match id {
            CHECK => TAB_ON.get() == Some(0),
            BACK_TO => page != Setup || screen.is_some_and(|s| !s.1),
            RECAP_ON_SITE => view(|v| v.on_site().is_some()) == Some(true),
            _ => true,
        };
        visible(h, here && (![SETTINGS, COPY].contains(&id) || !code.is_empty()));
    }
    for (h, label) in tabs.into_iter().zip(TABS) {
        SetWindowTextW(h, wide(lang::of(label)).as_ptr());
        visible(h, page == Settings);
    }
    let (px, listed, rows) = (scale(hwnd), matches!(page, Setup | Settings), rows().0);
    for (h, r) in all.into_iter().zip(&ROWS) {
        let at = rows.iter().find(|o| o.0.id == r.id).map(|o| o.1);
        if let Some(y) = at {
            match r.third() {
                Some(i) => MoveWindow(h, px(24 + i * 112), px(y), px(108), px(if r.id >= KEYS { 66 } else { 46 }), 0),
                None => MoveWindow(h, px(20), px(y), px(340), px(r.high()), 0),
            };
        }
        visible(h, listed && at.is_some() && !matches!(r.what, settings::What::Choice(..)));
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
            SetWindowTextW(h, wide(&if on { tr!("{0}, chosen", lang::of(c.1)) } else { lang::of(c.1).into() }).as_ptr());
        }
        visible(h, listed && place.is_some());
    }
    let said: [String; 2] = if page == Home { pages::home_says() } else { Default::default() };
    for (h, said) in cards.into_iter().zip(said) {
        SetWindowTextW(h, wide(&said).as_ptr());
        visible(h, page == Home && (GetDlgCtrlID(h) as usize != DATA_USE || traffic::shown()));
    }
    // For screen readers: a row says what it's set to
    for h in buttons.into_iter().chain(all) {
        if let Some(r) = settings::find(GetDlgCtrlID(h) as usize) {
            let on = r.value();
            SetWindowTextW(h, wide(&tr!("{0}: {1}", r.label(), on)).as_ptr());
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
    if let Some((on, _, picture)) = listed() {
        if let Some((s, first, _)) = screen().filter(|_| page == Setup) {
            draw::text(c.dc, fonts[TITLE_FONT], text, at(if first { 18 } else { 48 }, 13, 230, 28), DT_LEFT, setup::title(s));
            steps(c, look, px);
        } else {
            let [x, y, w, h] = TABS_AT;
            c.round(at(x, y, w, h), px(look.ctl()) as f32, faint(look.text, 0.07));
        }
        setup::paint(c, look, px, fonts, on, picture);
        let (rows, end) = rows();
        let top = picture[1] + picture[3] + 14;
        look.card(c, at(14, top - 4, 352, end - top + 8), px);
        for (i, (r, y)) in rows.iter().enumerate() {
            if i > 0 && r.high() > 0 {
                c.round(rect(px(28), px(*y), px(324), px(1).max(1)), 0.0, Fill::solid(look.line));
            }
            if let settings::What::Choice(..) = r.what {
                draw::text(c.dc, fonts[TEXT], if settings::works(r.id, paired()) { text } else { muted }, at(28, y + 6, 324, 24), DT_LEFT, r.label());
                c.round(at(28, y + 34, 324, 32), px(look.ctl()) as f32, faint(look.text, 0.07));
            }
        }
        let tip = match on {
            _ if page == Setup => "",
            settings::DATA => tr!("Sent encrypted, only to Vidyagaems. Delete what was sent on the site, in Settings › Account."),
            settings::OVERLAY => tr!("Click one, then press the keys. Backspace: off."),
            _ => "",
        };
        draw::lines(c.dc, fonts[SMALL], muted, at(20, end + 9, 340, 50), 2, tip);
        return;
    }
    if page == Details {
        view(|v| v.paint(c, look, px, fonts));
        return;
    }
    let icon = LoadImageW(GetModuleHandleW(null()), 1 as *const u16, IMAGE_ICON, px(30), px(30), 0);
    DrawIconEx(c.dc, px(14), px(12), icon, px(30), px(30), 0, null_mut(), DI_NORMAL);
    DestroyIcon(icon);
    draw::text(c.dc, fonts[BOLD], text, at(54, 9, 246, 20), DT_LEFT, "Vidyagaems Helper");
    c.round(at(54, 34, 8, 8), px(4) as f32, Fill::solid(dot));
    draw::text(c.dc, fonts[SMALL], muted, at(68, 29, 234, 18), DT_LEFT, if HOSTS.get() { line().split(',').next().unwrap_or_default() } else { line() });
    if page == Code {
        let who = match now() { Status::Code(Some(p)) => p.who, _ => None };
        setup::pairing(c, look, px, fonts, who.as_ref().map(|w| (w.name.as_str(), w.avatar.as_path())));
        return;
    }
    pages::home(c, look, px, fonts);
    view(|v| v.paint(c, look, px, fonts));
}

/// How far the setup is: a dot for each screen, the one that shows is longer
unsafe fn steps(c: &mut Canvas, look: &Look, px: &dyn Fn(i32) -> i32) {
    let (n, at) = (setup::left().len() as i32, SCREEN.get() as i32);
    let mut x = 326 - n * 12 - 8;
    for i in 0..n {
        let w = if i == at { 14 } else { 6 };
        c.round(rect(px(x), px(24), px(w), px(6)), px(3) as f32, if i <= at { Fill::solid(look.accent) } else { Fill { colour: look.text, top: 0.2, low: 0.2 } });
        x += w + 6;
    }
}
fn next_says() -> &'static str {
    if screen().is_some_and(|s| s.2) { tr!("Done") } else { tr!("Next") }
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
    let label = BUTTONS.iter().find(|b| b.0 == id && b.2.contains(&page())).map_or("", |b| lang::of(b.1));
    let row = settings::find(id);
    let off = d.itemState & ODS_DISABLED != 0;
    if let Some(r) = row.filter(|r| r.third().is_none()) {
        c.round(inside(0, px(1)), round, veil(lit / 2.0));
        let (ink, noted) = (if off { muted } else { text }, !r.note.is_empty());
        draw::text(c.dc, fonts[TEXT], ink, if noted { rect(px(8), px(4), c.w - px(60), px(19)) } else { inside(px(8), 0) }, DT_LEFT, r.label());
        if noted {
            draw::text(c.dc, fonts[SMALL], muted, rect(px(8), px(22), c.w - px(60), px(18)), DT_LEFT, lang::of(r.note));
        }
    }
    if let Some(settings::What::Switch(on)) = row.map(|r| &r.what) {
        let on = on();
        let (w, h) = (px(36), px(20));
        let (x, y) = (r.right - w - px(8), (r.bottom - h) / 2);
        let (back, front) = if on && !off { (Fill::solid(look.accent), look.on_accent()) } else { (veil(0.22), if look.light { [255; 3] } else { look.muted }) };
        let track = if look.corners == Corners::Sharp { px(2) } else { h / 2 } as f32;
        c.round(rect(x, y, w, h), track, back);
        let knob = h - px(6);
        c.round(rect(if on { x + w - knob - px(3) } else { x + px(3) }, y + px(3), knob, knob), track, Fill::solid(front));
    } else if let Some(row) = row {
        // A button, under what it's for when it says something else
        let keys = (KEYS..KEYS + 3).contains(&id);
        let waits = id == UNPAIR && unpairing() || keys && keys::waiting() == Some(id - KEYS);
        let says = if keys || id == UNPAIR { row.value() } else if row.note.is_empty() { row.label().into() } else { lang::of(row.note).into() };
        if keys {
            draw::text(c.dc, fonts[SMALL], muted, rect(0, px(5), c.w, px(18)), DT_CENTER, lang::of(row.note));
        }
        let at = rect(px(4), r.bottom - px(38), c.w - px(8), px(30));
        c.round(at, round, if waits { Fill::solid(look.accent) } else { veil(0.07 + lit) });
        c.ring(at, round, px(1) as f32, look.text, 0.1);
        draw::text(c.dc, fonts[SMALL], if waits { colour(look.on_accent()) } else if off { muted } else { text }, at, DT_CENTER, &says);
    } else {
        match id {
            0 if d.hwndItem == APP.with_borrow(|a| a.as_ref().map_or(null_mut(), |a| a.code)) => {
                draw::text(c.dc, fonts[CODE], text, r, DT_CENTER, &says)
            }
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
                draw::text(c.dc, fonts[BUTTON], if on { colour(look.on_accent()) } else if hover { text } else { muted }, r, DT_CENTER, lang::of(TABS[id - TAB]));
            }
            _ if settings::choices().any(|c| c.0 == id) => {
                let on = ROWS.iter().any(|r| matches!(&r.what, settings::What::Choice(_, on) if on() == Some(id)));
                if on {
                    c.round(inside(px(3), px(3)), px((look.ctl() - 2).max(2)) as f32, Fill::solid(if off { look.muted } else { look.accent }));
                }
                let name = settings::choices().find(|c| c.0 == id).map_or("", |c| lang::of(c.1));
                draw::text(c.dc, fonts[BUTTON], if on { colour(look.on_accent()) } else if hover && !off { text } else { muted }, r, DT_CENTER, name);
            }
            LATEST | DATA_USE => c.round(r, px(look.radius()) as f32, veil(lit / 2.0)),
            CHECK => {
                c.round(r, round, veil(lit / 2.0));
                draw::text(c.dc, fonts[SMALL], if hover { text } else { muted }, inside(px(6), 0), DT_CENTER, &format!("{} · {says}", env!("CARGO_PKG_VERSION")));
            }
            NEXT | SETTINGS | SITE | RECAP_ON_SITE => {
                let label = if id == NEXT { next_says() } else { label };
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
    PASSING.set(None);
    if IsWindowVisible(hwnd) == 0 {
        TAB_ON.set(None);
        OPENED.set(None);
        LOG.set(None); // from the top again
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

/// A line of our icon's menu, that we draw. It starts as Windows wants it, so that screen readers can say it
#[repr(C)]
struct Item {
    signature: u32,
    length: u32,
    text: *const u16,
    wide: Vec<u16>,
    says: &'static str,
    icon: &'static icons::Glyph,
}
/// Only what isn't a setting, those are in the window
unsafe fn menu(hwnd: HWND) {
    let (m, look) = (CreatePopupMenu(), look::now());
    let some = [(OPEN, tr!("Open"), &icons::WINDOW), (OVERLAY_OPEN, overlay_says(), &icons::EYE), (QUIT, tr!("Quit"), &icons::CROSS)];
    let items: Vec<(usize, Item)> = some.into_iter().filter(|i| i.0 != OVERLAY_OPEN || paired()).map(|(id, says, icon)| {
        let wide = wide(says);
        (id, Item { signature: 0xAA0D_F00D, length: wide.len() as u32 - 1, text: wide.as_ptr(), wide, says, icon })
    }).collect();
    for (id, item) in &items {
        AppendMenuW(m, MF_OWNERDRAW, *id, (&raw const *item).cast());
    }
    let back = CreateSolidBrush(colour(look.surface));
    SetMenuInfo(m, &MENUINFO { cbSize: size_of::<MENUINFO>() as u32, fMask: MIM_BACKGROUND, hbrBack: back, ..std::mem::zeroed() });
    let mut at = POINT { x: 0, y: 0 };
    GetCursorPos(&mut at);
    SetForegroundWindow(hwnd); // else it stays open when you click elsewhere
    TrackPopupMenu(m, TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, null());
    DestroyMenu(m);
    DeleteObject(back);
}
unsafe fn measure(hwnd: HWND, m: &mut MEASUREITEMSTRUCT) {
    let (px, item, dc) = (scale(hwnd), &*(m.itemData as *const Item), GetDC(hwnd));
    m.itemWidth = (px(60) + draw::width(dc, fonts()[TEXT], item.says)) as u32;
    m.itemHeight = px(36) as u32;
    ReleaseDC(hwnd, dc);
}
unsafe fn menu_item(hwnd: HWND, d: &DRAWITEMSTRUCT) {
    let (px, look, item, r) = (scale(hwnd), look::now(), &*(d.itemData as *const Item), d.rcItem);
    let Some(mut c) = Canvas::new(r.right - r.left, r.bottom - r.top) else { return };
    let all = rect(0, 0, c.w, c.h);
    c.round(all, 0.0, Fill::solid(look.surface));
    let on = d.itemState & ODS_SELECTED != 0;
    if on {
        c.round(rect(px(4), px(2), c.w - px(8), c.h - px(4)), px(look.ctl()) as f32, Fill::solid(look.accent));
    }
    let ink = if on { look.on_accent() } else { look.text };
    parts::icon(&mut c, rect(px(10), px(5), px(26), px(26)), item.icon, if on { ink } else { look.accent });
    draw::text(c.dc, fonts()[TEXT], colour(ink), RECT { left: px(44), ..all }, DT_LEFT, item.says);
    BitBlt(d.hDC, r.left, r.top, c.w, c.h, c.dc, 0, 0, SRCCOPY);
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
        NEXT => {
            if screen().is_some_and(|s| s.2) {
                setup::done();
                SCREEN.set(0);
            } else {
                SCREEN.set(SCREEN.get() + 1);
            }
            update(hwnd);
        }
        BACK_TO if page() == Setup => {
            SCREEN.set(SCREEN.get().saturating_sub(1));
            update(hwnd);
        }
        RECAP_ON_SITE => {
            if let Some(path) = view(|v| v.on_site()).flatten() {
                open(&format!("{}{path}", link::site()));
            }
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
        LATEST => {
            if let Some((app, start)) = mine::with(|m| m.latest().map(|s| (s.app, s.start))) {
                open_view(hwnd, Of::Session(app, start));
            }
        }
        DATA_USE => open_view(hwnd, Of::DataUse),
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
        MANAGE => open(&format!("{}/settings#helper", link::site())),
        SETTINGS => {
            if let Status::Code(Some(Pairing { code: c, .. })) = now() {
                open(&format!("{}/settings?pair={c}#helper", link::site()))
            }
        }
        COPY => {
            if let Status::Code(Some(Pairing { code: c, .. })) = now() {
                copy(hwnd, &c)
            }
        }
        CODE_AT => open(SOURCE),
        STARTS => {
            win::start_with_windows(!win::starts_with_windows());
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
        _ if (GROUPS..GROUPS + keep::GROUPS.len()).contains(&id) => {
            keep::set_group(id - GROUPS, !keep::group(id - GROUPS)); // link.rs sees it within two seconds
            update(hwnd);
        }
        _ if (SENDS..SENDS + 3).contains(&id) => {
            keep::set_data([keep::Data::All, keep::Data::Picked, keep::Data::Nothing][id - SENDS]);
            update(hwnd);
        }
        RECAPS => {
            keep::set_recaps(!keep::recaps());
            update(hwnd);
        }
        _ if (LANGUAGES..LANGUAGES + keep::LANGUAGES.len()).contains(&id) => {
            keep::set_lang(keep::LANGUAGES[id - LANGUAGES].0);
            speak(hwnd as isize);
        }
        OPENS.. => {
            keep::set_opens(keep::OPENS.get(id - OPENS).copied().unwrap_or(keep::Opens::Nothing));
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
        WM_TIMER if w == GUEST => guest_moves(hwnd),
        WM_TIMER => {
            if !HOSTS.get() && welcomes(hwnd) && guest::welcome() {
                guest::seen();
                hosts(hwnd, true);
                guest_moves(hwnd);
            }
            if IsWindowVisible(hwnd) == 0 {
                KillTimer(hwnd, 1);
            } else if PASSING.get().is_some_and(|p| p.elapsed() > PASSES) {
                let (mut at, mut is) = (POINT { x: 0, y: 0 }, rect(0, 0, 0, 0));
                GetCursorPos(&mut at);
                GetWindowRect(hwnd, &mut is);
                if PtInRect(&is, at) != 0 {
                    PASSING.set(Some(Instant::now()));
                } else {
                    PASSING.set(None);
                    ShowWindow(hwnd, SW_HIDE);
                }
            } else if IsIconic(hwnd) == 0 && matches!(page(), Home | Details) || UNPAIRING.get().is_some() && !unpairing() {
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
            if HOSTS.get() {
                BACK.with_borrow(|b| b.as_ref().map(|b| paint_guest(hwnd, dc, &b.all)));
            }
            BACK.with_borrow(|b| b.as_ref().map(|b| BitBlt(dc, 0, 0, b.all.w, b.all.h, b.all.dc, 0, 0, SRCCOPY)));
            EndPaint(hwnd, &p);
        }
        WM_ERASEBKGND => return 1,
        WM_MEASUREITEM => {
            measure(hwnd, &mut *(l as *mut MEASUREITEMSTRUCT));
            return 1;
        }
        WM_DRAWITEM if w == 0 && (*(l as *const DRAWITEMSTRUCT)).CtlType == ODT_MENU => {
            menu_item(hwnd, &*(l as *const DRAWITEMSTRUCT));
            return 1;
        }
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
            if w & 0xffff != 0 {
                PASSING.set(None);
            }
            if w & 0xffff == 0 && keys::waiting().is_some() {
                keys::wait_for(None);
                keys::update(hwnd, paired());
                update(hwnd);
            }
        }
        WM_NCHITTEST => {
            let mut at = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
            ScreenToClient(hwnd, &mut at);
            if guest_at(hwnd, at) {
                return HTCLIENT as LRESULT;
            }
            let (x, y) = mouse(hwnd, (at.y as LPARAM) << 16 | at.x as LPARAM & 0xffff);
            let listed = view(|v| {
                let [left, top, w, h] = v.area();
                (left..left + w).contains(&x) && (top..top + h).contains(&y)
            });
            return if listed == Some(true) { HTCLIENT } else { HTCAPTION } as LRESULT; // the buttons get their own clicks
        }
        WM_LBUTTONDOWN if mouse(hwnd, l).0 >= pages::BAR - 6 && view(|v| v.bar().is_some()) == Some(true) => {
            SetCapture(hwnd);
            scroll(hwnd, |v| v.dragged(mouse(hwnd, l).1));
        }
        WM_MOUSEMOVE if GetCapture() == hwnd => scroll(hwnd, |v| v.dragged(mouse(hwnd, l).1)),
        WM_MOUSEMOVE => {
            TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 });
            let y = mouse(hwnd, l).1;
            moved(hwnd, |v| v.point(y));
        }
        WM_MOUSELEAVE => moved(hwnd, |v| v.on.take().is_some()),
        WM_LBUTTONUP if GetCapture() == hwnd => {
            ReleaseCapture();
        }
        WM_SETCURSOR if l as u32 & 0xffff == HTCLIENT => {
            let mut at = POINT { x: 0, y: 0 };
            GetCursorPos(&mut at);
            ScreenToClient(hwnd, &mut at);
            if !guest_at(hwnd, at) {
                return DefWindowProcW(hwnd, msg, w, l);
            }
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            return 1;
        }
        WM_LBUTTONUP if guest_at(hwnd, POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 }) => {
            guest::press();
            guest_moves(hwnd);
        }
        WM_LBUTTONUP => {
            let y = mouse(hwnd, l).1;
            moved(hwnd, |v| v.point(y));
            open_row(hwnd);
        }
        WM_MOUSEWHEEL => scroll(hwnd, |v| v.top - (w >> 16) as i16 as i32 * 92 / 120),
        LEARNED => update(hwnd),
        RECAP => show_recap(hwnd, w as u32, l as u64),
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
            KillTimer(hwnd, GUEST);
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
