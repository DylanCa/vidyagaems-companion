// The few things asked of Windows itself: the registry, whose window is in front and when something was last touched, encrypting the key, starting with Windows, downloading an update.
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, FILETIME, STILL_ACTIVE, SYSTEMTIME};
use windows_sys::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, GetUserDefaultUILanguage, LCIDToLocaleName, DATE_SHORTDATE, TIME_NOSECONDS};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::Input::XboxController::XInputGetState;
use windows_sys::Win32::UI::Input::{GetRawInputDeviceInfoW, GetRawInputDeviceList, RAWINPUTDEVICELIST, RIDI_DEVICEINFO, RIDI_DEVICENAME, RID_DEVICE_INFO, RIM_TYPEHID};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// Text for Windows: UTF-16, ends with a zero
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The language Windows is in, "fr" for all kinds of French
pub fn lang() -> String {
    let mut name = [0u16; 85]; // LOCALE_NAME_MAX_LENGTH
    let n = unsafe { LCIDToLocaleName(GetUserDefaultUILanguage() as u32, name.as_mut_ptr(), name.len() as i32, 0) };
    String::from_utf16_lossy(&name[..(n.max(1) - 1) as usize]).split('-').next().unwrap_or("").into()
}

/// The time now, as this PC writes it
pub fn clock() -> String {
    written(null())
}
fn written(t: *const SYSTEMTIME) -> String {
    let mut buf = [0u16; 40];
    let n = unsafe { GetTimeFormatEx(null(), TIME_NOSECONDS, t, null(), buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

/// A unix time on this PC's clock
fn here(at: u64) -> Option<SYSTEMTIME> {
    let t = (at + FROM_1601) * 10_000_000;
    let t = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    unsafe {
        let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = std::mem::zeroed();
        (FileTimeToSystemTime(&t, &mut utc) != 0 && SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) != 0).then_some(local)
    }
}
/// The date and the time of a unix time, as this PC writes them
pub fn date(at: u64) -> (String, String) {
    let Some(local) = here(at) else { return Default::default() };
    let mut buf = [0u16; 40];
    let n = unsafe { GetDateFormatEx(null(), DATE_SHORTDATE, &local, null(), buf.as_mut_ptr(), buf.len() as i32, null()) };
    (String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize]), written(&local))
}
/// The day, as "2026-12-24"
pub fn day(at: u64) -> String {
    here(at).map_or(String::new(), |t| format!("{}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay))
}
/// The same moment on this PC's clock, as seconds since 1970 there
pub fn local(at: u64) -> u64 {
    let Some(local) = here(at) else { return at };
    let mut out: FILETIME = unsafe { std::mem::zeroed() };
    if unsafe { SystemTimeToFileTime(&local, &mut out) } == 0 {
        return at;
    }
    (((out.dwHighDateTime as u64) << 32 | out.dwLowDateTime as u64) / 10_000_000).saturating_sub(FROM_1601)
}
/// Windows counts from 1601: this many seconds before unix time
const FROM_1601: u64 = 11_644_473_600;

/// Unix time
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// "2026-12-22 21:05:54" on this PC's clock, as unix time
pub fn unix(at: &str) -> Option<u64> {
    let n: Vec<u16> = at.split(['-', ' ', ':']).map_while(|n| n.parse().ok()).collect();
    let &[year, month, day, hour, minute, second] = &n[..] else { return None };
    let local = SYSTEMTIME { wYear: year, wMonth: month, wDayOfWeek: 0, wDay: day, wHour: hour, wMinute: minute, wSecond: second, wMilliseconds: 0 };
    unsafe {
        let (mut utc, mut t): (SYSTEMTIME, FILETIME) = std::mem::zeroed();
        if TzSpecificLocalTimeToSystemTime(null(), &local, &mut utc) == 0 || SystemTimeToFileTime(&utc, &mut t) == 0 {
            return None;
        }
        // From 1601, in tenths of a microsecond
        (((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) / 10_000_000).checked_sub(FROM_1601)
    }
}

/// The program whose window is in front, as a number. Which program that is isn't looked up
pub fn pid_in_front() -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid
}

/// Seconds since the mouse, the keyboard or a controller was touched. 0 as well when it's `far` or longer and there's a
/// controller Windows says nothing about (not Xbox's kind): someone may be playing with it.
pub fn idle(far: u64) -> u64 {
    static PADS: Mutex<([u32; 4], u32)> = Mutex::new(([0; 4], 0)); // how often each changed, and when that was last seen
    unsafe {
        let now = GetTickCount();
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: now };
        GetLastInputInfo(&mut last);
        let mut pads = PADS.lock().unwrap_or_else(|e| e.into_inner());
        for i in 0..4 {
            let mut state = std::mem::zeroed();
            if XInputGetState(i as u32, &mut state) == 0 && state.dwPacketNumber != pads.0[i] {
                pads.0[i] = state.dwPacketNumber;
                pads.1 = now;
            }
        }
        // These go round after 49 days
        let quiet = now.wrapping_sub(last.dwTime).min(now.wrapping_sub(pads.1)) as u64 / 1000;
        if quiet >= far && other_pad() { 0 } else { quiet }
    }
}
unsafe fn other_pad() -> bool {
    let (mut n, one) = (0, size_of::<RAWINPUTDEVICELIST>() as u32);
    GetRawInputDeviceList(null_mut(), &mut n, one);
    let mut list: Vec<RAWINPUTDEVICELIST> = vec![std::mem::zeroed(); n as usize + 8];
    n = list.len() as u32;
    let got = GetRawInputDeviceList(list.as_mut_ptr(), &mut n, one);
    list.iter().take(if got == u32::MAX { 0 } else { got as usize }).filter(|d| d.dwType == RIM_TYPEHID).any(|d| {
        let mut info: RID_DEVICE_INFO = std::mem::zeroed();
        let mut size = size_of::<RID_DEVICE_INFO>() as u32;
        info.cbSize = size;
        GetRawInputDeviceInfoW(d.hDevice, RIDI_DEVICEINFO, (&raw mut info).cast(), &mut size);
        let hid = info.Anonymous.hid;
        if (hid.usUsagePage, matches!(hid.usUsage, 4 | 5)) != (1, true) {
            return false; // not a joystick or gamepad
        }
        let (mut name, mut len) = ([0u16; 300], 300);
        GetRawInputDeviceInfoW(d.hDevice, RIDI_DEVICENAME, name.as_mut_ptr().cast(), &mut len);
        !String::from_utf16_lossy(&name).contains("IG_") // what Windows puts in the name of Xbox's kind
    })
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
