// The connection to the site: a WebSocket, wss://<site>/ws/helper. Everything that leaves this PC is built in this file.
//   We say                                                      The site says
//   hello   this PC's name and our version                      code    type this on the site to pair this PC
//   steam   is Steam running, and the game that runs            paired  our key, kept in keep.rs
//   games   [app, minutes, last played, last two weeks] each    hello   whose account this PC is paired with
//   changed the running game has new achievements               read    which achievements are unlocked in these games?
//   achs    the answer to read                                  unpaired
//   set     is "send data" on                               names   the names of games we sent the numbers of, for our window
//   overlay is it open; "I finished the game", done, skip   overlay what the overlay shows, only text; close it (overlay.rs)
//   bye     unpaired here                                   icon    a small picture for it
//                                                               look    the colours of our window, as picked on the site (look.rs)
// The site can't change anything else here: the settings are only in our window and menu (tray.rs).
// While "send data" is off, or when Steam is signed in to another account than the paired one, the site is only told that Steam isn't running.
use crate::keep;
use crate::look;
use crate::overlay;
use crate::sent;
use crate::steam::{Achievements, Steam};
use serde_json::{json, Value};
use std::net::TcpStream;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::error::Error;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

const LOOK_EVERY: Duration = Duration::from_secs(2);
/// How long a shortcut waits at most
const WAKE: Duration = Duration::from_millis(300);
/// The site pings every 30 seconds
const SILENT: Duration = Duration::from_secs(100);
const RETRY_FIRST: Duration = Duration::from_secs(5);
const RETRY_MAX: Duration = Duration::from_secs(300);

/// What the tray icon shows
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Connecting,
    /// Not paired. The code to type on the site, once there is one
    Code(Option<String>),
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
    std::env::var("VG_SITE").unwrap_or_else(|_| "https://vidyagaems.dylanca.dev".into())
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
        overlay::connected(false);
        show(Status::Offline);
        match asks.recv_timeout(retry) {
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

fn open(key: Option<&str>) -> Result<Socket, Error> {
    let mut request = format!("{}/ws/helper", site().replacen("http", "ws", 1)).into_client_request()?;
    if let Some(v) = key.and_then(|k| format!("Bearer {k}").parse().ok()) {
        request.headers_mut().insert("Authorization", v);
    }
    let (mut ws, _) = tungstenite::connect(request)?;
    let tcp = match ws.get_ref() {
        MaybeTlsStream::Plain(s) => s,
        MaybeTlsStream::NativeTls(s) => s.get_ref(),
        _ => return Err(Error::ConnectionClosed),
    };
    tcp.set_read_timeout(Some(WAKE))?;
    tcp.set_write_timeout(Some(Duration::from_secs(20)))?;
    say(&mut ws, json!({ "t": "hello", "pc": std::env::var("COMPUTERNAME").unwrap_or_default(), "app": env!("CARGO_PKG_VERSION") }))?;
    Ok(ws)
}

fn say(ws: &mut Socket, m: Value) -> Result<(), Error> {
    ws.send(Message::text(m.to_string()))
}

/// The site's next message. Ok(None): nothing within WAKE
fn listen(ws: &mut Socket, heard: &mut Instant) -> Result<Option<Value>, Error> {
    match ws.read() {
        Ok(m) => {
            *heard = Instant::now();
            Ok(m.to_text().ok().and_then(|t| serde_json::from_str(t).ok()))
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
    loop {
        let m = match listen(ws, &mut heard) {
            Ok(Some(m)) => m,
            Ok(None) => continue,
            Err(_) => return End::Lost,
        };
        match m["t"].as_str() {
            Some("code") => show(Status::Code(m["code"].as_str().map(str::to_string))),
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
    let mut told: Option<bool> = None; // "send data", as the site knows it
    let mut overlaid: Option<bool> = None; // is the overlay open, as the site knows it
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
                fresh = true;
                overlay::connected(true);
            }
            Some("overlay" | "icon") if mine.is_some() => overlay::hear(&m),
            Some("look") if mine.is_some() => look::hear(&m),
            Some("unpaired") => return End::Unpaired,
            Some("names") => sent::with(|s| {
                for (app, name) in m["names"].as_object().into_iter().flatten().take(200) {
                    if let (Ok(app), Some(name)) = (app.parse(), name.as_str()) {
                        s.named(app, name);
                    }
                }
            }),
            Some("read") if mine.is_some() && steam.now().steamid() == mine && keep::sends() => {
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
        if mine.is_some() && told != Some(sends) {
            fresh = true; // turned on or off: everything again, or that there's nothing
            told = Some(sends);
            if say(ws, json!({ "t": "set", "send": sends })).is_err() {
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
        if mine.is_none() || (!fresh && looked.is_some_and(|l| l.elapsed() < LOOK_EVERY)) {
            continue;
        }
        looked = Some(Instant::now());
        let changes = steam.look();
        let right = steam.now().steamid() == mine;
        let ours = right && sends;
        let mut out = Vec::new();
        if changes.now || fresh {
            out.push(now(&steam, ours));
            let playing = steam.now().playing;
            sent::with(|s| if ours { s.plays(playing, progress(&steam, playing)) } else { s.stop() });
        }
        if ours {
            if changes.library || fresh {
                out.push(games(&steam));
                sent::with(|s| s.library(steam.library()));
            }
            if let Some(app) = changes.achievements {
                out.push(json!({ "t": "changed", "appid": app }));
                sent::with(|s| {
                    s.add(sent::What::Changed(app));
                    if s.playing == Some(app) {
                        s.progress = progress(&steam, Some(app));
                    }
                });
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

/// Unlocked and total in the running game
fn progress(steam: &Steam, app: Option<u32>) -> Option<(usize, usize)> {
    steam.achievements(app?).map(|a| (a.unlocked.len(), a.total))
}

fn now(steam: &Steam, ours: bool) -> Value {
    let n = steam.now();
    json!({ "t": "steam", "running": ours, "steamid": if ours { n.steamid() } else { None }, "playing": if ours { n.playing } else { None } })
}
fn games(steam: &Steam) -> Value {
    let l = steam.library();
    json!({ "t": "games", "lic": l.licences, "list": l.games.iter().map(|g| json!([g.appid, g.minutes, g.last, g.lately])).collect::<Vec<_>>() })
}
fn achievements(a: &Achievements) -> Value {
    json!({ "appid": a.appid, "total": a.total, "unlocked": a.unlocked, "at": a.at })
}

/// "See what it sends": everything the site can get from this PC, as it would be sent
pub fn everything() -> String {
    let mut steam = Steam::default();
    steam.look();
    let read: Vec<Value> = steam.library().games.iter().filter_map(|g| steam.achievements(g.appid)).map(|a| achievements(&a)).collect();
    format!("{}\r\n\r\n{}\r\n\r\n{}\r\n", now(&steam, steam.now().account.is_some()), games(&steam), json!({ "t": "achs", "games": read }))
}
