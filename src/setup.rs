// The setup: a few screens with the settings of settings.rs that matter, each with a picture of what they do. tray.rs shows it before
// anything else, and again, only its screens with something new, when a setting to opt in or out of is added: give that one the next number.
// The tabs of the settings page have the same pictures, in the same order.
use crate::draw::{self, rect, Canvas, Fill};
use crate::icons;
use crate::lang::tr;
use crate::look::Look;
use crate::parts::{self, corners, faint, framed, game, lines, Fonts, Px, PANEL, WHITE};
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

/// Where the picture is, before the screen's scale: it takes the room its rows leave, down to `end`
pub fn picture(rows: &[&Row], end: i32) -> [i32; 4] {
    [14, 58, 352, end - 58 - 22 - rows.iter().map(|r| r.high()).sum::<i32>()]
}
pub unsafe fn paint(c: &mut Canvas, look: &Look, px: Px, fonts: Fonts, screen: usize, at: [i32; 4]) {
    if screen == 1 {
        return sent(c, look, px, fonts, at);
    }
    framed(c, look, px, at, |s| {
        game(s);
        match screen {
            0 => taskbar(s, look, px, fonts),
            2 => played(s, look, px),
            _ => overlay::sample(s, px(96), px(10)),
        }
    });
}
/// Where the code is in the next picture: in a window of its own, for screen readers
pub const CODE_AT: [i32; 4] = [72, 214, 236, 52];
/// The site, that asks if it's the same code, and the same name and avatar when it knows who is there
pub unsafe fn pairing(c: &mut Canvas, look: &Look, px: Px, fonts: Fonts, who: Option<(&str, &std::path::Path)>) {
    framed(c, look, px, [14, 58, 352, 356], |s| {
        game(s);
        let (x, y, w, h) = (px(26), px(30), s.w - px(52), s.h - px(30));
        s.round(rect(x, y, w, h + px(20)), px(10) as f32, Fill::solid(look.bg));
        for i in 0..3 {
            s.round(rect(x + px(12) + i * px(12), y + px(11), px(6), px(6)), px(3) as f32, faint(look.text, 0.3));
        }
        s.round(rect(x + px(56), y + px(7), w - px(68), px(14)), px(7) as f32, faint(look.text, 0.1));
        for i in 0..9 {
            let (wide, high) = ((w - px(36)) / 3, px(90));
            s.round(rect(x + px(12) + i % 3 * (wide + px(6)), y + px(34) + i / 3 * (high + px(6)), wide, high), px(6) as f32, faint(look.text, 0.05));
        }
        let ask = rect(px(46), px(88), px(260), px(190));
        let round = px(look.radius()) as f32;
        s.round(ask, round, Fill::solid(look.surface));
        s.ring(ask, round, px(1) as f32, look.text, 0.16);
        let ink = draw::colour(look.text);
        if let Some((name, avatar)) = who {
            let wide = draw::width(s.dc, fonts[BOLD], name).min(px(180));
            let left = ask.left + (px(260) - wide - px(46)) / 2;
            let seen = s.picture(rect(left, px(102), px(36), px(36)), px(look.ctl()) as f32, avatar);
            draw::text(s.dc, fonts[BOLD], ink, rect(left + if seen { px(46) } else { px(23) }, px(102), wide + px(2), px(36)), DT_LEFT, name);
        } else {
            parts::icon(s, rect(ask.left + px(108), px(98), px(44), px(44)), &icons::WINDOW, look.accent);
        }
        for (i, says, back, ink) in [(0, tr!("No"), faint(look.text, 0.1), look.muted), (1, tr!("Yes"), Fill::solid(look.accent), look.on_accent())] {
            let r = rect(ask.left + px(14) + i * px(121), ask.bottom - px(50), px(111), px(36));
            s.round(r, px(look.ctl()) as f32, back);
            draw::text(s.dc, fonts[BUTTON], draw::colour(ink), r, DT_CENTER, says);
        }
    });
}
/// The desktop, with our icon beside the clock
unsafe fn taskbar(c: &mut Canvas, look: &Look, px: Px, fonts: Fonts) {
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
unsafe fn sent(c: &mut Canvas, look: &Look, px: Px, fonts: Fonts, [x, y, w, h]: [i32; 4]) {
    let cards = [(tr!("Now playing"), "DOOM Eternal"), (tr!("Today"), "2 h 45"), (tr!("Achievements"), "36 / 50"), (tr!("Friends' activity"), "Robin: 100%")];
    let (wide, high) = ((w - 10) / 2, (h - 10) / 2);
    for (i, (what, says)) in cards.into_iter().enumerate() {
        let on = keep::sends() && keep::group(i);
        let (left, top) = (x + (i as i32 % 2) * (wide + 10), y + (i as i32 / 2) * (high + 10));
        parts::says(c, look, px, fonts, [left, top, wide, high], look.green(), on, what, says);
        if i == 2 {
            parts::bar(c, px, [left + 14, top + 68, wide - 28], 0.72, faint(look.text, 0.12), faint(look.accent, if on { 1.0 } else { 0.25 }));
        }
        let room = high - 98;
        if room >= 50 {
            drawn(c, look, px, i, [left + 14, top + 84, wide - 28, room], if on { 1.0 } else { 0.25 });
        }
    }
}

/// What a card's group looks like: the game, the week, what was unlocked, the friends
unsafe fn drawn(c: &mut Canvas, look: &Look, px: Px, group: usize, [x, y, w, h]: [i32; 4], much: f32) {
    match group {
        0 => {
            let Some(mut art) = Canvas::new(px(w), px(h)) else { return };
            game(&mut art);
            art.round(rect(0, 0, art.w, art.h), 0.0, faint(look.bg, 1.0 - much));
            corners(c, &art, [px(x), px(y)], px(8) as f32);
        }
        1 => parts::week(c, look, px, [x, y, w, h], [0.35, 0.6, 0.2, 0.45, 0.8, 0.3, 1.0], much),
        2 => {
            let side = (w - 18) / 4;
            parts::squares(c, look, px, [x, y, side], [4, ((h + 6) / (side + 6)).min(2)], 5, much);
        }
        _ => {
            for (i, back) in [[0x5c, 0xc9, 0x78], [0x6f, 0xb1, 0xe0], [0xd8, 0x6a, 0x3c]].into_iter().take((h as usize + 8) / 32).enumerate() {
                let top = y + i as i32 * 32;
                c.round(rect(px(x), px(top), px(24), px(24)), px(6) as f32, faint(back, much));
                c.round(rect(px(x + 32), px(top + 5), px(76 - 14 * i as i32), px(5)), px(2) as f32, faint(look.text, 0.5 * much));
                c.round(rect(px(x + 32), px(top + 14), px(46 + 10 * i as i32), px(5)), px(2) as f32, faint(look.text, 0.2 * much));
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
            assert!(HEIGHT - 56 - 22 - 58 - high >= 180, "{high}");
        }
    }
}
