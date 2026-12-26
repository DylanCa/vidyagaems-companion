// The setup: a few screens with the settings of settings.rs that matter, each with a picture of what they do. tray.rs shows it before
// anything else, and again, only its screens with something new, when a setting to opt in or out of is added: give that one the next number.
use crate::draw::{self, colour, rect, Canvas, Fill, Rgb};
use crate::lang::tr;
use crate::look::Look;
use crate::settings::*;
use crate::tray::*;
use crate::{keep, overlay, win};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL};

/// The rows of each screen, and when each was added
const SCREENS: [&[(usize, u32)]; 4] = [
    &[(STARTS, 1), (UPDATES, 1)],
    &[(DATA_ROW, 1), (GROUPS, 1), (GROUPS + 1, 1), (GROUPS + 2, 1), (GROUPS + 3, 1)],
    &[(STARTING_ROW, 1), (RECAPS, 1)],
    &[(OVERLAY_BARE, 1), (OVERLAY_THROUGH, 1), (OVERLAY_SOUND, 1), (OVERLAY_BIG, 1), (SIZE_ROW, 1)],
];
/// Those with something added after `seen`
fn unseen(seen: u32) -> Vec<usize> {
    (0..SCREENS.len()).filter(|s| SCREENS[*s].iter().any(|r| r.1 > seen)).collect()
}
pub fn left() -> Vec<usize> {
    unseen(keep::seen())
}
pub fn done() {
    keep::set_seen(SCREENS.iter().flat_map(|s| s.iter()).map(|r| r.1).max().unwrap_or(0));
}
pub fn rows(screen: usize) -> Vec<&'static Row> {
    SCREENS[screen].iter().filter_map(|r| find(r.0)).filter(|r| shown(r.id)).collect()
}
pub fn title(screen: usize) -> &'static str {
    match screen {
        0 => tr!("Always ready"),
        1 => tr!("What it sends"),
        2 => tr!("When you play"),
        _ => tr!("On your game"),
    }
}

/// Where the picture is, before the screen's scale: it takes the room its rows leave
pub fn picture(screen: usize) -> [i32; 4] {
    let rows: i32 = rows(screen).iter().map(|r| r.high()).sum();
    [14, 58, 352, HEIGHT_SETUP - 56 - 22 - 58 - rows]
}
type Px<'a> = &'a dyn Fn(i32) -> i32;

pub unsafe fn paint(c: &mut Canvas, look: &Look, px: Px, fonts: [HFONT; 6], screen: usize) {
    let [x, y, w, h] = picture(screen);
    if screen == 1 {
        return sent(c, look, px, fonts, [x, y, w, h]);
    }
    let Some(mut s) = c.part(rect(px(x), px(y), px(w), px(h))) else { return };
    let all = rect(0, 0, s.w, s.h);
    game(&mut s, all);
    match screen {
        0 => taskbar(&mut s, look, px, fonts),
        2 => played(&mut s, look, px),
        _ => overlay::sample(&s, px(96), px(10)),
    }
    corners(c, &s, [px(x), px(y)], px(look.radius()) as f32);
    c.ring(rect(px(x), px(y), px(w), px(h)), px(look.radius()) as f32, px(1) as f32, look.text, 0.14);
}
/// Puts `s` on `c`, with round corners
unsafe fn corners(c: &mut Canvas, s: &Canvas, at: [i32; 2], round: f32) {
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
fn game(c: &mut Canvas, r: RECT) {
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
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
fn lines(c: &mut Canvas, px: Px, at: [i32; 2], wide: &[i32], ink: Rgb) {
    for (i, w) in wide.iter().enumerate() {
        c.round(rect(at[0], at[1] + px(9) * i as i32, px(*w), px(4)), px(2) as f32, Fill { colour: ink, top: 0.8, low: 0.8 });
    }
}
const PANEL: Rgb = [0x11, 0x13, 0x15];
const WHITE: Rgb = [0xec, 0xee, 0xef];

/// The desktop, with our icon beside the clock
unsafe fn taskbar(c: &mut Canvas, look: &Look, px: Px, fonts: [HFONT; 6]) {
    let (w, h, high) = (c.w, c.h, px(38));
    c.round(rect(0, h - high, w, high), 0.0, Fill { colour: PANEL, top: 0.88, low: 0.88 });
    for i in 0..4 {
        let (x, y) = (px(16) + (i % 2) * px(8), h - high / 2 - px(7) + (i / 2) * px(8));
        c.round(rect(x, y, px(6), px(6)), px(1) as f32, Fill::solid([0x6f, 0xb1, 0xe0]));
    }
    for i in 0..3 {
        c.round(rect(px(48) + i * px(26), h - high / 2 - px(8), px(16), px(16)), px(4) as f32, Fill { colour: WHITE, top: 0.22, low: 0.22 });
    }
    draw::text(c.dc, fonts[SMALL], draw::TEXT, rect(w - px(74), h - high, px(66), high), DT_CENTER, &win::date(win::now()).1);
    if !win::starts_with_windows() {
        return;
    }
    let icon = draw::icon(px(24), draw::GREEN);
    DrawIconEx(c.dc, w - px(102), h - high / 2 - px(12), icon, px(24), px(24), 0, std::ptr::null_mut(), DI_NORMAL);
    DestroyIcon(icon);
    // Its new version, on its own
    if keep::updates() {
        let says = tr!("Up to date");
        let (wide, tall) = (draw::width(c.dc, fonts[BUTTON], says) + px(44), px(34));
        let at = rect(w - wide - px(12), h - high - tall - px(10), wide, tall);
        c.round(at, px(look.ctl()).min(tall / 2) as f32, Fill { colour: PANEL, top: 0.92, low: 0.92 });
        let side = px(20);
        let mark = rect(at.left + px(8), at.top + (tall - side) / 2, side, side);
        c.round(mark, side as f32 / 2.0, Fill::solid([0x5c, 0xc9, 0x78]));
        if let Some(mut small) = c.part(mark) {
            small.tick(px(1) as f32 * 1.8, PANEL);
            BitBlt(c.dc, mark.left, mark.top, side, side, small.dc, 0, 0, SRCCOPY);
        }
        draw::text(c.dc, fonts[BUTTON], draw::TEXT, RECT { left: mark.right + px(8), ..at }, DT_LEFT, says);
    }
}

/// A card for each group, as the site has it. Faded: it isn't sent
unsafe fn sent(c: &mut Canvas, look: &Look, px: Px, fonts: [HFONT; 6], [x, y, w, h]: [i32; 4]) {
    let cards = [(tr!("Now playing"), "DOOM Eternal"), (tr!("Today"), "2 h 45"), (tr!("Achievements"), "36 / 50"), (tr!("Friends' activity"), "Robin: 100%")];
    let (wide, high) = ((w - 10) / 2, (h - 10) / 2);
    for (i, (what, says)) in cards.into_iter().enumerate() {
        let on = keep::sends() && keep::group(i);
        let (left, top) = (x + (i as i32 % 2) * (wide + 10), y + (i as i32 / 2) * (high + 10));
        let r = rect(px(left), px(top), px(wide), px(high));
        let fade = |ink: Rgb| if on { colour(ink) } else { colour(std::array::from_fn(|k| (look.bg[k] as f32 * 0.68 + ink[k] as f32 * 0.32) as u8)) };
        if on {
            look.card(c, r, px);
        } else {
            c.ring(r, px(look.radius()) as f32, px(1) as f32, look.text, 0.12);
        }
        let dot = if on { look.green() } else { look.muted };
        c.round(rect(px(left + 14), px(top + 20), px(7), px(7)), px(4) as f32, if on { Fill::solid(dot) } else { Fill { colour: dot, top: 0.4, low: 0.4 } });
        draw::text(c.dc, fonts[SMALL], fade(look.muted), rect(px(left + 27), px(top + 14), px(wide - 34), px(18)), DT_LEFT, what);
        draw::text(c.dc, fonts[BOLD], fade(look.text), rect(px(left + 14), px(top + 38), px(wide - 24), px(24)), DT_LEFT, says);
        if i == 2 {
            let bar = |c: &mut Canvas, w: i32, ink: Rgb, much: f32| c.round(rect(px(left + 14), px(top + 68), px(w), px(5)), px(3) as f32, Fill { colour: ink, top: much, low: much });
            bar(c, wide - 28, look.text, 0.12);
            bar(c, (wide - 28) * 36 / 50, look.accent, if on { 1.0 } else { 0.25 });
        }
        let room = high - 98;
        if room >= 50 {
            drawn(c, look, px, i, [left + 14, top + 84, wide - 28, room], if on { 1.0 } else { 0.25 });
        }
    }
}

/// What a card's group looks like: the game, the week, what was unlocked, the friends
unsafe fn drawn(c: &mut Canvas, look: &Look, px: Px, group: usize, [x, y, w, h]: [i32; 4], much: f32) {
    let ink = |colour: Rgb, much: f32| Fill { colour, top: much, low: much };
    match group {
        0 => {
            let Some(mut art) = Canvas::new(px(w), px(h)) else { return };
            let all = rect(0, 0, art.w, art.h);
            game(&mut art, all);
            art.round(all, 0.0, ink(look.bg, 1.0 - much));
            corners(c, &art, [px(x), px(y)], px(8) as f32);
        }
        1 => {
            for (i, tall) in [35, 60, 20, 45, 80, 30, 100].into_iter().enumerate() {
                let (step, tall) = ((w + 6) / 7, h * tall / 100);
                let colour = if i == 6 { look.accent } else { look.text };
                c.round(rect(px(x + i as i32 * step), px(y + h - tall), px(step - 6), px(tall)), px(4) as f32, ink(colour, if i == 6 { much } else { 0.2 * much }));
            }
        }
        2 => {
            let side = (w - 18) / 4;
            for i in 0..4 * ((h + 6) / (side + 6)).min(2) {
                let r = rect(px(x + i % 4 * (side + 6)), px(y + i / 4 * (side + 6)), px(side), px(side));
                c.round(r, px(6) as f32, if i < 5 { ink(look.accent, much) } else { ink(look.text, 0.12 * much) });
            }
        }
        _ => {
            for (i, back) in [[0x5c, 0xc9, 0x78], [0x6f, 0xb1, 0xe0], [0xd8, 0x6a, 0x3c]].into_iter().take((h as usize + 8) / 32).enumerate() {
                let top = y + i as i32 * 32;
                c.round(rect(px(x), px(top), px(24), px(24)), px(6) as f32, ink(back, much));
                c.round(rect(px(x + 32), px(top + 5), px(76 - 14 * i as i32), px(5)), px(2) as f32, ink(look.text, 0.5 * much));
                c.round(rect(px(x + 32), px(top + 14), px(46 + 10 * i as i32), px(5)), px(2) as f32, ink(look.text, 0.2 * much));
            }
        }
    }
}

/// What a game that starts, then closes, brings
fn played(c: &mut Canvas, look: &Look, px: Px) {
    let (w, h) = (c.w, c.h);
    match keep::opens() {
        keep::Opens::Overlay => {
            let (x, y) = (w - px(122), px(12));
            c.round(rect(x, y, px(110), px(66)), px(8) as f32, Fill { colour: PANEL, top: 0.87, low: 0.87 });
            lines(c, px, [x + px(10), y + px(10)], &[52], WHITE);
            c.round(rect(x + px(10), y + px(20), px(90), px(3)), px(1) as f32, Fill { colour: WHITE, top: 0.2, low: 0.2 });
            c.round(rect(x + px(10), y + px(20), px(62), px(3)), px(1) as f32, Fill::solid([0x5c, 0xc9, 0x78]));
            c.round(rect(x + px(10), y + px(32), px(22), px(22)), px(4) as f32, Fill::solid(look.accent));
            lines(c, px, [x + px(38), y + px(35)], &[56, 40], WHITE);
        }
        keep::Opens::Browser => {
            let (x, y, wide, high) = (px(16), px(14), px(212), px(132));
            c.round(rect(x, y, wide, high), px(8) as f32, Fill::solid([0x1f, 0x24, 0x37]));
            c.round(rect(x + px(8), y + px(7), wide - px(16), px(10)), px(5) as f32, Fill { colour: WHITE, top: 0.14, low: 0.14 });
            for i in 0..3 {
                let top = y + px(28) + i * px(33);
                c.round(rect(x + px(10), top, wide - px(20), px(27)), px(5) as f32, Fill { colour: WHITE, top: 0.07, low: 0.07 });
                c.round(rect(x + px(15), top + px(5), px(17), px(17)), px(4) as f32, Fill::solid(if i == 0 { look.accent } else { [0x5a, 0x63, 0x80] }));
                lines(c, px, [x + px(40), top + px(7)], &[90 - i * 18, 126 - i * 22], WHITE);
            }
        }
        keep::Opens::Nothing => {}
    }
    if keep::recaps() {
        let (x, y) = (w - px(122), h - px(100));
        c.round(rect(x, y, px(110), px(90)), px(8) as f32, Fill::solid(PANEL));
        c.round(rect(x, y, px(110), px(90)), px(8) as f32, Fill { colour: look.accent, top: 0.18, low: 0.0 });
        lines(c, px, [x + px(10), y + px(11)], &[64, 38], WHITE);
        for i in 0..3 {
            c.round(rect(x + px(10) + i * px(31), y + px(34), px(26), px(26)), px(5) as f32, Fill::solid(look.accent));
        }
        c.round(rect(x + px(10), y + px(69), px(90), px(12)), px(4) as f32, Fill { colour: WHITE, top: 0.16, low: 0.16 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_back_only_with_something_new() {
        assert_eq!(unseen(0), [0, 1, 2, 3]);
        let newest = SCREENS.iter().flat_map(|s| s.iter()).map(|r| r.1).max().unwrap();
        assert!(unseen(newest).is_empty());
    }

    #[test]
    fn fits_the_window() {
        for s in SCREENS {
            assert!(s.iter().all(|r| find(r.0).is_some()));
            let high: i32 = s.iter().filter_map(|r| find(r.0)).map(Row::high).sum();
            assert!(HEIGHT_SETUP - 56 - 22 - 58 - high >= 180, "{high}");
        }
    }
}
