// The Vidyagaems helper: reads Steam's files on this PC (steam.rs, sessions.rs, library.rs) and tells the site what they say (link.rs), from an icon
// beside the clock. Its window (tray.rs) begins with a setup (setup.rs), then shows what this PC knows about your games (mine.rs) and a log of what was sent (sent.rs), and how much data that was (traffic.rs). It can show the step of your guide over a game (overlay.rs), with three shortcuts (keys.rs). It reads no other files, writes none but its key and
// settings (keep.rs) and its own updates (update.rs), and needs no administrator.
//   --quiet    started with Windows: no window when this PC isn't paired
//   --updated  an update just started it
//   --leave    from the uninstaller: the site takes this PC off the list, nothing else starts
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod chime;
mod details;
mod draw;
mod guest;
mod icons;
mod keep;
mod keys;
mod lang;
mod library;
mod link;
mod look;
mod mine;
mod news;
mod overlay;
mod pages;
mod parts;
mod sent;
mod sessions;
mod settings;
mod setup;
mod steam;
mod traffic;
mod tray;
mod update;
mod vdf;
mod visit;
mod win;

use std::ptr::null;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

fn main() {
    let has = |arg: &str| std::env::args().any(|a| a == arg);
    let (quiet, updated) = (has("--quiet"), has("--updated"));
    if has("--leave") {
        return link::leave();
    }
    unsafe {
        // Only once: a second start shows the first one's window
        CreateMutexW(null(), 0, win::wide("VidyagaemsHelperRuns").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            PostMessageW(FindWindowW(win::wide(tray::CLASS).as_ptr(), null()), tray::SHOW, 0, 0);
            return;
        }
    }
    if !quiet && !updated && update::first() {
        return;
    }
    keep::start();
    lang::start();
    let (asks, asked) = std::sync::mpsc::channel();
    let (check, checks) = std::sync::mpsc::channel();
    look::start();
    traffic::start();
    let hwnd = tray::start(asks, check);
    look::owner(hwnd);
    overlay::start(hwnd);
    std::thread::spawn(sessions::run);
    std::thread::spawn(move || mine::run(hwnd));
    std::thread::spawn(move || link::run(asked, |s| tray::show(hwnd, s)));
    std::thread::spawn(move || update::run(hwnd, updated, checks));
    if !quiet && (updated || keep::key().is_none()) {
        unsafe { PostMessageW(hwnd as _, tray::SHOW, 0, 0) };
    }
    tray::wait(hwnd);
    traffic::save();
}
