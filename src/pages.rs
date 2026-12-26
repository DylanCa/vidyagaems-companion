// The pages of the window that show things: Home, and the lists that scroll, there and in what it opens. tray.rs has the window itself.
use crate::lang::tr;
use crate::details::{self, long, Dot, Row, To};
use crate::draw::{self, colour, rect, Canvas, Fill, Rgb};
use crate::look::Look;
use crate::parts::{self, faint, framed, game, Fonts, Px, WHITE};
use crate::{icons, keep, library, mine, traffic};
use crate::sent::{self, Line};
use crate::sessions::Spent;
use crate::tray::{BOLD, BUTTON, CODE, HEIGHT, SMALL, TEXT, TITLE_FONT};
use crate::win;
use std::cell::RefCell;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

/// What a list shows
#[derive(Clone)]
pub enum Of {
    /// What was sent, on Home
    Log,
    /// A line of the log
    Line(Line),
    /// The game, and when it began
    Session(u32, u64),
    /// How much data went out and in
    DataUse,
}
pub struct View {
    pub of: Of,
    pub title: String,
    pub under: String,
    rows: Vec<Row>,
    /// How far it's scrolled, before the screen's scale
    pub top: i32,
    /// The row under the mouse, or the one the arrow keys went to
    pub on: Option<usize>,
    stamp: (u32, u32, u64),
}
impl View {
    pub fn new(of: Of) -> View {
        let mut v = View { of, title: String::new(), under: String::new(), rows: vec![], top: 0, on: None, stamp: Default::default() };
        v.fill(Self::now());
        v
    }
    fn now() -> (u32, u32, u64) {
        (mine::with(|m| m.count), sent::with(|s| s.count), win::now() / 30)
    }
    /// As things are now
    pub fn refresh(&mut self) {
        let now = Self::now();
        if now != self.stamp {
            self.fill(now);
        }
    }
    fn fill(&mut self, stamp: (u32, u32, u64)) {
        let (now, before) = (win::now(), self.rows.len());
        (self.title, self.under, self.rows) = match &self.of {
            Of::Log => sent::with(|s| (String::new(), String::new(), details::log(s))),
            Of::Session(app, start) => mine::with(|m| m.recap(*app, *start, now)),
            Of::DataUse => (tr!("Data use").into(), tr!("Counted on this PC since {0}", traffic::said().since), traffic::rows()),
            Of::Line(l) => sent::with(|s| {
                let under = if l.times > 1 { tr!("Sent at {0}, {1} times", l.at, l.times) } else { tr!("Sent at {0}", l.at) };
                (s.say(&l.what), under, details::rows(l, s))
            }),
        };
        if self.rows.len() != before {
            self.on = None;
        }
        self.stamp = stamp;
        self.scroll(self.top);
    }

    /// Where it is in the window: under what is drawn above it, over a button if there's one
    pub fn area(&self) -> [i32; 4] {
        let top = match self.of {
            Of::Log => 362, // four rows, none cut
            Of::Session(..) => if self.spent().is_some() { 288 } else { 210 },
            Of::DataUse => 154,
            Of::Line(_) => 58,
        };
        let end = if matches!(self.of, Of::Log) || self.on_site().is_some() { HEIGHT - 58 } else { HEIGHT - 14 };
        [14, top, 352, end - top]
    }
    fn spent(&self) -> Option<Spent> {
        let Of::Session(app, start) = self.of else { return None };
        mine::with(|m| m.lasted(app, start)).and_then(|l| l.1)
    }
    /// A recap's page on the site, when its session is sent there
    pub fn on_site(&self) -> Option<String> {
        match self.of {
            Of::Session(app, start) if keep::sends() && keep::kind(keep::Kind::Sessions) => mine::with(|m| m.on_site(app, start)),
            _ => None,
        }
    }
    fn high(row: &Row) -> i32 {
        match row {
            Row::Head(_) => 32,
            Row::Bar(..) => 14,
            Row::Fact(_, _, under) | Row::Link { under, .. } => if under.is_empty() { 34 } else { 48 },
        }
    }
    /// Everything, with some room above and below
    fn all(&self) -> i32 {
        self.rows.iter().map(View::high).sum::<i32>() + 12
    }
    pub fn scroll(&mut self, to: i32) {
        self.top = to.min(self.all() - self.area()[3]).max(0);
    }
    /// How long the bar is, and how far down. None: all of it fits
    pub fn bar(&self) -> Option<(i32, i32)> {
        let (all, high) = (self.all(), self.area()[3]);
        let long = ((high - 16) * high / all).max(28);
        (all > high).then(|| (long, (high - 16 - long) * self.top / (all - high)))
    }
    /// The mouse holds the bar at this height of the window: how far to scroll
    pub fn dragged(&self, y: i32) -> i32 {
        let [_, top, _, high] = self.area();
        self.bar().map_or(0, |(long, _)| {
            let room = (high - 16 - long).max(1);
            (y - top - 8 - long / 2).clamp(0, room) * (self.all() - high) / room
        })
    }
    fn opens(&self, i: usize) -> Option<To> {
        match self.rows.get(i) {
            Some(Row::Link { to, .. }) if *to != To::Nowhere => Some(*to),
            _ => None,
        }
    }
    /// The row at this height of the window, if a click on it opens something
    pub fn row_at(&self, y: i32) -> Option<usize> {
        let [_, top, _, high] = self.area();
        let mut end = top + 6 - self.top;
        let i = (top..top + high).contains(&y).then(|| self.rows.iter().position(|r| {
            end += View::high(r);
            y < end
        }))??;
        self.opens(i).map(|_| i)
    }
    /// The mouse is at this height. True: on another row than before
    pub fn point(&mut self, y: i32) -> bool {
        let on = self.row_at(y);
        std::mem::replace(&mut self.on, on) != on
    }
    /// The next one that opens, for the arrow keys: it's scrolled to. False: there's none
    pub fn step(&mut self, down: bool) -> bool {
        let next = match (self.on, down) {
            (Some(on), true) => (on + 1..self.rows.len()).find(|i| self.opens(*i).is_some()),
            (Some(on), false) => (0..on).rev().find(|i| self.opens(*i).is_some()),
            (None, _) => (0..self.rows.len()).find(|i| self.opens(*i).is_some()),
        };
        let Some(i) = next else { return false };
        self.on = Some(i);
        let y: i32 = 6 + self.rows[..i].iter().map(View::high).sum::<i32>();
        let high = self.area()[3];
        self.scroll(self.top.clamp(y + View::high(&self.rows[i]) + 6 - high, (y - 38).max(0)));
        true
    }
    /// What the row opens
    pub fn open(&self) -> Option<Of> {
        Some(match self.opens(self.on?)? {
            To::Line(id) => Of::Line(sent::with(|s| s.lines.iter().find(|l| l.id == id).cloned())?),
            To::Nowhere => return None,
        })
    }

    pub unsafe fn paint(&self, c: &mut Canvas, look: &Look, px: Px, fonts: Fonts) {
        let at = |x, y, w, h| rect(px(x), px(y), px(w), px(h));
        let [text, muted] = [look.text, look.muted].map(colour);
        if !self.title.is_empty() {
            draw::text(c.dc, fonts[BOLD], text, at(48, 9, 284, 20), DT_LEFT, &self.title);
            draw::text(c.dc, fonts[SMALL], muted, at(48, 29, 284, 18), DT_LEFT, &self.under);
        }
        match self.of {
            Of::Session(app, start) => session(c, look, px, fonts, app, start),
            Of::DataUse => {
                let t = traffic::said();
                for (x, icon, what, n) in [(14, &icons::UP, tr!("Sent"), &t.sent), (195, &icons::DOWN, tr!("Received"), &t.got)] {
                    look.card(c, at(x, 58, 171, 84), px);
                    parts::tile(c, look, at(x + 14, 72, 56, 56), icon, look.accent);
                    draw::text(c.dc, fonts[SMALL], muted, at(x + 82, 78, 84, 18), DT_LEFT, what);
                    draw::text(c.dc, fonts[TITLE_FONT], text, at(x + 82, 97, 84, 24), DT_LEFT, n);
                }
            }
            _ => {}
        }
        let [x, y, w, h] = self.area();
        look.card(c, at(x, y, w, if matches!(self.of, Of::Log) || self.rows.is_empty() { h } else { self.all().min(h) }), px);
        if self.rows.is_empty() {
            let says = match self.of {
                Of::Log => if keep::sends() { tr!("Nothing yet") } else { tr!("Sending is off in Settings, under Data") },
                _ if !mine::with(|m| m.ready) => tr!("Reading Steam's files…"),
                _ => tr!("Nothing to show"),
            };
            draw::text(c.dc, fonts[TEXT], muted, at(x, y, w, h), DT_CENTER, says);
        }
        let (from, to) = (px(y + 2), px(y + h - 2));
        let kept = SaveDC(c.dc);
        IntersectClipRect(c.dc, px(x), from, px(x + w), to);
        let (mut y, wide) = (y + 6 - self.top, if self.bar().is_some() { 316 } else { 324 });
        for (i, row) in self.rows.iter().enumerate() {
            let high = View::high(row);
            if px(y + high) > from && px(y) < to {
                let (icon, left, right, under, opens) = match row {
                    Row::Head(s) => {
                        draw::text(c.dc, fonts[BUTTON], colour(look.accent), at(28, y + 6, wide, 24), DT_LEFT, s);
                        y += high;
                        continue;
                    }
                    Row::Bar(n, of) => {
                        if px(y) > from && px(y + 7) < to {
                            parts::bar(c, px, [28, y, wide], *n as f32 / *of as f32, faint(look.text, 0.12), Fill::solid(look.accent));
                        }
                        y += high;
                        continue;
                    }
                    Row::Fact(left, right, under) => (None, left, right, under, false),
                    Row::Link { icon, left, right, under, .. } => (*icon, left, right, under, self.opens(i).is_some()),
                };
                if self.on == Some(i) && opens {
                    let r = at(20, y + 1, wide + 14, high - 2);
                    let r = RECT { top: r.top.max(from), bottom: r.bottom.min(to), ..r }; // shapes aren't cut off by Windows
                    c.round(r, px(look.ctl()) as f32, Fill { colour: look.text, top: 0.07, low: 0.07 });
                } else if i > 0 && icon.is_none() && !matches!(self.rows[i - 1], Row::Head(_)) && self.on != Some(i - 1) && px(y) > from {
                    c.round(rect(px(28), px(y), px(wide), px(1).max(1)), 0.0, Fill::solid(look.line));
                }
                let (top, line) = if under.is_empty() { (y, high) } else { (y + 4, 20) };
                let (start, end) = (28 + if icon.is_some() { 34 } else { 0 }, 28 + wide - if opens { 14 } else { 0 });
                let whole = at(start, top, end - start, line);
                let taken = if right.is_empty() { 0 } else { (draw::width(c.dc, fonts[TEXT], right) + px(10)).min(px(wide * 2 / 3)) };
                draw::text(c.dc, fonts[TEXT], text, RECT { right: whole.right - taken, ..whole }, DT_LEFT, left);
                draw::text(c.dc, fonts[if icon.is_some() { SMALL } else { TEXT }], muted, RECT { left: whole.right - taken, ..whole }, DT_RIGHT, right);
                draw::text(c.dc, fonts[SMALL], muted, at(start, y + 23, end - start, 18), DT_LEFT, under);
                if let Some((dot, glyph)) = icon {
                    let ink = match dot {
                        Dot::Green => look.green(),
                        Dot::Blue => look.blue(),
                        Dot::Accent => look.accent,
                        Dot::Grey => look.muted,
                        Dot::Red => look.red(),
                    };
                    parts::tile(c, look, at(28, y + (high - 24) / 2, 24, 24), glyph, ink);
                }
                if opens {
                    arrow(c, look, px, px(28 + wide - 3), px(y) + px(high) / 2);
                }
            }
            y += high;
        }
        RestoreDC(c.dc, kept);
        if let Some((long, down)) = self.bar() {
            c.round(at(BAR, self.area()[1] + 8 + down, 5, long), px(3) as f32, Fill { colour: look.text, top: 0.3, low: 0.3 });
        }
    }
}
/// Where the scroll bar is
pub const BAR: i32 = 354;

unsafe fn arrow(c: &mut Canvas, look: &Look, px: Px, x: i32, y: i32) {
    let side = px(10);
    let Some(mut small) = c.part(rect(x - side / 2, y - side / 2, side, side)) else { return };
    small.arrow([side as f32 / 2.0; 2], px(3) as f32, px(15) as f32 / 10.0, [1.0, 0.0], look.muted);
    BitBlt(c.dc, x - side / 2, y - side / 2, side, side, small.dc, 0, 0, SRCCOPY);
}

// ---------- a game ----------
const HERO: [i32; 4] = [14, 58, 352, 142];
/// The game's picture as Steam kept it, else any game's, darker where the words are. Kept, as it takes the longest to draw
unsafe fn hero(c: &mut Canvas, look: &Look, px: Px, app: Option<u32>, with: impl FnOnce(&mut Canvas)) {
    thread_local!(static KEPT: RefCell<Option<(Option<u32>, Canvas)>> = const { RefCell::new(None) });
    framed(c, look, px, HERO, |s| {
        let all = rect(0, 0, s.w, s.h);
        let kept = KEPT.take().filter(|k| k.0 == app && (k.1.w, k.1.h) == (s.w, s.h)).map(|k| k.1).or_else(|| {
            let mut new = Canvas::new(s.w, s.h)?;
            let file = app.and_then(|a| library::picture(&win::steam_registry().path, a));
            if !file.is_some_and(|f| draw::drawn(&new, &f)) {
                game(&mut new);
            }
            new.round(all, 0.0, Fill { colour: [0x0b, 0x0d, 0x12], top: 0.0, low: 0.82 });
            Some(new)
        });
        let Some(kept) = kept else { return };
        BitBlt(s.dc, 0, 0, s.w, s.h, kept.dc, 0, 0, SRCCOPY);
        KEPT.set(Some((app, kept)));
        with(s);
    });
}
const PALE: Rgb = [0xc4, 0xc9, 0xd2];

/// Over a session's list: how long, and where that time went
unsafe fn session(c: &mut Canvas, look: &Look, px: Px, fonts: Fonts, app: u32, start: u64) {
    let Some((all, spent)) = mine::with(|m| m.lasted(app, start)) else { return hero(c, look, px, Some(app), |_| {}) };
    let going = mine::with(|m| m.playing.as_ref().is_some_and(|p| p.app == app && p.start.abs_diff(start) < 120));
    hero(c, look, px, Some(app), |s| {
        let at = |y, h| rect(px(14), px(y), px(324), px(h));
        draw::text(s.dc, fonts[SMALL], colour(PALE), at(80, 18), DT_LEFT, if going { tr!("Played so far") } else { tr!("Played") });
        draw::text(s.dc, fonts[CODE], colour(WHITE), at(97, 34), DT_LEFT, &long(all));
    });
    let Some(spent) = spent else { return };
    let some = [(tr!("In the game"), spent.front, look.green()), (tr!("Elsewhere"), spent.back, look.blue()), (tr!("Away"), spent.away, look.muted)];
    for (i, (what, n, ink)) in some.into_iter().enumerate() {
        parts::says(c, look, px, fonts, [14 + i as i32 * 119, 210, 114, 68], ink, n > 0, what, &long(n));
    }
}

// ---------- Home ----------
/// Its cards that open something: where they are
pub const LATEST: [i32; 4] = HERO;
pub const DATA_USE: [i32; 4] = [196, 332, 170, 26];

/// For screen readers, in the order above
pub fn home_says() -> [String; 2] {
    let t = traffic::said();
    let data = tr!("Data use: {0} sent and {1} received", t.sent, t.got);
    mine::with(|m| {
        let latest = m.latest().map_or(tr!("No sessions yet").into(), |s| tr!("{0}: {1}", if m.playing.is_some() { tr!("Now playing") } else { tr!("Last session") }, sent::with(|n| n.name(s.app))));
        [latest, data]
    })
}

pub unsafe fn home(c: &mut Canvas, look: &Look, px: Px, fonts: Fonts) {
    let at = |x, y, w, h| rect(px(x), px(y), px(w), px(h));
    let now = win::now();
    let (last, playing, ready, week) = mine::with(|m| (m.latest().map(|s| (s.app, s.start, s.end - s.start, m.progress.get(&s.app).copied().filter(|p| p.1 > 0))), m.playing.is_some(), m.ready, m.week(now)));
    hero(c, look, px, last.map(|l| l.0), |s| {
        let at = |x, y, w, h| rect(px(x), px(y), px(w), px(h));
        let Some((app, start, time, progress)) = last else {
            draw::text(s.dc, fonts[TITLE_FONT], colour(WHITE), at(14, 104, 324, 24), DT_LEFT, if ready { tr!("No sessions yet") } else { tr!("Reading Steam's files…") });
            return;
        };
        let up = if progress.is_some() { 14 } else { 0 };
        if playing {
            s.round(at(14, 87 - up, 8, 8), px(4) as f32, Fill::solid([0x5c, 0xc9, 0x78]));
        }
        let what = if playing { tr!("Now playing").into() } else { tr!("Last session · {0}, {1}", mine::day(start, now), win::date(start).1) };
        draw::text(s.dc, fonts[SMALL], colour(PALE), at(if playing { 28 } else { 14 }, 82 - up, 310, 18), DT_LEFT, &what);
        draw::text(s.dc, fonts[TITLE_FONT], colour(WHITE), at(14, 101 - up, 250, 24), DT_LEFT, &sent::with(|n| n.name(app)));
        draw::text(s.dc, fonts[BOLD], colour(WHITE), at(238, 101 - up, 100, 24), DT_RIGHT, &long(time));
        if let Some((n, of)) = progress {
            let ink = if look.light { look.accent.map(|c| c / 2 + 128) } else { look.accent }; // the one of a light page is too dark here
            parts::bar(s, px, [14, 122, 262], n as f32 / of as f32, faint(WHITE, 0.24), Fill::solid(ink));
            draw::text(s.dc, fonts[SMALL], colour(PALE), at(268, 115, 70, 18), DT_RIGHT, &format!("{n} / {of}"));
        }
    });
    // The week, as the setup shows what is sent
    let (played, got) = week.iter().fold((0, 0), |a, d| (a.0 + d.0, a.1 + d.1));
    let shares = |of: fn(&(u64, usize)) -> f32| {
        let most = week.iter().map(of).fold(1.0, f32::max);
        std::array::from_fn(|i| of(&week[i]) / most)
    };
    for (x, ink, what, says, days) in [(14, look.green(), tr!("Last 7 days"), long(played), shares(|d| d.0 as f32)), (195, look.accent, tr!("Achievements"), format!("+{got}"), shares(|d| d.1 as f32))] {
        parts::says(c, look, px, fonts, [x, 210, 171, 112], ink, true, what, &says);
        parts::week(c, look, px, [x + 14, 278, 143, 32], days, 1.0);
    }
    draw::text(c.dc, fonts[BOLD], colour(look.text), at(18, 334, 176, 22), DT_LEFT, tr!("Sent to the site"));
    if !traffic::shown() {
        return;
    }
    let ([x, y, w, _], t) = (DATA_USE, traffic::said());
    arrow(c, look, px, px(x + w - 10), px(y + 13));
    let mut right = px(x + w - 22);
    for (icon, n) in [(&icons::DOWN, &t.got), (&icons::UP, &t.sent)] {
        let wide = draw::width(c.dc, fonts[SMALL], n) + px(2);
        draw::text(c.dc, fonts[SMALL], colour(look.muted), rect(right - wide, px(y + 4), wide, px(18)), DT_RIGHT, n);
        parts::icon(c, rect(right - wide - px(20), px(y + 3), px(20), px(20)), icon, look.accent);
        right -= wide + px(26);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_through_a_list() {
        let mut v = View::new(Of::Session(1, 1));
        let link = |to| Row::Link { icon: None, left: "a".into(), right: String::new(), under: String::new(), to };
        v.rows = vec![Row::Head("x".into()), link(To::Line(5)), link(To::Nowhere)];
        v.rows.extend((0..40).map(|_| details::fact("a", "b")));
        v.rows.push(link(To::Line(7)));
        let top = v.area()[1];
        assert_eq!((v.row_at(top + 10), v.row_at(top + 44), v.row_at(top + 80), v.row_at(5)), (None, Some(1), None, None));
        assert!(v.bar().is_some() && v.step(true) && v.step(true) && !v.step(true));
        assert!(v.opens(v.on.unwrap()) == Some(To::Line(7)) && v.top > 700);
        assert_eq!(v.row_at(top + v.area()[3] - 20), v.on);
        assert!(v.step(false) && v.top == 0);
        assert_eq!((v.dragged(0), v.dragged(9999)), (0, v.all() - v.area()[3]));
    }
}
