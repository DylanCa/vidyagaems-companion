// Keyboard shortcuts for the overlay: show or hide it, mark what's at the top as done, skip it. Windows tells us when one of these
// three is pressed (RegisterHotKey) and nothing about any other key: we don't listen to the keyboard. The last two are only taken while
// the overlay is open. Changed or turned off in a small window, from the menu.
use crate::draw::{self, rect};
use crate::win::wide;
use crate::{keep, overlay};
use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const SHOW: usize = 0;
pub const DONE: usize = 1;
pub const SKIP: usize = 2;
const DOES: [&str; 3] = ["Show or hide the overlay", "Mark what's at the top as done", "Skip what's at the top"];
const CLASS: &str = "VidyagaemsKeys";
const CLEAR: usize = 10; // and the next ones: the "Off" buttons
const BOX: usize = 20; // and the next ones: where a shortcut is typed

thread_local! {
    static OWNER: Cell<HWND> = const { Cell::new(null_mut()) };
    static WINDOW: Cell<HWND> = const { Cell::new(null_mut()) };
    /// Registered with Windows now, 0 for none
    static TAKEN: Cell<[u16; 3]> = const { Cell::new([0; 3]) };
}

/// A shortcut as Windows' own shortcut box writes it: the key, and Shift 1, Ctrl 2, Alt 4 in the higher byte
fn parts(key: u16) -> (u32, u32) {
    let (vk, held) = (key as u8 as u32, (key >> 8) as u32);
    let mods = [(HOTKEYF_SHIFT, MOD_SHIFT), (HOTKEYF_CONTROL, MOD_CONTROL), (HOTKEYF_ALT, MOD_ALT)];
    (vk, mods.into_iter().filter(|(flag, _)| held & flag != 0).fold(0, |all, (_, m)| all | m))
}
/// "Ctrl+Shift+F9", or nothing when it's off
pub fn name(which: usize) -> String {
    said(keep::keys()[which])
}
fn said(key: u16) -> String {
    let (vk, mods) = parts(key);
    if vk == 0 {
        return String::new();
    }
    let mut key_name = [0u16; 40];
    let more = ((key >> 8) as u32 & HOTKEYF_EXT != 0) as u32;
    let n = unsafe { GetKeyNameTextW((MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) << 16 | more << 24) as i32, key_name.as_mut_ptr(), 40) };
    let held = [(MOD_CONTROL, "Ctrl+"), (MOD_SHIFT, "Shift+"), (MOD_ALT, "Alt+")];
    held.into_iter().filter(|(m, _)| mods & m != 0).map(|h| h.1).chain([String::from_utf16_lossy(&key_name[..n.max(0) as usize]).as_str()]).collect()
}

/// Takes the shortcuts that count now, on the main window's thread
pub unsafe fn update(owner: HWND, paired: bool) {
    OWNER.set(owner);
    let on = |i: usize| paired && WINDOW.get().is_null() && (i == SHOW || overlay::open());
    let (old, keys) = (TAKEN.get(), keep::keys());
    let now = [SHOW, DONE, SKIP].map(|i| if on(i) { keys[i] } else { 0 });
    if old == now {
        return;
    }
    for i in 0..3 {
        if old[i] != 0 {
            UnregisterHotKey(owner, i as i32);
        }
    }
    TAKEN.set([SHOW, DONE, SKIP].map(|i| if take(owner, i, now[i]) { now[i] } else { 0 }));
}
unsafe fn take(hwnd: HWND, id: usize, key: u16) -> bool {
    let (vk, mods) = parts(key);
    vk != 0 && RegisterHotKey(hwnd, id as i32, mods | MOD_NOREPEAT, vk) != 0
}
pub fn pressed(which: usize) {
    match which {
        SHOW => overlay::toggle(),
        DONE => overlay::press("tick"),
        SKIP => overlay::press("skip"),
        _ => {}
    }
}

// ---------- the window to change them ----------
const WIDTH: i32 = 440;
const HEIGHT: i32 = 196;
const ROW: i32 = 44;

pub unsafe fn open(owner: HWND) {
    if WINDOW.get().is_null() {
        let icc = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_HOTKEY_CLASS };
        InitCommonControlsEx(&icc);
        let (class, inst) = (wide(CLASS), GetModuleHandleW(null()));
        let wc = WNDCLASSW { lpfnWndProc: Some(window), hInstance: inst, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let hwnd = CreateWindowExW(WS_EX_CONTROLPARENT, class.as_ptr(), wide("Overlay shortcuts").as_ptr(), style, CW_USEDEFAULT, CW_USEDEFAULT, 0, 0, null_mut(), null_mut(), inst, null());
        if hwnd.is_null() {
            return;
        }
        WINDOW.set(hwnd);
        update(owner, true); // none while it's open: else we'd take what is typed here
        let dpi = GetDpiForWindow(hwnd).max(96);
        let px = |n: i32| n * dpi as i32 / 96;
        let mut size = rect(0, 0, px(WIDTH), px(HEIGHT));
        AdjustWindowRectExForDpi(&mut size, style, 0, WS_EX_CONTROLPARENT, dpi);
        SetWindowPos(hwnd, null_mut(), 0, 0, size.right - size.left, size.bottom - size.top, SWP_NOMOVE | SWP_NOZORDER);
        let font = CreateFontW(-px(14), 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide("Segoe UI").as_ptr());
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, font as isize);
        let child = |class: *const u16, label: &str, style: u32, id: usize, r: RECT| {
            let h = CreateWindowExW(0, class, wide(label).as_ptr(), WS_CHILD | WS_VISIBLE | style, r.left, r.top, r.right - r.left, r.bottom - r.top, hwnd, id as HMENU, inst, null());
            SendMessageW(h, WM_SETFONT, font as WPARAM, 1);
            h
        };
        for (i, key) in keep::keys().into_iter().enumerate() {
            let y = px(16 + i as i32 * ROW);
            let h = child(HOTKEY_CLASS, DOES[i], WS_TABSTOP | WS_BORDER, BOX + i, rect(px(222), y, px(140), px(26)));
            // A key alone, or with Shift, is one the game needs
            SendMessageW(h, HKM_SETRULES, (HKCOMB_NONE | HKCOMB_S) as WPARAM, (HOTKEYF_CONTROL | HOTKEYF_SHIFT) as LPARAM);
            SendMessageW(h, HKM_SETHOTKEY, key as WPARAM, 0);
            child(wide("BUTTON").as_ptr(), "Off", WS_TABSTOP, CLEAR + i, rect(px(372), y, px(52), px(26)));
        }
        ShowWindow(hwnd, SW_SHOWNORMAL);
    }
    SetForegroundWindow(WINDOW.get());
}

unsafe fn typed(hwnd: HWND, i: usize) -> u16 {
    SendMessageW(GetDlgItem(hwnd, (BOX + i) as i32), HKM_GETHOTKEY, 0, 0) as u16
}
/// Why a shortcut can't work, if so
unsafe fn trouble(hwnd: HWND, keys: [u16; 3]) -> Option<String> {
    for (i, key) in keys.into_iter().enumerate().filter(|k| k.1 != 0) {
        if keys[..i].contains(&key) {
            return Some(format!("{} is there twice", said(key)));
        }
        if !take(hwnd, i, key) {
            return Some(format!("Another program has {}", said(key)));
        }
        UnregisterHotKey(hwnd, i as i32);
    }
    None
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut p: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut p);
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            let px = |n: i32| n * dpi / 96;
            let font = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HFONT;
            let back = CreateSolidBrush(draw::BG);
            FillRect(dc, &rect(0, 0, px(WIDTH), px(HEIGHT)), back);
            DeleteObject(back);
            for (i, does) in DOES.into_iter().enumerate() {
                draw::text(dc, font, draw::TEXT, rect(px(16), px(16 + i as i32 * ROW), px(200), px(26)), DT_LEFT, does);
            }
            let (colour, line) = trouble(hwnd, keep::keys()).map_or((draw::MUTED, "Click a box, then press the keys".to_string()), |t| (draw::YELLOW, t));
            draw::text(dc, font, colour, rect(px(16), px(154), px(WIDTH - 32), px(26)), DT_LEFT, &line);
            EndPaint(hwnd, &p);
        }
        WM_COMMAND => {
            let (id, what) = (w & 0xffff, (w >> 16) as u32);
            if (CLEAR..CLEAR + 3).contains(&id) {
                SendMessageW(GetDlgItem(hwnd, (id - CLEAR + BOX) as i32), HKM_SETHOTKEY, 0, 0);
            }
            if (CLEAR..CLEAR + 3).contains(&id) || what == EN_CHANGE {
                // Only Ctrl so far, say: the key is still to come
                keep::set_keys([0, 1, 2].map(|i| Some(typed(hwnd, i)).filter(|k| k & 0xff != 0).unwrap_or(0)));
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_DESTROY => {
            WINDOW.set(null_mut());
            DeleteObject(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HGDIOBJ);
            update(OWNER.get(), true);
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_shortcut() {
        assert_eq!(parts(0x0378), (0x78, MOD_CONTROL | MOD_SHIFT));
        assert_eq!(parts(0x0441), (0x41, MOD_ALT));
        assert_eq!((said(0), said(0x0378)), (String::new(), "Ctrl+Shift+F9".to_string()));
    }
}
