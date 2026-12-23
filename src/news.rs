// What the site already has of the playtime and the friends' activity, so only what's new goes there.
//   A mark stands for all the site has from us: each message says which one it builds on ("from") and which one it makes
//   ("mark"). The site answers { t: "have", games: mark } once it's kept, and only then does it count as sent.
//   { games: null } instead: it doesn't have what we built on (lost, deleted, or from another PC). Then it gets everything.
// Kept in keep.rs's "sent-games" and "sent-friends", so a restart or a lost connection doesn't send it all again.
use crate::keep;
use crate::library::Friends;
use crate::steam::{Game, Library};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

const GAMES: &str = "sent-games";
const FRIENDS: &str = "sent-friends";

/// The same for the same text, in every version of the helper (FNV-1a)
fn mark(s: &str) -> String {
    format!("{:016x}", number(s))
}
fn number(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// What the site says it has: none of it, or all up to this mark. None: it says nothing about it
fn said<'a>(have: &'a Value, what: &str) -> Option<Option<&'a str>> {
    have.get(what).map(Value::as_str)
}

// ---------- playtime ----------
fn write(l: &Library) -> String {
    let mut games: Vec<&Game> = l.games.iter().collect();
    games.sort_by_key(|g| g.appid);
    format!("{}\n", l.licences) + &games.iter().map(|g| format!("{} {} {} {}\n", g.appid, g.minutes, g.last, g.lately)).collect::<String>()
}
fn read(s: &str) -> Option<Library> {
    let mut lines = s.lines();
    let licences = lines.next()?.parse().ok()?;
    let games = lines.map(|l| {
        let n: Vec<u64> = l.split(' ').map_while(|n| n.parse().ok()).collect();
        (n.len() == 4).then(|| Some(Game { appid: n[0].try_into().ok()?, minutes: n[1], last: n[2], lately: n[3] }))?
    });
    Some(Library { games: games.collect::<Option<_>>()?, licences })
}

#[derive(Default)]
pub struct Playtime {
    /// What the site has for sure, as `write` writes it
    has: Option<String>,
    /// Sent, and not confirmed yet
    waits: Option<String>,
}
/// What goes to the site
#[derive(Debug, PartialEq)]
pub struct Part {
    pub message: Value,
    /// Everything, not only what changed
    pub all: bool,
    pub games: Vec<Game>,
    /// Not in Steam's list any more
    pub gone: Vec<u32>,
    /// Nothing changed: the message only says so
    pub same: bool,
}
impl Playtime {
    /// have: what the site has, as it says when we connect
    pub fn open(have: &Value) -> Playtime {
        Playtime::with(have, keep::sent(GAMES))
    }
    fn with(have: &Value, kept: Option<String>) -> Playtime {
        let mark_there = said(have, "games").flatten();
        Playtime { has: kept.filter(|k| mark_there == Some(&mark(k))), waits: None }
    }
    pub fn part(&mut self, l: &Library) -> Part {
        let now = write(l);
        let row = |g: &Game| json!([g.appid, g.minutes, g.last, g.lately]);
        let part = match self.has.as_ref().and_then(|h| Some((mark(h), read(h)?))) {
            Some((from, had)) => {
                let was: HashMap<u32, &Game> = had.games.iter().map(|g| (g.appid, g)).collect();
                let is: HashSet<u32> = l.games.iter().map(|g| g.appid).collect();
                let games: Vec<Game> = l.games.iter().filter(|g| was.get(&g.appid) != Some(g)).cloned().collect();
                let gone: Vec<u32> = had.games.iter().map(|g| g.appid).filter(|a| !is.contains(a)).collect();
                Part {
                    message: json!({ "t": "played", "from": from, "mark": mark(&now), "lic": l.licences, "list": games.iter().map(row).collect::<Vec<_>>(), "gone": gone }),
                    all: false,
                    same: from == mark(&now),
                    games,
                    gone,
                }
            }
            None => Part {
                message: json!({ "t": "games", "mark": mark(&now), "lic": l.licences, "list": l.games.iter().map(row).collect::<Vec<_>>() }),
                all: true,
                same: false,
                games: l.games.clone(),
                gone: vec![],
            },
        };
        self.waits = Some(now);
        part
    }
    /// The site's answer. True: it needs everything
    pub fn hear(&mut self, have: &Value) -> bool {
        match said(have, "games") {
            Some(Some(m)) => {
                if let Some(now) = self.waits.take_if(|w| mark(w) == m) {
                    if self.has.as_ref() != Some(&now) {
                        keep::set_sent(GAMES, &now);
                    }
                    self.has = Some(now);
                }
                false
            }
            Some(None) => self.has.take().is_some(), // else everything is already on its way
            None => false,
        }
    }
}

// ---------- friends' activity ----------
/// Entry -> when it happened
type Told = BTreeMap<u64, u64>;
fn write_told(t: &Told) -> String {
    t.iter().map(|(n, at)| format!("{n:016x} {at}\n")).collect()
}
fn read_told(s: &str) -> Option<Told> {
    s.lines().map(|l| l.split_once(' ').and_then(|(n, at)| Some((u64::from_str_radix(n, 16).ok()?, at.parse().ok()?)))).collect()
}

#[derive(Default)]
pub struct Activity {
    files: Friends,
    has: Told,
    waits: Option<Told>,
}
impl Activity {
    pub fn open(have: &Value) -> Activity {
        Activity::with(have, keep::sent(FRIENDS))
    }
    fn with(have: &Value, kept: Option<String>) -> Activity {
        let mark_there = said(have, "friends").flatten();
        let has = kept.filter(|k| mark_there == Some(&mark(k))).and_then(|k| read_told(&k)).unwrap_or_default();
        Activity { has, ..Default::default() }
    }
    /// What friends did that the site doesn't have, and the message that says it. None: nothing new
    pub fn part(&mut self, root: &Path, account: u32, now: u64) -> Option<(Value, Vec<Value>)> {
        let list = self.files.news(root, account, now);
        self.only_new(list, now)
    }
    fn only_new(&mut self, mut list: Vec<Value>, now: u64) -> Option<(Value, Vec<Value>)> {
        let told = |e: &Value| (number(&e.to_string()), e[1].as_u64().unwrap_or(0));
        list.retain(|e| !self.has.contains_key(&told(e).0));
        if list.is_empty() {
            return None;
        }
        let from = (!self.has.is_empty()).then(|| mark(&write_told(&self.has)));
        let mut all = self.has.clone();
        all.extend(list.iter().map(told));
        all.retain(|_, at| *at + crate::library::DAYS * 86400 >= now);
        let message = json!({ "t": "friends", "from": from, "mark": mark(&write_told(&all)), "list": list });
        self.waits = Some(all);
        Some((message, list))
    }
    /// The site's answer. True: it needs everything
    pub fn hear(&mut self, have: &Value) -> bool {
        match said(have, "friends") {
            Some(Some(m)) => {
                if let Some(all) = self.waits.take_if(|w| mark(&write_told(w)) == m) {
                    keep::set_sent(FRIENDS, &write_told(&all));
                    self.has = all;
                }
                false
            }
            Some(None) if !self.has.is_empty() => {
                *self = Activity::default();
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(appid: u32, minutes: u64) -> Game {
        Game { appid, minutes, last: 5, lately: 1 }
    }

    #[test]
    fn sends_only_the_playtime_that_changed() {
        let mut l = Library { games: vec![game(620, 90), game(400, 10)], licences: 7 };
        let mut p = Playtime::with(&json!({ "games": null }), Some(write(&l)));
        let first = p.part(&l);
        assert!(first.all && first.message["t"] == "games" && first.games.len() == 2);
        // Not confirmed: it doesn't count as sent
        assert!(p.part(&l).all);
        assert!(!p.hear(&json!({ "t": "have", "games": first.message["mark"] })));
        let again = p.part(&l);
        assert!(again.same && again.message["from"] == again.message["mark"] && again.message["list"] == json!([]));

        l.games = vec![game(620, 95), game(70, 1)];
        let part = p.part(&l);
        assert_eq!((part.message["t"].as_str(), &part.message["list"], &part.message["gone"]), (Some("played"), &json!([[620, 95, 5, 1], [70, 1, 5, 1]]), &json!([400])));
        assert_eq!(part.message["from"], first.message["mark"]);
        // The site lost it: everything, once
        assert!(p.hear(&json!({ "t": "have", "games": null })));
        assert!(!p.hear(&json!({ "t": "have", "games": null })));
        assert!(p.part(&l).all);
    }

    #[test]
    fn goes_on_after_a_restart_only_from_what_the_site_has() {
        let l = Library { games: vec![game(620, 90), game(400, 10)], licences: 7 };
        let kept = write(&l);
        assert_eq!(read(&kept).map(|k| write(&k)), Some(kept.clone()));
        assert!(Playtime::with(&json!({ "games": mark(&kept) }), Some(kept.clone())).part(&l).same);
        for have in [json!({ "games": "another" }), json!({}), Value::Null] {
            assert!(Playtime::with(&have, Some(kept.clone())).part(&l).all);
        }
        let broken = "7\n620 90".to_string();
        assert!(Playtime::with(&json!({ "games": mark(&broken) }), Some(broken)).part(&l).all);
    }

    #[test]
    fn sends_what_friends_did_once() {
        const DAY: u64 = 86400;
        let e = |at: u64| json!([9, at, "76561197960278073", 620, ""]);
        let now = 200 * DAY;
        let mut a = Activity::with(&Value::Null, None);
        let (m, list) = a.only_new(vec![e(now - 1), e(now - 80 * DAY)], now).unwrap();
        assert!(m["from"].is_null() && list.len() == 2);
        assert!(a.only_new(vec![e(now - 1)], now).is_some()); // not confirmed
        let (m, _) = a.only_new(vec![e(now - 1), e(now - 80 * DAY)], now).unwrap();
        assert!(!a.hear(&json!({ "friends": m["mark"] })));
        assert!(a.only_new(vec![e(now - 1), e(now - 80 * DAY)], now).is_none());

        let kept = write_told(&a.has);
        let mut b = Activity::with(&json!({ "friends": m["mark"] }), Some(kept.clone()));
        let (n, list) = b.only_new(vec![e(now), e(now - 1)], now + 20 * DAY).unwrap();
        assert_eq!((&n["from"], list), (&m["mark"], vec![e(now)]));
        assert_eq!(b.waits.as_ref().map(|w| w.len()), Some(2)); // too old now: the site forgets it too
        assert!(b.hear(&json!({ "friends": null })) && !b.hear(&json!({ "friends": null })));
        assert!(Activity::with(&json!({ "friends": null }), Some(kept)).has.is_empty());
    }
}
