// The settings page of the window (tray.rs draws it): every setting that is also in our icon's menu. To add one: a number and
// what it does in tray.rs chosen(), and a line here.
use crate::tray::*;
use crate::keep::{self, Kind};
use crate::win;

pub enum What {
    Switch(fn() -> bool),
    /// Opens a list: the number of each choice and its name, and which one it's on. None: nothing to show
    List(&'static [(usize, &'static str)], fn() -> Option<usize>),
    /// Opens something else, and says this
    Open(fn() -> String),
}
pub struct Row {
    /// Its number. A list has one of its own, not used in chosen()
    pub id: usize,
    pub tab: usize,
    pub label: &'static str,
    /// Under it: what it gives. All rows of a tab have one, or none
    pub note: &'static str,
    pub what: What,
}
pub const TABS: [&str; 4] = ["General", "Data", "Games", "Overlay"];
pub const DATA: usize = 1;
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
/// At most 9 in a tab, 8 with notes
pub const ROWS: [Row; 19] = [
    row(STARTS, 0, "Start with Windows", Switch(win::starts_with_windows)),
    row(UPDATES, 0, "Update by itself", Switch(keep::updates)),
    row(LISTS, 0, "Unpair this PC", List(&[(UNPAIR, "Yes, unpair this PC")], || None)),
    data(SENDS, "Send data", "The switch for everything below", keep::sends),
    kind(Kind::Game, "The game you're playing", "So the site and the overlay follow it", || keep::kind(Kind::Game)),
    kind(Kind::Playtime, "Playtime", "Your hours in each game, right after you play", || keep::kind(Kind::Playtime)),
    kind(Kind::Unlocks, "Achievements", "Your unlocks show right away", || keep::kind(Kind::Unlocks)),
    kind(Kind::Sessions, "Play sessions", "When you started and stopped, and the recap", || keep::kind(Kind::Sessions)),
    kind(Kind::Times, "Time really in the game", "Makes your pace and the time left more exact", || keep::kind(Kind::Times)),
    kind(Kind::Facts, "Facts about your games", "Steam Deck, controllers, tags of games gone from the store", || keep::kind(Kind::Facts)),
    kind(Kind::Friends, "Friends' activity", "What they did on Steam, only in your own Feed", || keep::kind(Kind::Friends)),
    row(STARTING_ROW, 2, "When a game starts", List(&STARTING, || keep::OPENS.iter().position(|o| o.0 == keep::opens()).map(|i| OPENS + i))), // one with a guide
    row(RECAPS, 2, "Recap when a game closes", Switch(keep::recaps)),
    row(OVERLAY_BARE, 3, "Straight on the game, no window", Switch(|| keep::overlay().bare)),
    row(OVERLAY_THROUGH, 3, "Let clicks through to the game", Switch(|| keep::overlay().through || keep::overlay().bare)),
    row(OVERLAY_SOUND, 3, "Sound when you unlock something", Switch(|| !keep::overlay().quiet)),
    row(OVERLAY_BIG, 3, "Show unlocks big", Switch(|| !keep::overlay().small)),
    row(LISTS + 2, 3, "Size", List(&SIZES, || keep::SIZES.iter().position(|s| s.0 == keep::overlay().size).map(|i| OVERLAY_SIZE + i))),
    row(OVERLAY_KEYS, 3, "Shortcuts", Open(|| "Change".into())),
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
const SIZES: [(usize, &str); keep::SIZES.len()] = choices!(OVERLAY_SIZE, keep::SIZES);
const STARTING: [(usize, &str); keep::OPENS.len()] = choices!(OPENS, keep::OPENS);

pub fn find(id: usize) -> Option<&'static Row> {
    static ALL: [Row; ROWS.len()] = ROWS;
    ALL.iter().find(|r| r.id == id)
}
/// Does it do something now? Unpaired, only what is about this PC; straight on the game, clicks always go through
pub fn works(id: usize, paired: bool) -> bool {
    match id {
        RECAPS => paired && keep::sends() && keep::kind(Kind::Sessions),
        STARTING_ROW => paired && keep::sends() && keep::kind(Kind::Game),
        _ if id == KINDS + Kind::Times as usize => paired && keep::sends() && keep::kind(Kind::Sessions),
        _ if (KINDS..KINDS + keep::KINDS.len()).contains(&id) => paired && keep::sends(),
        SENDS | LISTS.. => paired,
        OVERLAY_THROUGH => !keep::overlay().bare,
        _ => true,
    }
}
impl Row {
    /// What it's on, in words. A switch shows it itself
    pub fn value(&self) -> String {
        match &self.what {
            Switch(_) => String::new(),
            List(all, on) => on().and_then(|on| all.iter().find(|c| c.0 == on)).map_or(String::new(), |c| c.1.into()),
            Open(says) => says(),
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
        assert!((0..TABS.len()).all(|t| (1..=9).contains(&ROWS.iter().filter(|r| r.tab == t).count())));
        assert!(ROWS.iter().all(|r| r.note.is_empty() == (r.tab != DATA)) && ROWS.iter().filter(|r| r.tab == DATA).count() <= 8);
    }
}
