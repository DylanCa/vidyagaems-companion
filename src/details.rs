// Rows of text for the window (tray.rs draws them), and those that say what a line of the log held.
use crate::icons::{self, Glyph};
use crate::lang::{thousands, tr};
use crate::sent::{self, hours, Held, Line, Sent, What};
use crate::steam::{self, Game, Steam};
use crate::{library, mine, win};
use serde_json::Value;
use std::collections::HashSet;

#[derive(Clone)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub enum Row {
    Head(String),
    /// On the left, on the right, and under them (may be empty)
    Fact(String, String, String),
    /// How many of how many, drawn
    Bar(u32, u32),
    /// The same, and a click opens more. With a small drawing in front, or without
    Link { icon: Option<(Dot, &'static Glyph)>, left: String, right: String, under: String, to: To },
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dot {
    Green,
    Blue,
    Accent,
    Grey,
    Red,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum To {
    /// A line of the log, by its id
    Line(u32),
    /// It says all there is
    Nowhere,
}
use Row::*;
pub fn fact(left: impl Into<String>, right: impl Into<String>) -> Row {
    Fact(left.into(), right.into(), String::new())
}
/// Those that say something, with a dot between them
fn join(parts: impl IntoIterator<Item = String>) -> String {
    parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
}
/// Unix time; 0: not known
fn day(at: u64) -> String {
    if at == 0 { String::new() } else { win::date(at).0 }
}
fn when(at: u64) -> String {
    let (day, time) = win::date(at);
    format!("{day} {time}")
}
/// "3 min", or "40 s"
pub fn long(seconds: u64) -> String {
    if seconds < 60 { tr!("{0} s", seconds) } else { hours(seconds / 60) }
}

/// What was sent, on Home
pub fn log(s: &Sent) -> Vec<Row> {
    let row = |l: &Line| Link {
        icon: Some(match l.what {
            What::Playing(_) => (Dot::Green, &icons::PLAY),
            What::Online => (Dot::Green, &icons::TICK),
            What::Stopped(_) => (Dot::Grey, &icons::STOP),
            What::Offline => (Dot::Red, &icons::CROSS),
            What::Changed(_) | What::Achievements(_) => (Dot::Accent, &icons::TROPHY),
            What::Friends(_) => (Dot::Accent, &icons::PEOPLE),
            What::Facts(_) => (Dot::Blue, &icons::TAG),
            What::Lists(_) => (Dot::Blue, &icons::LIST),
            What::Playtime(..) | What::Sessions(..) => (Dot::Blue, &icons::CLOCK),
        }),
        left: if l.times > 1 { format!("{}  ×{}", s.say(&l.what), l.times) } else { s.say(&l.what) },
        right: l.at.clone(),
        under: String::new(),
        to: if matches!(l.what, What::Online | What::Offline) { To::Nowhere } else { To::Line(l.id) },
    };
    s.lines.iter().map(row).collect()
}

pub fn rows(l: &Line, s: &Sent) -> Vec<Row> {
    let me = s.me.iter().map(|m| fact(tr!("Your Steam ID"), m.clone()));
    let game = |a: u32| [fact(tr!("Game"), s.name(a)), fact(tr!("Its number on Steam"), a.to_string())];
    match (&l.held, &l.what) {
        (Held::Games(all, licences, gone), what) => {
            let title = if matches!(what, What::Playtime(_, c) if c.is_empty()) { tr!("All games") } else { tr!("Changed since the last time") };
            let mut all: Vec<&Game> = all.iter().collect();
            all.sort_by_key(|g| std::cmp::Reverse(g.last));
            let head = |title: &str, n: usize| (n > 0).then(|| Head(tr!("{0}: {1}", title, thousands(n as u64))));
            let mut out: Vec<Row> = head(title, all.len()).into_iter().collect();
            out.extend(all.iter().map(|g| {
                let lately = if g.lately > 0 { tr!("{0} in the last 2 weeks", hours(g.lately)) } else { String::new() };
                let last = if g.last > 0 { tr!("Last played {0}", day(g.last)) } else { String::new() };
                Fact(s.name(g.appid), hours(g.minutes), join([last, lately]))
            }));
            out.extend(head(tr!("Not in your Steam list any more"), gone.len()));
            out.extend(gone.iter().map(|a| fact(s.name(*a), "")));
            out.extend([Head(tr!("Also sent").into()), Fact(tr!("Size of Steam's licence file").into(), tr!("{0} bytes", thousands(*licences)), tr!("Another size means a game was added").into())]);
            out
        }
        (Held::Achievements(all), _) => all.iter().flat_map(|a| {
            let mut list: Vec<(&String, u64)> = a.unlocked.iter().enumerate().map(|(i, n)| (n, a.at.get(i).copied().unwrap_or(0))).collect();
            list.sort_by_key(|l| std::cmp::Reverse(l.1));
            let head = Head(tr!("{0}: {1} of {2}", s.name(a.appid), a.unlocked.len(), a.total));
            [head].into_iter().chain(list.into_iter().map(|(n, at)| fact(s.achievement(a.appid, n), day(at)))).collect::<Vec<_>>()
        }).collect(),
        (Held::Sessions(all), _) => all.iter().rev().map(|p| {
            let spent = p.spent.into_iter().flat_map(|w| [(w.front, tr!("in the game")), (w.back, tr!("in another window")), (w.away, tr!("away"))]);
            let spent = spent.filter(|w| w.0 > 0).map(|(n, what)| format!("{} {what}", long(n)));
            Fact(s.name(p.app), long(p.end.saturating_sub(p.start)), join([tr!("{0} to {1}", when(p.start), win::date(p.end).1)].into_iter().chain(spent)))
        }).collect(),
        (Held::Facts(all), _) => all.iter().map(|f| {
            let n = |i: usize| f[i].as_u64().unwrap_or(0);
            let first = if n(2) > 0 { n(2) } else { n(1) };
            let word = |i: usize, all: &[&str]| all.get(n(i) as usize).copied().unwrap_or("").to_string();
            let tags = f[8].as_array().map_or(0, Vec::len);
            Fact(s.name(n(0) as u32), if n(3) > 0 { tr!("{0}% liked it", n(3)) } else { String::new() }, join([
                if first > 0 { tr!("Out {0}", day(first)) } else { String::new() },
                word(5, &["", tr!("partly for controllers"), tr!("for controllers")]),
                word(6, &["", tr!("not for Steam Deck"), tr!("playable on Steam Deck"), tr!("verified on Steam Deck")]),
                match tags { 0 => String::new(), 1 => tr!("1 tag").into(), _ => tr!("{0} tags", tags) },
            ]))
        }).collect(),
        (Held::Lists(all), _) => {
            let what = Fact(tr!("Of each achievement").into(), String::new(), tr!("Name, goal, hidden or not, picture. Not if you have it").into());
            [what].into_iter().chain(all.iter().map(|(a, n)| fact(s.name(*a), mine::achievements(*n)))).collect()
        }
        (Held::Friends(all), _) => all.iter().map(|e| {
            let (who, app) = (e[2].as_str().unwrap_or(""), e[3].as_u64().unwrap_or(0) as u32);
            let game = s.name(app);
            let did = match e[0].as_u64() {
                Some(2) => tr!("Unlocked {0} in {1}", s.achievement(app, e[4].as_str().unwrap_or("")), game),
                Some(3) => tr!("Got {0}", game),
                Some(9) => tr!("Wants {0}", game),
                Some(10) => tr!("Recommends {0}", game),
                _ => tr!("Played {0} for the first time", game),
            };
            Fact(s.friends.get(who).cloned().unwrap_or_else(|| who.into()), day(e[1].as_u64().unwrap_or(0)), did)
        }).collect(),
        (_, What::Playing(a)) => game(*a).into_iter().chain(me).collect(),
        (_, What::Stopped(a)) => [Fact(tr!("Playing now").into(), tr!("No game").into(), tr!("Before: {0}", s.name(*a)))].into_iter().chain(me).collect(),
        (_, What::Changed(a)) => {
            let [name, number] = game(*a);
            vec![name, number, Fact(tr!("Its achievements").into(), tr!("Not in this one").into(), tr!("The site asks for them after this").into())]
        }
        _ => vec![],
    }
}

/// The names that `rows` lacks, from Steam's own files. Takes a while: not on the window's thread
pub fn learn(l: &Line) {
    let mut steam = Steam::default();
    steam.look();
    let root = steam.root();
    let of = |list: &[Value], i: usize| list.iter().filter_map(|v| v[i].as_u64()).map(|a| a as u32).collect::<HashSet<u32>>();
    let mut apps: HashSet<u32> = match (&l.held, &l.what) {
        (Held::Games(g, _, gone), _) => g.iter().map(|g| g.appid).chain(gone.iter().copied()).collect(),
        (Held::Achievements(a), _) => a.iter().map(|a| a.appid).collect(),
        (Held::Sessions(p), _) => p.iter().map(|p| p.app).collect(),
        (Held::Facts(f), _) => of(f, 0),
        (Held::Lists(l), _) => l.iter().map(|l| l.0).collect(),
        (Held::Friends(f), _) => of(f, 3),
        (_, What::Playing(a) | What::Stopped(a) | What::Changed(a)) => HashSet::from([*a]),
        _ => HashSet::new(),
    };
    let unlocks: Vec<(u32, String, String)> = match &l.held {
        Held::Achievements(_) | Held::Friends(_) => apps.iter().flat_map(|a| steam::achievement_names(root, *a).into_iter().map(|(n, said)| (*a, n, said))).collect(),
        _ => vec![],
    };
    let friends = match (&l.held, steam.now().account) {
        (Held::Friends(_), Some(me)) => steam::friend_names(root, me),
        _ => vec![],
    };
    sent::with(|s| apps.retain(|a| !s.knows(*a)));
    let names = if apps.is_empty() { vec![] } else { library::names(root, &apps) };
    sent::with(|s| {
        for (app, name) in names {
            s.named(app, &name);
        }
        s.achievements.extend(unlocks.into_iter().map(|(app, n, said)| ((app, n), said)));
        s.friends.extend(friends);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::{Session, Spent};
    use crate::news::Part;
    use crate::steam::Achievements;
    use serde_json::json;

    #[test]
    fn says_what_a_line_held() {
        let mut s = Sent::default();
        s.me = Some("76561197960265729".into());
        s.named(620, "Portal 2");
        let game = |appid, minutes| Game { appid, minutes, last: 1_700_000_000 + minutes, lately: minutes / 2 };
        let part = |games, all, gone| Part { message: Value::Null, all, games, gone, same: false };
        s.library(&part(vec![game(620, 90)], true, vec![]), 1234);
        assert_eq!(rows(&s.lines[0], &s)[0], Head("All games: 1".into()));
        s.library(&part(vec![game(620, 120)], false, vec![400]), 1234);
        let last = |s: &Sent| rows(&s.lines[0], s);
        let is = |a: &str, b: &str, c: &str| Fact(a.into(), b.into(), c.into());
        let day = day(1_700_000_120);
        assert_eq!(last(&s), [
            Head("Changed since the last time: 1".into()), is("Portal 2", "2.0 h", &format!("Last played {day} · 60 min in the last 2 weeks").replace("60 min", "1.0 h")),
            Head("Not in your Steam list any more: 1".into()), is("App 400", "", ""),
            Head("Also sent".into()), is("Size of Steam's licence file", "1,234 bytes", "Another size means a game was added"),
        ]);
        s.plays(Some(620));
        assert_eq!(last(&s), [is("Game", "Portal 2", ""), is("Its number on Steam", "620", ""), is("Your Steam ID", "76561197960265729", "")]);
        s.achievements.insert((620, "A".into()), "First".into());
        s.answered(&[Achievements { appid: 620, total: 3, unlocked: vec!["B".into(), "A".into()], at: vec![0, 1_700_000_000] }]);
        assert_eq!(last(&s), [Head("Portal 2: 2 of 3".into()), is("First", &day, ""), is("B", "", "")]);
        let p = Session { app: 620, start: 1_700_000_000, end: 1_700_003_600, spent: Some(Spent { front: 3000, back: 0, away: 30 }) };
        s.add(What::Sessions(1, 620, 3600, None), Held::Sessions(vec![p]));
        assert_eq!(last(&s), [is("Portal 2", "1.0 h", &format!("{} to {} · 50 min in the game · 30 s away", when(1_700_000_000), win::date(1_700_003_600).1))]);
        s.add(What::Facts(2), Held::Facts(vec![json!([620, 1_700_000_000, 0, 91, 0, 1, 3, 0, [19, 21]]), json!([400, 0, 0, 0, 0, 0, 0, 0, []])]));
        assert_eq!(last(&s), [is("Portal 2", "91% liked it", &format!("Out {day} · partly for controllers · verified on Steam Deck · 2 tags")), is("App 400", "", "")]);
        s.friends.insert("7".into(), "Sam".into());
        s.add(What::Friends(2), Held::Friends(vec![json!([2, 1_700_000_000, "7", 620, "A"]), json!([9, 1_700_000_000, "8", 620, ""])]));
        assert_eq!(last(&s), [is("Sam", &day, "Unlocked First in Portal 2"), is("8", &day, "Wants Portal 2")]);
        s.plays(None);
        assert_eq!(last(&s)[0], is("Playing now", "No game", "Before: Portal 2"));
        assert!(!rows(&Line { id: 0, what: What::Changed(620), held: Held::Nothing, at: String::new(), times: 1 }, &s).is_empty());
    }
}
