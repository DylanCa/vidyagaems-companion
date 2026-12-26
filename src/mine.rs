// What this PC knows about your last session, for our window only: how long, what you unlocked, the game so far, from Steam's own
// files. None of it needs the site, and nothing is sent from here (that's link.rs). Read while the window shows and when a game closes.
use crate::lang::{self, tr};
use crate::details::{fact, Dot, Row, To};
use crate::icons;
use crate::sent::{self, hours};
use crate::sessions::{self, Session, Spent};
use crate::steam::{self, Game, Steam, STEAMID64_BASE};
use crate::{keep, library, tray, win};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

const LOOK_EVERY: Duration = Duration::from_secs(1);
/// Seconds. Shorter sessions get no recap
const RECAP_MIN: u64 = 600;
/// The site leaves out sessions shorter than this
const ON_SITE_MIN: u64 = 300;
/// An unlock this long before or after a session is still of it
const NEAR: u64 = 60;
const DAY: u64 = 86400;

#[derive(Debug, Clone, PartialEq)]
struct Unlock {
    app: u32,
    name: String,
    /// Unix time, 0: not known
    at: u64,
}
#[derive(Default)]
pub struct Mine {
    /// Everything was read once
    pub ready: bool,
    /// Another number when something changed
    pub count: u32,
    /// Both from new to old
    unlocks: Vec<Unlock>,
    sessions: Vec<Session>,
    games: Vec<Game>,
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

    /// Where the site has it. Not while it's going on, and it keeps none that short
    pub fn on_site(&self, app: u32, start: u64) -> Option<String> {
        let s = self.find(app, start).filter(|s| self.playing.as_ref() != Some(s) && s.end >= s.start + ON_SITE_MIN)?;
        Some(format!("/sessions?u={}&recap={app}&day={}", keep::me()?, win::day(s.start)))
    }
    /// How long a session was, in seconds, and what of it was really in the game
    pub fn lasted(&self, app: u32, start: u64) -> Option<(u64, Option<Spent>)> {
        self.find(app, start).map(|s| (s.end - s.start, s.spent))
    }
    /// The last seven days, today last: seconds played, and how many achievements
    pub fn week(&self, now: u64) -> [(u64, usize); 7] {
        let mut days = [(0, 0); 7];
        let of = |at: u64| (win::local(now) / DAY).checked_sub(win::local(at) / DAY).filter(|d| *d < 7).map(|d| 6 - d as usize);
        for s in self.sessions.iter().chain(&self.playing) {
            if let Some(d) = of(s.start) {
                days[d].0 += s.end - s.start;
            }
        }
        for d in self.unlocks.iter().filter_map(|u| of(u.at)) {
            days[d].1 += 1;
        }
        days
    }
    /// A session's title, when it was, and the rest of it
    pub fn recap(&self, app: u32, start: u64, now: u64) -> (String, String, Vec<Row>) {
        let Some(s) = self.find(app, start) else { return (name(app), String::new(), vec![]) };
        let going = self.playing.as_ref() == Some(s);
        let when = format!("{}, {}", day(s.start, now), if going { tr!("since {0}", win::date(s.start).1) } else { from_to(s) });
        let mut out = vec![];
        let mut got = self.unlocked_in(s);
        got.sort_by_key(|u| u.at);
        if !got.is_empty() {
            out.push(Row::Head(tr!("Unlocked: {0}", got.len())));
            out.extend(got.iter().map(|u| Row::Link { icon: Some((Dot::Accent, &icons::TROPHY)), left: u.name.clone(), right: win::date(u.at).1, under: String::new(), to: To::Nowhere }));
        }
        let progress = self.progress.get(&app).filter(|p| p.1 > 0);
        let next = sent::with(|s| s.next.get(&app).cloned()).filter(|_| progress.is_none_or(|p| p.0 < p.1));
        let minutes = self.games.iter().find(|g| g.appid == app).map(|g| g.minutes);
        out.push(Row::Head(tr!("The game so far").into()));
        out.extend(progress.map(|(n, of)| fact(tr!("Achievements"), if n == of { tr!("All {0}, that's 100%!", of) } else { tr!("{0} of {1}", n, of) })));
        out.extend(progress.map(|&(n, of)| Row::Bar(n.min(of) as u32, of as u32)));
        out.extend(minutes.map(|m| fact(tr!("Played in all"), hours(m))));
        out.extend(next.map(|n| Row::Fact(tr!("Next").into(), String::new(), n)));
        if out.last().is_some_and(|r| matches!(r, Row::Head(_))) {
            out.pop();
        }
        (name(app), when, out)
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
        let got = |name: &str, at| Row::Link { icon: Some((Dot::Accent, &icons::TROPHY)), left: name.into(), right: win::date(at).1, under: String::new(), to: To::Nowhere };
        assert_eq!(rows, [
            Row::Head("Unlocked: 2".into()), got("Early", 1_700_001_000), got("Late", 1_700_003_650),
            Row::Head("The game so far".into()), fact("Achievements", "3 of 5"), Row::Bar(3, 5), fact("Played in all", hours(90)), Row::Fact("Next".into(), String::new(), "Still Alive".into()),
        ]);
        assert!(some().recap(9001, 5, 1_700_004_000).2.is_empty());
        let (all, spent) = some().lasted(9001, 1_700_000_002).unwrap();
        assert_eq!((all, spent.map(|s| s.back)), (3600, Some(600)));
    }

    #[test]
    fn counts_the_week() {
        let mut m = some();
        let now = 1_700_004_000;
        assert_eq!(m.week(now).iter().fold((0, 0), |a, d| (a.0 + d.0, a.1 + d.1)), (4200, 3), "not what has no date");
        m.playing = Some(Session { app: 9002, start: now - 60, end: now, spent: None });
        assert!(m.week(now)[6].0 >= 60);
        assert_eq!(m.week(now + 8 * DAY), [(0, 0); 7]);
    }

    #[test]
    fn says_which_day() {
        let midnight = 1_700_000_000 + DAY - win::local(1_700_000_000) % DAY; // on this PC's clock
        assert_eq!((day(midnight, midnight + 60), day(midnight - 60, midnight + 60)), ("Today".into(), "Yesterday".into()));
    }
}
