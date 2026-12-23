// What this PC knows about your games, for our window only: your achievements, play sessions and hours, from Steam's own
// files. None of it needs the site, and nothing is sent from here (that's link.rs). Read while the window shows and when a game closes.
use crate::lang::{self, tr};
use crate::details::{fact, long, Row, To};
use crate::sent::{self, hours};
use crate::sessions::{self, Session};
use crate::steam::{self, Game, Steam, STEAMID64_BASE};
use crate::{keep, library, tray, win};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

const LOOK_EVERY: Duration = Duration::from_secs(1);
/// Seconds. Shorter sessions get no recap
const RECAP_MIN: u64 = 600;
/// An unlock this long before or after a session is still of it
const NEAR: u64 = 60;
const DAY: u64 = 86400;

#[derive(Debug, Clone, PartialEq)]
pub struct Unlock {
    pub app: u32,
    pub name: String,
    /// Unix time, 0: not known
    pub at: u64,
}
#[derive(Default)]
pub struct Mine {
    /// Everything was read once
    pub ready: bool,
    /// Another number when something changed
    pub count: u32,
    /// Both from new to old
    pub unlocks: Vec<Unlock>,
    pub sessions: Vec<Session>,
    pub games: Vec<Game>,
    /// Unlocked and total
    pub progress: HashMap<u32, (usize, usize)>,
    /// The game that runs, as a session that isn't over
    pub playing: Option<Session>,
}

static MINE: Mutex<Option<Mine>> = Mutex::new(None);
pub fn with<R>(f: impl FnOnce(&mut Mine) -> R) -> R {
    let mut m: MutexGuard<Option<Mine>> = MINE.lock().unwrap_or_else(|e| e.into_inner());
    f(m.get_or_insert_default())
}

// ---------- reading ----------
/// A game's file of achievements, read again only when it changed
struct Read {
    at: Option<SystemTime>,
    unlocks: Vec<Unlock>,
    progress: Option<(usize, usize)>,
}
/// The paired account, also while the site or Steam is off. Never paired: who was signed in last
fn account() -> Option<u32> {
    let paired = keep::me().and_then(|m| u32::try_from(m.parse::<u64>().ok()?.checked_sub(STEAMID64_BASE)?).ok());
    paired.or_else(sessions::signed_in)
}

/// On a thread of its own
pub fn run(hwnd: isize) {
    let begun = win::now();
    let (mut me, mut news, mut recapped) = (None, 0, None::<Session>);
    let (mut steam, mut files) = (Steam::default(), HashMap::<u32, Read>::new());
    let mut named = HashSet::new(); // looked for in Steam's files
    let mut said = lang::steam(); // the language of the achievements' names
    loop {
        let count = sessions::news();
        if count != news || tray::visible(hwnd) {
            let is = account();
            if is != me {
                me = is;
                (steam, files) = Default::default();
                with(|m| *m = Mine { count: m.count + 1, ..Default::default() });
            }
            if std::mem::replace(&mut said, lang::steam()) != lang::steam() {
                files.clear();
            }
            if let Some(me) = me {
                look(&mut steam, &mut files, &mut named, me);
            }
            if count != news {
                news = count;
                let last = with(|m| m.sessions.first().filter(|_| m.playing.is_none()).cloned());
                // The same one can be seen twice: when the game stopped, then as Steam's log has it
                let last = last.filter(|s| s.end > begun && s.end + 60 > win::now() && s.end >= s.start + RECAP_MIN);
                if let Some(s) = last.filter(|s| !recapped.as_ref().is_some_and(|r| r.app == s.app && s.start <= r.end)) {
                    if keep::recaps() {
                        tray::recap(hwnd, s.app, s.start);
                    }
                    recapped = Some(s);
                }
            }
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

fn look(steam: &mut Steam, files: &mut HashMap<u32, Read>, named: &mut HashSet<u32>, me: u32) {
    let library = steam.look_for(me).library;
    let root = steam.root();
    let mut changed = false;
    for (app, at) in steam::with_achievements(root, me) {
        if files.get(&app).is_some_and(|f| f.at == at) {
            continue;
        }
        let read = steam::unlocked_in(root, me, app);
        let names: HashMap<String, String> = if read.is_some() { steam::achievement_names(root, app).into_iter().collect() } else { HashMap::new() };
        let progress = read.as_ref().map(|a| (a.unlocked.len(), a.total));
        let unlocks = read.into_iter().flat_map(|a| a.unlocked.into_iter().zip(a.at));
        let unlocks = unlocks.map(|(id, at)| Unlock { app, name: names.get(&id).cloned().unwrap_or(id), at }).collect();
        files.insert(app, Read { at, unlocks, progress });
        changed = true;
    }
    let playing = steam.now().playing.map(|app| {
        let (start, spent) = sessions::running(app).unwrap_or((win::now(), None));
        Session { app, start, end: win::now(), spent }
    });
    let mut list = sessions::all(me);
    list.reverse();
    with(|m| {
        let same = |a: &Option<Session>, b: &Option<Session>| a.as_ref().map(|s| (s.app, s.end / 30)) == b.as_ref().map(|s| (s.app, s.end / 30));
        if changed {
            m.unlocks = files.values().flat_map(|f| f.unlocks.iter().cloned()).collect();
            m.unlocks.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.name.cmp(&b.name)));
            m.progress = files.iter().filter_map(|(a, f)| Some((*a, f.progress?))).collect();
        }
        if library {
            m.games = steam.library().games.clone();
        }
        if changed || library || !m.ready || m.sessions != list || !same(&m.playing, &playing) {
            m.count += 1;
        }
        (m.sessions, m.playing, m.ready) = (list, playing, true);
    });
    // What the site didn't tell the name of, or can't
    let apps = with(|m| m.games.iter().map(|g| g.appid).chain(m.unlocks.iter().map(|u| u.app)).chain(m.sessions.iter().map(|s| s.app)).chain(m.playing.iter().map(|s| s.app)).collect::<HashSet<u32>>());
    let apps: HashSet<u32> = sent::with(|s| apps.into_iter().filter(|a| !s.knows(*a) && !named.contains(a)).collect());
    if !apps.is_empty() {
        let found = library::names(root, &apps);
        sent::with(|s| found.iter().for_each(|(app, name)| s.named(*app, name)));
        named.extend(apps);
    }
}

// ---------- in words ----------
fn name(app: u32) -> String {
    sent::with(|s| s.name(app))
}
/// "Today", "Yesterday", or the date
pub fn day(at: u64, now: u64) -> String {
    match (win::local(now) / DAY).checked_sub(win::local(at) / DAY) {
        _ if at == 0 => tr!("Date not known").into(),
        Some(0) => tr!("Today").into(),
        Some(1) => tr!("Yesterday").into(),
        _ => win::date(at).0,
    }
}
fn from_to(s: &Session) -> String {
    tr!("{0} to {1}", win::date(s.start).1, win::date(s.end).1)
}
pub fn achievements(n: usize) -> String {
    if lang::one(n as u64) { tr!("{0} achievement", n) } else { tr!("{0} achievements", n) }
}
fn played(all: &[&Session]) -> u64 {
    all.iter().map(|s| s.end - s.start).sum()
}

impl Mine {
    fn unlocked_in(&self, s: &Session) -> Vec<&Unlock> {
        self.unlocks.iter().filter(|u| u.app == s.app && u.at + NEAR >= s.start && u.at <= s.end + NEAR).collect()
    }
    fn find(&self, app: u32, start: u64) -> Option<&Session> {
        self.playing.iter().chain(&self.sessions).filter(|s| s.app == app && s.start.abs_diff(start) < 120).min_by_key(|s| s.start.abs_diff(start))
    }
    /// What is played now, else the last session
    pub fn latest(&self) -> Option<&Session> {
        self.playing.as_ref().or(self.sessions.first())
    }

    /// The tab "Sessions", by day
    pub fn session_rows(&self, now: u64) -> Vec<Row> {
        let mut out = Vec::new();
        let row = |s: &Session, right: String| {
            let got = self.unlocked_in(s).len();
            let under = if got > 0 { format!("{} · {}", from_to(s), achievements(got)) } else { from_to(s) };
            Row::Link { dot: None, left: name(s.app), right, under, to: To::Session(s.app, s.start) }
        };
        if let Some(s) = &self.playing {
            out.push(Row::Head(tr!("Playing now").into()));
            out.push(row(s, long(s.end - s.start)));
        }
        for some in self.sessions.chunk_by(|a, b| win::local(a.start) / DAY == win::local(b.start) / DAY) {
            out.push(Row::Head(format!("{} · {}", day(some[0].start, now), long(played(&some.iter().collect::<Vec<_>>())))));
            out.extend(some.iter().map(|s| row(s, long(s.end - s.start))));
        }
        out
    }
    /// The tab "Achievements", by day
    pub fn unlock_rows(&self, now: u64) -> Vec<Row> {
        let mut out = Vec::new();
        for some in self.unlocks.chunk_by(|a, b| win::local(a.at) / DAY == win::local(b.at) / DAY) {
            let known = some[0].at > 0;
            out.push(Row::Head(if some.len() > 1 { format!("{} · {}", day(some[0].at, now), some.len()) } else { day(some[0].at, now) }));
            out.extend(some.iter().map(|u| Row::Fact(u.name.clone(), if known { win::date(u.at).1 } else { String::new() }, name(u.app))));
        }
        out
    }
    /// A session's title, when it was, and all of it
    pub fn recap(&self, app: u32, start: u64, now: u64) -> (String, String, Vec<Row>) {
        let Some(s) = self.find(app, start) else { return (name(app), String::new(), vec![]) };
        let going = self.playing.as_ref() == Some(s);
        let when = format!("{}, {}", day(s.start, now), if going { tr!("since {0}", win::date(s.start).1) } else { from_to(s) });
        let mut out = vec![fact(if going { tr!("Played so far") } else { tr!("Played") }, long(s.end - s.start))];
        if let Some(w) = s.spent {
            let some = [(tr!("In the game"), w.front), (tr!("In another window"), w.back), (tr!("Away"), w.away)];
            out.extend(some.into_iter().filter(|w| w.1 > 0).map(|(what, n)| fact(what, long(n))));
        }
        let mut got = self.unlocked_in(s);
        got.sort_by_key(|u| u.at);
        if !got.is_empty() {
            out.push(Row::Head(tr!("Unlocked: {0}", got.len())));
            out.extend(got.iter().map(|u| fact(u.name.clone(), win::date(u.at).1)));
        }
        let progress = self.progress.get(&app).filter(|p| p.1 > 0);
        let next = sent::with(|s| s.next.get(&app).cloned()).filter(|_| progress.is_none_or(|p| p.0 < p.1));
        let minutes = self.games.iter().find(|g| g.appid == app).map(|g| g.minutes);
        out.push(Row::Head(tr!("The game so far").into()));
        out.extend(progress.map(|(n, of)| fact(tr!("Achievements"), if n == of { tr!("All {0}, that's 100%!", of) } else { tr!("{0} of {1}", n, of) })));
        out.extend(minutes.map(|m| fact(tr!("Played in all"), hours(m))));
        out.extend(next.map(|n| Row::Fact(tr!("Next").into(), String::new(), n)));
        if out.last().is_some_and(|r| matches!(r, Row::Head(_))) {
            out.pop();
        }
        (name(app), when, out)
    }
    pub fn stat_rows(&self, now: u64) -> Vec<Row> {
        let mut out = Vec::new();
        for days in [7, 30] {
            let from = (win::local(now) / DAY + 1 - days) * DAY;
            let some: Vec<&Session> = self.playing.iter().chain(&self.sessions).filter(|s| win::local(s.start) >= from).collect();
            let got = self.unlocks.iter().filter(|u| u.at > 0 && win::local(u.at) >= from).count();
            out.push(Row::Head(tr!("Last {0} days on this PC", days)));
            out.push(fact(tr!("Played"), long(played(&some))));
            out.push(fact(tr!("Sessions"), some.len().to_string()));
            out.push(fact(tr!("Achievements"), got.to_string()));
            if let Some(s) = some.iter().max_by_key(|s| s.end - s.start) {
                out.push(Row::Fact(tr!("Longest session").into(), long(s.end - s.start), format!("{}, {}", name(s.app), day(s.start, now).to_lowercase())));
            }
        }
        for (title, of) in [(tr!("Most played in the last 2 weeks"), (|g| g.lately) as fn(&Game) -> u64), (tr!("Most played"), |g| g.minutes)] {
            let mut top: Vec<&Game> = self.games.iter().filter(|g| of(g) > 0).collect();
            top.sort_by_key(|g| std::cmp::Reverse(of(g)));
            if !top.is_empty() {
                out.push(Row::Head(title.into()));
                out.extend(top.into_iter().take(5).map(|g| fact(name(g.appid), hours(of(g)))));
            }
        }
        out
    }
    /// The last seven days, today last: "Mon", and seconds played. A session over midnight counts for both days
    pub fn week(&self, now: u64) -> [(&'static str, u64); 7] {
        let today = win::local(now) / DAY;
        std::array::from_fn(|i| {
            let d = today + i as u64 - 6;
            let (from, to) = (d * DAY, (d + 1) * DAY);
            let some = self.playing.iter().chain(&self.sessions).map(|s| {
                let start = win::local(s.start);
                (start + s.end - s.start).min(to).saturating_sub(start.max(from))
            });
            ([tr!("Thu"), tr!("Fri"), tr!("Sat"), tr!("Sun"), tr!("Mon"), tr!("Tue"), tr!("Wed")][(d % 7) as usize], some.sum())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::Spent;

    fn some() -> Mine {
        sent::with(|s| {
            s.named(9001, "Portal 2");
            s.next.insert(9001, "Still Alive".into());
        });
        let s = |start, end, spent| Session { app: 9001, start, end, spent };
        let at = |app, name: &str, at| Unlock { app, name: name.into(), at };
        Mine {
            unlocks: vec![at(9001, "Late", 1_700_003_650), at(9002, "Another game's", 1_700_002_000), at(9001, "Early", 1_700_001_000), at(9001, "Old", 0)],
            sessions: vec![s(1_700_000_000, 1_700_003_600, Some(Spent { front: 3000, back: 600, away: 0 })), s(1_699_800_000, 1_699_800_600, None)],
            games: vec![Game { appid: 9001, minutes: 90, last: 1, lately: 60 }],
            progress: HashMap::from([(9001, (3, 5))]),
            ..Default::default()
        }
    }

    #[test]
    fn tells_a_session() {
        let (title, when, rows) = some().recap(9001, 1_700_000_002, 1_700_004_000);
        assert_eq!(title, "Portal 2");
        assert!(when.contains(" to "), "{when}");
        let time = |t| win::date(t).1;
        assert_eq!(rows, [
            fact("Played", "1.0 h"), fact("In the game", "50 min"), fact("In another window", "10 min"),
            Row::Head("Unlocked: 2".into()), fact("Early", time(1_700_001_000)), fact("Late", time(1_700_003_650)),
            Row::Head("The game so far".into()), fact("Achievements", "3 of 5"), fact("Played in all", hours(90)), Row::Fact("Next".into(), String::new(), "Still Alive".into()),
        ]);
        assert!(some().recap(9001, 5, 1_700_004_000).2.is_empty());
    }

    #[test]
    fn lists_by_day() {
        let m = some();
        let heads = |r: Vec<Row>| r.iter().filter(|r| matches!(r, Row::Head(_))).count();
        assert_eq!(heads(m.session_rows(1_700_004_000)), 2);
        assert_eq!(m.session_rows(1_700_004_000).len(), 4);
        assert_eq!(m.unlock_rows(1_700_004_000).last(), Some(&Row::Fact("Old".into(), String::new(), "Portal 2".into())));
        assert_eq!(m.stat_rows(1_700_004_000)[1], fact("Played", "1.2 h"));
    }

    #[test]
    fn splits_a_session_at_midnight() {
        let midnight = 1_700_000_000 + DAY - win::local(1_700_000_000) % DAY; // on this PC's clock
        let m = Mine { sessions: vec![Session { app: 1, start: midnight - 600, end: midnight + 1200, spent: None }], ..Default::default() };
        let w = m.week(midnight + 3600);
        assert_eq!((w[5].1, w[6].1, w[..5].iter().map(|d| d.1).sum::<u64>()), (600, 1200, 0));
        assert_ne!(w[5].0, w[6].0);
        assert_eq!((day(midnight, midnight + 60), day(midnight - 60, midnight + 60)), ("Today".into(), "Yesterday".into()));
    }
}
