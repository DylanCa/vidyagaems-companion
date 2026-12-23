// What is kept on this PC, in %APPDATA%\Vidyagaems Helper: "look", the look of our window as the site sent it, "overlay", where the overlay was left and its settings, "keys", its shortcuts, "paused" and "no-updates", empty files, only while sending data or
// updating is off, "times", how long you were in each game (sessions.rs), "no-…", the kinds of data that aren't sent, "no-recap", "opens", "language", settings, "languages", empty, while the site lets it speak another language than English, "me", the SteamID this PC is paired with, "sent-…", what the site already has (news.rs), and "key", the key the site gave us. Windows encrypts it for this Windows account (DPAPI), so a copy of the file is of no use elsewhere. The key can only send this PC's Steam data.
use crate::lang::LANGS;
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
    let _ = std::fs::remove_file(dir().join("look"));
    let _ = std::fs::remove_file(dir().join("me"));
    set_languages(false);
    for what in ["sent-games", "sent-friends"] {
        let _ = std::fs::remove_file(dir().join(what));
    }
    crate::look::forget();
    send(true); // whoever pairs it next expects it to work
}

/// The SteamID this PC is paired with, so our window knows it without the site
pub fn me() -> Option<String> {
    std::fs::read_to_string(dir().join("me")).ok()
}
pub fn set_me(id: &str) {
    if me().as_deref() != Some(id) {
        let _ = std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(dir().join("me"), id));
    }
}

/// The window's look, as the site sent it (look.rs)
pub fn look() -> Option<String> {
    std::fs::read_to_string(dir().join("look")).ok()
}
pub fn set_look(m: &str) {
    let _ = std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(dir().join("look"), m));
}

/// The setting "Send data"
pub fn sends() -> bool {
    !dir().join("paused").exists()
}
pub fn send(on: bool) {
    turn("paused", on);
}
/// The kinds of data, each with a switch of its own. "Send data" is the one for all of them
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Game,
    Playtime,
    Unlocks,
    Sessions,
    /// How long the game was in front, in a session
    Times,
    Facts,
    /// Friends' activity
    Friends,
}
/// And the file that's there while it's off
pub const KINDS: [(Kind, &str); 7] = [
    (Kind::Game, "no-game"),
    (Kind::Playtime, "no-playtime"),
    (Kind::Unlocks, "no-unlocks"),
    (Kind::Sessions, "no-sessions"),
    (Kind::Times, "no-times"),
    (Kind::Facts, "no-facts"),
    (Kind::Friends, "no-friends"),
];
/// Is this kind on? It's only sent when "Send data" is on too
pub fn kind(k: Kind) -> bool {
    !dir().join(KINDS[k as usize].1).exists()
}
pub fn set_kind(k: Kind, on: bool) {
    turn(KINDS[k as usize].1, on);
}
/// Are play sessions kept from the site, and since when
pub fn sessions_off() -> Option<u64> {
    let at = |file: &str| std::fs::metadata(dir().join(file)).and_then(|m| m.modified()).ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs());
    [at("paused"), at("no-sessions")].into_iter().flatten().min()
}
/// The setting "Recap when a game closes"
pub fn recaps() -> bool {
    !dir().join("no-recap").exists()
}
pub fn set_recaps(on: bool) {
    turn("no-recap", on);
}

/// What happens when a game with a guide starts
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Opens {
    Nothing,
    Overlay,
    Browser,
}
pub const OPENS: [(Opens, &str); 3] = [(Opens::Nothing, "Nothing"), (Opens::Overlay, "Show overlay"), (Opens::Browser, "Open guide")];
pub fn opens() -> Opens {
    let kept = std::fs::read_to_string(dir().join("opens")).ok().and_then(|n| n.trim().parse::<usize>().ok());
    kept.and_then(|n| OPENS.get(n)).map_or(Opens::Overlay, |o| o.0)
}
pub fn set_opens(what: Opens) {
    let n = OPENS.iter().position(|o| o.0 == what).unwrap_or(0);
    let _ = std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(dir().join("opens"), n.to_string()));
}

/// The language of the helper: Windows' own, or one of lang.rs's, by its code
pub const LANGUAGES: [(&str, &str); LANGS.len() + 1] = {
    let mut out = [("", "Automatic"); LANGS.len() + 1];
    let mut i = 0;
    while i < LANGS.len() {
        out[i + 1] = (LANGS[i].0, LANGS[i].1);
        i += 1;
    }
    out
};
/// May it be in another language than English? The site says so
pub fn languages() -> bool {
    dir().join("languages").exists()
}
/// True: that changed
pub fn set_languages(on: bool) -> bool {
    let changed = languages() != on;
    if changed {
        turn("languages", !on); // a file that's there while it's on
        crate::lang::start();
    }
    changed
}
pub fn lang() -> Option<String> {
    std::fs::read_to_string(dir().join("language")).ok().filter(|l| LANGS.iter().any(|o| o.0 == l))
}
pub fn set_lang(code: &str) {
    let _ = std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(dir().join("language"), code));
}

/// How long you were in each game, as sessions.rs writes it
pub fn times() -> String {
    std::fs::read_to_string(dir().join("times")).unwrap_or_default()
}
pub fn save_times(s: &str) {
    whole("times", s);
}
/// Never half written: another file takes its place
fn whole(file: &str, s: &str) {
    let new = dir().join(format!("{file}.new"));
    let _ = std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(&new, s)).and_then(|_| std::fs::rename(&new, dir().join(file)));
}

/// What the site has confirmed it has, as news.rs writes it
pub fn sent(what: &str) -> Option<String> {
    std::fs::read_to_string(dir().join(what)).ok()
}
pub fn set_sent(what: &str, s: &str) {
    if !cfg!(test) {
        whole(what, s);
    }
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

/// The overlay's settings, kept as "<size> <its switches> <x> <y>"
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Overlay {
    /// In percent, one of SIZES
    pub size: u32,
    /// Clicks go to the game under it
    pub through: bool,
    /// Straight on the game, without a background. Clicks always go through
    pub bare: bool,
    /// No sound when something is unlocked
    pub quiet: bool,
    /// Unlocks aren't shown big
    pub small: bool,
    pub at: Option<(i32, i32)>,
}
pub const SIZES: [(u32, &str); 3] = [(85, "Small"), (100, "Normal"), (130, "Large")];

pub fn overlay() -> Overlay {
    read(&std::fs::read_to_string(dir().join("overlay")).unwrap_or_default())
}
fn read(s: &str) -> Overlay {
    let n: Vec<i32> = s.split(' ').filter_map(|n| n.parse().ok()).collect();
    let size = n.first().map(|s| *s as u32).filter(|s| SIZES.iter().any(|z| z.0 == *s)).unwrap_or(100);
    let on = |flag: i32| n.get(1).is_some_and(|f| f & flag != 0);
    Overlay { size, through: on(1), bare: on(2), quiet: on(4), small: on(8), at: n.get(2).copied().zip(n.get(3).copied()) }
}
pub fn set_overlay(o: Overlay) {
    let flags = o.through as i32 | (o.bare as i32) << 1 | (o.quiet as i32) << 2 | (o.small as i32) << 3;
    let at = o.at.map(|(x, y)| format!(" {x} {y}")).unwrap_or_default();
    let _ = std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(dir().join("overlay"), format!("{} {flags}{at}", o.size)));
}

/// The overlay's shortcuts, as keys.rs reads them: show or hide, done, skip. 0: off
const KEYS: [u16; 3] = [0x0378, 0x0379, 0x037a]; // Ctrl+Shift+F9, F10, F11
pub fn keys() -> [u16; 3] {
    read_keys(&std::fs::read_to_string(dir().join("keys")).unwrap_or_default())
}
fn read_keys(s: &str) -> [u16; 3] {
    let n: Vec<u16> = s.split(' ').filter_map(|n| n.parse().ok()).collect();
    n.try_into().unwrap_or(KEYS)
}
pub fn set_keys(k: [u16; 3]) {
    let _ = std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(dir().join("keys"), k.map(|n| n.to_string()).join(" ")));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_a_file_for_each_kind() {
        assert!(KINDS.iter().enumerate().all(|(i, k)| k.0 as usize == i));
    }

    #[test]
    fn reads_the_shortcuts() {
        assert_eq!(read_keys(""), KEYS);
        assert_eq!(read_keys("888 0 890"), [888, 0, 890]);
        assert_eq!(read_keys("888 70000 890"), KEYS);
    }

    #[test]
    fn reads_the_overlays_settings() {
        let usual = Overlay { size: 100, through: false, bare: false, quiet: false, small: false, at: None };
        assert_eq!(read(""), usual);
        assert_eq!(read("130 1 -1900 24"), Overlay { size: 130, through: true, at: Some((-1900, 24)), ..usual });
        assert_eq!(read("7 14 5"), Overlay { bare: true, quiet: true, small: true, ..usual });
    }
}
