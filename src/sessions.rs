// When each play session on this PC began and ended, and how much of it was really spent in the game.
//   began, ended   Steam's logs\gameprocess_log.txt: when each game's programs started and stopped, also from while the helper
//                  was off. Steam's log doesn't say who played: logs\connection_log.txt has who was signed in when, and nothing
//                  else of it is used
//   in the game    looked at here every two seconds while a game runs: is the window in front the game's (only yes or no, never
//                  what it is instead), and has the mouse, keyboard or controller been touched lately
// The second part, and when "Send data" was off, are kept in keep.rs's "times". What was played while it was off is never sent.
use crate::keep::{self, Kind};
use crate::win;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

const LOOK_EVERY: Duration = Duration::from_secs(2);
/// Nothing touched for this long: away, since the last touch
const AWAY_AFTER: u64 = 600;
/// Longer between two looks: the PC slept
const SLEPT: u64 = 60;
const SAVE_EVERY: u64 = 60;
/// Every program of the game stopped, and Steam didn't say the game did: over, unless another one starts within this
const STRAY: u64 = 600;
const KEPT_DAYS: u64 = 400;

/// Seconds in the game's window, in another one, and with nobody there
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spent {
    pub front: u64,
    pub back: u64,
    pub away: u64,
}
impl Spent {
    /// Never in front: the game's window belongs to a program Steam doesn't follow, so this says nothing
    fn known(&self) -> bool {
        self.front > 0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub app: u32,
    /// Unix time
    pub start: u64,
    pub end: u64,
    pub spent: Option<Spent>,
}

// ---------- Steam's logs ----------
/// "[2026-12-22 21:05:54] what it says", the time as this PC's clock shows it
fn line(l: &str) -> Option<(&str, &str)> {
    let (at, says) = l.strip_prefix('[')?.split_once("] ")?;
    (at.len() == 19).then_some((at, says))
}

#[derive(Default)]
struct Running {
    start: u64,
    /// The last time one of its programs stopped
    stopped: u64,
    pids: HashSet<u32>,
}
#[derive(Default)]
struct Log {
    running: HashMap<u32, Running>,
    /// App, start, end
    over: Vec<(u32, u64, u64)>,
}
impl Log {
    fn read(&mut self, l: &str, unix: &impl Fn(&str) -> Option<u64>) {
        let Some((at, says)) = line(l) else { return };
        let mut words = says.split_whitespace();
        let (first, second) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        if says.starts_with("Client version") {
            self.running.clear(); // Steam started again. What still ran then ended at a time it doesn't say
            return;
        }
        let Ok(app) = second.parse::<u32>() else { return }; // bigger: not a Steam game
        let pid = || says.split_once(" PID ").and_then(|(_, p)| p.split(|c: char| !c.is_ascii_digit()).next()?.parse::<u32>().ok());
        if first == "AppID" && says.contains(" adding PID ") {
            let (Some(pid), Some(at)) = (pid(), unix(at)) else { return };
            if let Some(r) = self.running.get(&app).filter(|r| r.pids.is_empty() && at > r.stopped + STRAY) {
                self.over.push((app, r.start, r.stopped));
                self.running.remove(&app);
            }
            self.running.entry(app).or_insert(Running { start: at, stopped: at, pids: HashSet::new() }).pids.insert(pid);
        } else if says.contains("no longer tracking PID ") {
            if let (Some(pid), Some(at), Some(r)) = (pid(), unix(at), self.running.get_mut(&app)) {
                r.pids.remove(&pid);
                r.stopped = at;
            }
        } else if first == "Remove" && says.ends_with("from running list") {
            if let (Some(at), Some(r)) = (unix(at), self.running.remove(&app)) {
                self.over.push((app, r.start, at));
            }
        }
    }
}

/// Who was signed in from when on. "[time] [Logged On, 4, 3] [U:1:<account>] …"
#[derive(Default)]
struct Accounts(Vec<(u64, u32)>);
impl Accounts {
    fn read(&mut self, l: &str, unix: &impl Fn(&str) -> Option<u64>) {
        let Some((at, says)) = line(l).filter(|(_, s)| s.starts_with("[Logged On,")) else { return };
        let account = says.split_once("[U:1:").and_then(|(_, a)| a.split_once(']')?.0.parse().ok()).filter(|a| *a != 0);
        if let Some(a) = account.filter(|a| self.0.last().map(|l| l.1) != Some(*a)) {
            self.0.extend(unix(at).map(|at| (at, a)));
        }
    }
    fn at(&self, t: u64) -> Option<u32> {
        self.0.iter().take_while(|(from, _)| *from <= t).last().map(|(_, a)| *a)
    }
}

/// A log Steam adds to: only what's new is read. When it's full, Steam renames it to .previous and begins another
#[derive(Default)]
struct Tail {
    read: u64,
    begun: bool,
}
impl Tail {
    fn news(&mut self, dir: &Path, name: &str, mut each: impl FnMut(&str)) -> bool {
        let (path, before) = (dir.join(format!("{name}.txt")), dir.join(format!("{name}.previous.txt")));
        let Ok(size) = std::fs::metadata(&path).map(|m| m.len()) else { return false };
        if self.begun && size == self.read {
            return false;
        }
        let mut read = |path: &Path, from: u64| -> u64 {
            let mut bytes = Vec::new();
            let got = std::fs::File::open(path).and_then(|mut f| f.seek(SeekFrom::Start(from)).and_then(|_| f.read_to_end(&mut bytes)));
            // A line that's still being written waits for the next time
            let whole = if got.is_ok() { bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1) } else { 0 };
            String::from_utf8_lossy(&bytes[..whole]).lines().for_each(&mut each);
            from + whole as u64
        };
        if !self.begun || size < self.read {
            read(&before, self.read); // the rest of it, or all of it the first time
            self.read = 0;
            self.begun = true;
        }
        self.read = read(&path, self.read);
        true
    }
}

// ---------- in the game or not ----------
#[derive(Debug, Clone, PartialEq)]
struct Watched {
    account: u32,
    app: u32,
    start: u64,
    end: u64,
    spent: Spent,
}
#[derive(Debug, Default)]
struct Times {
    watched: Vec<Watched>,
    /// "Send data" was off, from and to; 0 = it still is
    off: Vec<(u64, u64)>,
    /// The last of `watched` goes on
    now: bool,
    saved: u64,
    /// In front and in the background since the last touch
    quiet: (u64, u64),
}
impl Times {
    fn from(s: &str) -> Times {
        let mut t = Times::default();
        for l in s.lines() {
            let mut w = l.split(' ');
            let kind = w.next();
            let n: Vec<u64> = w.map_while(|n| n.parse().ok()).collect();
            match (kind, n[..].len()) {
                (Some("off"), 2) => t.off.push((n[0], n[1])),
                (Some("on"), 7) => t.watched.push(Watched { account: n[0] as u32, app: n[1] as u32, start: n[2], end: n[3], spent: Spent { front: n[4], back: n[5], away: n[6] } }),
                _ => {}
            }
        }
        t
    }
    fn write(&self) -> String {
        let off = self.off.iter().map(|(a, b)| format!("off {a} {b}\n"));
        off.chain(self.watched.iter().map(|w| format!("on {} {} {} {} {} {} {}\n", w.account, w.app, w.start, w.end, w.spent.front, w.spent.back, w.spent.away))).collect()
    }
    fn save(&mut self, now: u64) {
        let old = now.saturating_sub(KEPT_DAYS * 86400);
        self.watched.retain(|w| w.end > old);
        self.saved = now;
        keep::save_times(&self.write());
    }

    fn sends(&mut self, on: bool, now: u64, since: Option<u64>) {
        let is_off = self.off.last().is_some_and(|o| o.1 == 0);
        if on != is_off {
            return;
        }
        if on {
            self.off.last_mut().unwrap().1 = now;
        } else {
            self.off.push((since.unwrap_or(now).min(now), 0));
        }
        self.save(now);
    }

    /// One look. front: the window in front is the game's, None: can't tell. idle: seconds since something was touched
    fn look(&mut self, now: u64, plays: Option<(u32, u32)>, front: Option<bool>, idle: u64) {
        let going = self.watched.last().filter(|_| self.now).map(|w| (w.account, w.app));
        if going.is_some() && going != plays {
            self.now = false;
            self.save(now);
        }
        let Some((account, app)) = plays else { return };
        if going != plays {
            self.watched.push(Watched { account, app, start: now, end: now, spent: Spent::default() });
            (self.now, self.quiet) = (true, (0, 0));
            self.save(now);
            return;
        }
        let w = self.watched.last_mut().unwrap();
        let passed = now.saturating_sub(w.end);
        w.end = w.end.max(now);
        if let Some(front) = front {
            if passed > SLEPT {
                w.spent.away += passed;
            } else if idle >= AWAY_AFTER {
                let (f, b) = std::mem::take(&mut self.quiet);
                w.spent.front -= f;
                w.spent.back -= b;
                w.spent.away += passed + f + b;
            } else {
                *(if front { &mut w.spent.front } else { &mut w.spent.back }) += passed;
                if idle <= passed {
                    self.quiet = (0, 0);
                } else if front {
                    self.quiet.0 += passed;
                } else {
                    self.quiet.1 += passed;
                }
            }
        }
        if now >= self.saved + SAVE_EVERY {
            self.save(now);
        }
    }
}

// ---------- both together ----------
#[derive(Default)]
struct All {
    log: Log,
    accounts: Accounts,
    times: Times,
    /// Counts up when a session ended
    news: u32,
}
impl All {
    /// Without those from while they weren't to be sent
    fn sessions(&self, account: u32, since: u64) -> Vec<Session> {
        let mut out = self.every(account, since);
        out.retain(|s| !self.times.off.iter().any(|&(from, to)| s.end > from && (to == 0 || s.start < to)));
        out
    }
    fn every(&self, account: u32, since: u64) -> Vec<Session> {
        let t = &self.times;
        let overlap = |a: (u64, u64), b: (u64, u64)| a.1.min(b.1).saturating_sub(a.0.max(b.0));
        // One look apart is still the same session
        let near = |w: &Watched, app: u32, start: u64, end: u64| w.app == app && w.start <= end + 5 && w.end + 5 >= start;
        let mut out: Vec<Session> = Vec::new();
        for &(app, start, end) in self.log.over.iter().filter(|s| s.2 > since && s.2 > s.1 && self.accounts.at(s.1) == Some(account)) {
            let best = t.watched.iter().filter(|w| w.account == account && near(w, app, start, end)).max_by_key(|w| overlap((w.start, w.end), (start, end)));
            out.push(Session { app, start, end, spent: best.map(|w| w.spent).filter(Spent::known) });
        }
        // Steam's log has no end when the PC or Steam crashed: until we last saw it
        let ended = t.watched.len() - t.now as usize;
        for w in t.watched[..ended].iter().filter(|w| w.account == account && w.end > since && w.end > w.start + 60) {
            if !self.log.over.iter().any(|&(app, start, end)| near(w, app, start, end)) {
                out.push(Session { app: w.app, start: w.start, end: w.end, spent: Some(w.spent).filter(Spent::known) });
            }
        }
        out.sort_by_key(|s| s.end);
        out
    }
}

static ALL: Mutex<Option<All>> = Mutex::new(None);
fn with<R>(f: impl FnOnce(&mut All) -> R) -> R {
    let mut a: MutexGuard<Option<All>> = ALL.lock().unwrap_or_else(|e| e.into_inner());
    f(a.get_or_insert_default())
}

/// Another number than last time: a session ended
pub fn news() -> u32 {
    with(|a| a.news)
}
/// This account's sessions that ended after `since`, oldest first
pub fn ended(account: u32, since: u64) -> Vec<Session> {
    with(|a| a.sessions(account, since))
}

/// All of them, for our own window
pub fn all(account: u32) -> Vec<Session> {
    with(|a| a.every(account, 0))
}
/// Since when this game runs, and how much of that was in it
pub fn running(app: u32) -> Option<(u64, Option<Spent>)> {
    with(|a| {
        let watched = a.times.watched.last().filter(|w| a.times.now && w.app == app);
        let start = a.log.running.get(&app).map(|r| r.start).or(watched.map(|w| w.start))?;
        Some((start, watched.map(|w| w.spent).filter(Spent::known)))
    })
}
/// Who was signed in to Steam last
pub fn signed_in() -> Option<u32> {
    with(|a| a.accounts.0.last().map(|l| l.1))
}

/// On a thread of its own, so it goes on while the site can't be reached
pub fn run() {
    let (mut games, mut people) = (Tail::default(), Tail::default());
    let mut root = PathBuf::new();
    with(|a| a.times = Times::from(&keep::times()));
    loop {
        let reg = win::steam_registry();
        if reg.path != root {
            (games, people) = (Tail::default(), Tail::default());
            root = reg.path.clone();
            with(|a| (a.log, a.accounts) = Default::default());
        }
        let logs = root.join("logs");
        let now = win::now();
        with(|a| {
            let before = a.log.over.len();
            if games.news(&logs, "gameprocess_log", |l| a.log.read(l, &win::unix)) {
                people.news(&logs, "connection_log", |l| a.accounts.read(l, &win::unix));
            }
            let off = keep::sessions_off();
            let sends = off.is_none();
            a.times.sends(sends, now, off);
            let plays = (sends && reg.running && reg.account != 0 && reg.app != 0).then_some((reg.account, reg.app));
            let front = plays.filter(|_| keep::kind(Kind::Times)).and_then(|p| a.log.running.get(&p.1)).filter(|r| !r.pids.is_empty()).map(|r| r.pids.contains(&win::pid_in_front()));
            let went_on = a.times.now;
            a.times.look(now, plays, front, if front.is_some() { win::idle(AWAY_AFTER) } else { 0 });
            if a.log.over.len() != before || (went_on && !a.times.now) {
                a.news += 1;
            }
        });
        std::thread::sleep(LOOK_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds of the day, for a log within one day
    fn unix(at: &str) -> Option<u64> {
        let n: Vec<u64> = at.split([' ', ':']).skip(1).filter_map(|n| n.parse().ok()).collect();
        Some(n[0] * 3600 + n[1] * 60 + n[2])
    }
    fn all(log: &str, people: &str) -> All {
        let mut a = All::default();
        log.lines().for_each(|l| a.log.read(&format!("[2026-12-22 {l}"), &unix));
        people.lines().for_each(|l| a.accounts.read(&format!("[2026-12-22 {l}"), &unix));
        a
    }
    const LOG: &str = r#"10:00:00] AppID 620 adding PID 11 as a tracked process ""C:\portal2.exe" -game PID 99"
10:00:05] AppID 620 adding PID 12 as a tracked process "x"
10:00:06] AppID 620 no longer tracking PID 11, exit code 0
11:00:00] AppID 620 no longer tracking PID 12, exit code -1
11:00:00] Remove 620 from running list
12:00:00] AppID 400 adding PID 20 as a tracked process "x"
12:10:00] AppID 400 no longer tracking PID 20, exit code 0
14:00:00] AppID 400 adding PID 21 as a tracked process "x"
14:30:00] Remove 400 from running list
15:00:00] AppID 70 adding PID 5 as a tracked process "x"
16:00:00] Client version: 1
16:01:00] Remove 70 from running list
17:00:00] AppID 16777216000 adding PID 5 as a tracked process "a game that isn't Steam's""#;
    const PEOPLE: &str = "09:00:00] [Logged On, 4, 3] [U:1:7] ok\n11:30:00] [Logged Off, 0, 0] [U:1:0] ok\n13:00:00] [Logged On, 4, 3] [U:1:8] ok";
    const H: u64 = 3600;
    fn session(app: u32, start: u64, end: u64) -> Session {
        Session { app, start, end, spent: None }
    }

    #[test]
    fn reads_steams_log() {
        let a = all(LOG, PEOPLE);
        assert_eq!(a.sessions(7, 0), [session(620, 10 * H, 11 * H), session(400, 12 * H, 12 * H + 600)]);
        assert_eq!(a.sessions(7, 11 * H), [session(400, 12 * H, 12 * H + 600)]);
        assert_eq!(a.sessions(8, 0), [session(400, 14 * H, 14 * H + 1800)]);
        assert_eq!(all(LOG, "").sessions(7, 0), []); // nobody knows whose they are
    }

    #[test]
    fn says_how_much_was_in_the_game() {
        let mut t = Times::default();
        let mut look = |now: u64, plays: bool, front: bool, idle: u64| t.look(now, plays.then_some((7, 620)), Some(front), idle);
        look(10 * H, true, true, 0);
        for s in (2..=100).step_by(2) {
            look(10 * H + s, true, true, 0);
        }
        for s in (102..=130).step_by(2) {
            look(10 * H + s, true, false, 0);
        }
        for s in (132..=930).step_by(2) {
            look(10 * H + s, true, true, s - 130); // the last touch was at 130
        }
        look(10 * H + 1930, true, true, 0); // it slept
        look(10 * H + 1932, true, true, 0);
        look(10 * H + 1934, false, false, 0);
        assert_eq!(t.watched, [Watched { account: 7, app: 620, start: 10 * H, end: 10 * H + 1932, spent: Spent { front: 104, back: 30, away: 1798 } }]);
        let again = Times::from(&t.write());
        assert_eq!((again.watched, again.now), (t.watched.clone(), false));

        let mut a = all(LOG, PEOPLE);
        a.times = t;
        assert_eq!(a.sessions(7, 0)[0].spent, Some(Spent { front: 104, back: 30, away: 1798 }));
    }

    #[test]
    fn keeps_a_session_that_crashed_and_drops_what_was_turned_off() {
        let mut a = all(LOG, PEOPLE);
        let w = |app, start, end| Watched { account: 7, app, start, end, spent: Spent::default() };
        a.times.watched = vec![w(70, 15 * H, 15 * H + 900), w(500, 18 * H, 19 * H)];
        a.times.now = true; // the last one goes on
        assert_eq!(a.sessions(7, 0).last(), Some(&session(70, 15 * H, 15 * H + 900)));
        a.times.off = vec![(10 * H + 100, 10 * H + 200)];
        assert_eq!(a.sessions(7, 0).len(), 2);
        a.times.off = vec![(10 * H + 100, 0)];
        assert_eq!(a.sessions(7, 0), []);
    }

    #[test]
    fn reads_only_what_is_new() {
        let dir = std::env::temp_dir().join(format!("vg-helper-tail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, before) = (dir.join("x.txt"), dir.join("x.previous.txt"));
        std::fs::write(&before, "a\n").unwrap();
        std::fs::write(&file, "b\nc").unwrap();
        let mut t = Tail::default();
        let got = |t: &mut Tail| {
            let mut v: Vec<String> = vec![];
            t.news(&dir, "x", |l| v.push(l.into()));
            v.join(",")
        };
        assert_eq!(got(&mut t), "a,b");
        std::fs::write(&file, "b\ncc\n").unwrap();
        assert_eq!(got(&mut t), "cc");
        std::fs::write(&before, "b\ncc\nd\n").unwrap(); // full: another one began
        std::fs::write(&file, "e\n").unwrap();
        assert_eq!(got(&mut t), "d,e");
        assert_eq!(got(&mut t), "");
    }

    /// A copy of real files: VG_STEAM (the Steam folder) and VG_ACCOUNT
    #[test]
    fn real_files() {
        let (Ok(root), Ok(account)) = (std::env::var("VG_STEAM"), std::env::var("VG_ACCOUNT")) else { return };
        let (mut a, logs) = (All::default(), PathBuf::from(root).join("logs"));
        Tail::default().news(&logs, "gameprocess_log", |l| a.log.read(l, &win::unix));
        Tail::default().news(&logs, "connection_log", |l| a.accounts.read(l, &win::unix));
        let s = a.sessions(account.parse().unwrap(), 0);
        println!("{} sessions, the last {:?}", s.len(), s.last());
        assert!(!s.is_empty());
    }
}
