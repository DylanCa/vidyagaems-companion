// The window's look: the one picked on the site (Settings › Look), sent when we connect and when it changes, and kept for the
// next start. Only colours, a few choices and a pattern's dots: nothing here reads a picture or a font that came from outside.
use crate::draw::{Canvas, Fill, Rgb};
use crate::{keep, tray, update, win};
use serde_json::Value;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::RECT;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Corners {
    Sharp,
    Soft,
    Round,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cards {
    Solid,
    Glass,
    Outline,
}
/// A pattern, laid side by side over the background. Twice as large as on the screen, `side` dots wide and high:
/// red, green, blue, how solid, the colours already multiplied by how solid they are
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    pub side: usize,
    pub dots: Vec<[u8; 4]>,
}
/// How an unlock looks over the game, as in the Companion. The site says it all, so a new style needs nothing here
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Popup {
    pub back: Rgb,
    pub text: Rgb,
    pub title: Rgb,
    pub edge: Rgb,
    pub wide: i32,
    pub corner: i32,
    pub font: usize,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub light: bool,
    pub bg: Rgb,
    pub surface: Rgb,
    pub track: Rgb,
    pub line: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    /// Top left, top right, bottom, and how strong
    pub gradient: Option<([Rgb; 3], f32)>,
    pub tile: Option<Tile>,
    pub corners: Corners,
    pub cards: Cards,
    /// Around the cards, how thick. 0: none
    pub border: f32,
    pub border_accent: bool,
    /// Which of draw::FONTS: for titles, for the rest
    pub fonts: [usize; 2],
    /// None: the overlay's own
    pub popup: Option<Popup>,
}

/// The site's own, until it sends another
const MIDNIGHT: Look = Look {
    light: false,
    bg: [0x15, 0x18, 0x29],
    surface: [0x1f, 0x25, 0x37],
    track: [0x30, 0x39, 0x53],
    line: [0x30, 0x39, 0x53],
    text: [0xec, 0xee, 0xef],
    muted: [0x9e, 0xa9, 0xbd],
    accent: [0xe7, 0xb8, 0x4b],
    gradient: Some(([[0x4f, 0x6b, 0xff], [0x8a, 0x5c, 0xff], [0x1f, 0x9b, 0xd1]], 0.34)),
    tile: None,
    corners: Corners::Soft,
    cards: Cards::Solid,
    border: 0.0,
    border_accent: false,
    fonts: [0, 0],
    popup: None,
};

fn font(v: &Value) -> usize {
    ["inter", "nunito", "lora", "mono", "pixel"].iter().position(|f| v["font"] == *f).unwrap_or(0)
}
pub fn rgb(v: &Value) -> Option<Rgb> {
    update::bytes(v.as_str()?.strip_prefix('#')?)?.try_into().ok()
}
impl Popup {
    fn from(v: &Value) -> Option<Popup> {
        let c = |k: &str| rgb(&v[k]);
        let n = |k: &str, most: i64| v[k].as_i64().unwrap_or(0).clamp(0, most) as i32;
        Some(Popup { back: c("back")?, text: c("text")?, title: c("title")?, edge: c("edge")?, wide: n("wide", 6), corner: n("corner", 99), font: font(v) })
    }
}
impl Tile {
    /// Each dot as "xxxyyyrrggbbaa"
    pub fn from(v: &Value) -> Option<Tile> {
        let side = v["side"].as_u64().filter(|s| (1..=1024).contains(s))? as usize;
        let mut dots = vec![[0; 4]; side * side];
        for d in v["dots"].as_str().filter(|d| d.is_ascii())?.as_bytes().chunks_exact(14) {
            let d = std::str::from_utf8(d).ok()?;
            let at = |s: &str| usize::from_str_radix(s, 16).ok().filter(|n| *n < side);
            dots[at(&d[3..6])? * side + at(&d[..3])?] = update::bytes(&d[6..])?.try_into().ok()?;
        }
        Some(Tile { side, dots })
    }
}
impl Look {
    fn from(v: &Value, light: bool) -> Option<Look> {
        let c = |k: &str| rgb(&v[k]);
        let gradient = v["gradient"].as_array().and_then(|g| Some([rgb(g.first()?)?, rgb(g.get(1)?)?, rgb(g.get(2)?)?]));
        let font = font(v);
        Some(Look {
            light,
            bg: c("bg")?, surface: c("surface")?, track: c("track")?, line: c("line")?, text: c("text")?, muted: c("muted")?, accent: c("accent")?,
            gradient: gradient.map(|g| (g, v["glow"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0) as f32)),
            tile: Tile::from(&v["tile"]),
            corners: match v["corners"].as_str() { Some("sharp") => Corners::Sharp, Some("round") => Corners::Round, _ => Corners::Soft },
            cards: match v["cards"].as_str() { Some("glass") => Cards::Glass, Some("outline") => Cards::Outline, _ => Cards::Solid },
            border: match v["border"].as_str() { Some("plain") | None => 0.0, Some("glow") => 1.0, Some("thin") => 1.5, Some("thick") => 3.0, _ => 2.0 },
            border_accent: v["borderAccent"] == true,
            fonts: [font, if font == 4 { 0 } else { font }], // the pixel font's small digits can't be read
            popup: Popup::from(&v["popup"]),
        })
    }

    /// Of a card or the window. `ctl`: of a button
    pub fn radius(&self) -> i32 {
        match self.corners { Corners::Sharp => 2, Corners::Soft => 12, Corners::Round => 20 }
    }
    pub fn ctl(&self) -> i32 {
        match self.corners { Corners::Sharp => 2, Corners::Soft => 8, Corners::Round => 99 }
    }
    // As on the site, darker on a light page
    pub fn green(&self) -> Rgb {
        if self.light { [0x23, 0x89, 0x4a] } else { [0x5c, 0xc9, 0x78] }
    }
    pub fn yellow(&self) -> Rgb {
        if self.light { [0xa3, 0x74, 0x00] } else { [0xf2, 0xc2, 0x30] }
    }
    pub fn red(&self) -> Rgb {
        if self.light { [0xc0, 0x39, 0x2b] } else { [0xe5, 0x53, 0x4b] }
    }
    pub fn blue(&self) -> Rgb {
        if self.light { [0x2a, 0x6f, 0xa8] } else { [0x6f, 0xb1, 0xe0] }
    }
    /// What reads on the accent
    pub fn on_accent(&self) -> Rgb {
        let [r, g, b] = self.accent.map(|c| c as u32);
        if r * 299 + g * 587 + b * 114 > 140_000 { [0x15, 0x17, 0x1a] } else { [255; 3] }
    }

    pub fn card(&self, c: &mut Canvas, r: RECT, px: &dyn Fn(i32) -> i32) {
        let (round, one) = (px(self.radius()) as f32, px(100) as f32 / 100.0);
        let white = [255; 3];
        match (self.cards, self.light) {
            (Cards::Solid, _) => c.round(r, round, Fill::solid(self.surface)),
            (Cards::Outline, _) => c.ring(r, round, one, self.track, 1.0),
            (Cards::Glass, light) => {
                let (top, low, edge) = if light { (0.75, 0.4, 0.9) } else { (0.11, 0.035, 0.13) };
                c.round(r, round, Fill { colour: white, top, low });
                c.ring(r, round, one, white, edge);
            }
        }
        if self.border > 0.0 {
            c.ring(r, round, self.border * one, if self.border_accent { self.accent } else { self.track }, 1.0);
        }
    }
}

struct Looks {
    dark: Option<Look>,
    light: Option<Look>,
}
static LOOKS: Mutex<Option<Looks>> = Mutex::new(None);
static OWNER: AtomicIsize = AtomicIsize::new(0);

/// { dark, light }: both when it follows the system, else one. False: it isn't a look
fn take(m: &Value) -> bool {
    let looks = Looks { dark: Look::from(&m["dark"], false), light: Look::from(&m["light"], true) };
    let ok = looks.dark.is_some() || looks.light.is_some();
    if ok {
        *LOOKS.lock().unwrap_or_else(|e| e.into_inner()) = Some(looks);
    }
    ok
}
/// Takes the one of the last time, before the window is made
pub fn start() {
    if let Some(m) = keep::look().and_then(|l| serde_json::from_str(&l).ok()) {
        take(&m);
    }
}
pub fn owner(hwnd: isize) {
    OWNER.store(hwnd, Ordering::Relaxed);
}
/// The main window
pub fn window() -> isize {
    OWNER.load(Ordering::Relaxed)
}
/// From the site
pub fn hear(m: &Value) {
    if take(m) {
        keep::set_look(&m.to_string());
        tray::changed(window());
    }
}
/// Unpaired: the site's own again
pub fn forget() {
    *LOOKS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
pub fn now() -> Look {
    let looks = LOOKS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(l) = looks.as_ref() else { return MIDNIGHT };
    let (first, second) = if win::light() { (&l.light, &l.dark) } else { (&l.dark, &l.light) };
    first.as_ref().or(second.as_ref()).cloned().unwrap_or(MIDNIGHT)
}

/// Where the background's three glows are, and how far they reach, in shares of the window: as look.css on the site
const GLOWS: [([f32; 2], [f32; 2], f32); 3] = [([0.0, 0.0], [0.75, 0.65], 1.0), ([1.0, 0.0], [0.7, 0.7], 0.85), ([0.65, 1.1], [0.9, 0.6], 1.0)];

/// The page behind everything. `scale`: 1.5 on a screen at 150%
pub fn background(c: &mut Canvas, look: &Look, scale: f32) {
    let (w, h) = (c.w, c.h);
    let step = 2.0 / scale; // the pattern's dots for one of ours
    for (i, p) in c.px().iter_mut().enumerate() {
        let (x, y) = ((i as i32 % w) as f32 + 0.5, (i as i32 / w) as f32 + 0.5);
        let mut to = look.bg.map(|v| v as f32);
        if let Some((colours, strong)) = &look.gradient {
            for ((at, reach, share), colour) in GLOWS.iter().zip(colours).rev() {
                let far = ((x / w as f32 - at[0]) / reach[0]).hypot((y / h as f32 - at[1]) / reach[1]);
                let a = strong * share * (1.0 - far).max(0.0);
                for k in 0..3 {
                    to[k] += (colour[k] as f32 - to[k]) * a;
                }
            }
        }
        if let Some(t) = &look.tile {
            let d = t.at(x * step - 0.5, y * step - 0.5);
            for k in 0..3 {
                to[k] = to[k] * (1.0 - d[3] / 255.0) + d[k];
            }
        }
        // A little unevenness, else a dark gradient shows as bands
        let uneven = [0.125, 0.625, 0.875, 0.375][(i as i32 % w % 2 + i as i32 / w % 2 * 2) as usize];
        *p = [to[2], to[1], to[0], 0.0].map(|v| (v + uneven) as u8);
    }
}
impl Tile {
    /// Between four dots
    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        let (fx, fy) = (x.floor(), y.floor());
        let (dx, dy) = (x - fx, y - fy);
        let wrap = |n: f32| (n as i64).rem_euclid(self.side as i64) as usize;
        let mut out = [0.0; 4];
        for (ox, oy, share) in [(0.0, 0.0, (1.0 - dx) * (1.0 - dy)), (1.0, 0.0, dx * (1.0 - dy)), (0.0, 1.0, (1.0 - dx) * dy), (1.0, 1.0, dx * dy)] {
            let d = self.dots[wrap(fy + oy) * self.side + wrap(fx + ox)];
            for k in 0..4 {
                out[k] += d[k] as f32 * share;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw;
    use serde_json::json;

    fn sent() -> Value {
        json!({ "bg": "#101010", "surface": "#202020", "track": "#303030", "line": "#303030", "text": "#eeeeee", "muted": "#999999", "accent": "#66c0f4",
            "gradient": null, "glow": 0.3, "tile": { "side": 2, "dots": "000001ffffffff" }, "corners": "round", "font": "pixel", "cards": "glass", "border": "thick", "borderAccent": true })
    }

    #[test]
    fn takes_only_a_whole_look() {
        let l = Look::from(&sent(), false).unwrap();
        assert_eq!((l.accent, l.corners, l.cards, l.border, l.fonts), ([0x66, 0xc0, 0xf4], Corners::Round, Cards::Glass, 3.0, [4, 0]));
        assert_eq!(l.tile.as_ref().unwrap().dots, [[0; 4], [0; 4], [255; 4], [0; 4]]);
        assert_eq!(l.popup, None);
        let mut m = sent();
        m["popup"] = json!({ "back": "#101112", "text": "#ffffff", "title": "#66c0f4", "edge": "#ffffff", "wide": 300, "corner": 99, "font": "lora" });
        assert_eq!(Look::from(&m, false).unwrap().popup.map(|p| (p.back, p.wide, p.corner, p.font)), Some(([0x10, 0x11, 0x12], 6, 99, 2)));
        for (k, v) in [("bg", json!("red")), ("text", json!("#12345")), ("accent", Value::Null)] {
            let mut m = sent();
            m[k] = v;
            assert_eq!(Look::from(&m, false), None, "{k}");
        }
        for tile in [json!({ "side": 2, "dots": "009001ffffffff" }), json!({ "side": 90000, "dots": "" }), json!({ "side": 2, "dots": "é".repeat(7) }), json!(3)] {
            assert_eq!(Tile::from(&tile), None);
        }
    }

    #[test]
    fn draws_the_background_and_a_card() {
        let l = Look { gradient: None, ..Look::from(&sent(), false).unwrap() };
        let mut c = Canvas::new(40, 40).unwrap();
        background(&mut c, &l, 2.0);
        assert_eq!([c.px()[0], c.px()[40]].map(|p| p[0]), [0x10, 0xff], "the pattern, dot for dot");
        background(&mut c, &MIDNIGHT, 1.0);
        let corner = c.px()[0];
        assert!(corner[0] > MIDNIGHT.bg[2] + 40, "a glow in the corner: {corner:?}");
        MIDNIGHT.card(&mut c, draw::rect(0, 0, 40, 40), &|n| n);
        assert_eq!((c.px()[0], c.px()[40 * 20 + 20][..3].to_vec()), (corner, vec![0x37, 0x25, 0x1f]), "round corners");
    }
}
