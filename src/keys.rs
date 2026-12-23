// Keyboard shortcuts for the overlay: show or hide it, mark what's at the top as done, skip it. Windows tells us when one of these
// three is pressed (RegisterHotKey) and nothing about any other key: we don't listen to the keyboard. The last two are only taken while
// the overlay is open. Changed or turned off on the settings page.
use crate::lang::tr;
use crate::{keep, overlay};
use std::cell::Cell;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::Controls::{HOTKEYF_ALT, HOTKEYF_CONTROL, HOTKEYF_EXT, HOTKEYF_SHIFT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub const SHOW: usize = 0;
pub const DONE: usize = 1;
pub const SKIP: usize = 2;

thread_local! {
    static OWNER: Cell<HWND> = const { Cell::new(null_mut()) };
    static WAITING: Cell<Option<usize>> = const { Cell::new(None) };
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
    let held = [(MOD_CONTROL, "Ctrl+"), (MOD_SHIFT, tr!("Shift+")), (MOD_ALT, "Alt+")];
    held.into_iter().filter(|(m, _)| mods & m != 0).map(|h| h.1).chain([String::from_utf16_lossy(&key_name[..n.max(0) as usize]).as_str()]).collect()
}

/// Takes the shortcuts that count now, on the main window's thread
pub unsafe fn update(owner: HWND, paired: bool) {
    OWNER.set(owner);
    let on = |i: usize| paired && WAITING.get().is_none() && (i == SHOW || overlay::open());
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

// ---------- changing them, on the settings page ----------
/// The shortcut that waits for its keys, if one does
pub fn waiting() -> Option<usize> {
    WAITING.get()
}
/// None are taken meanwhile: else we'd never see what is typed. Call `update` after it
pub fn wait_for(which: Option<usize>) {
    WAITING.set(which);
}
/// A key while one waits. True: that's over
pub unsafe fn typed(key: VIRTUAL_KEY, l: LPARAM) -> bool {
    let Some(which) = WAITING.get() else { return false };
    let held = |k: VIRTUAL_KEY| GetKeyState(k as i32) < 0;
    let Some(new) = shortcut(key, held(VK_SHIFT), held(VK_CONTROL), held(VK_MENU), l >> 24 & 1 != 0) else { return false };
    if key != VK_ESCAPE {
        let mut keys = keep::keys();
        keys[which] = new;
        keep::set_keys(keys);
    }
    WAITING.set(None);
    true
}
/// None: the key is still to come. 0: off
fn shortcut(key: VIRTUAL_KEY, shift: bool, ctrl: bool, alt: bool, more: bool) -> Option<u16> {
    match key {
        VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN => None,
        VK_BACK | VK_DELETE | VK_ESCAPE if !shift && !ctrl && !alt => Some(0),
        _ => {
            // A key alone, or with Shift, is one the game needs
            let (shift, ctrl) = if ctrl || alt { (shift, ctrl) } else { (true, true) };
            let held = [(shift, HOTKEYF_SHIFT), (ctrl, HOTKEYF_CONTROL), (alt, HOTKEYF_ALT), (more, HOTKEYF_EXT)];
            Some(key & 0xff | (held.into_iter().filter(|h| h.0).fold(0, |all, h| all | h.1) as u16) << 8)
        }
    }
}
/// For its row: its keys, or why they can't work
pub fn says(which: usize) -> String {
    if WAITING.get() == Some(which) {
        return tr!("Press the keys…").into();
    }
    let keys = keep::keys();
    let (key, owner) = (keys[which], OWNER.get());
    if key == 0 {
        return tr!("Off").into();
    }
    if keys[..which].contains(&key) {
        return tr!("{0} is there twice", said(key));
    }
    let ours = TAKEN.get()[which] == key || unsafe { take(owner, which, key) && UnregisterHotKey(owner, which as i32) != 0 };
    if ours { said(key) } else { tr!("Another program has {0}", said(key)) }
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

    #[test]
    fn makes_a_shortcut_of_what_is_typed() {
        assert_eq!(shortcut(VK_CONTROL, false, true, false, false), None);
        assert_eq!(shortcut(VK_F9, true, true, false, false), Some(0x0378));
        assert_eq!(shortcut(VK_F9, false, false, false, false), Some(0x0378)); // alone: with Ctrl and Shift
        assert_eq!(shortcut(VK_A, false, false, true, false), Some(0x0441));
        assert_eq!(shortcut(VK_DELETE, false, false, false, true), Some(0));
        assert_eq!(shortcut(VK_DELETE, false, true, false, true), Some(0x0a2e));
    }
}
