// The connection to the site: a WebSocket, wss://<site>/ws/helper. Everything that leaves this PC is built in this file.
//   We say                                                      The site says
//   who     who is signed in to Steam here, while pairing
//   hello   this PC's name and our version                      code    type this on the site to pair this PC
//   steam   is Steam running, and the game that runs            paired  our key, kept in keep.rs
//   games   [app, minutes, last played, last two weeks] each    hello   whose account this PC is paired with, and what the site has of it
//   played  the same, only of games that changed since         have    it has all of that now, or needs everything again (news.rs)
//   changed the running game has new achievements               read    which achievements are unlocked in these games?
//   achs    the answer to read                                  unpaired
//   set     is "send data" on                               names   the names of games we sent the numbers of, for our window
//   overlay is it open; "I finished the game", done, skip   overlay what the overlay shows, only text; close it (overlay.rs)
//   sessions when each play session began and ended, seconds in front, in the background, away
//                                                              sessions the last one it has: what ended after it, please
//   facts   the answer to facts                                facts   Steam's facts on these games, please (library.rs)
//   list    a game's achievements: names, texts, pictures      lists   which of these games' achievements are called what?
//   friends what friends did, only when that's on (library.rs)
//   begin   a game starts, and you want its guide then         guide   it has one
//                                                              recap   what's next in the game that just closed
//   bye     unpaired here                                   icon    a small picture for it
//                                                               look    the colours of our window, as picked on the site (look.rs)
//                                                               visit   a small picture that crosses the screen once (visit.rs)
// The site can't change anything else here: the settings are only in our window (tray.rs).
// While "send data" is off, or when Steam is signed in to another account than the paired one, the site is only told that Steam isn't running.
use crate::guest;
use crate::library;
use crate::look;
use crate::news::{Activity, Playtime};
use crate::overlay;
use crate::sent::{self, Held};
use crate::sessions::{self, Session};
use crate::steam::{self, Achievements, Steam, Who};
use crate::keep::{self, Kind};
use crate::traffic::{self, Counted};
use crate::visit;
use crate::{tray, win};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::hash::{BuildHasher, RandomState};
use std::net::TcpStream;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use tungstenite::client::{uri_mode, IntoClientRequest};
use tungstenite::error::UrlError;
use tungstenite::error::Error;
use tungstenite::handshake::client::Request;
use tungstenite::handshake::HandshakeError;
use tungstenite::stream::{MaybeTlsStream, Mode};
use tungstenite::{Message, WebSocket};

type Socket = WebSocket<MaybeTlsStream<Counted>>;

/// Addresses the site may send us on to
const MOVES: usize = 3;
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// How long a shortcut waits at most
const WAKE: Duration = Duration::from_millis(300);
/// The site pings every 30 seconds
const SILENT: Duration = Duration::from_secs(100);
const RETRY_FIRST: Duration = Duration::from_secs(5);
const RETRY_MAX: Duration = Duration::from_secs(300);
/// The site has this long to answer while we connect, and to take what we send
const ANSWERS_WITHIN: Duration = if cfg!(test) { Duration::from_millis(200) } else { Duration::from_secs(20) };
/// The uninstaller doesn't wait longer for the site
const LEAVES_WITHIN: Duration = Duration::from_secs(8);
const FRIENDS_EVERY: Duration = Duration::from_secs(300);
/// Sessions in one message
const BATCH: usize = 1000;
/// Achievement lists in one look
const LISTS: usize = 20;
/// Bytes. The site closes the connection on a message that is too long
const LONGEST: usize = 300_000;
/// A game that closed and starts again within this: its guide was already opened. Seconds
const AGAIN: u64 = 600;

/// What the tray icon shows
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Connecting,
    /// Not paired. What the site shows too, once there is a code
    Code(Option<Pairing>),
    /// Paired and connected, and data goes to the site (sent.rs says when)
    Sending,
    /// Connected, nothing to send now
    Idle,
    /// Connected, Steam doesn't run
    NoSteam,
    /// "Send data" is off
    Paused,
    /// Steam is signed in to someone else's account
    OtherAccount,
    Offline,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pairing {
    pub code: String,
    pub who: Option<Who>,
}

/// What the menu asks for
pub enum Ask {
    /// The code window opened: a code, please
    Pair,
    Unpair,
}

enum End {
    Lost,
    Paired,
    /// The site doesn't know our key (any more)
    Unpaired,
}

pub fn site() -> String {
    std::env::var("VG_SITE").unwrap_or_else(|_| "https://vidyagaems.app".into())
}

pub fn run(asks: Receiver<Ask>, show: impl Fn(Status)) {
    let mut key = keep::key();
    let mut retry = RETRY_FIRST;
    let mut wanted = true; // a code: when we start, then each time the window opens
    loop {
        if key.is_none() && !wanted {
            show(Status::Code(None));
            match asks.recv() {
                Ok(Ask::Pair) => wanted = true,
                Ok(Ask::Unpair) => {}
                Err(_) => return,
            }
            continue;
        }
        show(Status::Connecting);
        let started = Instant::now();
        let end = match open(key.as_deref()) {
            Ok(mut ws) if key.is_some() => with_key(&mut ws, &asks, &show),
            Ok(mut ws) => with_code(&mut ws, &show),
            Err(Error::Http(r)) if r.status() == 401 => End::Unpaired,
            Err(_) => End::Lost,
        };
        match end {
            End::Paired => {
                key = keep::key();
                retry = RETRY_FIRST;
                continue;
            }
            End::Unpaired => {
                overlay::close();
                keep::forget();
                key = None;
                wanted = false;
                continue;
            }
            End::Lost => {}
        }
        if key.is_none() && started.elapsed() > SILENT {
            wanted = false; // the code ran out: another one when the window opens again
            continue;
        }
        if started.elapsed() > RETRY_MAX {
            retry = RETRY_FIRST;
        }
        sent::with(|s| s.online(false));
        overlay::connected(false);
        show(Status::Offline);
        match asks.recv_timeout(spread(retry)) {
            Ok(Ask::Unpair) => {
                overlay::close();
                keep::forget(); // the site can't be told now: the PC stays in its list until it's removed there
                key = None;
                wanted = false;
            }
            Ok(Ask::Pair) => wanted = true,
            Err(RecvTimeoutError::Timeout) => retry = (retry * 2).min(RETRY_MAX),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Up to half as long again, by chance: after the site restarts, not every PC comes back at once
fn spread(wait: Duration) -> Duration {
    wait + wait.mul_f64(RandomState::new().hash_one(()) as f64 / u64::MAX as f64 / 2.0)
}

fn open(key: Option<&str>) -> Result<Socket, Error> {
    let mut request = format!("{}/ws/helper", site().replacen("http", "ws", 1)).into_client_request()?;
    if let Some(v) = key.and_then(|k| format!("Bearer {k}").parse().ok()) {
        request.headers_mut().insert("Authorization", v);
    }
    traffic::opened();
    let mut ws = connect(request)?;
    let tcp = match ws.get_ref() {
        MaybeTlsStream::Plain(s) => &s.0,
        MaybeTlsStream::NativeTls(s) => &s.get_ref().0,
        _ => return Err(Error::ConnectionClosed),
    };
    tcp.set_read_timeout(Some(WAKE))?;
    say(&mut ws, json!({ "t": "hello", "pc": std::env::var("COMPUTERNAME").unwrap_or_default(), "app": env!("CARGO_PKG_VERSION") }))?;
    Ok(ws)
}

/// As tungstenite::connect does it, but over a connection that's counted
fn connect(mut request: Request) -> Result<Socket, Error> {
    for _ in 0..MOVES {
        match connect_once(request.clone()) {
            Err(Error::Http(r)) if r.status().is_redirection() => match r.headers().get("Location").and_then(|l| l.to_str().ok()?.parse().ok()) {
                Some(to) => *request.uri_mut() = to,
                None => return Err(Error::Http(r)),
            },
            done => return done,
        }
    }
    connect_once(request)
}
fn connect_once(request: Request) -> Result<Socket, Error> {
    let uri = request.uri();
    let host = uri.host().ok_or(Error::Url(UrlError::NoHostName))?.trim_matches(['[', ']']);
    let port = uri.port_u16().unwrap_or(match uri_mode(uri)? {
        Mode::Plain => 80,
        Mode::Tls => 443,
    });
    let tcp = TcpStream::connect((host, port))?;
    tcp.set_nodelay(true)?;
    tcp.set_read_timeout(Some(ANSWERS_WITHIN))?;
    tcp.set_write_timeout(Some(ANSWERS_WITHIN))?;
    match tungstenite::client_tls(request, Counted(tcp)) {
        Ok((ws, _)) => Ok(ws),
        Err(HandshakeError::Failure(e)) => Err(e),
        Err(HandshakeError::Interrupted(_)) => Err(Error::ConnectionClosed),
    }
}

/// Uninstalled: the site takes this PC off your list. Without internet it stays there, until it's removed on the site
pub fn leave() {
    let Some(key) = keep::key() else { return };
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = bye(&key);
        let _ = done.send(());
    });
    let _ = wait.recv_timeout(LEAVES_WITHIN);
}
fn bye(key: &str) -> Result<(), Error> {
    let mut ws = open(Some(key))?;
    say(&mut ws, json!({ "t": "bye" }))?;
    let mut heard = Instant::now();
    while listen(&mut ws, &mut heard)?.is_none_or(|m| m["t"] != "unpaired") {}
    Ok(())
}

fn say(ws: &mut Socket, m: Value) -> Result<(), Error> {
    let asks = match m["t"].as_str() {
        Some("hello") => Some("hello"),
        Some("games" | "played") => Some("games"),
        Some("friends") => Some("friends"),
        _ => None, // the site doesn't answer
    };
    ws.send(Message::text(m.to_string()))?;
    if let Some(what) = asks {
        traffic::asks(what);
    }
    Ok(())
}

/// The site's next message. Ok(None): nothing within WAKE
fn listen(ws: &mut Socket, heard: &mut Instant) -> Result<Option<Value>, Error> {
    let read = ws.read();
    traffic::alive();
    match read {
        Ok(m) => {
            *heard = Instant::now();
            let m: Option<Value> = m.to_text().ok().and_then(|t| serde_json::from_str(t).ok());
            match m.as_ref().and_then(|m| m["t"].as_str()) {
                Some("hello" | "code") => traffic::answered("hello"),
                Some("have") => ["games", "friends"].into_iter().filter(|w| m.as_ref().is_some_and(|m| m.get(w).is_some())).for_each(traffic::answered),
                _ => {}
            }
            Ok(m)
        }
        Err(Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
            if heard.elapsed() > SILENT {
                return Err(Error::ConnectionClosed);
            }
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

fn with_code(ws: &mut Socket, show: &impl Fn(Status)) -> End {
    let mut heard = Instant::now();
    let mut code: Option<String> = None;
    let mut looked: Option<Instant> = None;
    let mut told: Option<Pairing> = None;
    loop {
        let m = match listen(ws, &mut heard) {
            Ok(m) => m.unwrap_or_default(),
            Err(_) => return End::Lost,
        };
        if let Some(code) = code.as_ref().filter(|_| looked.is_none_or(|l| l.elapsed() >= LOOK_EVERY)) {
            looked = Some(Instant::now());
            let now = Pairing { code: code.clone(), who: steam::who() };
            if told.as_ref() != Some(&now) {
                if say(ws, json!({ "t": "who", "steamid": now.who.as_ref().map(|w| &w.steamid) })).is_err() {
                    return End::Lost;
                }
                show(Status::Code(Some(now.clone())));
                told = Some(now);
            }
        }
        match m["t"].as_str() {
            Some("code") => {
                code = m["code"].as_str().map(str::to_string);
                looked = None;
            }
            Some("paired") => {
                if let Some(k) = m["key"].as_str() {
                    keep::save(k);
                    return End::Paired;
                }
            }
            _ => {}
        }
    }
}

fn with_key(ws: &mut Socket, asks: &Receiver<Ask>, show: &impl Fn(Status)) -> End {
    let mut steam = Steam::default();
    let mut heard = Instant::now();
    let mut mine: Option<String> = None; // the paired account
    let mut looked: Option<Instant> = None;
    let mut shown: Option<Status> = None;
    let mut told: Option<Value> = None; // what is sent and what isn't, as the site knows it
    let mut overlaid: Option<bool> = None; // is the overlay open, as the site knows it
    let mut since: Option<u64> = None; // the end of the last session the site has
    let mut news = 0; // sessions.rs's count when they were sent
    let mut wanted: Vec<u32> = vec![]; // the facts the site asked for
    let (mut lists, mut listed) = (Vec::<u32>::new(), Vec::<(u32, usize)>::new()); // those whose achievement list it asked for, and those that went
    let (mut playtime, mut friends, mut friends_at) = (Playtime::default(), Activity::default(), None::<Instant>);
    let mut last: Option<(u32, u64)> = None; // the game that ran, and when that was last seen
    let mut looks = 0;
    let mut closed: Option<u32> = None; // the game we asked a recap for
    let mut opened: Option<u32> = None; // the game the overlay opened by itself for: it closes with it
    sent::with(|s| s.stop());
    loop {
        let m = match listen(ws, &mut heard) {
            Ok(m) => m.unwrap_or_default(),
            Err(_) => return End::Lost,
        };
        let mut fresh = false;
        match m["t"].as_str() {
            Some("hello") => {
                mine = m["steamid"].as_str().map(str::to_string);
                if let Some(id) = &mine {
                    keep::set_me(id);
                }
                (playtime, friends) = (Playtime::open(&m["have"]), Activity::open(&m["have"]));
                sent::with(|s| s.online(true));
                fresh = true;
                if keep::set_languages(m["languages"] == true) {
                    tray::speak(look::window());
                }
                keep::set_per_game(m["perGame"] == true);
                if traffic::show(m["dataUse"] == true) {
                    tray::changed(look::window());
                }
                overlay::connected(true);
            }
            Some("have") if mine.is_some() => {
                fresh = playtime.hear(&m);
                if friends.hear(&m) {
                    friends_at = None;
                }
            }
            Some("overlay" | "icon") if mine.is_some() => overlay::hear(&m),
            Some("look") if mine.is_some() => look::hear(&m),
            Some("visit") if mine.is_some() => visit::hear(&m),
            Some("guest") if mine.is_some() => guest::hear(&m),
            Some("unpaired") => return End::Unpaired,
            Some("sessions") => (since, news) = (Some(m["since"].as_u64().unwrap_or(0)), u32::MAX),
            Some("facts") => wanted = m["appids"].as_array().into_iter().flatten().filter_map(|a| u32::try_from(a.as_u64()?).ok()).take(1000).collect(),
            Some("lists") => {
                let mut apps = m["appids"].as_array().into_iter().flatten().filter_map(|a| u32::try_from(a.as_u64()?).ok()).take(1000).collect();
                keep_ours(&mut apps, &steam);
                lists = apps.into_iter().collect();
            }
            Some("guide") if m["appid"].as_u64().is_some() && m["appid"].as_u64() == steam.now().playing.map(u64::from) => match keep::opens() {
                keep::Opens::Nothing => {}
                keep::Opens::Overlay if overlay::open() => {}
                keep::Opens::Overlay => {
                    overlay::show();
                    opened = steam.now().playing;
                }
                keep::Opens::Browser => tray::browse(&format!("{}/companion?game={}", site(), m["appid"])),
            },
            // The rest of a recap is known here (mine.rs)
            Some("recap") => {
                if let Some((app, next)) = closed.zip(m["next"].as_str()) {
                    sent::with(|s| s.goes_on(app, next));
                }
            }
            Some("names") => sent::with(|s| {
                for (app, name) in m["names"].as_object().into_iter().flatten().take(200) {
                    if let (Ok(app), Some(name)) = (app.parse(), name.as_str()) {
                        s.named(app, name);
                    }
                }
            }),
            Some("read") if mine.is_some() && steam.now().steamid() == mine && keep::sends() && keep::kind(Kind::Unlocks) => {
                let apps = m["appids"].as_array().into_iter().flatten().filter_map(|a| u32::try_from(a.as_u64()?).ok()).take(200);
                let games: Vec<Achievements> = apps.filter_map(|a| steam.achievements(a)).collect();
                if say(ws, json!({ "t": "achs", "id": m["id"], "games": games.iter().map(achievements).collect::<Vec<_>>() })).is_err() {
                    return End::Lost;
                }
                sent::with(|s| s.answered(&games));
            }
            Some("read") => {
                if say(ws, json!({ "t": "achs", "id": m["id"], "games": [] })).is_err() {
                    return End::Lost;
                }
            }
            _ => {}
        }
        if let Ok(Ask::Unpair) = asks.try_recv() {
            let _ = say(ws, json!({ "t": "bye" }));
            let _ = ws.close(None);
            return End::Unpaired;
        }
        let sends = keep::sends();
        let on = keep::KINDS.map(|k| keep::kind(k.0));
        let on = |k: Kind| on[k as usize];
        let set = json!({
            "t": "set", "send": sends, "game": on(Kind::Game), "playtime": on(Kind::Playtime), "unlocks": on(Kind::Unlocks),
            "sessions": on(Kind::Sessions), "times": on(Kind::Times), "facts": on(Kind::Facts), "share": on(Kind::Facts), "friends": on(Kind::Friends)
        });
        if mine.is_some() && told.as_ref() != Some(&set) {
            fresh = true; // turned on or off: everything again, or that there's nothing
            told = Some(set.clone());
            friends_at = None;
            if say(ws, set).is_err() {
                return End::Lost;
            }
        }
        let open = overlay::open();
        let (finished, press) = if mine.is_some() { overlay::said() } else { (None, None) };
        if mine.is_some() && (overlaid != Some(open) || finished.is_some() || press.is_some()) {
            overlaid = Some(open);
            if say(ws, json!({ "t": "overlay", "open": open, "finished": finished, "press": press })).is_err() {
                return End::Lost;
            }
        }
        if let Some(pressed) = guest::said().filter(|_| mine.is_some()) {
            if say(ws, pressed).is_err() {
                return End::Lost;
            }
        }
        if mine.is_none() || (!fresh && looked.is_some_and(|l| l.elapsed() < LOOK_EVERY)) {
            continue;
        }
        looked = Some(Instant::now());
        let changes = steam.look();
        let right = steam.now().steamid() == mine;
        let ours = right && sends;
        let mut out = Vec::new();
        if changes.now || fresh {
            let playing = steam.now().playing.filter(|_| on(Kind::Game));
            out.push(now(&steam, ours, playing));
            sent::with(|s| {
                if ours {
                    s.me = steam.now().steamid();
                    s.plays(playing);
                } else {
                    s.stop();
                }
            });
        }
        if ours {
            if on(Kind::Playtime) && (changes.library || fresh) {
                let part = playtime.part(steam.library());
                sent::with(|s| s.library(&part, steam.library().licences));
                out.push(part.message);
            }
            let account = steam.now().account.unwrap_or(0);
            let count = sessions::news();
            if let Some(from) = since.filter(|_| on(Kind::Sessions) && news != count) {
                news = count;
                let mut list = sessions::ended(account, from);
                if !on(Kind::Times) {
                    list.iter_mut().for_each(|s| s.spent = None);
                }
                for some in list.chunks(BATCH) {
                    let last = &some[some.len() - 1];
                    since = Some(last.end);
                    let recap = last.end + 60 > win::now() && steam.now().playing != Some(last.app);
                    if recap {
                        closed = Some(last.app);
                    }
                    out.push(json!({ "t": "sessions", "list": some.iter().map(session).collect::<Vec<_>>(), "recap": recap }));
                    sent::with(|s| s.add(sent::What::Sessions(some.len(), last.app, last.end - last.start, last.spent.map(|w| w.front)), Held::Sessions(some.to_vec())));
                }
            }
            if on(Kind::Facts) && !wanted.is_empty() {
                let mut apps = std::mem::take(&mut wanted).into_iter().collect();
                keep_ours(&mut apps, &steam);
                let list = library::facts(steam.root(), &apps);
                if !list.is_empty() {
                    sent::with(|s| s.add(sent::What::Facts(list.len()), Held::Facts(list.clone())));
                }
                out.push(json!({ "t": "facts", "list": list }));
            }
            if on(Kind::Facts) && !lists.is_empty() {
                for app in lists.split_off(lists.len().saturating_sub(LISTS)) {
                    let list = steam::achievement_list(steam.root(), app);
                    let size: usize = list.iter().map(|a| a.id.len() + a.name.len() + a.text.len() + a.icon.len() + 20).sum();
                    if (1..LONGEST).contains(&size) {
                        listed.push((app, list.len()));
                        out.push(json!({ "t": "list", "appid": app, "list": list.iter().map(|a| json!([a.id, a.name, a.text, a.hidden as u8, a.icon])).collect::<Vec<_>>() }));
                    }
                }
                if lists.is_empty() && !listed.is_empty() {
                    let all = std::mem::take(&mut listed);
                    sent::with(|s| s.add(sent::What::Lists(all.len()), Held::Lists(all)));
                }
            }
            if since.is_some() && on(Kind::Friends) && friends_at.is_none_or(|t| t.elapsed() > FRIENDS_EVERY) {
                friends_at = Some(Instant::now());
                if let Some((message, list)) = friends.part(steam.root(), account, win::now()) {
                    sent::with(|s| s.add(sent::What::Friends(list.len()), Held::Friends(list)));
                    out.push(message);
                }
            }
            if opened.is_some() && steam.now().playing != opened {
                opened = None;
                overlay::close();
                overlaid = Some(false); // told at once: the site would send the next step, and open it again
                out.push(json!({ "t": "overlay", "open": false }));
            }
            // A game starts, not one that already ran when we connected
            if let Some(app) = steam.now().playing {
                let began = looks > 0 && last.is_none_or(|(a, at)| a != app || at + AGAIN < win::now());
                last = Some((app, win::now()));
                if began && on(Kind::Game) && keep::opens() != keep::Opens::Nothing {
                    out.push(json!({ "t": "begin", "appid": app }));
                }
            }
            looks += 1;
            if let Some(app) = changes.achievements.filter(|_| on(Kind::Unlocks)) {
                out.push(json!({ "t": "changed", "appid": app }));
                sent::with(|s| s.add(sent::What::Changed(app), Held::Nothing));
            }
        }
        for m in out {
            if say(ws, m).is_err() {
                return End::Lost;
            }
        }
        let status = match steam.now().account {
            _ if !sends => Status::Paused,
            None => Status::NoSteam,
            Some(_) if !right => Status::OtherAccount,
            Some(_) if sent::with(|s| s.sending()) => Status::Sending,
            Some(_) => Status::Idle,
        };
        if shown.as_ref() != Some(&status) {
            shown = Some(status.clone());
            show(status);
        }
    }
}

fn now(steam: &Steam, ours: bool, playing: Option<u32>) -> Value {
    let n = steam.now();
    json!({ "t": "steam", "running": ours, "steamid": if ours { n.steamid() } else { None }, "playing": if ours { playing } else { None } })
}
fn session(s: &Session) -> Value {
    match s.spent {
        Some(w) => json!([s.app, s.start, s.end, w.front, w.back, w.away]),
        None => json!([s.app, s.start, s.end]),
    }
}
/// Only facts on games of the list we send anyway
fn keep_ours(apps: &mut HashSet<u32>, steam: &Steam) {
    let ours: HashSet<u32> = steam.library().games.iter().map(|g| g.appid).collect();
    apps.retain(|a| ours.contains(a));
}
fn achievements(a: &Achievements) -> Value {
    json!({ "appid": a.appid, "total": a.total, "unlocked": a.unlocked, "at": a.at })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_up_on_a_site_that_stops_answering() {
        let quiet = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); // takes the connection, then nothing
        let request = format!("ws://{}/", quiet.local_addr().unwrap()).into_client_request().unwrap();
        let begun = Instant::now();
        assert!(connect_once(request).is_err());
        assert!(begun.elapsed() < ANSWERS_WITHIN * 10);
    }

    #[test]
    fn waits_a_little_longer_by_chance() {
        let waits: Vec<_> = (0..50).map(|_| spread(RETRY_FIRST)).collect();
        assert!(waits.iter().all(|w| (RETRY_FIRST..=RETRY_FIRST * 3 / 2).contains(w)));
        assert!(waits.iter().any(|w| *w != waits[0]));
    }
}
