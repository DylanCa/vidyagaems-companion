// Now and then a small drawing the site sends walks on the two buttons of the window: { t: "guest", id, name, wait, colors, frames, play, pressed }.
// frames: drawings, a letter of `colors` for each dot. play and pressed: steps [frame, ms, x, y, back], from where it was to x (0 to 100, null: it stays)
// and y (dots above the buttons, less than 0: behind them). `wait`: for how many seconds it waits for the window to open. Nothing runs while it's closed.
use crate::{draw, look, visit};
use draw::{Canvas, Rgb};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::RECT;

/// Where it can be, before the screen's scale: it stands on the lower edge
pub const AREA: [i32; 4] = [22, 468, 336, 52];
const TICK: u64 = 40;
const AGAIN: Duration = Duration::from_secs(3);

struct Frame {
    wide: i32,
    dots: Vec<Option<Rgb>>,
}
impl Frame {
    fn from(rows: &Value, colors: &Value) -> Option<Frame> {
        let rows: Vec<&str> = rows.as_array()?.iter().map(Value::as_str).collect::<Option<_>>()?;
        let wide = rows.first()?.len();
        let fits = (1..=48).contains(&wide) && rows.len() <= 48 && rows.iter().all(|r| r.len() == wide && r.is_ascii());
        let ink = |c: char| look::rgb(&colors[c.to_string().as_str()]);
        fits.then(|| Frame { wide: wide as i32, dots: rows.iter().flat_map(|r| r.chars()).map(ink).collect() })
    }
    fn high(&self) -> i32 {
        self.dots.len() as i32 / self.wide
    }
}
struct Step {
    frame: usize,
    lasts: Duration,
    x: Option<f32>,
    y: f32,
    back: bool,
}
fn steps(all: &Value, frames: usize) -> Option<Vec<Step>> {
    let all = all.as_array().filter(|a| (1..=2000).contains(&a.len()))?;
    let one = |s: &Value| {
        let frame = s[0].as_u64().filter(|f| (*f as usize) < frames)? as usize;
        let lasts = Duration::from_millis(s[1].as_u64()?.clamp(TICK, 60_000));
        Some(Step { frame, lasts, x: s[2].as_f64().map(|x| x.clamp(0.0, 100.0) as f32), y: s[3].as_f64()?.clamp(-48.0, 48.0) as f32, back: s[4] == true })
    };
    all.iter().map(one).collect()
}

pub struct Guest {
    id: String,
    name: String,
    until: Instant,
    frames: Vec<Frame>,
    play: Vec<Step>,
    pressed: Vec<Step>,
    /// Which step, since when, and where it was before. None: nobody saw it yet
    at: Option<(usize, Instant)>,
    from: [f32; 2],
    loved: Option<usize>,
    told: Option<Instant>,
}
impl Guest {
    fn from(m: &Value, now: Instant) -> Option<Guest> {
        let frames: Vec<Frame> = m["frames"].as_array().filter(|f| f.len() <= 60)?.iter().map(|f| Frame::from(f, &m["colors"])).collect::<Option<_>>()?;
        let play = steps(&m["play"], frames.len())?;
        let from = [play[0].x.unwrap_or(0.0), play[0].y];
        let short = |k: &str| m[k].as_str().filter(|s| s.chars().count() <= 20).map(String::from);
        let until = now + Duration::from_secs(m["wait"].as_u64()?.min(86_400));
        Some(Guest { id: short("id")?, name: short("name")?, until, pressed: steps(&m["pressed"], frames.len())?, frames, play, at: None, from, loved: None, told: None })
    }
    fn step(&self) -> &Step {
        match self.loved {
            Some(i) => &self.pressed[i],
            None => &self.play[self.at.map_or(0, |a| a.0)],
        }
    }
    fn spot(&self, now: Instant) -> [f32; 2] {
        let step = self.step();
        let part = self.at.map_or(0.0, |a| (now.saturating_duration_since(a.1).as_secs_f32() / step.lasts.as_secs_f32()).min(1.0));
        let to = [step.x.unwrap_or(self.from[0]), step.y];
        std::array::from_fn(|i| self.from[i] + (to[i] - self.from[i]) * part)
    }
    /// How long until something changes, None once it left
    fn goes_on(&mut self, now: Instant) -> Option<Duration> {
        let (i, since) = *self.at.get_or_insert((0, now));
        let step = self.step();
        let left = (since + step.lasts).saturating_duration_since(now);
        if !left.is_zero() {
            let moves = step.y != self.from[1] || step.x.is_some_and(|x| x != self.from[0]);
            return Some(if moves { left.min(Duration::from_millis(TICK)) } else { left });
        }
        self.from = self.spot(now);
        let next = match self.loved {
            Some(n) if n + 1 < self.pressed.len() => {
                self.loved = Some(n + 1);
                i
            }
            Some(_) => {
                self.loved = None;
                i
            }
            None => i + 1,
        };
        self.at = Some((next, now));
        (next < self.play.len()).then_some(Duration::from_millis(TICK))
    }
    /// The window was closed for a while: on from there
    fn back(&mut self, now: Instant) {
        if let Some(at) = &mut self.at {
            at.1 = now;
        }
    }
    /// True: the site hears of it
    fn press(&mut self, now: Instant) -> bool {
        self.from = self.spot(now);
        self.loved = Some(0);
        self.back(now);
        let news = self.told.is_none_or(|t| now.duration_since(t) > AGAIN);
        if news {
            self.told = Some(now);
        }
        news
    }
    /// Its drawing in the area, when a dot is `dot` wide there
    fn place(&self, now: Instant, area: [i32; 2], dot: i32) -> RECT {
        let (f, [x, y]) = (&self.frames[self.step().frame], self.spot(now));
        let left = ((area[0] - f.wide * dot).max(0) as f32 * x / 100.0) as i32;
        draw::rect(left, area[1] - f.high() * dot - (y * dot as f32) as i32, f.wide * dot, f.high() * dot)
    }
}

static GUEST: Mutex<Option<Guest>> = Mutex::new(None);
static SAID: Mutex<Option<String>> = Mutex::new(None);
fn with<T>(f: impl FnOnce(&mut Option<Guest>) -> T) -> T {
    f(&mut GUEST.lock().unwrap_or_else(|e| e.into_inner()))
}

/// For the connection's thread: who comes, and who was pressed
pub fn hear(m: &Value) {
    let now = Instant::now();
    if let Some(new) = Guest::from(m, now) {
        with(|g| if g.as_ref().is_none_or(|g| g.at.is_none()) { *g = Some(new) }); // one at a time
    }
}
pub fn said() -> Option<Value> {
    SAID.lock().unwrap_or_else(|e| e.into_inner()).take().map(|id| json!({ "t": "pressed", "id": id }))
}

/// The window opened
pub fn seen() {
    let now = Instant::now();
    with(|g| {
        if g.as_ref().is_some_and(|g| g.at.is_none() && g.until < now) {
            *g = None;
        }
        if let Some(g) = g {
            g.back(now);
        }
    });
}
/// Goes on: when to come back, None when nobody is there
pub fn next() -> Option<u32> {
    with(|g| {
        let left = g.as_mut()?.goes_on(Instant::now());
        if left.is_none() {
            *g = None;
        }
        left.map(|l| l.as_millis() as u32 + 1)
    })
}
/// A dot, a whole number of the screen's: as in the drawings
fn dot(dpi: i32) -> i32 {
    (dpi * 3 + 96) / 192
}
/// Is it there? In the area, x and y in the screen's dots
pub fn is_at(x: i32, y: i32, area: [i32; 2], dpi: i32) -> bool {
    with(|g| g.as_ref().filter(|g| g.at.is_some()).is_some_and(|g| {
        let r = g.place(Instant::now(), area, dot(dpi));
        (r.left..r.right).contains(&x) && (r.top.max(0)..r.bottom.min(area[1])).contains(&y)
    }))
}
pub fn press() {
    with(|g| {
        if let Some(g) = g.as_mut().filter(|g| g.at.is_some()).and_then(|g| g.press(Instant::now()).then_some(g)) {
            *SAID.lock().unwrap_or_else(|e| e.into_inner()) = Some(g.id.clone());
        }
    });
}
/// Draws it on what's there. Pressed: with its name beside it
pub fn paint(c: &mut Canvas, dpi: i32, name: impl FnOnce(&mut Canvas, &str, RECT, bool)) {
    with(|g| {
        let Some(g) = g.as_ref().filter(|g| g.at.is_some()) else { return };
        let (dot, now) = (dot(dpi), Instant::now());
        let (r, f) = (g.place(now, [c.w, c.h], dot), &g.frames[g.step().frame]);
        let (w, h) = (c.w, c.h);
        let px = c.px();
        for y in r.top.max(0)..r.bottom.min(h) {
            for x in r.left.max(0)..r.right.min(w) {
                let col = (x - r.left) / dot;
                let col = if g.step().back { f.wide - 1 - col } else { col };
                if let Some([red, green, blue]) = f.dots[((y - r.top) / dot * f.wide + col) as usize] {
                    px[(y * w + x) as usize] = [blue, green, red, 0];
                }
            }
        }
        if g.loved.is_some() {
            let left = r.left > w - r.right;
            let room = if left { RECT { left: 0, right: r.left - dot * 2, top: h / 2, bottom: h } } else { RECT { left: r.right + dot * 2, right: w, top: h / 2, bottom: h } };
            name(c, &g.name, room, left);
        }
    });
}
/// Someone who has Windows' animations off sees nobody move about
pub fn welcome() -> bool {
    with(|g| g.is_some()) && unsafe { visit::moves() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> Value {
        json!({ "id": "a", "name": "Ann", "wait": 60, "colors": { "a": "#ff8000" }, "frames": [["a.", "aa"], ["aaa"]],
            "play": [[0, 1000, 50, -2, false], [0, 1000, 50, 0, false], [1, 2000, 100, 0, true]], "pressed": [[1, 500, null, 0, false]] })
    }
    fn after(ms: u64, t: Instant) -> Instant {
        t + Duration::from_millis(ms)
    }

    #[test]
    fn takes_only_what_it_can_draw() {
        let now = Instant::now();
        assert!(Guest::from(&some(), now).is_some());
        for (k, bad) in [("frames", json!([["a.", "a"]])), ("frames", json!([["é"]])), ("frames", json!("x")), ("play", json!([])), ("play", json!([[2, 100, 0, 0, false]])), ("play", json!([[0, "x", 0, 0]])), ("pressed", json!(null)), ("wait", json!("long")), ("id", json!(3)), ("name", json!("x".repeat(99)))] {
            let mut m = some();
            m[k] = bad;
            assert!(Guest::from(&m, now).is_none(), "{k}");
        }
    }

    #[test]
    fn plays_then_leaves() {
        let t = Instant::now();
        let mut g = Guest::from(&some(), t).unwrap();
        assert_eq!(g.goes_on(t), Some(Duration::from_secs(1)), "still: nothing to draw again");
        assert!(g.goes_on(after(1000, t)).is_some());
        assert_eq!(g.goes_on(after(1100, t)), Some(Duration::from_millis(TICK)), "it moves");
        assert_eq!(g.spot(after(1500, t)), [50.0, -1.0]);
        assert!(g.goes_on(after(2000, t)).is_some());
        let r = g.place(after(4000, t), [30, 20], 2);
        assert_eq!([r.left, r.top, r.right, r.bottom], [24, 18, 30, 20]);
        assert_eq!(g.goes_on(after(4000, t)), None);
    }

    #[test]
    fn pressed_where_it_is_then_goes_on() {
        let t = Instant::now();
        let mut g = Guest::from(&some(), t).unwrap();
        g.goes_on(t);
        g.goes_on(after(1000, t));
        g.goes_on(after(2000, t));
        assert!(g.press(after(3000, t)));
        assert!(!g.press(after(3100, t)), "pressing fast is once");
        assert_eq!((g.spot(after(3200, t)), g.step().frame), ([75.0, 0.0], 1));
        g.goes_on(after(3600, t));
        assert!(g.loved.is_none() && g.at.unwrap().0 == 2);
        g.back(after(90_000, t));
        assert_eq!(g.spot(after(90_000, t))[0], 75.0, "closed meanwhile: from there");
    }
}
