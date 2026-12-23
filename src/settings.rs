// The settings page of the window (tray.rs draws it): every setting there is. To add one: a number and
// what it does in tray.rs chosen(), and a line here.
use crate::lang::{self, tr};
use crate::tray::*;
use crate::keep::{self, Kind};
use crate::{keys, win};

pub enum What {
    Switch(fn() -> bool),
    /// One of these, side by side under the label: the number of each and its name, and which one it's on
    Choice(&'static [(usize, &'static str)], fn() -> Option<usize>),
    /// A button that says this
    Press(fn() -> String),
    /// Opens a page of the site
    Link,
}
pub struct Row {
    /// Its number. A choice has one of its own, not used in chosen()
    pub id: usize,
    pub tab: usize,
    pub label: &'static str,
    /// Under it: what it gives. All rows of a tab have one, or none
    pub note: &'static str,
    pub what: What,
}
pub const TABS: [&str; 4] = ["General", "Data", "Games", "Overlay"];
pub const DATA: usize = 1;
pub const OVERLAY: usize = 3;
const fn row(id: usize, tab: usize, label: &'static str, what: What) -> Row {
    Row { id, tab, label, note: "", what }
}
const fn data(id: usize, label: &'static str, note: &'static str, on: fn() -> bool) -> Row {
    Row { id, tab: DATA, label, note, what: Switch(on) }
}
const fn kind(k: Kind, label: &'static str, note: &'static str, on: fn() -> bool) -> Row {
    data(KINDS + k as usize, label, note, on)
}
use What::*;
/// As many in a tab as fit (the test says)
pub const ROWS: [Row; 24] = [
    row(STARTS, 0, "Start with Windows", Switch(win::starts_with_windows)),
    row(LISTS, 0, "Language", Choice(&LANGS, || keep::LANGUAGES.iter().position(|l| l.0 == keep::lang().unwrap_or_default()).map(|i| LANGUAGES + i))),
    row(UPDATES, 0, "Update by itself", Switch(keep::updates)),
    row(MANAGE, 0, "Manage PCs on the site", Link),
    row(CODE_AT, 0, "Source code", Link),
    row(UNPAIR, 0, "Unpair this PC", Press(|| if unpairing() { tr!("Sure? Click again") } else { tr!("Unpair") }.into())),
    data(SENDS, "Send data", "The switch for everything below", keep::sends),
    kind(Kind::Game, "The game you're playing", "For the site and the overlay", || keep::kind(Kind::Game)),
    kind(Kind::Playtime, "Playtime", "Your hours, right after you play", || keep::kind(Kind::Playtime)),
    kind(Kind::Unlocks, "Achievements", "Your unlocks show right away", || keep::kind(Kind::Unlocks)),
    kind(Kind::Sessions, "Play sessions", "When you played, and the recap", || keep::kind(Kind::Sessions)),
    kind(Kind::Times, "Time really in the game", "For a more exact time left", || keep::kind(Kind::Times)),
    kind(Kind::Facts, "Facts about your games", "Also helps others, without your name", || keep::kind(Kind::Facts)),
    kind(Kind::Friends, "Friends' activity", "What they did, only in your Feed", || keep::kind(Kind::Friends)),
    row(STARTING_ROW, 2, "When a game with a guide starts", Choice(&STARTING, || keep::OPENS.iter().position(|o| o.0 == keep::opens()).map(|i| OPENS + i))),
    row(RECAPS, 2, "Recap when a game closes", Switch(keep::recaps)),
    row(OVERLAY_BARE, 3, "Straight on the game, no window", Switch(|| keep::overlay().bare)),
    row(OVERLAY_THROUGH, 3, "Let clicks through to the game", Switch(|| keep::overlay().through || keep::overlay().bare)),
    row(OVERLAY_SOUND, 3, "Sound when you unlock something", Switch(|| !keep::overlay().quiet)),
    row(OVERLAY_BIG, 3, "Show unlocks big", Switch(|| !keep::overlay().small)),
    row(LISTS + 2, 3, "Size", Choice(&SIZES, || keep::SIZES.iter().position(|s| s.0 == keep::overlay().size).map(|i| OVERLAY_SIZE + i))),
    row(KEYS + keys::SHOW, 3, "Show or hide it", Press(|| keys::says(keys::SHOW))),
    row(KEYS + keys::DONE, 3, "Mark the step as done", Press(|| keys::says(keys::DONE))),
    row(KEYS + keys::SKIP, 3, "Skip the step", Press(|| keys::says(keys::SKIP))),
];
const STARTING_ROW: usize = LISTS + 1;
/// The number of each choice in tray.rs, and its name, from its list in keep.rs
macro_rules! choices {
    ($first:expr, $all:expr) => {{
        let mut out = [(0, ""); $all.len()];
        let mut i = 0;
        while i < out.len() {
            out[i] = ($first + i, $all[i].1);
            i += 1;
        }
        out
    }};
}
static SIZES: [(usize, &str); keep::SIZES.len()] = choices!(OVERLAY_SIZE, keep::SIZES);
static STARTING: [(usize, &str); keep::OPENS.len()] = choices!(OPENS, keep::OPENS);

static LANGS: [(usize, &str); keep::LANGUAGES.len()] = choices!(LANGUAGES, keep::LANGUAGES);

/// Every choice of every row: a button each
pub const CHOICES: usize = SIZES.len() + STARTING.len() + LANGS.len();
pub fn choices() -> impl Iterator<Item = &'static (usize, &'static str)> {
    STARTING.iter().chain(&SIZES).chain(&LANGS)
}
pub fn find(id: usize) -> Option<&'static Row> {
    static ALL: [Row; ROWS.len()] = ROWS;
    ALL.iter().find(|r| r.id == id)
}
/// Is it there at all?
pub fn shown(id: usize) -> bool {
    id != LISTS || keep::languages()
}
/// Does it do something now? Straight on the game, clicks always go through
pub fn works(id: usize, paired: bool) -> bool {
    match id {
        STARTING_ROW => keep::sends() && keep::kind(Kind::Game),
        _ if id == KINDS + Kind::Times as usize => keep::sends() && keep::kind(Kind::Sessions),
        _ if (KINDS..KINDS + keep::KINDS.len()).contains(&id) => keep::sends(),
        UNPAIR => paired,
        OVERLAY_THROUGH => !keep::overlay().bare,
        _ => true,
    }
}
impl Row {
    pub fn label(&self) -> &'static str {
        lang::of(self.label)
    }
    /// Before the screen's scale
    pub fn high(&self) -> i32 {
        match self.what {
            Choice(..) => 74,
            _ if !self.note.is_empty() => 44,
            _ => 38,
        }
    }
    /// What it's on, in words
    pub fn value(&self) -> String {
        match &self.what {
            Switch(on) => if on() { tr!("on") } else { tr!("off") }.into(),
            Link => String::new(),
            Choice(all, on) => on().and_then(|on| all.iter().find(|c| c.0 == on)).map_or(String::new(), |c| lang::of(c.1).into()),
            Press(says) => says(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_the_page() {
        for (i, r) in ROWS.iter().enumerate() {
            assert!(r.tab < TABS.len() && ROWS[..i].iter().all(|o| o.id != r.id), "{}", r.label);
        }
        assert!((0..TABS.len()).all(|t| (1..=360).contains(&ROWS.iter().filter(|r| r.tab == t).map(Row::high).sum())));
        assert!(ROWS.iter().all(|r| r.note.is_empty() == (r.tab != DATA)));
    }
}
