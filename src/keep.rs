// What is kept on this PC, in %APPDATA%\Vidyagaems Helper: "paused" and "no-updates", empty files, only while sending data or
// updating is off, and "key", the key the site gave us. Windows encrypts it for this Windows account (DPAPI), so a copy of the file is of no use elsewhere. The key can only send this PC's Steam data.
use crate::win;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Vidyagaems Helper")
}
fn file() -> PathBuf {
    dir().join("key")
}

pub fn key() -> Option<String> {
    String::from_utf8(win::unprotect(&std::fs::read(file()).ok()?)?).ok()
}

pub fn save(key: &str) {
    let path = file();
    if let (Some(dir), Some(secret)) = (path.parent(), win::protect(key.as_bytes())) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(&path, secret);
    }
}

pub fn forget() {
    let _ = std::fs::remove_file(file());
    send(true); // whoever pairs it next expects it to work
}

/// The setting "Send data"
pub fn sends() -> bool {
    !dir().join("paused").exists()
}
pub fn send(on: bool) {
    turn("paused", on);
}
/// The setting "Update by itself"
pub fn updates() -> bool {
    !dir().join("no-updates").exists()
}
pub fn update(on: bool) {
    turn("no-updates", on);
}
fn turn(off: &str, on: bool) {
    let off = dir().join(off);
    let _ = if on { std::fs::remove_file(off) } else { std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(off, "")) };
}
