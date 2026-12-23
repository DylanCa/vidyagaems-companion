// The log: what was sent lately and whether the site was there, for the window (tray.rs): kept in memory only, gone when the helper stops.
use crate::sessions::Session;
use crate::news::Part;
use crate::steam::{Achievements, Game};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// "Sending data" stays this long after the last thing sent, else nobody would see it
const JUST_NOW: Duration = Duration::from_secs(10);
/// Lines
const KEPT: usize = 100;

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Playing(u32),
    Stopped(u32),
    /// The playtime of this many games. When only those that changed were sent: app, minutes of each
    Playtime(usize, Vec<(u32, u64)>),
    /// The running game has something new; the site then asks for it
    Changed(u32),
    /// What the site asked for: app, unlocked, total
    Achievements(Vec<(u32, usize, usize)>),
    /// Play sessions: how many, and the last one: app, seconds, seconds really in the game
    Sessions(usize, u32, u64, Option<u64>),
    /// Steam's facts on this many games
    Facts(usize),
    /// The achievement lists of this many games
    Lists(usize),
    /// What friends did: how many entries
    Friends(usize),
    /// Nothing was sent: the site can be reached, or not any more
    Online,
    Offline,
}

/// What a line held, for its details (details.rs)
#[derive(Debug, Clone, Default)]
pub enum Held {
    /// Only what the line says
    #[default]
    Nothing,
    /// The size of the licence file, and the games that aren't in Steam's list any more
    Games(Vec<Game>, u64, Vec<u32>),
    Achievements(Vec<Achievements>),
    Sessions(Vec<Session>),
    /// As library.rs makes them
    Facts(Vec<Value>),
    /// App, how many achievements
    Lists(Vec<(u32, usize)>),
    Friends(Vec<Value>),
}

#[derive(Clone)]
pub struct Line {
    /// Another one for each line
    pub id: u32,
    pub what: What,
    pub held: Held,
    /// As the clock beside the icon writes it
    pub at: String,
    /// The same thing several times in a row is one line
    pub times: u32,
}

#[derive(Default)]
pub struct Sent {
    /// Another number when something here changed
    pub count: u32,
    pub lines: VecDeque<Line>,
    /// Told by the site: the files read here only have numbers
    names: HashMap<u32, String>,
    /// Found in Steam's files for the details: the names of achievements, and of friends by SteamID
    pub achievements: HashMap<(u32, String), String>,
    pub friends: HashMap<String, String>,
    /// The account it's about, as a SteamID
    pub me: Option<String>,
    pub playing: Option<u32>,
    /// The site's next achievement for a game, from its recap
    pub next: HashMap<u32, String>,
    online: bool,
    last: Option<Instant>,
}

static SENT: Mutex<Option<Sent>> = Mutex::new(None);
pub fn with<R>(f: impl FnOnce(&mut Sent) -> R) -> R {
    let mut s: MutexGuard<Option<Sent>> = SENT.lock().unwrap_or_else(|e| e.into_inner());
    f(s.get_or_insert_default())
}

impl Sent {
    pub fn add(&mut self, what: What, held: Held) {
        self.last = Some(Instant::now());
        self.write(what, held);
    }
    fn write(&mut self, what: What, held: Held) {
        self.count += 1;
        let at = crate::win::clock();
        if let Some(l) = self.lines.front_mut().filter(|l| l.what == what) {
            l.at = at;
            l.times += 1;
            l.held = held;
            return;
        }
        self.lines.push_front(Line { id: self.count, what, held, at, times: 1 });
        self.lines.truncate(KEPT);
    }
    /// Is the site there? Written down when that changes
    pub fn online(&mut self, yes: bool) {
        if std::mem::replace(&mut self.online, yes) != yes {
            self.write(if yes { What::Online } else { What::Offline }, Held::Nothing);
        }
    }
    /// A game runs, or something was sent just now
    pub fn sending(&self) -> bool {
        self.playing.is_some() || self.last.is_some_and(|l| l.elapsed() < JUST_NOW)
    }
    /// Nothing of this account is sent any more
    pub fn stop(&mut self) {
        let was = std::mem::take(self);
        *self = Sent { count: was.count + 1, next: was.next, online: was.online, lines: was.lines, names: was.names, achievements: was.achievements, friends: was.friends, ..Default::default() };
    }

    pub fn plays(&mut self, app: Option<u32>) {
        if app == self.playing {
            return;
        }
        let was = std::mem::replace(&mut self.playing, app);
        if let Some(what) = app.map(What::Playing).or(was.map(What::Stopped)) {
            self.add(what, Held::Nothing);
        }
    }
    pub fn library(&mut self, p: &Part, licences: u64) {
        if p.same {
            return; // nothing new left this PC
        }
        let changed = p.games.iter().filter(|_| !p.all).map(|g| (g.appid, g.minutes)).collect();
        self.add(What::Playtime(p.games.len(), changed), Held::Games(p.games.clone(), licences, p.gone.clone()));
    }
    pub fn answered(&mut self, games: &[Achievements]) {
        if games.is_empty() {
            return; // nothing left this PC
        }
        let list: Vec<_> = games.iter().map(|a| (a.appid, a.unlocked.len(), a.total)).collect();
        self.add(What::Achievements(list), Held::Achievements(games.to_vec()));
    }

    pub fn named(&mut self, app: u32, name: &str) {
        self.count += 1;
        self.names.insert(app, name.chars().filter(|c| !c.is_control()).take(120).collect());
    }
    pub fn goes_on(&mut self, app: u32, next: &str) {
        self.count += 1;
        self.next.insert(app, next.chars().filter(|c| !c.is_control()).take(120).collect());
    }
    pub fn knows(&self, app: u32) -> bool {
        self.names.contains_key(&app)
    }
    pub fn name(&self, app: u32) -> String {
        self.names.get(&app).cloned().unwrap_or_else(|| format!("App {app}"))
    }
    pub fn achievement(&self, app: u32, name: &str) -> String {
        self.achievements.get(&(app, name.to_string())).cloned().unwrap_or_else(|| name.into())
    }
    /// A line for people
    pub fn say(&self, what: &What) -> String {
        match what {
            What::Playing(a) => format!("You're playing {}", self.name(*a)),
            What::Stopped(a) => format!("You stopped playing {}", self.name(*a)),
            What::Playtime(_, c) if c.len() == 1 => format!("{} played in {}", hours(c[0].1), self.name(c[0].0)),
            What::Playtime(0, _) => "Your list of games changed".into(),
            What::Playtime(n, _) => format!("Playtime of {}", games(*n)),
            What::Changed(a) => format!("Something new in {}", self.name(*a)),
            What::Achievements(l) if l.len() == 1 => format!("{} of {} achievements in {}", l[0].1, l[0].2, self.name(l[0].0)),
            What::Achievements(l) => format!("Achievements of {}", games(l.len())),
            What::Sessions(1, a, secs, Some(front)) => format!("{} in {}, {} really in it", hours(secs / 60), self.name(*a), hours(front / 60)),
            What::Sessions(1, a, secs, None) => format!("{} in {}", hours(secs / 60), self.name(*a)),
            What::Sessions(n, ..) => format!("{} play sessions", thousands(*n as u64)),
            What::Facts(n) => format!("Tags and reviews of {}", games(*n)),
            What::Lists(n) => format!("What achievements ask for in {}", games(*n)),
            What::Friends(n) => format!("{} from friends' activity", if *n == 1 { "1 entry".into() } else { format!("{} entries", thousands(*n as u64)) }),
            What::Online => "Connected to the site".into(),
            What::Offline => "Connection lost".into(),
        }
    }
}

pub fn games(n: usize) -> String {
    format!("{} game{}", thousands(n as u64), if n == 1 { "" } else { "s" })
}
pub fn hours(minutes: u64) -> String {
    match minutes {
        0..60 => format!("{minutes} min"),
        60..6000 => format!("{:.1} h", minutes as f64 / 60.0),
        _ => format!("{} h", thousands(minutes / 60)),
    }
}
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    s.char_indices().flat_map(|(i, c)| (i > 0 && (s.len() - i) % 3 == 0).then_some(',').into_iter().chain([c])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steam::Game;

    #[test]
    fn says_what_was_sent() {
        let mut s = Sent::default();
        assert!(!s.sending());
        let game = |appid, minutes| Game { appid, minutes, last: 1, lately: 5 };
        let part = |games, all, same| Part { message: Value::Null, all, games, gone: vec![], same };
        s.library(&part(vec![game(620, 95), game(400, 90_000)], true, false), 1);
        assert!(s.sending());
        s.plays(Some(620));
        s.library(&part(vec![], false, true), 1);
        s.library(&part(vec![game(620, 130)], false, false), 1);
        s.named(620, "Portal 2\n");
        let a = Achievements { appid: 620, total: 2, unlocked: vec!["A".into(), "B".into()], at: vec![0, 0] };
        s.answered(&[a.clone()]);
        s.answered(&[a]);
        s.answered(&[]);
        s.plays(None);
        let said: Vec<_> = s.lines.iter().map(|l| (s.say(&l.what), l.times)).collect();
        let want = [("You stopped playing Portal 2", 1), ("2 of 2 achievements in Portal 2", 2), ("2.2 h played in Portal 2", 1), ("You're playing Portal 2", 1), ("Playtime of 2 games", 1)];
        assert_eq!(said, want.map(|(t, n)| (t.to_string(), n)));
        assert_eq!((hours(90_000), thousands(1_234_567)), ("1,500 h".into(), "1,234,567".into()));
        s.stop();
        assert!(!s.sending());
        assert_eq!(s.lines.len(), 5);
        s.online(true);
        s.online(true);
        assert_eq!((s.lines.len(), s.sending()), (6, false));
    }
}
