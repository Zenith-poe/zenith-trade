//! The socketable the rune picker offers first for each item class: the one the player starred,
//! else Greater Iron Rune for weapons and armour. Kept in `rune-picks.json` in the data folder:
//! the item class and the socketable's name, so the file survives a reordered rune list.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// What is offered when nothing is starred.
const DEFAULT: &str = "Greater Iron Rune";

/// `%APPDATA%\Zenith Trade\rune-picks.json`.
fn file() -> PathBuf {
    crate::config::data_dir().join("rune-picks.json")
}

/// The picks, loaded on first use: class to socketable name.
static STORE: Mutex<Option<BTreeMap<String, String>>> = Mutex::new(None);

/// Reads the picks of the file; a file that is missing or cannot be read holds none.
fn read(path: &std::path::Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// Writes the picks whole through a temporary file beside it, so that it is never half written.
fn write(path: &std::path::Path, picks: &BTreeMap<String, String>) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let temp = path.with_extension("json.tmp");
    if let Ok(text) = serde_json::to_string_pretty(picks)
        && std::fs::write(&temp, text).is_ok()
    {
        let _ = std::fs::rename(&temp, path);
    }
}

fn with_store<T>(use_it: impl FnOnce(&mut BTreeMap<String, String>) -> T) -> T {
    let mut slot = STORE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    use_it(slot.get_or_insert_with(|| read(&file())))
}

/// The index in `zenith_data::runes()` of the socketable of this name.
fn index_of(name: &str) -> Option<usize> {
    zenith_data::runes().iter().position(|rune| rune.name == name)
}

/// The socketable, by its index in `zenith_data::runes()`, offered first for items of `class`.
pub fn offered(class: &str) -> Option<usize> {
    favourite(class).or_else(|| index_of(DEFAULT).filter(|&at| zenith_data::runes()[at].effect_for(class).is_some()))
}

/// The socketable the player starred for items of `class`.
pub fn favourite(class: &str) -> Option<usize> {
    with_store(|picks| picks.get(class).and_then(|name| index_of(name)))
}

/// Stars this socketable for items of `class`, and saves it.
pub fn set_favourite(class: &str, rune: usize) {
    let Some(def) = zenith_data::runes().get(rune) else { return };
    with_store(|picks| {
        picks.insert(class.to_owned(), def.name.clone());
        write(&file(), picks);
    });
}

/// Every starred socketable: the item class and the socketable's name, sorted by class.
pub fn all() -> Vec<(String, String)> {
    with_store(|picks| picks.iter().map(|(class, name)| (class.clone(), name.clone())).collect())
}

/// Forgets the star of `class`, and saves it.
pub fn clear(class: &str) {
    with_store(|picks| {
        if picks.remove(class).is_some() {
            write(&file(), picks);
        }
    });
}
