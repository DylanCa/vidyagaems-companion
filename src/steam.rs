// Steam on this PC, read from Steam's own files. Nothing is written, and Steam itself isn't touched.
//   registry   HKCU\Software\Valve\Steam: where Steam is, the game that runs (RunningAppID), and in ActiveProcess
//              whether Steam runs and who is signed in
//   playtime   userdata\<account>\config\localconfig.vdf: minutes and last played, for each game
//   unlocks    appcache\stats\UserGameStatsSchema_<app>.bin: which bit of which number is which achievement
//              appcache\stats\UserGameStats_<account>_<app>.bin: those numbers, and when each bit was set
//   who        config\loginusers.vdf: the name of who is signed in, and config\avatarcache\<SteamID>.png, only while pairing
//   sessions, a game's facts and friends' activity: sessions.rs and library.rs
//   licensecache is never read, only its size: another size means a game was added
// Steam brings an account's achievements in a game up to date when the game starts here. So a game last played on another PC
// has old ones in the file, and `achievements` says nothing about it (see `current`).
use crate::lang;
use crate::vdf::{self, Node};
use crate::win;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const STEAMID64_BASE: u64 = 76_561_197_960_265_728;
/// The files are written a moment after the clock says a session ended
const SLACK: u64 = 300;

/// What Steam does now
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Now {
    /// Steam runs with someone signed in: their account number (the last part of a SteamID)
    pub account: Option<u32>,
    /// The game that runs
    pub playing: Option<u32>,
}

impl Now {
    pub fn steamid(&self) -> Option<String> {
        self.account.map(|a| (STEAMID64_BASE + a as u64).to_string())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    pub appid: u32,
    pub minutes: u64,
    /// Last played, on any PC (unix time)
    pub last: u64,
    /// Minutes in the last two weeks
    pub lately: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Library {
    pub games: Vec<Game>,
    /// Size of the licence file: another one means a game was added or removed
    pub licences: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Achievements {
    pub appid: u32,
    pub total: usize,
    pub unlocked: Vec<String>,
    /// When each was unlocked (unix time), in the same order; 0 = unknown
    pub at: Vec<u64>,
}

type Stamp = (SystemTime, u64);
fn stamp(p: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}
fn unix(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[derive(Default)]
pub struct Steam {
    root: PathBuf,
    now: Now,
    library: Library,
    /// Sessions that took place on this PC: app -> when the last one was going on
    here: HashMap<u32, u64>,
    config: Option<(u32, Stamp)>,
    watched: Option<(u32, Option<Stamp>)>,
}

/// What changed since the last look
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    pub now: bool,
    pub library: bool,
    /// The achievements file of the game that runs (or was just closed)
    pub achievements: Option<u32>,
}

impl Steam {
    pub fn now(&self) -> &Now {
        &self.now
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn library(&self) -> &Library {
        &self.library
    }

    /// Cheap enough for every two seconds: a few registry values and the dates of three files
    pub fn look(&mut self) -> Changes {
        let reg = win::steam_registry();
        self.root = reg.path;
        let account = (reg.running && reg.account != 0).then_some(reg.account);
        self.see(Now { account, playing: account.and((reg.app != 0).then_some(reg.app)) })
    }

    /// The same for one account, also while Steam or the account is signed out
    pub fn look_for(&mut self, account: u32) -> Changes {
        let reg = win::steam_registry();
        self.root = reg.path;
        let playing = (reg.running && reg.account == account && reg.app != 0).then_some(reg.app);
        self.see(Now { account: Some(account), playing })
    }

    fn see(&mut self, now: Now) -> Changes {
        let mut changes = Changes { now: now != self.now, ..Default::default() };
        if now.account != self.now.account {
            self.library = Library::default();
            self.config = None;
            self.watched = None;
            self.here.clear();
        }
        self.now = now;
        let Some(account) = self.now.account else { return changes };
        changes.library = self.read_library(account);
        if let Some(app) = self.now.playing {
            self.here.insert(app, unix(SystemTime::now()));
            if self.watched.map(|w| w.0) != Some(app) {
                self.watched = Some((app, stamp(&self.stats_file(account, app))));
            }
        }
        // Still watched after the game closed: the last ones are written then
        if let Some((app, was)) = self.watched {
            let is = stamp(&self.stats_file(account, app));
            if is != was {
                self.watched = Some((app, is));
                changes.achievements = Some(app);
            }
        }
        changes
    }

    fn stats_file(&self, account: u32, app: u32) -> PathBuf {
        self.root.join("appcache").join("stats").join(format!("UserGameStats_{account}_{app}.bin"))
    }

    fn read_library(&mut self, account: u32) -> bool {
        let dir = self.root.join("userdata").join(account.to_string()).join("config");
        let path = dir.join("localconfig.vdf");
        let Some(is) = stamp(&path) else { return false };
        if self.config == Some((account, is)) {
            return false;
        }
        let Ok(bytes) = std::fs::read(&path) else { return false };
        let tree = vdf::parse_text(&String::from_utf8_lossy(&bytes));
        let games = parse_games(&tree);
        self.config = Some((account, is));
        if games.is_empty() {
            return false; // caught while Steam was writing it: the next one is whole
        }
        for (app, at) in parse_recent(&tree) {
            let e = self.here.entry(app).or_default();
            *e = at.max(*e);
        }
        let library = Library { games, licences: std::fs::metadata(dir.join("licensecache")).map(|m| m.len()).unwrap_or(0) };
        let changed = library != self.library;
        self.library = library;
        changed
    }

    /// Does the file of this game have everything unlocked so far? Only when it runs here now, was last played here, or was
    /// written after it was last played anywhere.
    fn current(&self, app: u32, written: SystemTime) -> bool {
        if self.now.playing == Some(app) {
            return true;
        }
        let Some(last) = self.library.games.iter().find(|g| g.appid == app).map(|g| g.last).filter(|l| *l > 0) else { return false };
        unix(written) + SLACK >= last || self.here.get(&app).is_some_and(|h| h + SLACK >= last)
    }

    pub fn achievements(&self, app: u32) -> Option<Achievements> {
        let path = self.stats_file(self.now.account?, app);
        if !self.current(app, stamp(&path)?.0) {
            return None;
        }
        unlocked_in(&self.root, self.now.account?, app)
    }
}

/// The games with a file of this account's achievements here, and when each was written
pub fn with_achievements(root: &Path, account: u32) -> Vec<(u32, Option<SystemTime>)> {
    let start = format!("UserGameStats_{account}_");
    let files = std::fs::read_dir(root.join("appcache").join("stats")).into_iter().flatten().flatten();
    files.filter_map(|f| Some((f.file_name().to_str()?.strip_prefix(&start)?.strip_suffix(".bin")?.parse().ok()?, f.metadata().ok().and_then(|m| m.modified().ok())))).collect()
}
/// What that file says, also when newer achievements are only known to another PC (see `current`)
pub fn unlocked_in(root: &Path, account: u32, app: u32) -> Option<Achievements> {
    let stats = root.join("appcache").join("stats");
    let schema = parse_schema(&std::fs::read(stats.join(format!("UserGameStatsSchema_{app}.bin"))).ok()?);
    if schema.is_empty() {
        return None;
    }
    Some(unlocked(&schema, &vdf::parse_binary(&std::fs::read(stats.join(format!("UserGameStats_{account}_{app}.bin"))).ok()?)?, app))
}

/// What the achievements of a game are called: their names in Steam's API, and those people see, in their language where Steam has it
pub fn achievement_names(root: &Path, app: u32) -> Vec<(String, String)> {
    let file = root.join("appcache").join("stats").join(format!("UserGameStatsSchema_{app}.bin"));
    let Some(tree) = std::fs::read(file).ok().and_then(|b| vdf::parse_binary(&b)) else { return vec![] };
    let stats = tree.entries().first().and_then(|(_, game)| game.get("stats")).map(Node::entries).unwrap_or(&[]);
    let bits = stats.iter().filter_map(|(_, s)| s.get("bits")).flat_map(Node::entries);
    bits.filter_map(|(_, b)| {
        let said = b.at(&["display", "name"])?;
        Some((b.get("name")?.str()?.to_string(), said.get(lang::steam()).or(said.get("english")).unwrap_or(said).str()?.to_string()))
    })
    .collect()
}
/// An achievement as Steam describes it, whoever has it
#[derive(Debug, Clone, PartialEq)]
pub struct Described {
    /// Its name in Steam's API
    pub id: String,
    pub name: String,
    /// What it asks for, also of a hidden one
    pub text: String,
    pub hidden: bool,
    /// The name of its picture's file
    pub icon: String,
}
/// All the achievements of a game, in English. None at all when one of them has no English name
pub fn achievement_list(root: &Path, app: u32) -> Vec<Described> {
    let file = root.join("appcache").join("stats").join(format!("UserGameStatsSchema_{app}.bin"));
    std::fs::read(file).ok().and_then(|b| described(&vdf::parse_binary(&b)?)).unwrap_or_default()
}
fn described(tree: &Node) -> Option<Vec<Described>> {
    let stats = tree.entries().first()?.1.get("stats")?.entries();
    let bits = stats.iter().filter_map(|(_, s)| s.get("bits")).flat_map(Node::entries).filter(|(_, b)| b.get("name").is_some());
    bits.map(|(_, b)| {
        let display = b.get("display")?;
        let english = |key: &str| display.get(key).and_then(|t| t.get("english").unwrap_or(t).str()).map(str::to_string);
        let hidden = display.get("hidden").is_some_and(|h| h.str() == Some("1") || h.int() == Some(1));
        let icon = display.get("icon").and_then(Node::str).unwrap_or("").to_string();
        Some(Described { id: b.get("name")?.str()?.into(), name: english("name").filter(|n| !n.is_empty())?, text: english("desc").unwrap_or_default(), hidden, icon })
    }).collect()
}

/// What this account's friends are called, by SteamID
pub fn friend_names(root: &Path, account: u32) -> Vec<(String, String)> {
    let Ok(b) = std::fs::read(root.join("userdata").join(account.to_string()).join("config").join("localconfig.vdf")) else { return vec![] };
    let tree = vdf::parse_text(&String::from_utf8_lossy(&b));
    let friends = tree.at(&["UserLocalConfigStore", "friends"]).map(Node::entries).unwrap_or(&[]);
    friends.iter().filter_map(|(id, f)| Some(((STEAMID64_BASE + id.parse::<u32>().ok()? as u64).to_string(), f.get("name")?.str()?.to_string()))).collect()
}

/// Who uses Steam here, to compare with the site while pairing
#[derive(Debug, Clone, PartialEq)]
pub struct Who {
    pub steamid: String,
    pub name: String,
    pub avatar: PathBuf,
}
/// Who is signed in, or was last
pub fn who() -> Option<Who> {
    let reg = win::steam_registry();
    who_in(&reg.path, if reg.running { reg.account } else { 0 })
}
fn who_in(root: &Path, account: u32) -> Option<Who> {
    let config = root.join("config");
    let tree = vdf::parse_text(&String::from_utf8_lossy(&std::fs::read(config.join("loginusers.vdf")).ok()?));
    let now = (STEAMID64_BASE + account as u64).to_string();
    let (steamid, user) = tree.get("users")?.entries().iter().find(|(id, u)| if account != 0 { *id == now } else { u.get("MostRecent").and_then(Node::str) == Some("1") })?;
    Some(Who { steamid: steamid.clone(), name: user.get("PersonaName")?.str()?.into(), avatar: config.join("avatarcache").join(format!("{steamid}.png")) })
}

/// One achievement: which number, which bit of it, its name in Steam's API
type Schema = Vec<(String, u32, String)>;

/// <app> > stats > <number> > bits > <bit> > name
fn parse_schema(bytes: &[u8]) -> Schema {
    let Some(tree) = vdf::parse_binary(bytes) else { return vec![] };
    let mut out = Vec::new();
    for (stat, s) in tree.entries().first().and_then(|(_, game)| game.get("stats")).map(Node::entries).unwrap_or(&[]) {
        for (key, b) in s.get("bits").map(Node::entries).unwrap_or(&[]) {
            let bit = b.get("bit").and_then(Node::int).or_else(|| key.parse().ok());
            if let (Some(bit @ 0..=31), Some(name)) = (bit, b.get("name").and_then(Node::str).filter(|n| !n.is_empty())) {
                out.push((stat.clone(), bit as u32, name.to_string()));
            }
        }
    }
    out
}

/// cache > <number> > data (its bits), AchievementTimes > <bit>
fn unlocked(schema: &Schema, user: &Node, appid: u32) -> Achievements {
    let cache = user.get("cache").unwrap_or(user);
    let mut a = Achievements { appid, total: schema.len(), unlocked: vec![], at: vec![] };
    for (stat, bit, name) in schema {
        let Some(s) = cache.get(stat) else { continue };
        if s.get("data").and_then(Node::int).unwrap_or(0) as u64 >> bit & 1 == 1 {
            a.unlocked.push(name.clone());
            a.at.push(s.at(&["AchievementTimes", &bit.to_string()]).and_then(Node::int).unwrap_or(0).max(0) as u64);
        }
    }
    a
}

fn parse_games(tree: &Node) -> Vec<Game> {
    let num = |n: &Node, k: &str| n.get(k).and_then(Node::int).unwrap_or(0).max(0) as u64;
    tree.at(&["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"])
        .map(Node::entries)
        .unwrap_or(&[])
        .iter()
        .filter_map(|(id, app)| Some(Game { appid: id.parse().ok()?, minutes: num(app, "Playtime"), last: num(app, "LastPlayed"), lately: num(app, "Playtime2wks") }))
        .filter(|g| g.last > 0)
        .collect()
}

/// RecentLocalPlayedGameIDs: the games last played on this PC, in hex. 16 bytes each: the app (8), when (4), leftovers (4)
fn parse_recent(tree: &Node) -> Vec<(u32, u64)> {
    let hex = tree.at(&["UserLocalConfigStore", "RecentLocalPlayedGameIDs"]).and_then(Node::str).unwrap_or("");
    let bytes: Vec<u8> = hex.as_bytes().chunks_exact(2).map_while(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect();
    bytes
        .chunks_exact(16)
        .filter_map(|r| {
            let app = u32::try_from(u64::from_le_bytes(r[..8].try_into().ok()?)).ok()?; // bigger: not a Steam game
            Some((app, u32::from_le_bytes(r[8..12].try_into().ok()?) as u64))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(key: &str, inside: &[u8]) -> Vec<u8> {
        [&[0], key.as_bytes(), &[0], inside, &[8]].concat()
    }
    fn int(key: &str, v: i32) -> Vec<u8> {
        [&[2], key.as_bytes(), &[0], &v.to_le_bytes()[..]].concat()
    }
    fn text(key: &str, v: &str) -> Vec<u8> {
        [&[1], key.as_bytes(), &[0], v.as_bytes(), &[0]].concat()
    }

    /// A Steam folder with one game (app 620): two achievements, the second unlocked
    fn folder(name: &str, last: u64, recent: &str) -> Steam {
        let root = std::env::temp_dir().join(format!("vg-helper-{name}-{}", std::process::id()));
        let (stats, config) = (root.join("appcache/stats"), root.join("userdata/7/config"));
        std::fs::create_dir_all(&stats).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        let bits = [map("0", &[int("bit", 0), text("name", "FIRST")].concat()), map("31", &[int("bit", 31), text("name", "LAST")].concat())].concat();
        std::fs::write(stats.join("UserGameStatsSchema_620.bin"), map("620", &map("stats", &map("1", &map("bits", &bits))))).unwrap();
        std::fs::write(stats.join("UserGameStats_7_620.bin"), map("cache", &map("1", &[int("data", i32::MIN), map("AchievementTimes", &int("31", 1_700_000_000))].concat()))).unwrap();
        std::fs::write(
            config.join("localconfig.vdf"),
            format!(r#""UserLocalConfigStore" {{ "RecentLocalPlayedGameIDs" "{recent}" "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ "620" {{ "LastPlayed" "{last}" "Playtime" "95" "Playtime2wks" "5" }} "7" {{ "cloud" "1" }} }} }} }} }} }}"#),
        )
        .unwrap();
        Steam { root, ..Default::default() }
    }
    const HOUR: u64 = 3600;

    #[test]
    fn reads_playtime_and_unlocks() {
        let now = unix(SystemTime::now());
        let mut s = folder("read", now - HOUR, "");
        let c = s.see(Now { account: Some(7), playing: None });
        assert_eq!(c, Changes { now: true, library: true, achievements: None });
        assert_eq!(s.library().games, [Game { appid: 620, minutes: 95, last: now - HOUR, lately: 5 }]);
        assert_eq!(s.achievements(620), Some(Achievements { appid: 620, total: 2, unlocked: vec!["LAST".into()], at: vec![1_700_000_000] }));
        assert_eq!(s.achievements(400), None);
        assert_eq!(s.see(Now { account: Some(7), playing: None }), Changes::default());
    }

    #[test]
    fn knows_who_is_signed_in_or_was_last() {
        let root = std::env::temp_dir().join(format!("vg-helper-who-{}", std::process::id()));
        std::fs::create_dir_all(root.join("config")).unwrap();
        assert_eq!(who_in(&root, 7), None);
        let user = |account: u64, name: &str, last: &str| format!(r#""{}" {{ "AccountName" "x" "PersonaName" "{name}" "mostrecent" "{last}" }}"#, STEAMID64_BASE + account);
        std::fs::write(root.join("config/loginusers.vdf"), format!(r#""users" {{ {} {} }}"#, user(7, "Ann", "0"), user(8, "Bob", "1"))).unwrap();
        let name = |account| who_in(&root, account).map(|w| w.name);
        assert_eq!([name(7), name(0), name(9)], [Some("Ann".into()), Some("Bob".into()), None]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn describes_every_achievement() {
        let said = |v: &str| map("name", &[text("english", v), text("french", "Non")].concat());
        let one = |id: &str, display: &[u8]| map(id, &[text("name", id), map("display", display)].concat());
        let list = |bits: &[u8]| described(&vdf::parse_binary(&map("620", &map("stats", &map("1", &map("bits", bits)))))?);
        let door = one("DOOR", &[said("Lunacy"), map("desc", &text("english", "Open the door")), text("hidden", "1"), text("icon", "ab.jpg")].concat());
        let plain = one("PLAIN", &[text("name", "Plain"), text("hidden", "0")].concat());
        let is = |id: &str, name: &str, text: &str, hidden, icon: &str| Described { id: id.into(), name: name.into(), text: text.into(), hidden, icon: icon.into() };
        assert_eq!(list(&[door.clone(), plain].concat()), Some(vec![is("DOOR", "Lunacy", "Open the door", true, "ab.jpg"), is("PLAIN", "Plain", "", false, "")]));
        assert_eq!(list(&[door, one("BARE", &[])].concat()), None);
    }

    #[test]
    fn says_nothing_when_it_was_played_on_another_pc_since() {
        let later = unix(SystemTime::now()) + 5 * HOUR; // after the file was written
        let mut s = folder("elsewhere", later, "");
        s.see(Now { account: Some(7), playing: None });
        assert_eq!(s.achievements(620), None);
        assert_eq!(with_achievements(&s.root, 7).iter().map(|a| a.0).collect::<Vec<_>>(), [620]);
        assert_eq!(unlocked_in(&s.root, 7, 620).map(|a| a.unlocked.len()), Some(1)); // for our own window it's still good
        s.see(Now { account: Some(7), playing: Some(620) }); // now it runs here: Steam brought it up to date
        assert!(s.achievements(620).is_some());

        // Last played later than the file, but here: nothing was unlocked in that session
        let recent = [&620u64.to_le_bytes()[..], &(later as u32).to_le_bytes(), b"junk"].concat().iter().map(|b| format!("{b:02x}")).collect::<String>();
        let mut s = folder("here", later, &recent);
        s.see(Now { account: Some(7), playing: None });
        assert!(s.achievements(620).is_some());
    }

    #[test]
    fn sees_an_unlock_while_playing_and_just_after() {
        let mut s = folder("watch", unix(SystemTime::now()) - HOUR, "");
        s.see(Now { account: Some(7), playing: Some(620) });
        let file = s.stats_file(7, 620);
        std::fs::write(&file, [std::fs::read(&file).unwrap(), vec![8]].concat()).unwrap();
        assert_eq!(s.see(Now { account: Some(7), playing: Some(620) }).achievements, Some(620));
        std::fs::write(&file, [std::fs::read(&file).unwrap(), vec![8]].concat()).unwrap();
        assert_eq!(s.see(Now { account: Some(7), playing: None }).achievements, Some(620));
        assert_eq!(s.see(Now { account: Some(7), playing: None }).achievements, None);
    }

    /// A copy of real files: VG_STEAM (the Steam folder) and VG_ACCOUNT
    #[test]
    fn real_files() {
        let (Ok(root), Ok(account)) = (std::env::var("VG_STEAM"), std::env::var("VG_ACCOUNT")) else { return };
        let mut s = Steam { root: root.into(), ..Default::default() };
        s.see(Now { account: account.parse().ok(), playing: None });
        let got: Vec<_> = s.library().games.iter().filter_map(|g| s.achievements(g.appid)).collect();
        println!("{} games, {} with achievements as they are now", s.library().games.len(), got.len());
        assert!(!got.is_empty());
    }
}
