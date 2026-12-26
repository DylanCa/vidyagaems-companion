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
    /// Under it, when the label doesn't say it all. Of three side by side: what the window says instead
    pub note: &'static str,
    pub what: What,
}
pub const TABS: [&str; 4] = ["General", "Data", "Games", "Overlay"];
/// Where each one ends in the window: some have a line or a button under it
pub fn end(tab: usize) -> i32 {
    HEIGHT - [50, 64, 14, 36][tab]
}
pub const DATA: usize = 1;
pub const OVERLAY: usize = 3;
const fn row(id: usize, tab: usize, label: &'static str, what: What) -> Row {
    Row { id, tab, label, note: "", what }
}
use What::*;
/// As many in a tab as fit (the test says)
pub const ROWS: [Row; 21] = [
    row(STARTS, 0, "Start with Windows", Switch(win::starts_with_windows)),
    row(LISTS, 0, "Language", Choice(&LANGS, || keep::LANGUAGES.iter().position(|l| l.0 == keep::lang().unwrap_or_default()).map(|i| LANGUAGES + i))),
    row(UPDATES, 0, "Automatic, silent updates", Switch(keep::updates)),
    Row { note: "My PCs", ..row(MANAGE, 0, "Manage PCs on the site", Link) },
    row(CODE_AT, 0, "Source code", Link),
    row(UNPAIR, 0, "Unpair this PC", Press(|| if unpairing() { tr!("Sure? Click again") } else { tr!("Unpair") }.into())),
    row(DATA_ROW, DATA, "Send all public data", Choice(&SENDING, || Some(SENDS + keep::data() as usize))),
    row(GROUPS, DATA, "Currently playing game", Switch(|| keep::group(0))),
    row(GROUPS + 1, DATA, "Playtime and play sessions", Switch(|| keep::group(1))),
    Row { note: "And what Steam says of your games", ..row(GROUPS + 2, DATA, "Achievements", Switch(|| keep::group(2))) },
    Row { note: "Only for your personal feed", ..row(GROUPS + 3, DATA, "Friends' activity", Switch(|| keep::group(3))) },
    row(STARTING_ROW, 2, "Show overlay", Choice(&STARTING, || keep::OPENS.iter().position(|o| *o == keep::opens()).map(|i| OPENS + i))),
    row(RECAPS, 2, "Recap when a game closes", Switch(keep::recaps)),
    row(OVERLAY_BARE, OVERLAY, "See-through overlay", Switch(|| keep::overlay().bare)),
    row(OVERLAY_THROUGH, OVERLAY, "Don't capture clicks on overlay", Switch(|| keep::overlay().through)),
    row(OVERLAY_SOUND, OVERLAY, "Sounds", Switch(|| !keep::overlay().quiet)),
    row(OVERLAY_BIG, OVERLAY, "Big unlocks", Switch(|| !keep::overlay().small)),
    row(SIZE_ROW, OVERLAY, "Size", Choice(&SIZES, || keep::SIZES.iter().position(|s| s.0 == keep::overlay().size).map(|i| OVERLAY_SIZE + i))),
    Row { note: "Show or hide", ..row(KEYS + keys::SHOW, OVERLAY, "Show or hide it", Press(|| keys::says(keys::SHOW))) },
    Row { note: "Step done", ..row(KEYS + keys::DONE, OVERLAY, "Mark the step as done", Press(|| keys::says(keys::DONE))) },
    Row { note: "Skip step", ..row(KEYS + keys::SKIP, OVERLAY, "Skip the step", Press(|| keys::says(keys::SKIP))) },
];
pub const STARTING_ROW: usize = LISTS + 1;
pub const SIZE_ROW: usize = LISTS + 2;
pub const DATA_ROW: usize = LISTS + 3;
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
static STARTING: [(usize, &str); keep::OPENS.len()] = [(OPENS + 1, "On"), (OPENS + 2, "Open guide"), (OPENS, "Off")];
/// In the order of keep::Data
static SENDING: [(usize, &str); 3] = [(SENDS, "On"), (SENDS + 1, "Let me pick"), (SENDS + 2, "Off")];

static LANGS: [(usize, &str); keep::LANGUAGES.len()] = choices!(LANGUAGES, keep::LANGUAGES);

/// Every choice of every row: a button each
pub const CHOICES: usize = SIZES.len() + STARTING.len() + SENDING.len() + LANGS.len();
pub fn choices() -> impl Iterator<Item = &'static (usize, &'static str)> {
    STARTING.iter().chain(&SIZES).chain(&SENDING).chain(&LANGS)
}
pub fn find(id: usize) -> Option<&'static Row> {
    static ALL: [Row; ROWS.len()] = ROWS;
    ALL.iter().find(|r| r.id == id)
}
/// Is it there at all?
pub fn shown(id: usize) -> bool {
    match id {
        LISTS => keep::languages(),
        _ if (GROUPS..GROUPS + keep::GROUPS.len()).contains(&id) => keep::data() == keep::Data::Picked,
        _ => true,
    }
}
/// Does it do something now?
pub fn works(id: usize, paired: bool) -> bool {
    match id {
        STARTING_ROW => keep::sends() && keep::kind(Kind::Game),
        UNPAIR => paired,
        _ => true,
    }
}
impl Row {
    pub fn label(&self) -> &'static str {
        lang::of(self.label)
    }
    /// Which of three side by side
    pub fn third(&self) -> Option<i32> {
        [[MANAGE, CODE_AT, UNPAIR], [KEYS, KEYS + 1, KEYS + 2]].iter().find_map(|t| t.iter().position(|id| *id == self.id)).map(|i| i as i32)
    }
    /// Before the screen's scale. Three side by side: the first one's
    pub fn high(&self) -> i32 {
        match self.what {
            _ if self.third().is_some_and(|i| i > 0) => 0,
            Press(_) => 66,
            Link => 46,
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
        for t in 0..TABS.len() {
            let rows: Vec<&Row> = ROWS.iter().filter(|r| r.tab == t).collect();
            assert!(crate::setup::picture(&rows, end(t))[3] >= 150, "{}", TABS[t]);
        }
    }
}
