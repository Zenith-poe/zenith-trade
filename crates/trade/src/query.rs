//! Builds the body of a trade search request.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use zenith_core::Game;

/// Which sellers a search keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Securable,
    Available,
    Online,
    Any,
}

/// The currency a listing must be priced in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Currency {
    ChaosDivine,
    Chaos,
    Divine,
    /// The second game's base orb; the first game has no such choice.
    Exalted,
}

impl Currency {
    /// The choice as `game` knows it: the first game has no exalted choice and falls back to its
    /// default, chaos and divine.
    pub fn in_game(self, game: Game) -> Self {
        match (game, self) {
            (Game::Poe1, Self::Exalted) => Self::ChaosDivine,
            _ => self,
        }
    }
}

/// The oldest a listing may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Listed {
    #[serde(rename = "1day")]
    Day1,
    #[serde(rename = "3days")]
    Days3,
    #[serde(rename = "1week")]
    Week1,
}

/// The ids of the site's filters for the influences and the synthesis, in the order of the bits of
/// `SearchOptions::influences`.
pub const INFLUENCE_FILTERS: [&str; 9] = [
    "shaper_item",
    "elder_item",
    "crusader_item",
    "redeemer_item",
    "hunter_item",
    "warlord_item",
    "searing_item",
    "tangled_item",
    "synthesised_item",
];

/// `None` leaves the corresponding filter out of the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchOptions {
    pub status: Status,
    pub currency: Option<Currency>,
    pub listed: Option<Listed>,
    /// Keep corrupted listings only, or only those that are not.
    pub corrupted: Option<bool>,
    /// The influences and the synthesis the listing must have, as bits in the order of
    /// `INFLUENCE_FILTERS`.
    pub influences: u16,
    pub mirrored: Option<bool>,
    pub split: Option<bool>,
    pub identified: Option<bool>,
    /// Keep Foulborn listings only, or only those that are not; `None` for both.
    pub mutated: Option<bool>,
    /// Keep vestigial listings only, or only those that are not; `None` for both.
    pub vestigial: Option<bool>,
    /// Imbued gems only, or only those that are not; `None` for both.
    pub imbued: Option<bool>,
    /// The game whose trade site is searched.
    pub game: Game,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            status: Status::Securable,
            currency: Some(Currency::ChaosDivine),
            listed: None,
            corrupted: None,
            influences: 0,
            mirrored: None,
            split: None,
            identified: None,
            mutated: None,
            vestigial: None,
            imbued: None,
            game: Game::Poe1,
        }
    }
}

/// A stat a search asks for: its id, its minimum and its maximum.
pub type Stat = (String, Option<f64>, Option<f64>);

/// The search request for a unique item, cheapest first. `links_min`, when given, is the least
/// size of its largest group of linked sockets. Every stat of `stats` must be on the item,
/// within its bounds; without any, the item is searched by its name alone.
pub fn unique_request(
    name: &str,
    base: &str,
    links_min: Option<u32>,
    stats: &[Stat],
    opts: &SearchOptions,
) -> Value {
    let mut sockets = Map::new();
    add_range(&mut sockets, "links", links_min, None);
    let mut filters = Map::new();
    if opts.game == Game::Poe1 {
        add_group(&mut filters, "socket_filters", sockets);
    }
    add_group(&mut filters, "trade_filters", trade_filters(opts));
    add_group(&mut filters, "misc_filters", misc_filters(opts));
    json!({
        "query": {
            "status": { "option": opts.status },
            "name": name,
            "type": base,
            "stats": [{ "type": "and", "filters": stat_filters(stats, opts.game) }],
            "filters": filters
        },
        "sort": { "price": "asc" }
    })
}

/// The weapon filters of a search: damage per second, critical strike chance, attack speed.
fn weapon_filters(search: &GearSearch<'_>) -> Map<String, Value> {
    let mut weapon = Map::new();
    add_range(&mut weapon, "pdps", search.pdps_min, search.pdps_max);
    add_range(&mut weapon, "edps", search.edps_min, search.edps_max);
    add_range(&mut weapon, "dps", search.dps_min, search.dps_max);
    add_range(&mut weapon, "crit", search.crit_min, search.crit_max);
    add_range(&mut weapon, "aps", search.aps_min, search.aps_max);
    weapon
}

/// The PoE 2 equipment filters: weapon and armour ones together, spirit and rune sockets.
fn equipment_filters(search: &GearSearch<'_>) -> Map<String, Value> {
    let mut equipment = weapon_filters(search);
    equipment.extend(armour_filters(search));
    equipment.remove("base_defence_percentile");
    add_range(&mut equipment, "spirit", search.spirit_min, None);
    add_range(&mut equipment, "rune_sockets", search.rune_sockets_min, None);
    equipment
}

/// Adds the weapon filters of `search` to a request built without them, such as a unique's.
pub fn add_weapon_filters(request: &mut Value, search: &GearSearch<'_>) {
    let weapon = weapon_filters(search);
    if weapon.is_empty() {
        return;
    }
    if let Some(filters) = request.pointer_mut("/query/filters").and_then(Value::as_object_mut) {
        add_group(filters, "weapon_filters", weapon);
    }
}

/// Adds the weapon and armour filters of `search`, and the spirit and rune sockets, to a PoE 2
/// request: the site has one `equipment_filters` group for all of them.
pub fn add_equipment_filters(request: &mut Value, search: &GearSearch<'_>) {
    let equipment = equipment_filters(search);
    if equipment.is_empty() {
        return;
    }
    if let Some(filters) = request.pointer_mut("/query/filters").and_then(Value::as_object_mut) {
        add_group(filters, "equipment_filters", equipment);
    }
}

/// The armour filters of a search: defences, chance to block, where the defence lies in the range
/// of its base type.
fn armour_filters(search: &GearSearch<'_>) -> Map<String, Value> {
    let mut armour = Map::new();
    add_range(&mut armour, "ar", search.armour_min, search.armour_max);
    add_range(&mut armour, "ev", search.evasion_min, search.evasion_max);
    add_range(
        &mut armour,
        "es",
        search.energy_shield_min,
        search.energy_shield_max,
    );
    add_range(&mut armour, "block", search.block_min, search.block_max);
    add_range(&mut armour, "base_defence_percentile", search.base_percentile_min, None);
    armour
}

/// Adds the armour filters of `search` to a request built without them, such as a unique's.
pub fn add_armour_filters(request: &mut Value, search: &GearSearch<'_>) {
    let armour = armour_filters(search);
    if armour.is_empty() {
        return;
    }
    if let Some(filters) = request.pointer_mut("/query/filters").and_then(Value::as_object_mut) {
        add_group(filters, "armour_filters", armour);
    }
}

/// Adds the least quality to a request built without it, such as a unique's.
pub fn add_quality(request: &mut Value, quality_min: Option<u32>) {
    let mut quality = Map::new();
    add_range(&mut quality, "quality", quality_min, None);
    if quality.is_empty() {
        return;
    }
    let Some(filters) = request.pointer_mut("/query/filters").and_then(Value::as_object_mut) else { return };
    let group = filters.entry("misc_filters").or_insert_with(|| json!({ "filters": {} }));
    if let Some(group) = group.get_mut("filters").and_then(Value::as_object_mut) {
        group.extend(quality);
    }
}

/// Asks a PoE 2 gem search for at least this many support sockets.
pub fn add_gem_sockets(request: &mut Value, sockets_min: Option<u32>) {
    let Some(filters) = request.pointer_mut("/query/filters").and_then(Value::as_object_mut) else { return };
    let Some(sockets) = sockets_min else { return };
    let group = filters.entry("misc_filters").or_insert_with(|| json!({ "filters": {} }));
    group["filters"]["gem_sockets"] = json!({ "min": sockets });
}

/// A search for a skill or support gem by its name: `base` is the gem as the site lists it, and
/// `disc` tells a transfigured gem from it. The least level and quality are asked as the item has
/// them; no mod is asked of a gem.
pub fn gem_request(
    base: &str,
    disc: Option<&str>,
    level_min: Option<u32>,
    quality_min: Option<u32>,
    stats: &[Stat],
    opts: &SearchOptions,
) -> Value {
    let mut misc = Map::new();
    add_range(&mut misc, "gem_level", level_min, None);
    if opts.game == Game::Poe1 {
        add_range(&mut misc, "quality", quality_min, None);
    }
    misc.extend(misc_filters(opts));
    let mut filters = Map::new();
    if opts.game == Game::Poe2 {
        let mut kind = Map::new();
        add_range(&mut kind, "quality", quality_min, None);
        add_group(&mut filters, "type_filters", kind);
    }
    add_group(&mut filters, "misc_filters", misc);
    add_group(&mut filters, "trade_filters", trade_filters(opts));
    let kind = match disc {
        Some(disc) => json!({ "option": base, "discriminator": disc }),
        None => json!(base),
    };
    json!({
        "query": {
            "status": { "option": opts.status },
            "type": kind,
            "stats": [{ "type": "and", "filters": stat_filters(stats, opts.game) }],
            "filters": filters
        },
        "sort": { "price": "asc" }
    })
}

/// What a search for a piece of gear asks for. `None`, `false` and an empty list each
/// leave their filter out; a search that asks for nothing is still a valid request.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GearSearch<'a> {
    /// The id of an item category of the site, such as `armour.chest`.
    pub category: Option<&'a str>,
    /// The base type, such as `Vaal Regalia`.
    pub base: Option<&'a str>,
    /// Magic items only; it wins over `rarity_nonunique`.
    pub rarity_magic: bool,
    /// Normal items only; it wins over `rarity_nonunique`.
    pub rarity_normal: bool,
    /// Leave unique items out.
    pub rarity_nonunique: bool,
    /// Unique items only: an unidentified unique is searched by its base.
    pub rarity_unique: bool,
    /// Stat id, minimum and maximum. Every stat must be on the item.
    pub stats: &'a [Stat],
    pub item_level_min: Option<u32>,
    pub quality_min: Option<u32>,
    /// The most quality a listing may have; 0 leaves out the catalysed jewellery.
    pub quality_max: Option<u32>,
    /// The size of the largest group of linked sockets.
    pub links_min: Option<u32>,
    /// Keep fractured listings only, or only those that are not.
    pub fractured: Option<bool>,
    /// The least and the most of each defence.
    pub armour_min: Option<u32>,
    pub armour_max: Option<u32>,
    pub evasion_min: Option<u32>,
    pub evasion_max: Option<u32>,
    pub energy_shield_min: Option<u32>,
    pub energy_shield_max: Option<u32>,
    /// A shield's chance to block, in percent.
    pub block_min: Option<u32>,
    pub block_max: Option<u32>,
    /// The least percentile of the defence in the range of its base type.
    pub base_percentile_min: Option<u32>,
    /// The least experience stored in a Facetor's Lens.
    pub stored_experience_min: Option<u64>,
    /// The least of the numbers of a heist, by the site's filter ids, and what its target is worth.
    pub heist: &'a [(&'a str, u32)],
    pub heist_value: Option<&'a str>,
    /// The least level of the areas of a PoE 2 trial key or of a PoE 1 errand, and the fate a
    /// trial key hints at.
    pub area_level_min: Option<u32>,
    pub trial_hint: Option<&'a str>,
    /// A map's tier, exactly; and the least of what it adds, in percent.
    pub map_tier: Option<u32>,
    pub map_bonus_min: Option<u32>,
    pub map_quantity_min: Option<u32>,
    pub map_rarity_min: Option<u32>,
    pub map_pack_size_min: Option<u32>,
    /// PoE 2 waystones: the least of the rare monsters, the magic monsters and the revives.
    pub map_rare_monsters_min: Option<u32>,
    pub map_magic_monsters_min: Option<u32>,
    pub map_revives_min: Option<u32>,
    /// PoE 2: the least spirit and the least rune sockets.
    pub spirit_min: Option<u32>,
    pub rune_sockets_min: Option<u32>,
    /// The unique a Valdo map gives once completed.
    pub map_reward: Option<&'a str>,
    /// A blighted map: the discriminator (`blighted`, `uberblighted`) that makes `base` the id of
    /// its area.
    pub map_blight: Option<&'a str>,
    /// Physical damage per second.
    pub pdps_min: Option<f64>,
    pub pdps_max: Option<f64>,
    /// Elemental damage per second.
    pub edps_min: Option<f64>,
    pub edps_max: Option<f64>,
    /// Damage per second, of every kind together.
    pub dps_min: Option<f64>,
    pub dps_max: Option<f64>,
    /// Critical strike chance, in percent.
    pub crit_min: Option<f64>,
    pub crit_max: Option<f64>,
    /// Attacks per second.
    pub aps_min: Option<f64>,
    pub aps_max: Option<f64>,
}

/// The most quality to allow in a search for an amulet, ring or belt: 0 when the item has
/// none (catalysts show as quality on jewellery, so this keeps the catalysed ones out), and
/// nothing otherwise. `quality` is the one a catalyst gave it. `category` is the site's item category id, such as `accessory.ring`.
pub fn jewellery_quality_max(category: &str, quality: Option<u32>) -> Option<u32> {
    let jewellery = matches!(
        category,
        "accessory.amulet" | "accessory.ring" | "accessory.belt"
    );
    (jewellery && quality.unwrap_or(0) == 0).then_some(0)
}

/// The search request for a piece of gear, cheapest first.
pub fn gear_request(search: &GearSearch<'_>, opts: &SearchOptions) -> Value {
    let mut kind = Map::new();
    if let Some(category) = search.category {
        kind.insert("category".into(), json!({ "option": category }));
    }
    if search.rarity_magic {
        kind.insert("rarity".into(), json!({ "option": "magic" }));
    } else if search.rarity_normal {
        kind.insert("rarity".into(), json!({ "option": "normal" }));
    } else if search.rarity_nonunique {
        kind.insert("rarity".into(), json!({ "option": "nonunique" }));
    } else if search.rarity_unique {
        kind.insert("rarity".into(), json!({ "option": "unique" }));
    }

    let mut sockets = Map::new();
    add_range(&mut sockets, "links", search.links_min, None);

    let poe2 = opts.game == Game::Poe2;
    let mut misc = Map::new();
    if !poe2 {
        add_range(&mut misc, "ilvl", search.item_level_min, None);
        add_range(&mut misc, "quality", search.quality_min, search.quality_max);
    } else {
        add_range(&mut kind, "ilvl", search.item_level_min, None);
        add_range(&mut kind, "quality", search.quality_min, search.quality_max);
    }
    if let Some(fractured) = search.fractured {
        misc.insert("fractured_item".into(), yes_or_no(fractured));
    }
    if let (Some(xp), false) = (search.stored_experience_min, poe2) {
        misc.insert("stored_experience".into(), json!({ "min": xp }));
    }
    if poe2 {
        add_range(&mut misc, "area_level", search.area_level_min, None);
    }
    misc.extend(misc_filters(opts));

    let mut map = Map::new();
    if poe2 {
        if let Some(hint) = search.trial_hint {
            map.insert("ultimatum_hint".into(), json!({ "option": hint }));
        }
        add_range(&mut map, "map_tier", search.map_tier, search.map_tier);
        add_range(&mut map, "map_packsize", search.map_pack_size_min, None);
        add_range(&mut map, "map_iir", search.map_rarity_min, None);
        add_range(&mut map, "map_bonus", search.map_bonus_min, None);
        add_range(&mut map, "map_rare_monsters", search.map_rare_monsters_min, None);
        add_range(&mut map, "map_magic_monsters", search.map_magic_monsters_min, None);
        add_range(&mut map, "map_revives", search.map_revives_min, None);
    } else {
        add_range(&mut map, "area_level", search.area_level_min, None);
        add_range(&mut map, "map_tier", search.map_tier, search.map_tier);
        add_range(&mut map, "map_bonus", search.map_bonus_min, None);
        add_range(&mut map, "map_iiq", search.map_quantity_min, None);
        add_range(&mut map, "map_iir", search.map_rarity_min, None);
        add_range(&mut map, "map_packsize", search.map_pack_size_min, None);
        if let Some(reward) = search.map_reward {
            map.insert("map_completion_reward".into(), json!({ "option": reward }));
        }
        match search.map_blight {
            Some("blighted") => _ = map.insert("map_blighted".into(), json!({ "option": "true" })),
            Some("uberblighted") => _ = map.insert("map_uberblighted".into(), json!({ "option": "true" })),
            _ => {}
        }
    }

    let mut filters = Map::new();
    add_group(&mut filters, "type_filters", kind);
    if poe2 {
        add_group(&mut filters, "equipment_filters", equipment_filters(search));
        add_group(&mut filters, "misc_filters", misc);
    } else {
        add_group(&mut filters, "socket_filters", sockets);
        add_group(&mut filters, "misc_filters", misc);
        add_group(&mut filters, "armour_filters", armour_filters(search));
        add_group(&mut filters, "weapon_filters", weapon_filters(search));
    }
    add_group(&mut filters, "map_filters", map);
    let mut heist = Map::new();
    for (id, least) in search.heist {
        add_range(&mut heist, id, Some(*least), None);
    }
    if let Some(worth) = search.heist_value {
        heist.insert("heist_objective_value".into(), json!({ "option": worth }));
    }
    add_group(&mut filters, "heist_filters", heist);
    add_group(&mut filters, "trade_filters", trade_filters(opts));

    let stats = stat_filters(search.stats, opts.game);

    let mut query = Map::new();
    query.insert("status".into(), json!({ "option": opts.status }));
    match (search.base, search.map_blight) {
        (Some(area), Some(disc)) => _ = query.insert("type".into(), json!({ "option": area, "discriminator": disc })),
        (Some(base), None) => _ = query.insert("type".into(), json!(base)),
        (None, _) => {}
    }
    query.insert("stats".into(), json!([{ "type": "and", "filters": stats }]));
    query.insert("filters".into(), Value::Object(filters));
    json!({ "query": query, "sort": { "price": "asc" } })
}

/// Regroups the stats of a finished request: the stats of `not` go into a `not` group, which the
/// site reads as "none of these on the item", and with `count` the stats of the `and` group go
/// into a `count` group, which wants that many of them at least, but for those of `keep`, which
/// stay in the `and` group as requirements. Empty groups are left out, and
/// a request that has no `and` group is left as it is.
pub fn regroup_stats(request: &mut Value, not: &[String], count: Option<u32>, keep: &[&str]) {
    let Some(groups) = request.pointer_mut("/query/stats").and_then(Value::as_array_mut) else {
        return;
    };
    let mut counted = None;
    if let (Some(min), Some(first)) = (count, groups.first_mut()) {
        let all = first["filters"].take();
        let (kept, alternatives): (Vec<Value>, Vec<Value>) = all
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .partition(|filter| filter["id"].as_str().is_some_and(|id| keep.contains(&id)));
        first["filters"] = Value::Array(kept);
        if !alternatives.is_empty() {
            counted = Some(json!({ "type": "count", "value": { "min": min }, "filters": alternatives, "disabled": false }));
        }
    }
    if let Some(counted) = counted {
        // Alone, the count group takes the place of the "and" group; else it follows it.
        if groups[0]["filters"].as_array().is_some_and(Vec::is_empty) {
            groups[0] = counted;
        } else {
            groups.push(counted);
        }
    }
    if !not.is_empty() {
        let filters: Vec<Value> = not.iter().map(|id| json!({ "id": id, "disabled": false })).collect();
        groups.push(json!({ "type": "not", "filters": filters }));
    }
}

/// The stats of a search, each with the bounds it has, as the site's `and` group takes them.
fn stat_filters(stats: &[Stat], game: Game) -> Vec<Value> {
    stats
        .iter()
        .map(|(id, min, max)| {
            // The second site lists a stat of options one entry per option, the `|` part of its
            // id (`explicit.stat_448592698|84`, +# to Level of all Earthshatter Skills): asked by
            // that whole id, with its bounds when it has a number. As an option it is a stat the
            // site no longer knows.
            if game == Game::Poe2 && id.contains('|') {
                let mut value = Map::new();
                if let Some(min) = min {
                    value.insert("min".into(), number(*min));
                }
                if let Some(max) = max {
                    value.insert("max".into(), number(*max));
                }
                if value.is_empty() {
                    return json!({ "id": id, "disabled": false });
                }
                return json!({ "id": id, "value": value, "disabled": false });
            }
            // An imbued gem's support: the site lists one stat per gem, the `|` part of the id,
            // and asks it without a value.
            // A legacy of a PoE 2 Mageblood is a stat of its own too, asked by its `|` id alone.
            // A notable a PoE 2 jewel allocates (`enchant.stat_2954116742|28482`) is the same.
            if id.starts_with("imbued.") || id.starts_with("explicit.stat_264262054|") || id.starts_with("enchant.stat_2954116742|") {
                return json!({ "id": id, "disabled": false });
            }
            // A stat of options, `implicit.stat_3624393862|4`: the option is the value.
            if let Some((id, option)) = id.split_once('|') {
                let option: Value = option.parse::<u64>().map_or_else(|_| json!(option), |n| json!(n));
                return json!({ "id": id, "value": { "option": option }, "disabled": false });
            }
            let mut value = Map::new();
            if let Some(min) = min {
                value.insert("min".into(), number(*min));
            }
            if let Some(max) = max {
                value.insert("max".into(), number(*max));
            }
            json!({ "id": id, "value": value, "disabled": false })
        })
        .collect()
}

/// The filters on the listing itself: its currency and its age.
fn trade_filters(opts: &SearchOptions) -> Map<String, Value> {
    let mut trade = Map::new();
    if let Some(currency) = opts.currency {
        let option = match (opts.game, currency.in_game(opts.game)) {
            (Game::Poe2, Currency::ChaosDivine) => json!("exalted_divine"),
            (Game::Poe2, Currency::Exalted) => json!("exalted"),
            (Game::Poe2, Currency::Chaos) => json!("chaos"),
            (Game::Poe2, Currency::Divine) => json!("divine"),
            (Game::Poe1, currency) => json!(currency),
        };
        trade.insert("price".into(), json!({ "option": option }));
    }
    if let Some(listed) = opts.listed {
        trade.insert("indexed".into(), json!({ "option": listed }));
    }
    trade
}

/// The filters of the site's miscellaneous group that the options decide.
fn misc_filters(opts: &SearchOptions) -> Map<String, Value> {
    let mut misc = Map::new();
    if let Some(corrupted) = opts.corrupted {
        misc.insert("corrupted".into(), yes_or_no(corrupted));
    }
    if opts.game == Game::Poe2 {
        // PoE 2 has no influences, split, vestigial or imbued gems.
        for (id, value) in [("mirrored", opts.mirrored), ("identified", opts.identified), ("mutated", opts.mutated)] {
            if let Some(value) = value {
                misc.insert(id.into(), yes_or_no(value));
            }
        }
        return misc;
    }
    for (bit, id) in INFLUENCE_FILTERS.iter().enumerate() {
        if opts.influences & (1 << bit) != 0 {
            misc.insert((*id).into(), yes_or_no(true));
        }
    }
    for (id, value) in [
        ("mirrored", opts.mirrored),
        ("split", opts.split),
        ("identified", opts.identified),
        ("mutated", opts.mutated),
        ("vestigial", opts.vestigial),
        ("gem_imbued", opts.imbued),
    ] {
        if let Some(value) = value {
            misc.insert(id.into(), yes_or_no(value));
        }
    }
    misc
}

/// A yes-or-no option of the site: the word, not a JSON boolean.
fn yes_or_no(yes: bool) -> Value {
    json!({ "option": if yes { "true" } else { "false" } })
}

/// Adds a group of filters under its name, unless it is empty.
fn add_group(filters: &mut Map<String, Value>, name: &str, group: Map<String, Value>) {
    if !group.is_empty() {
        filters.insert(name.into(), json!({ "filters": group }));
    }
}

/// Adds `name: { "min": min, "max": max }` with the bounds there are, unless there is none.
fn add_range<T: Into<f64>>(
    group: &mut Map<String, Value>,
    name: &str,
    min: Option<T>,
    max: Option<T>,
) {
    let mut range = Map::new();
    if let Some(min) = min {
        range.insert("min".into(), number(min.into()));
    }
    if let Some(max) = max {
        range.insert("max".into(), number(max.into()));
    }
    if !range.is_empty() {
        group.insert(name.into(), Value::Object(range));
    }
}

/// A whole number without a fraction part, as a person would type it.
fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

/// The stat id a "Unknown stat provided: <id>" answer names; `None` for any other message.
pub fn unknown_stat(message: &str) -> Option<String> {
    let rest = message.split_once("Unknown stat provided:")?.1;
    let id = rest.trim().split(|c: char| c.is_whitespace() || c == ',').next()?.trim_matches(['"', '\'', '.']);
    (!id.is_empty()).then(|| id.to_owned())
}

/// `body` without the stat filter `id`; `None` when the request has no such filter.
pub fn without_stat(body: &Value, id: &str) -> Option<Value> {
    let mut out = body.clone();
    let mut dropped = false;
    for group in out.pointer_mut("/query/stats")?.as_array_mut()? {
        if let Some(filters) = group.get_mut("filters").and_then(Value::as_array_mut) {
            let before = filters.len();
            filters.retain(|filter| filter.get("id").and_then(Value::as_str) != Some(id));
            dropped |= filters.len() != before;
        }
    }
    dropped.then_some(out)
}
