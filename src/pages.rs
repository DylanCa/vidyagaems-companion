// The pages of the window that show things: Home, and the lists that scroll, there and in what it opens. tray.rs has the window itself.
use crate::lang::tr;
use crate::details::{self, long, Dot, Row, To};
use crate::draw::{self, colour, rect, Canvas, Fill};
use crate::look::Look;
use crate::{keep, mine, traffic};
use crate::sent::{self, Line};
use crate::tray::{BOLD, BUTTON, SMALL, TEXT, TITLE_FONT};
use crate::win;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

type Fonts = [HFONT; 6];
type Px<'a> = &'a dyn Fn(i32) -> i32;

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

    /// Where it is in the window
    pub fn area(&self) -> [i32; 4] {
        match self.of {
            Of::Log => [14, 168, 352, 266],
            Of::Session(..) if self.on_site().is_some() => [14, 58, 352, 412 + room()],
            _ => [14, 58, 352, 458 + room()],
        }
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
            Row::Fact(_, _, under) | Row::Link { under, .. } => if under.is_empty() { 30 } else { 46 },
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
        let [x, y, w, h] = self.area();
        look.card(c, at(x, y, w, h), px);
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
                let (dot, left, right, under, opens) = match row {
                    Row::Head(s) => {
                        draw::text(c.dc, fonts[BUTTON], colour(look.accent), at(28, y + 6, wide, 24), DT_LEFT, s);
                        y += high;
                        continue;
                    }
                    Row::Bar(n, of) => {
                        if px(y) > from && px(y + 7) < to {
                            c.round(at(28, y, wide, 6), px(3) as f32, Fill { colour: look.text, top: 0.12, low: 0.12 });
                            c.round(at(28, y, wide * *n as i32 / *of as i32, 6), px(3) as f32, Fill::solid(look.accent));
                        }
                        y += high;
                        continue;
                    }
                    Row::Fact(left, right, under) => (None, left, right, under, false),
                    Row::Link { dot, left, right, under, .. } => (*dot, left, right, under, self.opens(i).is_some()),
                };
                if self.on == Some(i) && opens {
                    let r = at(20, y + 1, wide + 14, high - 2);
                    let r = RECT { top: r.top.max(from), bottom: r.bottom.min(to), ..r }; // shapes aren't cut off by Windows
                    c.round(r, px(look.ctl()) as f32, Fill { colour: look.text, top: 0.07, low: 0.07 });
                } else if i > 0 && dot.is_none() && !matches!(self.rows[i - 1], Row::Head(_)) && self.on != Some(i - 1) && px(y) > from {
                    c.round(rect(px(28), px(y), px(wide), px(1).max(1)), 0.0, Fill::solid(look.line));
                }
                let (top, line) = if under.is_empty() { (y, high) } else { (y + 4, 20) };
                let (start, end) = (28 + if dot.is_some() { 16 } else { 0 }, 28 + wide - if opens { 14 } else { 0 });
                let whole = at(start, top, end - start, line);
                let taken = if right.is_empty() { 0 } else { (draw::width(c.dc, fonts[TEXT], right) + px(10)).min(px(wide * 2 / 3)) };
                draw::text(c.dc, fonts[TEXT], text, RECT { right: whole.right - taken, ..whole }, DT_LEFT, left);
                draw::text(c.dc, fonts[if dot.is_some() { SMALL } else { TEXT }], muted, RECT { left: whole.right - taken, ..whole }, DT_RIGHT, right);
                draw::text(c.dc, fonts[SMALL], muted, at(start, y + 23, end - start, 18), DT_LEFT, under);
                let middle = px(y) + px(high) / 2;
                if middle - px(4) > from && middle + px(4) < to {
                    if let Some(d) = dot {
                        let ink = match d {
                            Dot::Green => look.green(),
                            Dot::Blue => look.blue(),
                            Dot::Accent => look.accent,
                            Dot::Grey => look.muted,
                            Dot::Red => look.red(),
                        };
                        c.round(rect(px(28), middle - px(7) / 2, px(7), px(7)), px(4) as f32, Fill::solid(ink));
                    }
                    if opens {
                        arrow(c, look, px, px(28 + wide - 3), middle);
                    }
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

// ---------- Home ----------
/// Its cards that open something: where they are
pub const LATEST: [i32; 4] = [14, 58, 352, 72];
pub const DATA_USE: [i32; 4] = [14, 444, 352, 72];
/// The window is this much higher for that last one
pub fn room() -> i32 {
    if traffic::shown() { DATA_USE[3] + 10 } else { 0 }
}

/// For screen readers, in the order above
pub fn home_says() -> [String; 2] {
    let t = traffic::said();
    let data = tr!("Data use: {0} sent and {1} received, {2} today", t.sent, t.got, t.today);
    mine::with(|m| {
        let latest = m.latest().map_or(tr!("No sessions yet").into(), |s| tr!("{0}: {1}", if m.playing.is_some() { tr!("Now playing") } else { tr!("Last session") }, sent::with(|n| n.name(s.app))));
        [latest, data]
    })
}

pub unsafe fn home(c: &mut Canvas, look: &Look, px: Px, fonts: Fonts) {
    let at = |x, y, w, h| rect(px(x), px(y), px(w), px(h));
    let [text, muted] = [look.text, look.muted].map(colour);
    let bar = |c: &mut Canvas, r: RECT, ink| c.round(r, px(3) as f32, Fill::solid(ink));
    let now = win::now();
    mine::with(|m| {
        let [x, y, w, h] = LATEST;
        look.card(c, at(x, y, w, h), px);
        let (what, name, time) = match m.latest() {
            Some(s) => {
                let what = if m.playing.is_some() { tr!("Now playing").into() } else { tr!("Last session · {0}, {1}", mine::day(s.start, now), win::date(s.start).1) };
                (what, sent::with(|n| n.name(s.app)), long(s.end - s.start))
            }
            None => (tr!("Last session").into(), if m.ready { tr!("None on this PC yet") } else { tr!("Reading Steam's files…") }.into(), String::new()),
        };
        draw::text(c.dc, fonts[SMALL], muted, at(x + 14, y + 8, 304, 17), DT_LEFT, &what);
        let progress = m.latest().and_then(|s| m.progress.get(&s.app)).filter(|p| p.1 > 0);
        draw::text(c.dc, fonts[BOLD], text, at(x + 14, y + 26, 220, 20), DT_LEFT, &name);
        draw::text(c.dc, fonts[TEXT], muted, at(x + 238, y + 26, 100, 20), DT_RIGHT, &time);
        if let Some((n, of)) = progress {
            draw::text(c.dc, fonts[SMALL], muted, at(x + 238, y + 46, 100, 17), DT_RIGHT, &tr!("{0} of {1}", n, of));
            bar(c, at(x + 14, y + 52, 244, 6), look.track);
            bar(c, at(x + 14, y + 52, (244 * n.min(of) / of) as i32, 6), look.accent);
        }
        if m.latest().is_some() {
            arrow(c, look, px, px(x + w - 17), px(y + 17));
        }
    });
    draw::text(c.dc, fonts[TITLE_FONT], text, at(18, 140, 330, 22), DT_LEFT, tr!("Sent to the site"));
    if !traffic::shown() {
        return;
    }
    let ([x, y, w, h], t) = (DATA_USE, traffic::said());
    look.card(c, at(x, y, w, h), px);
    draw::text(c.dc, fonts[SMALL], muted, at(x + 14, y + 8, 304, 17), DT_LEFT, &if t.since.is_empty() { tr!("Data use").into() } else { tr!("Data use · since {0}", t.since) });
    arrow(c, look, px, px(x + w - 17), px(y + 17));
    // Up and down in one place, then three more. Each as wide as it needs, the room that's left between them
    let said = [("", &t.sent), (tr!("In all"), &t.got), (tr!("Today"), &t.today), (tr!("Average"), &t.pace), (tr!("Response"), &t.answer)];
    let wide = said.map(|(_, v)| draw::width(c.dc, fonts[BUTTON], v) + px(2));
    let both = [px(14) + wide[0], px(8) + px(14) + wide[1]];
    let names = said.map(|(name, _)| draw::width(c.dc, fonts[SMALL], name) + px(2));
    let columns = [both[0] + both[1], wide[2].max(names[2]), wide[3].max(names[3]), wide[4].max(names[4])];
    let gap = ((px(w - 28) - columns.iter().sum::<i32>()) / 3).clamp(px(4), px(24));
    let mut left = px(x + 14);
    for (to, start, i) in [(-1.0, left, 0), (1.0, left + both[0] + px(8), 1)] {
        let side = px(12);
        if let Some(mut small) = c.part(rect(start, px(y + 30), side, side)) {
            small.arrow([side as f32 / 2.0; 2], px(4) as f32, px(15) as f32 / 10.0, [0.0, to], look.accent);
            BitBlt(c.dc, start, px(y + 30), side, side, small.dc, 0, 0, SRCCOPY);
        }
        draw::text(c.dc, fonts[BUTTON], text, rect(start + px(14), px(y + 26), wide[i], px(20)), DT_LEFT, said[i].1);
    }
    for (i, column) in columns.into_iter().enumerate() {
        let (name, v) = said[i + 1];
        if i > 0 {
            draw::text(c.dc, fonts[BUTTON], text, rect(left, px(y + 26), column, px(20)), DT_LEFT, v);
        }
        draw::text(c.dc, fonts[SMALL], muted, rect(left, px(y + 46), column, px(17)), DT_LEFT, name);
        left += column + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_through_a_list() {
        let mut v = View::new(Of::Session(1, 1));
        let link = |to| Row::Link { dot: None, left: "a".into(), right: String::new(), under: String::new(), to };
        v.rows = vec![Row::Head("x".into()), link(To::Line(5)), link(To::Nowhere)];
        v.rows.extend((0..40).map(|_| details::fact("a", "b")));
        v.rows.push(link(To::Line(7)));
        let top = v.area()[1];
        assert_eq!((v.row_at(top + 10), v.row_at(top + 40), v.row_at(top + 75), v.row_at(5)), (None, Some(1), None, None));
        assert!(v.bar().is_some() && v.step(true) && v.step(true) && !v.step(true));
        assert!(v.opens(v.on.unwrap()) == Some(To::Line(7)) && v.top > 700);
        assert_eq!(v.row_at(top + v.area()[3] - 20), v.on);
        assert!(v.step(false) && v.top == 0);
        assert_eq!((v.dragged(0), v.dragged(9999)), (0, v.all() - v.area()[3]));
    }
}
