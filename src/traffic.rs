// How much data the helper sends and receives, and how fast the site answers: for our window only, none of it is sent.
// Counted where it leaves and enters this PC, so with the encryption and the pings that keep the connection open (link.rs), and
// the updates from GitHub (update.rs). Kept in keep.rs's "traffic", from the first version that counts on.
use crate::details::{fact, Row};
use crate::lang::{self, tr};
use crate::{keep, win};
use std::io::{Read, Result, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tungstenite::stream::NoDelay;

const DAY: u64 = 86400;
/// The file is written at most this often, and when the helper stops
const SAVE_EVERY: Duration = Duration::from_secs(60);
/// An answer that takes longer isn't one to that question any more
const ANSWERS_WITHIN: Duration = Duration::from_secs(60);
/// Between two looks at the connection. More than this: the PC was asleep
const AWAKE: Duration = Duration::from_secs(10);

/// Bytes
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Data {
    pub sent: u64,
    pub got: u64,
}
impl Data {
    pub fn all(self) -> u64 {
        self.sent + self.got
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Traffic {
    /// Unix time of the first count
    pub since: u64,
    pub ever: Data,
    /// Of `ever`: from GitHub
    pub updates: u64,
    /// The day of `today`, on this PC's clock
    day: u64,
    today: Data,
    /// Milliseconds connected to the site
    connected: u64,
    /// How many answers, and the milliseconds they took together
    answers: u64,
    waited: u64,
}
impl Traffic {
    fn read(s: &str) -> Option<Traffic> {
        let n: Vec<u64> = s.split_whitespace().map_while(|n| n.parse().ok()).collect();
        let &[since, sent, got, updates, day, sent_today, got_today, connected, answers, waited] = &n[..] else { return None };
        Some(Traffic { since, ever: Data { sent, got }, updates, day, today: Data { sent: sent_today, got: got_today }, connected, answers, waited })
    }
    fn write(&self) -> String {
        [self.since, self.ever.sent, self.ever.got, self.updates, self.day, self.today.sent, self.today.got, self.connected, self.answers, self.waited].map(|n| n.to_string()).join(" ")
    }
    /// `at`: unix time, `day`: on this PC's clock
    fn add(&mut self, sent: u64, got: u64, at: u64, day: u64) {
        if self.since == 0 {
            self.since = at;
        }
        if self.day != day {
            (self.day, self.today) = (day, Data::default());
        }
        for d in [&mut self.ever, &mut self.today] {
            d.sent += sent;
            d.got += got;
        }
    }
    pub fn on(&self, day: u64) -> Data {
        if self.day == day { self.today } else { Data::default() }
    }
    fn without_updates(&self) -> u64 {
        self.ever.all().saturating_sub(self.updates)
    }
    /// Bytes a second while connected, without the updates. None: too early to say
    pub fn pace(&self) -> Option<u64> {
        (self.connected >= 10_000).then(|| self.without_updates() * 1000 / self.connected)
    }
    /// Bytes a day since the first count, without the updates. The first day counts as a whole one
    pub fn per_day(&self, now: u64) -> u64 {
        self.without_updates() * DAY / now.saturating_sub(self.since).max(DAY)
    }
    /// Milliseconds until the site answers. None: it hasn't yet
    pub fn answer(&self) -> Option<u64> {
        self.waited.checked_div(self.answers)
    }
}

#[derive(Default)]
struct Counting {
    now: Traffic,
    /// What was asked, and when
    asked: Vec<(&'static str, Instant)>,
    seen: Option<Instant>,
    saved: Option<Instant>,
}
static COUNTING: Mutex<Option<Counting>> = Mutex::new(None);
fn with<R>(f: impl FnOnce(&mut Counting) -> R) -> R {
    let mut c: MutexGuard<Option<Counting>> = COUNTING.lock().unwrap_or_else(|e| e.into_inner());
    f(c.get_or_insert_with(|| Counting { now: keep::traffic().and_then(|s| Traffic::read(&s)).unwrap_or_default(), ..Default::default() }))
}
fn today() -> u64 {
    win::local(win::now()) / DAY
}
fn count(sent: usize, got: usize) {
    with(|c| c.now.add(sent as u64, got as u64, win::now(), today()));
}
pub fn update(bytes: usize) {
    count(0, bytes);
    with(|c| c.now.updates += bytes as u64);
    save();
}
pub fn save() {
    with(|c| {
        c.saved = Some(Instant::now());
        if c.now.since > 0 {
            keep::save_traffic(&c.now.write());
        }
    });
}

// ---------- the connection ----------
/// A new one: what was asked on the last one gets no answer
pub fn opened() {
    with(|c| {
        c.asked.clear();
        c.seen = Some(Instant::now());
    });
}
/// It's still there
pub fn alive() {
    let late = with(|c| {
        let now = Instant::now();
        if let Some(gone) = c.seen.replace(now).map(|s| now - s).filter(|g| *g < AWAKE) {
            c.now.connected += gone.as_millis() as u64;
        }
        c.saved.get_or_insert(now).elapsed() > SAVE_EVERY
    });
    if late {
        save();
    }
}
pub fn asks(what: &'static str) {
    with(|c| {
        c.asked.retain(|a| a.0 != what);
        c.asked.push((what, Instant::now()));
    });
}
pub fn answered(what: &str) {
    with(|c| {
        let Some(i) = c.asked.iter().position(|a| a.0 == what) else { return };
        let took = c.asked.swap_remove(i).1.elapsed();
        if took < ANSWERS_WITHIN {
            c.now.answers += 1;
            c.now.waited += took.as_millis() as u64;
        }
    });
}

/// The connection, counted
#[derive(Debug)]
pub struct Counted(pub TcpStream);
impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        let n = self.0.read(buf)?;
        count(0, n);
        Ok(n)
    }
}
impl Write for Counted {
    fn write(&mut self, buf: &[u8]) -> Result<usize> {
        let n = self.0.write(buf)?;
        count(n, 0);
        Ok(n)
    }
    fn flush(&mut self) -> Result<()> {
        self.0.flush()
    }
}
impl NoDelay for Counted {
    fn set_nodelay(&mut self, on: bool) -> Result<()> {
        self.0.set_nodelay(on)
    }
}

// ---------- the window ----------
/// Does the window show it? The site says so
static SHOWN: AtomicBool = AtomicBool::new(false);
pub fn start() {
    SHOWN.store(keep::data_use(), Relaxed);
}
pub fn shown() -> bool {
    SHOWN.load(Relaxed)
}
/// True: that changed
pub fn show(on: bool) -> bool {
    keep::set_data_use(on);
    SHOWN.swap(on, Relaxed) != on
}

/// Three digits at most: "1.2 MB", "340 KB"
pub fn size(bytes: u64) -> String {
    if bytes < 1000 {
        return tr!("{0} B", bytes);
    }
    let (mut n, mut unit) = (bytes as f64 / 1000.0, 0);
    while n >= 999.5 && unit < 2 {
        (n, unit) = (n / 1000.0, unit + 1);
    }
    let n = if n < 99.95 { lang::tenths(n) } else { lang::thousands(n.round() as u64) };
    [tr!("{0} KB", n), tr!("{0} MB", n), tr!("{0} GB", n)][unit].clone()
}
fn or_none(n: Option<String>) -> String {
    n.unwrap_or_else(|| "–".into())
}
/// In all, today, a second, and the time an answer takes
pub struct Said {
    pub since: String,
    pub sent: String,
    pub got: String,
    pub today: String,
    pub pace: String,
    pub answer: String,
}
pub fn said() -> Said {
    let (t, today) = (with(|c| c.now.clone()), today());
    Said {
        since: if t.since > 0 { win::date(t.since).0 } else { String::new() },
        sent: size(t.ever.sent),
        got: size(t.ever.got),
        today: size(t.on(today).all()),
        pace: or_none(t.pace().map(|n| tr!("{0}/s", size(n)))),
        answer: or_none(t.answer().map(|n| tr!("{0} ms", lang::thousands(n)))),
    }
}
/// The page behind it
pub fn rows() -> Vec<Row> {
    let (t, s) = (with(|c| c.now.clone()), said());
    let today = t.on(today());
    let mut out = vec![Row::Head(tr!("In all").into()), fact(tr!("Sent"), s.sent), fact(tr!("Received"), s.got)];
    if t.updates > 0 {
        out.push(Row::Fact(tr!("Updates of the helper").into(), size(t.updates), tr!("Part of what was received, from GitHub").into()));
    }
    out.extend([
        Row::Head(tr!("Today").into()),
        fact(tr!("Sent"), size(today.sent)),
        fact(tr!("Received"), size(today.got)),
        Row::Head(tr!("On average").into()),
        Row::Fact(tr!("Data per day").into(), size(t.per_day(win::now())), tr!("Since {0}, without updates", s.since)),
        Row::Fact(tr!("Data per second").into(), s.pace, tr!("While connected, without updates").into()),
        Row::Fact(tr!("Answer time").into(), s.answer, tr!("How long the site takes to answer").into()),
    ]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_by_day() {
        let mut t = Traffic::default();
        assert_eq!((t.pace(), t.answer()), (None, None));
        t.add(100, 20, 5, 1);
        t.add(10, 5, 6, 1);
        assert_eq!((t.since, t.ever, t.on(1), t.on(2)), (5, Data { sent: 110, got: 25 }, Data { sent: 110, got: 25 }, Data::default()));
        t.add(1, 1000, 7, 2);
        t.updates = 1000;
        assert_eq!((t.since, t.ever.all(), t.on(2)), (5, 1136, Data { sent: 1, got: 1000 }));
        (t.connected, t.answers, t.waited) = (68_000, 4, 330);
        assert_eq!((t.pace(), t.answer()), (Some(2), Some(82)));
        assert_eq!([5, 5 + DAY, 5 + 4 * DAY].map(|now| t.per_day(now)), [136, 136, 34]);
        assert_eq!(Traffic::read(&t.write()), Some(t));
        assert_eq!(Traffic::read("1 2 x"), None);
    }

    #[test]
    fn writes_sizes() {
        let said = [0, 999, 1000, 99_949, 99_950, 999_499, 999_500, 12_340_000, 5_000_000_000, 1_234_000_000_000].map(size);
        assert_eq!(said, ["0 B", "999 B", "1.0 KB", "99.9 KB", "100 KB", "999 KB", "1.0 MB", "12.3 MB", "5.0 GB", "1,234 GB"]);
    }

    #[test]
    fn counts_what_passes_through() {
        let there = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut here = Counted(TcpStream::connect(there.local_addr().unwrap()).unwrap());
        let mut other = there.accept().unwrap().0;
        let before = with(|c| c.now.ever);
        here.write_all(b"hello").unwrap();
        other.write_all(b"hi").unwrap();
        here.read_exact(&mut [0; 2]).unwrap();
        let after = with(|c| c.now.ever);
        assert_eq!((after.sent - before.sent, after.got - before.got), (5, 2));
    }
}
