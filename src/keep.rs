// What is kept on this PC, in %APPDATA%\Vidyagaems Helper: "look", the look of our window as the site sent it, "overlay", where the overlay was left and its settings, "overlay-games", its place and size in each game, "keys", its shortcuts, "paused" and "no-updates", empty files, only while sending data or
// updating is off, "times", how long you were in each game (sessions.rs), "no-…", the kinds of data that aren't sent, "picks", empty, while those are picked one by one, "no-recap", "opens", "language", settings, "setup", which of its screens you went through (setup.rs), "languages", empty, while the site lets it speak another language than English, "per-game", the same for the overlay's place in each game, "me", the SteamID this PC is paired with, "sent-…", what the site already has (news.rs), "traffic", how much data went out and in (traffic.rs), "data-use", empty, while the site lets our window show that, and "key", the key the site gave us. Windows encrypts it for this Windows account (DPAPI), so a copy of the file is of no use elsewhere. The key can only send this PC's Steam data.
use crate::lang::LANGS;
use crate::win;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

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
    set_per_game(false);
    crate::traffic::show(false);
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
/// The setting "Send all public data"
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Data {
    All,
    /// Each group has its own switch
    Picked,
    Nothing,
}
pub fn data() -> Data {
    match sends() {
        false => Data::Nothing,
        _ if dir().join("picks").exists() || KINDS.iter().any(|k| !kind(k.0)) => Data::Picked,
        _ => Data::All,
    }
}
pub fn set_data(d: Data) {
    if d == Data::All {
        KINDS.iter().for_each(|k| set_kind(k.0, true));
    }
    turn("picks", d != Data::Picked); // a file that's there while it's on
    send(d != Data::Nothing);
}
/// The kinds that go on and off together
pub const GROUPS: [&[Kind]; 4] = [&[Kind::Game], &[Kind::Playtime, Kind::Sessions, Kind::Times], &[Kind::Unlocks, Kind::Facts], &[Kind::Friends]];
/// Off only when nothing of it is sent
pub fn group(n: usize) -> bool {
    GROUPS[n].iter().any(|k| kind(*k))
}
pub fn set_group(n: usize, on: bool) {
    GROUPS[n].iter().for_each(|k| set_kind(*k, on));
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
/// As they are kept: by their place
pub const OPENS: [Opens; 3] = [Opens::Nothing, Opens::Overlay, Opens::Browser];
pub fn opens() -> Opens {
    let kept = std::fs::read_to_string(dir().join("opens")).ok().and_then(|n| n.trim().parse::<usize>().ok());
    kept.and_then(|n| OPENS.get(n)).copied().unwrap_or(Opens::Overlay)
}
pub fn set_opens(what: Opens) {
    let n = OPENS.iter().position(|o| *o == what).unwrap_or(0);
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

/// How much data went out and in, as traffic.rs writes it
pub fn traffic() -> Option<String> {
    if cfg!(test) { None } else { std::fs::read_to_string(dir().join("traffic")).ok() }
}
pub fn save_traffic(s: &str) {
    if !cfg!(test) {
        whole("traffic", s);
    }
}
/// May the window show it? The site says so
pub fn data_use() -> bool {
    dir().join("data-use").exists()
}
pub fn set_data_use(on: bool) {
    if data_use() != on {
        turn("data-use", !on); // a file that's there while it's on
    }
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

/// The last thing added to the setup (setup.rs) that was seen, 0: none
pub fn seen() -> u32 {
    std::fs::read_to_string(dir().join("setup")).ok().and_then(|n| n.trim().parse().ok()).unwrap_or(0)
}
pub fn set_seen(n: u32) {
    let _ = std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(dir().join("setup"), n.to_string()));
}
/// Whoever had the helper before its setup and never touched the overlay keeps it as they know it
pub fn start() {
    if seen() == 0 && file().exists() && !dir().join("overlay").exists() {
        let _ = std::fs::write(dir().join("overlay"), "100 0");
    }
}

/// The setting "Automatic, silent updates"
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

/// May the overlay have a place and a size for each game? The site says so
pub fn set_per_game(on: bool) {
    if dir().join("per-game").exists() != on {
        turn("per-game", !on);
    }
}
fn game() -> u32 {
    if dir().join("per-game").exists() { GAME.load(Ordering::Relaxed) } else { 0 }
}
/// The game that runs, 0 for none
static GAME: AtomicU32 = AtomicU32::new(0);
pub fn set_game(app: Option<u32>) {
    GAME.store(app.unwrap_or(0), Ordering::Relaxed);
}
const GAMES: usize = 300;
/// "overlay-games": a line for each game, "<app> <size> <x> <y>", the last changed first
fn of_game(all: &str, app: u32, o: Overlay) -> Overlay {
    let Some(line) = all.lines().find_map(|l| l.strip_prefix(&format!("{app} "))) else { return o };
    let n: Vec<i32> = line.split(' ').filter_map(|n| n.parse().ok()).collect();
    Overlay { size: size(n.first()).unwrap_or(o.size), at: n.get(1).copied().zip(n.get(2).copied()).or(o.at), ..o }
}
fn with_game(all: &str, app: u32, o: Overlay) -> String {
    let at = o.at.map(|(x, y)| format!(" {x} {y}")).unwrap_or_default();
    let start = format!("{app} ");
    std::iter::once(format!("{app} {}{at}", o.size)).chain(all.lines().filter(|l| !l.starts_with(&start)).take(GAMES - 1).map(String::from)).collect::<Vec<_>>().join("\n")
}
fn games() -> String {
    std::fs::read_to_string(dir().join("overlay-games")).unwrap_or_default()
}

/// The overlay's settings, kept as "<size> <its switches> <x> <y>". Its size and place are those of the game that runs, or
/// where it was last left when that one has none yet
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Overlay {
    /// In percent, one of SIZES
    pub size: u32,
    /// Clicks go to the game under it
    pub through: bool,
    /// Straight on the game, without a background
    pub bare: bool,
    /// No sound when something is unlocked
    pub quiet: bool,
    /// Unlocks aren't shown big
    pub small: bool,
    pub at: Option<(i32, i32)>,
}
const THROUGH: i32 = 1;
const BARE: i32 = 2;
const QUIET: i32 = 4;
const SMALL: i32 = 8;
/// Kept since clicks have their own switch: before, they always went through a bare one
const APART: i32 = 16;
pub const SIZES: [(u32, &str); 3] = [(85, "Small"), (100, "Normal"), (130, "Large")];

pub fn overlay() -> Overlay {
    let o = read(&std::fs::read_to_string(dir().join("overlay")).unwrap_or_default());
    match game() {
        0 => o,
        app => of_game(&games(), app, o),
    }
}
fn size(n: Option<&i32>) -> Option<u32> {
    n.map(|s| *s as u32).filter(|s| SIZES.iter().any(|z| z.0 == *s))
}
fn read(s: &str) -> Overlay {
    let n: Vec<i32> = s.split(' ').filter_map(|n| n.parse().ok()).collect();
    let size = size(n.first()).unwrap_or(100);
    let flags = n.get(1).copied().unwrap_or(BARE | QUIET | APART);
    let on = |flag: i32| flags & flag != 0;
    Overlay { size, through: on(THROUGH) || on(BARE) && !on(APART), bare: on(BARE), quiet: on(QUIET), small: on(SMALL), at: n.get(2).copied().zip(n.get(3).copied()) }
}
pub fn set_overlay(o: Overlay) {
    let flags = [(o.through, THROUGH), (o.bare, BARE), (o.quiet, QUIET), (o.small, SMALL)].iter().filter(|f| f.0).fold(APART, |all, f| all | f.1);
    let at = o.at.map(|(x, y)| format!(" {x} {y}")).unwrap_or_default();
    let _ = std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(dir().join("overlay"), format!("{} {flags}{at}", o.size)));
    let app = game();
    if app != 0 {
        whole("overlay-games", &with_game(&games(), app, o));
    }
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
    fn puts_each_kind_in_one_group() {
        assert!(KINDS.iter().all(|k| GROUPS.iter().filter(|g| g.contains(&k.0)).count() == 1));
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
        assert_eq!(read(""), Overlay { bare: true, quiet: true, ..usual });
        assert_eq!(read("100 0"), usual);
        assert_eq!(read("130 1 -1900 24"), Overlay { size: 130, through: true, at: Some((-1900, 24)), ..usual });
        assert_eq!(read("7 14 5"), Overlay { through: true, bare: true, quiet: true, small: true, ..usual }, "clicks went through a bare one before they had a switch");
        assert_eq!(read("7 30 5"), Overlay { bare: true, quiet: true, small: true, ..usual });
    }

    #[test]
    fn has_a_place_and_a_size_for_each_game() {
        let last = Overlay { size: 100, through: true, bare: false, quiet: false, small: false, at: Some((9, 9)) };
        let all = with_game(&with_game("", 620, Overlay { size: 130, at: Some((-1900, 24)), ..last }), 62, Overlay { size: 85, at: None, ..last });
        assert_eq!(all, "62 85\n620 130 -1900 24");
        assert_eq!(of_game(&all, 620, last), Overlay { size: 130, at: Some((-1900, 24)), ..last });
        assert_eq!(of_game(&all, 62, last), Overlay { size: 85, ..last });
        assert_eq!(of_game(&all, 6, last), last);
        assert_eq!(with_game(&all, 620, last), "620 100 9 9\n62 85");
    }
}
