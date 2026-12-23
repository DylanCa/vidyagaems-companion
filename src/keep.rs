// What is kept on this PC, in %APPDATA%\Vidyagaems Helper: "overlay", where the overlay was left and its settings, "paused" and "no-updates", empty files, only while sending data or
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

/// The overlay's settings, kept as "<size> <through> <x> <y>"
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Overlay {
    /// In percent, one of SIZES
    pub size: u32,
    /// Clicks go to the game under it
    pub through: bool,
    pub at: Option<(i32, i32)>,
}
pub const SIZES: [(u32, &str); 3] = [(85, "Small"), (100, "Normal"), (130, "Large")];

pub fn overlay() -> Overlay {
    read(&std::fs::read_to_string(dir().join("overlay")).unwrap_or_default())
}
fn read(s: &str) -> Overlay {
    let n: Vec<i32> = s.split(' ').filter_map(|n| n.parse().ok()).collect();
    let size = n.first().map(|s| *s as u32).filter(|s| SIZES.iter().any(|z| z.0 == *s)).unwrap_or(100);
    Overlay { size, through: n.get(1) == Some(&1), at: n.get(2).copied().zip(n.get(3).copied()) }
}
pub fn set_overlay(o: Overlay) {
    let at = o.at.map(|(x, y)| format!(" {x} {y}")).unwrap_or_default();
    let _ = std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(dir().join("overlay"), format!("{} {}{at}", o.size, o.through as u8)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_overlays_settings() {
        assert_eq!(read(""), Overlay { size: 100, through: false, at: None });
        assert_eq!(read("130 1 -1900 24"), Overlay { size: 130, through: true, at: Some((-1900, 24)) });
        assert_eq!(read("7 0 5"), Overlay { size: 100, through: false, at: None });
    }
}
