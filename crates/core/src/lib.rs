//! Item text to structured item, its mods matched to trade stats, and the estimate. No
//! network, no interface.

pub mod estimate;
pub mod game;
pub mod item;
pub mod maps;
pub mod matching;
pub mod mods;
pub mod origin;
pub mod props;
pub mod pseudo;
pub mod rune_props;
pub mod runes;

pub use estimate::{Estimate, estimate, suspicious};
pub use game::Game;
pub use item::{Influence, Item, ParseError, Rarity, gem_level, imbued_support, parse_item, parse_item_for};
pub use maps::{MapInfo, is_map, parse_map};
pub use matching::{Filter, Local, Matched, Stats, default_filters, default_filters_for, imbued_filter, match_mod, unique_filters};
pub use origin::Origin;
pub use mods::{Mod, ModKind, ModLine, open_affixes, parse_mods};
pub use props::{Properties, parse_properties, short_number};
pub use pseudo::{Pseudo, is_pseudo, is_unrevealed, pseudo_totals, unrevealed};
