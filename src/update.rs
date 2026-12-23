// Updates: when someone starts it, once an hour and with "Check for updates", only from this repository's releases (FROM). A release has a small file, update.txt, with its version, the
// SHA-256 of its installer and a signature over both (installer/sign.sh). An installer only runs when the signature fits the
// public key inside this program (KEY), the file is exactly the one that was signed, and it's newer than us.
// Someone who can change the release but doesn't have the private key can't get anything installed.
// A helper built by hand has no KEY and never updates itself.
use crate::lang::{self, text};
use crate::{keep, overlay, sent, traffic, tray, win};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::Duration;
use windows_sys::Win32::Security::Cryptography::*;

const FROM: &str = "/DylanCa/vidyagaems-companion/releases";
const KEY: Option<&str> = option_env!("UPDATE_KEY");
const SOON: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(3600);
const RETRY: Duration = Duration::from_secs(600);
const MAX_SIZE: usize = 20_000_000;

/// GitHub couldn't be reached
struct Offline;

/// Someone just started us, maybe from an old installer: the latest version opens instead. True: it's on its way, we stop.
/// Without internet, or when it takes too long, this version opens
pub fn first() -> bool {
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(if keep::updates() { newer() } else { Ok(None) }));
    matches!(wait.recv_timeout(Duration::from_secs(10)), Ok(Ok(Some(file))) if install(&file, true))
}

/// What the button says
static SAYS: Mutex<&'static str> = Mutex::new(text!("Check for updates"));
pub fn says() -> &'static str {
    lang::of(*SAYS.lock().unwrap_or_else(|e| e.into_inner()))
}
fn say(hwnd: isize, what: &'static str) {
    *SAYS.lock().unwrap_or_else(|e| e.into_inner()) = what;
    tray::changed(hwnd);
}

/// Then once an hour, not while a game runs, and at once when someone asks (`checks`).
/// `updated`: an update just started us, so not again now, even if it failed
pub fn run(hwnd: isize, mut updated: bool, checks: Receiver<()>) {
    let mut wait = if updated { EVERY } else { SOON };
    loop {
        let asked = match checks.recv_timeout(wait) {
            Ok(()) => true,
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        while checks.try_recv().is_ok() {} // pressed twice
        if std::mem::take(&mut updated) {
            let _ = std::fs::remove_file(setup(env!("CARGO_PKG_VERSION"))); // the installer that brought us, done by now
        }
        if KEY.is_none() {
            say(hwnd, text!("Built by hand: it can't update itself"));
            wait = EVERY;
            continue;
        }
        if !asked && !keep::updates() {
            wait = EVERY;
            continue;
        }
        if asked {
            say(hwnd, text!("Checking…"));
        }
        let playing = !asked && (overlay::open() || sent::with(|s| s.playing.is_some()));
        let found = if playing { Err(Offline) } else { newer() };
        if let Ok(Some(file)) = &found {
            say(hwnd, text!("Updating…"));
            if install(file, tray::visible(hwnd)) {
                return tray::quit(hwnd);
            }
        }
        let (says, next) = match &found {
            Ok(None) => (text!("You have the latest version. Check again"), EVERY),
            Ok(Some(_)) => (text!("The update didn't start. Try again"), EVERY),
            Err(Offline) => (text!("Can't reach GitHub. Try again"), RETRY),
        };
        wait = next;
        if asked || matches!(found, Ok(Some(_))) {
            say(hwnd, says);
        }
    }
}

/// The installer of a newer version, checked
fn newer() -> Result<Option<PathBuf>, Offline> {
    let Some(key) = KEY.and_then(bytes) else { return Ok(None) };
    let told = win::download(&format!("{FROM}/latest/download/update.txt"), 1000).ok_or(Offline)?;
    traffic::update(told.len());
    let Some(new) = signed(&key, &String::from_utf8_lossy(&told), env!("CARGO_PKG_VERSION")) else { return Ok(None) };
    let got = win::download(&format!("{FROM}/download/v{0}/Vidyagaems-Helper-{0}-Setup.exe", new.version), MAX_SIZE).ok_or(Offline)?;
    traffic::update(got.len());
    if sha256(&got).as_ref() != Some(&new.sha256) {
        return Ok(None);
    }
    let file = setup(&new.version);
    Ok(std::fs::write(&file, got).is_ok().then_some(file))
}
fn setup(version: &str) -> PathBuf {
    std::env::temp_dir().join(format!("Vidyagaems-Helper-{version}-Setup.exe"))
}
/// The installer closes us, and starts the new version: with its window, or only its icon
fn install(file: &Path, window: bool) -> bool {
    Command::new(file).args(["/S", "/update"]).args(window.then_some("/window")).spawn().is_ok()
}

#[derive(Debug, PartialEq)]
struct New {
    version: String,
    sha256: Vec<u8>,
}
/// "<version> <SHA-256 of the installer> <signature>", when we signed it and it's newer than `ours`
fn signed(key: &[u8], line: &str, ours: &str) -> Option<New> {
    let (what, signature) = line.trim().rsplit_once(' ')?;
    let (version, sha) = what.split_once(' ')?;
    if number(version)? <= number(ours)? || !fits(key, &sha256(what.as_bytes())?, &bytes(signature)?) {
        return None;
    }
    Some(New { version: version.into(), sha256: bytes(sha).filter(|s| s.len() == 32)? })
}
/// 2.10.0 is newer than 2.9.0
fn number(version: &str) -> Option<[u32; 3]> {
    let n: Option<Vec<u32>> = version.split('.').map(|n| n.parse().ok()).collect();
    n?.try_into().ok()
}
pub fn bytes(hex: &str) -> Option<Vec<u8>> {
    if hex.len() % 2 != 0 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect()
}

fn sha256(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![0u8; 32];
    let r = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32) };
    (r == 0).then_some(out)
}
/// ECDSA on P-256, by Windows itself. `key` and `signature`: two numbers of 32 bytes each
fn fits(key: &[u8], hash: &[u8], signature: &[u8]) -> bool {
    if key.len() != 64 || signature.len() != 64 {
        return false;
    }
    let mut blob = Vec::with_capacity(72);
    blob.extend(BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob.extend(32u32.to_le_bytes());
    blob.extend(key);
    unsafe {
        let mut k = std::mem::zeroed();
        if BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, std::ptr::null_mut(), BCRYPT_ECCPUBLIC_BLOB, &mut k, blob.as_ptr(), blob.len() as u32, 0) != 0 {
            return false;
        }
        let r = BCryptVerifySignature(k, std::ptr::null(), hash.as_ptr(), hash.len() as u32, signature.as_ptr(), 64, 0);
        BCryptDestroyKey(k);
        r == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Made with installer/sign.sh and a key made for this test only
    const KEY: &str = "3d2164b3b0f7aa856e28f75c47dd0f5007df0da9e1ad431ffd7f7c83a21ed99186a8cecb57dad8f94d46f780a78a605dabf8b10d9f1fc7d970c94fb6a9f7eda5";
    const LINE: &str = "2.10.0 36b88446586b04e3c86320db363516229ae74a07ec30928b800aee7d751374da e5b40a0d006915c01e3691f21e199ab034100a4d91e46616e3826a6162eca328db951ad18bbe0cfb428f166771fbaba7214eded6b5eedfd6ad2638a6db879094";

    #[test]
    fn takes_only_what_we_signed() {
        let key = bytes(KEY).unwrap();
        let new = signed(&key, LINE, "2.9.0").unwrap();
        assert_eq!((new.version.as_str(), new.sha256), ("2.10.0", sha256(b"the installer").unwrap()));
        assert_eq!(signed(&key, &LINE.replacen("2.10.0", "2.11.0", 1), "2.9.0"), None, "another version");
        let sha = LINE.split(' ').nth(1).unwrap();
        assert_eq!(signed(&key, &LINE.replace(sha, &"0".repeat(64)), "2.9.0"), None, "another installer");
        let other = format!("{}{}", &KEY[64..], &KEY[..64]);
        assert_eq!(signed(&bytes(&other).unwrap(), LINE, "2.9.0"), None, "another key");
        assert_eq!(signed(&key, "", "2.9.0"), None);
    }
    #[test]
    fn never_goes_back() {
        let key = bytes(KEY).unwrap();
        assert_eq!(signed(&key, LINE, "2.10.0"), None);
        assert_eq!(signed(&key, LINE, "3.0.0"), None);
    }
    /// Asks GitHub: only where the installer is built (build.yml)
    #[test]
    #[ignore]
    fn downloads_from_github() {
        let got = win::download("/DylanCa/vidyagaems-companion/raw/main/Cargo.toml", 100_000).unwrap(); // sent on to another address, as releases are
        assert!(String::from_utf8(got).unwrap().contains("vidyagaems-helper"));
        assert_eq!(win::download("/DylanCa/vidyagaems-companion/raw/main/nothing", 100_000), None);
        assert_eq!(win::download("/DylanCa/vidyagaems-companion/raw/main/Cargo.toml", 10), None, "too big");
    }
}
