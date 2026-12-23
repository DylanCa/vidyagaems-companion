// The few things asked of Windows itself: the registry, encrypting the key, starting with Windows, downloading an update.
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, STILL_ACTIVE};
use windows_sys::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

/// Text for Windows: UTF-16, ends with a zero
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The time now, as this PC writes it
pub fn clock() -> String {
    let mut buf = [0u16; 40];
    let n = unsafe { GetTimeFormatEx(null(), TIME_NOSECONDS, null(), null(), buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

// ---------- the registry, only the current user's part ----------
fn number(key: &str, name: &str) -> u32 {
    let (mut v, mut size) = (0u32, 4u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_DWORD, null_mut(), (&raw mut v).cast(), &mut size) };
    if r == 0 { v } else { 0 }
}

fn text(key: &str, name: &str) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut size) };
    (r == 0).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

pub struct SteamRegistry {
    pub path: PathBuf,
    /// Steam's process is alive
    pub running: bool,
    /// Who is signed in, 0 = nobody
    pub account: u32,
    /// The game that runs, 0 = none
    pub app: u32,
}

pub fn steam_registry() -> SteamRegistry {
    const STEAM: &str = r"Software\Valve\Steam";
    const ACTIVE: &str = r"Software\Valve\Steam\ActiveProcess";
    SteamRegistry {
        path: text(STEAM, "SteamPath").unwrap_or_default().into(),
        running: alive(number(ACTIVE, "pid")),
        account: number(ACTIVE, "ActiveUser"),
        app: number(STEAM, "RunningAppID"),
    }
}

fn alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0;
        let ok = GetExitCodeProcess(h, &mut code) != 0 && code == STILL_ACTIVE as u32;
        CloseHandle(h);
        ok
    }
}

/// Windows' own setting: apps are light
pub fn light() -> bool {
    number(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme") == 1
}

// ---------- starting with Windows ----------
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Vidyagaems Helper";

pub fn starts_with_windows() -> bool {
    text(RUN, NAME).is_some()
}

pub fn start_with_windows(on: bool) {
    let (key, name) = (wide(RUN), wide(NAME));
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let v = wide(&format!("\"{}\" --quiet", exe.display()));
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, v.as_ptr().cast(), (v.len() * 2) as u32);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
        }
    }
}

// ---------- encrypted for this Windows account ----------
type Crypt = unsafe fn(&CRYPT_INTEGER_BLOB, &mut CRYPT_INTEGER_BLOB) -> i32;

fn crypt(data: &[u8], with: Crypt) -> Option<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
    let mut to = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    unsafe {
        if with(&from, &mut to) == 0 {
            return None;
        }
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        LocalFree(to.pbData.cast());
        Some(out)
    }
}

pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    crypt(data, |from, to| unsafe { CryptProtectData(from, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, to) })
}
pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    crypt(data, |from, to| unsafe { CryptUnprotectData(from, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, to) })
}

// ---------- a file from github.com ----------
struct Http(*mut std::ffi::c_void);
impl Drop for Http {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// None: it isn't there, it's bigger than `max`, or GitHub can't be reached
pub fn download(path: &str, max: usize) -> Option<Vec<u8>> {
    let some = |h: *mut std::ffi::c_void| (!h.is_null()).then_some(Http(h));
    unsafe {
        let web = some(WinHttpOpen(wide(NAME).as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
        WinHttpSetTimeouts(web.0, 5000, 5000, 10000, 10000);
        let site = some(WinHttpConnect(web.0, wide("github.com").as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let ask = some(WinHttpOpenRequest(site.0, wide("GET").as_ptr(), wide(path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE))?;
        if WinHttpSendRequest(ask.0, null(), 0, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(ask.0, null_mut()) == 0 {
            return None;
        }
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(ask.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), (&raw mut status).cast(), &mut size, null_mut());
        if status != 200 {
            return None;
        }
        let (mut out, mut part) = (Vec::new(), vec![0u8; 65536]);
        loop {
            let mut n = 0;
            if WinHttpReadData(ask.0, part.as_mut_ptr().cast(), part.len() as u32, &mut n) == 0 || out.len() + n as usize > max {
                return None;
            }
            if n == 0 {
                return Some(out);
            }
            out.extend(&part[..n as usize]);
        }
    }
}
