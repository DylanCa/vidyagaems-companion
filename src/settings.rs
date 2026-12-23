// The settings page of the window (tray.rs draws it): every setting that is also in our icon's menu. To add one: a number and
// what it does in tray.rs chosen(), and a line here.
use crate::tray::*;
use crate::{keep, win};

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
    pub what: What,
}
pub const TABS: [&str; 3] = ["General", "Games", "Overlay"];
const fn row(id: usize, tab: usize, label: &'static str, what: What) -> Row {
    Row { id, tab, label, what }
}
use What::*;
/// At most 9 in a tab
pub const ROWS: [Row; 13] = [
    row(SENDS, 0, "Send data", Switch(keep::sends)),
    row(FRIENDS, 0, "Send friends' activity", Switch(keep::friends)),
    row(STARTS, 0, "Start with Windows", Switch(win::starts_with_windows)),
    row(UPDATES, 0, "Update by itself", Switch(keep::updates)),
    row(LISTS, 0, "Unpair this PC", List(&[(UNPAIR, "Yes, unpair this PC")], || None)),
    row(LISTS + 1, 1, "When a game starts", List(&STARTING, || keep::OPENS.iter().position(|o| o.0 == keep::opens()).map(|i| OPENS + i))), // one with a guide
    row(RECAPS, 1, "Recap when a game closes", Switch(keep::recaps)),
    row(OVERLAY_BARE, 2, "Straight on the game, no window", Switch(|| keep::overlay().bare)),
    row(OVERLAY_THROUGH, 2, "Let clicks through to the game", Switch(|| keep::overlay().through || keep::overlay().bare)),
    row(OVERLAY_SOUND, 2, "Sound when you unlock something", Switch(|| !keep::overlay().quiet)),
    row(OVERLAY_BIG, 2, "Show unlocks big", Switch(|| !keep::overlay().small)),
    row(LISTS + 2, 2, "Size", List(&SIZES, || keep::SIZES.iter().position(|s| s.0 == keep::overlay().size).map(|i| OVERLAY_SIZE + i))),
    row(OVERLAY_KEYS, 2, "Shortcuts", Open(|| "Change".into())),
];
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
        SENDS | FRIENDS | RECAPS | LISTS.. => paired,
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
    }
}
