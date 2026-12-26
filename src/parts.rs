// What the window's pages are made of, the setup's as well as the others: pictures with round corners, cards that say one thing, small charts.
use crate::draw::{self, colour, rect, Canvas, Fill, Rgb};
use crate::icons::Glyph;
use crate::look::Look;
use crate::tray::{BOLD, SMALL};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

pub type Fonts = [HFONT; 6];
pub type Px<'a> = &'a dyn Fn(i32) -> i32;
pub fn faint(colour: Rgb, much: f32) -> Fill {
    Fill { colour, top: much, low: much }
}

/// A picture, drawn by `with`
pub unsafe fn framed(c: &mut Canvas, look: &Look, px: Px, [x, y, w, h]: [i32; 4], with: impl FnOnce(&mut Canvas)) {
    let r = rect(px(x), px(y), px(w), px(h));
    let Some(mut s) = c.part(r) else { return };
    with(&mut s);
    corners(c, &s, [px(x), px(y)], px(look.radius()) as f32);
    c.ring(r, px(look.radius()) as f32, px(1) as f32, look.text, 0.14);
}
/// Puts `s` on `c`, with round corners
pub unsafe fn corners(c: &mut Canvas, s: &Canvas, at: [i32; 2], round: f32) {
    let (w, h) = (s.w, s.h);
    let Some((mut under, mut over)) = c.part(rect(at[0], at[1], w, h)).zip(s.part(rect(0, 0, w, h))) else { return };
    let over = over.px();
    for (i, p) in under.px().iter_mut().enumerate() {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let (dx, dy) = (x.min(w - 1 - x) as f32 + 0.5, y.min(h - 1 - y) as f32 + 0.5);
        let a = if dx < round && dy < round { (round - (round - dx).hypot(round - dy) + 0.5).clamp(0.0, 1.0) } else { 1.0 };
        for (u, o) in p.iter_mut().zip(over[i]).take(3) {
            *u = (*u as f32 + (o as f32 - *u as f32) * a) as u8;
        }
    }
    BitBlt(c.dc, at[0], at[1], w, h, under.dc, 0, 0, SRCCOPY);
}

/// Any game: a sky at dusk, its sun, and hills one behind the other
pub fn game(c: &mut Canvas) {
    let (w, h) = (c.w as f32, c.h as f32);
    let mix = |a: Rgb, b: Rgb, t: f32| -> Rgb { std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t.clamp(0.0, 1.0)) as u8) };
    let wide = c.w;
    for (i, p) in c.px().iter_mut().enumerate() {
        let (x, y) = ((i as i32 % wide) as f32 / w, (i as i32 / wide) as f32 / h);
        let mut ink = mix([0x2b, 0x1f, 0x52], [0xd8, 0x6a, 0x3c], y * 1.35);
        let sun = ((x - 0.36) * w / h).hypot(y - 0.56);
        ink = mix(ink, [0xff, 0xd9, 0x8a], if sun < 0.13 { 1.0 } else { 0.55 * (1.0 - (sun - 0.13) / 0.4).clamp(0.0, 1.0) });
        for (top, high, turns, from, hill) in [(0.6, 0.07, 9.0, 0.4, [0x6b, 0x35, 0x55]), (0.72, 0.06, 6.0, 2.2, [0x3d, 0x23, 0x45]), (0.86, 0.05, 4.0, 4.4, [0x1c, 0x13, 0x2b])] {
            let edge = top + high * ((x * turns + from as f32).sin() + 0.5 * (x * turns * 2.3 + from as f32).sin());
            ink = mix(ink, hill, (y - edge) * h + 0.5);
        }
        *p = [ink[2], ink[1], ink[0], 0];
    }
}
/// Lines in place of text
pub fn lines(c: &mut Canvas, px: Px, at: [i32; 2], wide: &[i32], ink: Rgb) {
    for (i, w) in wide.iter().enumerate() {
        c.round(rect(at[0], at[1] + px(9) * i as i32, px(*w), px(4)), px(2) as f32, Fill { colour: ink, top: 0.8, low: 0.8 });
    }
}
pub const PANEL: Rgb = [0x11, 0x13, 0x15];
pub const WHITE: Rgb = [0xec, 0xee, 0xef];


/// A card that says one thing. Faded: not `on`
pub unsafe fn says(c: &mut Canvas, look: &Look, px: Px, fonts: Fonts, [x, y, w, h]: [i32; 4], dot: Rgb, on: bool, what: &str, says: &str) {
    let r = rect(px(x), px(y), px(w), px(h));
    let fade = |ink: Rgb| if on { colour(ink) } else { colour(std::array::from_fn(|k| (look.bg[k] as f32 * 0.68 + ink[k] as f32 * 0.32) as u8)) };
    if on {
        look.card(c, r, px);
    } else {
        c.ring(r, px(look.radius()) as f32, px(1) as f32, look.text, 0.12);
    }
    c.round(rect(px(x + 14), px(y + 20), px(7), px(7)), px(4) as f32, if on { Fill::solid(dot) } else { faint(look.muted, 0.4) });
    draw::text(c.dc, fonts[SMALL], fade(look.muted), rect(px(x + 27), px(y + 14), px(w - 34), px(18)), DT_LEFT, what);
    draw::text(c.dc, fonts[BOLD], fade(look.text), rect(px(x + 14), px(y + 38), px(w - 24), px(24)), DT_LEFT, says);
}
/// How many of how many
pub fn bar(c: &mut Canvas, px: Px, [x, y, w]: [i32; 3], share: f32, back: Fill, front: Fill) {
    c.round(rect(px(x), px(y), px(w), px(5)), px(3) as f32, back);
    c.round(rect(px(x), px(y), (px(w) as f32 * share.min(1.0)) as i32, px(5)), px(3) as f32, front);
}
/// Seven days, the last one lit
pub fn week(c: &mut Canvas, look: &Look, px: Px, [x, y, w, h]: [i32; 4], days: [f32; 7], much: f32) {
    let step = (w + 6) / 7;
    for (i, day) in days.into_iter().enumerate() {
        let tall = (px(h) as f32 * day) as i32;
        let tall = tall.max(px(if i == 6 { 5 } else { 3 }));
        let ink = if i == 6 { faint(look.accent, much) } else { faint(look.text, 0.22 * much) };
        c.round(rect(px(x + i as i32 * step), px(y + h) - tall, px(step - 6), tall), px(4) as f32, ink);
    }
}
/// One for each achievement, `lit` of them
pub fn squares(c: &mut Canvas, look: &Look, px: Px, [x, y, side]: [i32; 3], [wide, high]: [i32; 2], lit: usize, much: f32) {
    for i in 0..wide * high {
        let r = rect(px(x + i % wide * (side + 6)), px(y + i / wide * (side + 6)), px(side), px(side));
        c.round(r, px(6.min(side / 4)) as f32, if (i as usize) < lit { faint(look.accent, much) } else { faint(look.text, 0.12 * much) });
    }
}
/// A small drawing on its colour. Cut off where Windows' own text is
pub unsafe fn tile(c: &mut Canvas, look: &Look, r: RECT, glyph: &Glyph, ink: Rgb) {
    let Some(mut s) = c.part(r) else { return };
    let all = rect(0, 0, s.w, s.h);
    s.round(all, if look.radius() < 8 { 2.0 } else { s.w as f32 * 0.28 }, faint(ink, 0.18));
    icon(&mut s, all, glyph, ink);
    BitBlt(c.dc, r.left, r.top, s.w, s.h, s.dc, 0, 0, SRCCOPY);
}
/// Six tenths of the place, in its middle
pub unsafe fn icon(c: &mut Canvas, r: RECT, glyph: &Glyph, ink: Rgb) {
    let side = (r.bottom - r.top) * 3 / 5;
    let r = rect((r.left + r.right - side) / 2, (r.top + r.bottom - side) / 2, side, side);
    let Some(mut s) = c.part(r) else { return };
    s.glyph(glyph, ink);
    BitBlt(c.dc, r.left, r.top, side, side, s.dc, 0, 0, SRCCOPY);
}
