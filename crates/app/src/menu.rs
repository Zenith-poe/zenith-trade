//! What the quick menu remembers from one show to the next, in `%APPDATA%\Zenith Trade\menu.json`:
//! whether the saved searches are open under it, where the player dragged it, and the group of
//! searches last looked at in each game. And the saved searches as the menu lists them: the
//! groups, the searches of the one that is picked, and what is being added.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Value, json};
use zenith_core::Game;

use crate::hotkeys::Hotkeys;
use crate::stashsearch::{FIRST_GROUPS, MOST_GROUPS, MOST_SEARCHES, Search, group_name};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Memory {
    /// The saved searches stay open until the player closes them.
    pub open: bool,
    /// How far the menu was dragged from its place at the top of the game, in physical pixels.
    pub moved: (i32, i32),
    /// The group last picked in each game: empty for all of them, `None` before any pick.
    pub group: [Option<String>; 2],
}

impl Memory {
    pub fn to_json(&self) -> String {
        let group = |game: Game| json!(self.group[game.index()]);
        serde_json::to_string_pretty(&json!({ "open": self.open, "moved": [self.moved.0, self.moved.1], "group_poe1": group(Game::Poe1), "group_poe2": group(Game::Poe2) })).unwrap_or_default()
    }

    /// Reads the file's text; a part that cannot be read has its built-in value.
    pub fn from_json(text: &str) -> Self {
        let file: Value = serde_json::from_str(text).unwrap_or_default();
        let moved = |at: usize| file["moved"][at].as_i64().and_then(|n| i32::try_from(n).ok()).unwrap_or(0);
        let group = |key: &str| file[key].as_str().map(str::to_owned);
        Self { open: file["open"].as_bool().unwrap_or(false), moved: (moved(0), moved(1)), group: [group("group_poe1"), group("group_poe2")] }
    }

    fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, self.to_json())?;
        std::fs::rename(&temp, path)
    }
}

static MEMORY: Mutex<Option<Memory>> = Mutex::new(None);

fn file() -> PathBuf {
    crate::config::data_dir().join("menu.json")
}

pub fn memory() -> Memory {
    let mut slot = MEMORY.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    slot.get_or_insert_with(|| std::fs::read_to_string(file()).map(|text| Memory::from_json(&text)).unwrap_or_default()).clone()
}

/// Changes what is remembered and keeps it.
pub fn remember(change: impl FnOnce(&mut Memory)) {
    let mut now = memory();
    change(&mut now);
    let mut slot = MEMORY.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if slot.as_ref() == Some(&now) {
        return;
    }
    if let Err(error) = now.save(&file()) {
        log!("quick menu: what it remembers cannot be written: {error}");
    }
    *slot = Some(now);
}

/// What the player is adding from the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adding {
    Search,
    Group,
}

/// The saved searches as the menu lists them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Board {
    /// The groups; "All" comes before them and is no group.
    pub groups: Vec<String>,
    /// The group picked: its place in `groups`, or `None` for all.
    pub picked: Option<usize>,
    /// The searches of that group: the place in the player's list and the title.
    pub rows: Vec<(usize, String)>,
    pub adding: Option<Adding>,
}

/// The group the menu opens on in `game`: the one picked last there, else the game's own when it
/// holds something, else all.
fn opening_group(keys: &Hotkeys, game: Game, remembered: Option<&str>) -> String {
    match remembered {
        Some(name) => name.to_owned(),
        None => {
            let own = FIRST_GROUPS[game.index()];
            if keys.searches.iter().any(|search| search.group == own) { own.to_owned() } else { String::new() }
        }
    }
}

impl Board {
    pub fn new(keys: &Hotkeys, group: &str) -> Self {
        let picked = keys.search_groups.iter().position(|name| name == group);
        let rows = keys
            .searches
            .iter()
            .enumerate()
            .filter(|(_, search)| picked.is_none() || search.group == group)
            .map(|(at, search)| (at, search.title().to_owned()))
            .collect();
        Self { groups: keys.search_groups.clone(), picked, rows, adding: None }
    }

    /// As the player left it in `game`.
    pub fn open(keys: &Hotkeys, game: Game) -> Self {
        Self::new(keys, &opening_group(keys, game, memory().group[game.index()].as_deref()))
    }

    /// The name of the group picked, or empty for all.
    pub fn group(&self) -> &str {
        self.picked.and_then(|at| self.groups.get(at)).map_or("", String::as_str)
    }
}

/// `keys` with one more search, in `group`; `None` when the text is nothing to search for or the
/// list is full.
pub fn with_search(keys: &Hotkeys, name: &str, text: &str, group: &str) -> Option<Hotkeys> {
    let text = text.trim();
    if !crate::keys::is_command_text(text) || keys.searches.len() >= MOST_SEARCHES {
        return None;
    }
    let mut keys = keys.clone();
    keys.searches.push(Search { name: name.trim().to_owned(), text: text.to_owned(), keys: None, group: group.to_owned() });
    Some(keys)
}

/// `keys` with one more group; `None` when it has no name, is there already or is one too many.
pub fn with_group(keys: &Hotkeys, name: &str) -> Option<(Hotkeys, String)> {
    let name = group_name(name)?;
    if keys.search_groups.contains(&name) || keys.search_groups.len() >= MOST_GROUPS {
        return None;
    }
    let mut keys = keys.clone();
    keys.search_groups.push(name.clone());
    Some((keys, name))
}
