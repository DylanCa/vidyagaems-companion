// What Steam's own library knows, for the paired account only:
//   facts     appcache\appinfo\*.vdf: a game's tags, release date, reviews, controller and Steam Deck support
//   friends   userdata\<account>\config\librarycache\<app>.json: the activity Steam showed on a game's page in its library.
//             Friends' unlocks, first times, wishlists and reviews, unless that's switched off
use crate::vdf::{self, Node};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

// ---------- a game's facts ----------
const MAGIC: u32 = 0x0756_442a;
const HEAD: usize = 44;
const ENTRY: usize = 80;
const HASH: usize = 20;

/// What these games are called
pub fn names(root: &Path, apps: &HashSet<u32>) -> Vec<(u32, String)> {
    read(root, apps, |app, c| Some((app, c.get("name")?.str()?.to_string())))
}
/// The facts of these games, as they're sent: [app, released, first released, % of good reviews, Steam's review score,
/// controller (0 no, 1 partly, 2 fully), Steam Deck (0 unknown, 1 no, 2 playable, 3 verified), SteamOS, [tags]]
pub fn facts(root: &Path, apps: &HashSet<u32>) -> Vec<Value> {
    read(root, apps, fact)
}
/// `take`: what is wanted of a game, from what Steam says about it
fn read<T>(root: &Path, apps: &HashSet<u32>, take: fn(u32, &Node) -> Option<T>) -> Vec<T> {
    let files = std::fs::read_dir(root.join("appcache").join("appinfo")).into_iter().flatten().flatten();
    files.filter_map(|f| std::fs::read(f.path()).ok()).flat_map(|b| in_file(&b, apps, take).unwrap_or_default()).collect()
}

/// 44 bytes: what it is, …, how many games (16), where the keys begin (20), how many (24), how long they are (28).
/// Then 80 for each game: its number, where it begins, how long it is, … Then the keys, then the games
fn in_file<T>(b: &[u8], apps: &HashSet<u32>, take: fn(u32, &Node) -> Option<T>) -> Option<Vec<T>> {
    let n = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
    if n(0)? != MAGIC {
        return None; // another version of Steam writes it another way: no facts, rather than wrong ones
    }
    let mine: Vec<usize> = (0..n(16)? as usize).map(|i| HEAD + i * ENTRY).take_while(|at| at + ENTRY <= b.len()).filter(|at| n(*at).is_some_and(|a| apps.contains(&a))).collect();
    if mine.is_empty() {
        return Some(vec![]);
    }
    let (mut at, count) = (HEAD + n(20)? as usize, n(24)?);
    let games = at + n(28)? as usize;
    let mut keys = Vec::new();
    for _ in 0..count {
        keys.push(vdf::cstr(b, &mut at)?);
    }
    Some(mine.into_iter().filter_map(|e| {
        let from = games + n(e + 4)? as usize;
        let tree = vdf::parse_keyed(b.get(from + HASH..from + n(e + 8)? as usize)?, &keys)?;
        take(n(e)?, tree.at(&["appinfo", "common"]).or(tree.get("common"))?)
    }).collect())
}

fn fact(app: u32, c: &Node) -> Option<Value> {
    let int = |path: &[&str]| c.at(path).and_then(Node::int).unwrap_or(0).max(0);
    let pad = match c.get("controller_support").and_then(Node::str) {
        Some("full") => 2,
        Some("partial") => 1,
        _ => 0,
    };
    let tags: Vec<i64> = c.get("store_tags").map(Node::entries).unwrap_or(&[]).iter().filter_map(|(_, t)| t.int()).take(20).collect();
    Some(json!([
        app, int(&["steam_release_date"]), int(&["original_release_date"]), int(&["review_percentage"]), int(&["review_score"]), pad,
        int(&["steam_deck_compatibility", "category"]), int(&["steam_deck_compatibility", "steamos_compatibility"]), tags
    ]))
}

// ---------- friends' activity ----------
pub const DAYS: u64 = 90;
const AT_MOST: usize = 2000;

/// What it was read from last time, so only what changed is read again
#[derive(Default)]
pub struct Friends {
    read: HashMap<u32, SystemTime>,
}
impl Friends {
    /// [kind, unix time, who, app, achievement] each. kind: 2 unlocked, 3 got the game, 9 wants it, 10 recommends it, 30 played
    /// it for the first time
    pub fn news(&mut self, root: &Path, account: u32, now: u64) -> Vec<Value> {
        let dir = root.join("userdata").join(account.to_string()).join("config").join("librarycache");
        let mut out = Vec::new();
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Some(app) = f.file_name().to_str().and_then(|n| n.strip_suffix(".json")?.parse::<u32>().ok()) else { continue };
            let Some(at) = f.metadata().ok().and_then(|m| m.modified().ok()) else { continue };
            if self.read.insert(app, at) == Some(at) {
                continue;
            }
            if let Some(page) = std::fs::read(f.path()).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
                out.extend(on_page(&page, app, account, now.saturating_sub(DAYS * 86400)));
            }
        }
        out.sort_by_key(|e| std::cmp::Reverse(e[1].as_u64()));
        out.dedup();
        out.truncate(AT_MOST);
        out
    }
}

/// [["activityfeed", { data: [{ usernews: "…" }] }], ["usernews", { data: ["…"] }], …]
fn on_page(page: &Value, app: u32, account: u32, since: u64) -> Vec<Value> {
    let parts = page.as_array().into_iter().flatten().filter(|p| matches!(p[0].as_str(), Some("activityfeed" | "usernews")));
    let events = parts.flat_map(|p| p[1]["data"].as_array().into_iter().flatten()).filter_map(|e| e.as_str().or(e["usernews"].as_str()));
    let mut out: Vec<Value> = events.filter_map(|e| event(&base64(e)?, app, account, since)).collect();
    out.sort_by_key(Value::to_string);
    out.dedup();
    out
}

/// A protobuf message. 1: kind, 2: when, 3: who, 5: the app, 8: the achievement, 13: the apps it's about
fn event(b: &[u8], app: u32, account: u32, since: u64) -> Option<Value> {
    let (mut kind, mut at, mut who, mut ach, mut i) = (0, 0, 0, String::new(), 0);
    let number = |i: &mut usize| -> Option<u64> {
        let mut n = 0u64;
        for shift in (0..64).step_by(7) {
            let c = *b.get(*i)?;
            *i += 1;
            n |= ((c & 127) as u64) << shift;
            if c < 128 {
                return Some(n);
            }
        }
        None
    };
    while i < b.len() {
        let key = number(&mut i)?;
        let value = match key & 7 {
            0 => number(&mut i)?,
            1 => {
                let v = u64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?);
                i += 8;
                v
            }
            2 => {
                let len = number(&mut i)? as usize;
                let text = b.get(i..i.checked_add(len)?)?;
                i += len;
                if key >> 3 == 8 {
                    ach = String::from_utf8_lossy(text).into_owned();
                }
                continue;
            }
            5 => {
                i += 4;
                continue;
            }
            _ => return None,
        };
        match key >> 3 {
            1 => kind = value,
            2 => at = value,
            3 => who = value,
            _ => {}
        }
    }
    let person = who >> 32 == crate::steam::STEAMID64_BASE >> 32 && who as u32 != account; // not a group, not yourself
    (person && at >= since && matches!(kind, 2 | 3 | 9 | 10 | 30) && (kind == 2) != ach.is_empty()).then(|| json!([kind, at, who.to_string(), app, ach]))
}

fn base64(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut n) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0);
    for c in s.bytes().take_while(|c| *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

/// The wide picture of a game, that Steam kept for its own library. Where it is changed over the years
pub fn picture(root: &Path, app: u32) -> Option<PathBuf> {
    let all = root.join("appcache").join("librarycache");
    let own = all.join(app.to_string());
    let deeper = std::fs::read_dir(&own).into_iter().flatten().flatten().map(|d| d.path()).filter(|d| d.is_dir());
    let places: Vec<PathBuf> = std::iter::once(own.clone()).chain(deeper).collect();
    ["library_hero.jpg", "library_header.jpg", "header.jpg"].iter().find_map(|name| {
        places.iter().map(|p| p.join(name)).chain([all.join(format!("{app}_{name}"))]).find(|f| f.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_games_picture() {
        let root = std::env::temp_dir().join(format!("vg-helper-art-{}", std::process::id()));
        let all = root.join("appcache").join("librarycache");
        std::fs::create_dir_all(all.join("1").join("ab12")).unwrap();
        for f in ["1/header.jpg", "1/ab12/library_hero.jpg", "2_library_hero.jpg"] {
            std::fs::write(all.join(f), "x").unwrap();
        }
        let found = [1, 2, 3].map(|app| picture(&root, app).map(|p| p.strip_prefix(&all).unwrap().to_string_lossy().replace('\\', "/")));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, [Some("1/ab12/library_hero.jpg".into()), Some("2_library_hero.jpg".into()), None]);
    }

    #[test]
    fn reads_a_games_facts() {
        let keys = ["appinfo", "common", "controller_support", "store_tags", "0", "1", "review_percentage", "steam_deck_compatibility", "category", "steam_release_date"];
        let key = |k: &str| (keys.iter().position(|x| *x == k).unwrap() as u32).to_le_bytes();
        let int = |k: &str, v: i32| [&[2][..], &key(k), &v.to_le_bytes()].concat();
        let map = |k: &str, inside: Vec<u8>| [&[0][..], &key(k), &inside, &[8]].concat();
        let game = map("appinfo", map("common", [
            [&[1][..], &key("controller_support"), b"partial\0"].concat(), map("store_tags", [int("0", 19), int("1", 21)].concat()), int("review_percentage", 91),
            map("steam_deck_compatibility", int("category", 3)), int("steam_release_date", 1_584_676_800),
        ].concat()));
        let game = [vec![0u8; HASH], game].concat();
        let text: Vec<u8> = keys.iter().flat_map(|k| [k.as_bytes(), b"\0"].concat()).collect();
        let mut b = vec![0u8; HEAD + 2 * ENTRY];
        for (at, v) in [(0, MAGIC), (16, 2), (20, 2 * ENTRY as u32), (24, keys.len() as u32), (28, text.len() as u32), (HEAD, 620), (HEAD + 8, game.len() as u32), (HEAD + ENTRY, 400), (HEAD + ENTRY + 4, 9999)] {
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        let b = [b, text, game].concat();
        assert_eq!(in_file(&b, &HashSet::from([620, 400]), fact), Some(vec![json!([620, 1_584_676_800, 0, 91, 0, 1, 3, 0, [19, 21]])]));
        assert_eq!(in_file(&b, &HashSet::from([70]), fact), Some(vec![]));
        assert_eq!(in_file(b"another", &HashSet::from([620]), fact), None);
        for n in 0..b.len() {
            in_file(&b[..n], &HashSet::from([620]), fact); // cut short: never a crash
        }
    }

    #[test]
    fn reads_friends_activity() {
        const UNLOCK: &str = "CAIQgOLPqgYZOTAAAAEAEAEhAAAAAAAAAAApbAIAAAAAAABCCEFDSF9URVNU"; // account 12345
        let page = json!([["achievements", { "data": {} }], ["activityfeed", { "data": [{ "usernews": UNLOCK }, { "details": {} }] }], ["usernews", { "data": [UNLOCK, "?"] }]]);
        let want = json!([2, 1_700_000_000, "76561197960278073", 620, "ACH_TEST"]);
        assert_eq!(on_page(&page, 620, 7, 0), [want]);
        assert_eq!(on_page(&page, 620, 12_345, 0), [] as [Value; 0]); // yourself
        assert_eq!(on_page(&page, 620, 7, 1_700_000_001), [] as [Value; 0]);
    }

    /// A copy of real files: VG_STEAM (the Steam folder) and VG_ACCOUNT
    #[test]
    fn real_files() {
        let (Ok(root), Ok(account)) = (std::env::var("VG_STEAM"), std::env::var("VG_ACCOUNT")) else { return };
        let f = facts(root.as_ref(), &HashSet::from([782_330, 1_086_940, 620, 1_145_350]));
        println!("{f:?}");
        let mut friends = Friends::default();
        let n = friends.news(root.as_ref(), account.parse().unwrap(), 1_798_005_000);
        println!("{} from friends", n.len());
        assert!(!f.is_empty() && !n.is_empty() && friends.news(root.as_ref(), account.parse().unwrap(), 1_798_005_000).is_empty());
    }
}
