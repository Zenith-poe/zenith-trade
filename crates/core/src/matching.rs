//! Mods to the stats of the trade site, and the filters a search starts with.
//!
//! The site lists its stats in groups (`explicit`, `implicit`, `fractured`, ...), each stat
//! as a text with `#` for every number: `+# to maximum Life`. A mod is searchable when one
//! of its texts is in the list of its group.
//!
//! A mod of several lines is tried as one text, the lines joined by a line feed, then line
//! by line; the first line in the list gives the id. Failing that, its first line is tried
//! as the start of a longer text, for the mods the older format writes line by line.
//!
//! Each text is tried as written, then in the wordings the site may list instead:
//!
//! - `-#` as `+#`, `reduced` as `increased` and `less` as `more`, which turn the value
//!   around;
//! - `an additional Arrow` as `# additional Arrows`, with the value 1.
//!
//! All of that with `#` for every number first, then with some of the numbers written out:
//! the site keeps the numbers that never vary, as in `Has 1 Socket`.
//!
//! A stat of the item itself, not of the character, is listed with ` (Local)` after its
//! text, sometimes beside the plain text and sometimes alone; see [`Local`].

use std::collections::BTreeMap;
use std::ops::Bound;

use crate::game::Game;
use crate::item::Item;
use crate::mods::{Mod, ModKind, ModLine};
use crate::props::Properties;

/// `stats[group][text]` lists the trade ids of a text, as the data pack holds them.
pub type Stats = BTreeMap<String, BTreeMap<String, Vec<String>>>;

/// The ids of a group, by text.
type Texts = BTreeMap<String, Vec<String>>;

/// What the site writes after the text of a stat of the item itself.
const LOCAL: &str = " (Local)";

/// The words that make a text a local one on a piece of armour.
const DEFENCES: [&str; 4] = ["Armour", "Evasion", "Energy Shield", "Ward"];

/// The `Filter::id` of a property. They are the names the site gives these filters; a
/// stat id has a dot, so the two cannot be confused.
pub const ARMOUR: &str = "ar";
pub const EVASION: &str = "ev";
pub const ENERGY_SHIELD: &str = "es";
/// A shield's chance to block.
pub const BLOCK: &str = "block";
/// Where the defence of a piece of armour lies in the range of its base type, in percent.
pub const BASE_PERCENTILE: &str = "base_percentile";
/// What a map adds: atlas drops, item rarity, pack size, item quantity.
/// A Facetor's Lens's stored experience: the site's own filter id (`misc_filters`).
pub const STORED_EXPERIENCE: &str = "stored_experience";
/// The level of a trial key's areas, and the fate it hints at: the site's own filter ids.
pub const AREA_LEVEL: &str = "area_level";
pub const TRIAL_HINT: &str = "ultimatum_hint";
/// What the target of a contract is worth; the wings and the reward rooms of a blueprint: the
/// site's own filter ids, as are those of the jobs. All start with `HEIST`.
pub const HEIST: &str = "heist_";
pub const HEIST_VALUE: &str = "heist_objective_value";
pub const HEIST_WINGS: &str = "heist_wings";
pub const HEIST_MAX_WINGS: &str = "heist_max_wings";
pub const HEIST_ROOMS: &str = "heist_reward_rooms";
pub const MAP_BONUS: &str = "map_bonus";
pub const MAP_RARITY: &str = "map_iir";
pub const MAP_PACK_SIZE: &str = "map_packsize";
pub const MAP_QUANTITY: &str = "map_iiq";
/// What a map drops more of, and its number of affixes: pseudo stats of the site, which the
/// request asks for under their own ids (see [`map_pseudo`]).
pub const MAP_MORE_MAPS: &str = "map_more_maps";
pub const MAP_MORE_SCARABS: &str = "map_more_scarabs";
pub const MAP_MORE_CURRENCY: &str = "map_more_currency";
pub const MAP_MORE_CARDS: &str = "map_more_cards";
pub const MAP_TIER: &str = "map_tier";
pub const MAP_RARE_MONSTERS: &str = "map_rare_monsters";
pub const MAP_MAGIC_MONSTERS: &str = "map_magic_monsters";
pub const MAP_REVIVES: &str = "map_revives";
pub const MAP_MODIFIERS: &str = "map_modifiers";

/// The rows of a map written as a percent added.
const MAP_PERCENTS: [&str; 10] = [MAP_RARE_MONSTERS, MAP_MAGIC_MONSTERS, MAP_BONUS, MAP_QUANTITY, MAP_RARITY, MAP_PACK_SIZE, MAP_MORE_MAPS, MAP_MORE_SCARABS, MAP_MORE_CURRENCY, MAP_MORE_CARDS];

/// The site's pseudo stat that a property row of a map stands for.
pub fn map_pseudo(id: &str) -> Option<&'static str> {
    Some(match id {
        MAP_MORE_MAPS => "pseudo.pseudo_map_more_map_drops",
        MAP_MORE_SCARABS => "pseudo.pseudo_map_more_scarab_drops",
        MAP_MORE_CURRENCY => "pseudo.pseudo_map_more_currency_drops",
        MAP_MORE_CARDS => "pseudo.pseudo_map_more_card_drops",
        MAP_MODIFIERS => "pseudo.pseudo_number_of_affix_mods",
        _ => return None,
    })
}
pub const PHYSICAL_DPS: &str = "pdps";
pub const ELEMENTAL_DPS: &str = "edps";
/// Every damage together: physical, elemental and chaos.
pub const TOTAL_DPS: &str = "dps";
/// A weapon's critical strike chance.
pub const CRITICAL_CHANCE: &str = "crit";
/// A weapon's attacks per second.
pub const ATTACKS_PER_SECOND: &str = "aps";
/// A PoE 2 item's spirit.
pub const SPIRIT: &str = "spirit";

/// Which texts of an item are tried with ` (Local)` first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Local {
    /// A weapon: every text. Attack speed, accuracy and leech are local on a weapon only.
    Weapon,
    /// A piece of armour: the texts that name a defence.
    Armour,
    /// Anything else: none.
    None,
}

/// What the lists say about one mod.
#[derive(Debug, Clone, PartialEq)]
pub struct Matched {
    /// The trade id; `None` when the mod is in no list, so not searchable.
    pub id: Option<String>,
    /// The mean of the numbers the text that matched leaves open, as the stat counts it:
    /// negative for `20% reduced` found as `#% increased`. `None` without such a number or
    /// without an id.
    pub value: Option<f64>,
    /// The least and the most `value` could have been, counted as it is: the mean of the low
    /// ends of the ranges the numbers were rolled in, and the mean of their high ends. A number
    /// that has no range with two ends counts for itself at both. `None` when no number has
    /// such a range, or without a value.
    pub range: Option<(f64, f64)>,
    /// The mod as a person reads it, without the roll ranges; one line per line of the mod,
    /// separated by line feeds.
    pub label: String,
    /// The less of the stat, the better (`#% increased Elemental Damage taken`): what the item
    /// has is the most a search asks for, not the least.
    pub lower: bool,
}

/// One line of the search panel: a property or a mod, and the bounds asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Filter {
    /// A trade stat id, or one of the property ids of this module.
    pub id: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Whether the search uses it.
    pub on: bool,
    pub label: String,
    pub tier: Option<u32>,
}

/// The stats a hybrid mod adds to a local stat, by trade stat id: the site sums every line that
/// gives the same stat, so a "pure" tier of the stat must not have these. A short list for the
/// common local hybrids (the data pack does not tell them apart reliably): a % defence with
/// Stun and Block Recovery, and a % physical damage with accuracy rating.
pub fn hybrid_partners(id: &str) -> &'static [&'static str] {
    const STUN: &str = "explicit.stat_2511217560";
    const ACCURACY: &str = "explicit.stat_691932474";
    match id {
        // Local % Armour, % Evasion Rating, % Energy Shield.
        "explicit.stat_1062208444" | "explicit.stat_124859000" | "explicit.stat_4015621042" => &[STUN],
        // Local % physical damage.
        "explicit.stat_1509134228" => &[ACCURACY],
        _ => &[],
    }
}

/// The filter of an imbued gem's built-in support: the `imbued` group lists one option stat per
/// support gem, under the line as the game writes it.
pub fn imbued_filter(item: &crate::item::Item, stats: &Stats) -> Option<Filter> {
    let line = crate::item::imbued_support(item)?;
    let id = stats.get("imbued")?.get(line)?.first()?.clone();
    Some(Filter { id, min: None, max: None, on: true, label: line.to_owned(), tier: None })
}

pub fn match_mod(m: &Mod, local: Local, stats: &Stats) -> Matched {
    // A tablet's count of uses is its own pseudo filter: the rest of its implicit is the mod.
    let trimmed;
    let m = if m.lines.len() > 1 && m.lines.iter().any(|line| crate::pseudo::is_uses_line(&line.template)) {
        trimmed = Mod { lines: m.lines.iter().filter(|line| !crate::pseudo::is_uses_line(&line.template)).cloned().collect(), ..m.clone() };
        &trimmed
    } else {
        m
    };
    let label = label(m);
    let found = stats
        .get(group(m))
        .and_then(|texts| find_mod(m, local, texts));
    match found {
        Some(found) => Matched {
            id: Some(if m.own_group { found.id } else { plain_id(found.id) }),
            value: found.value,
            range: found.range,
            label,
            lower: found.lower,
        },
        None => Matched {
            id: None,
            value: None,
            range: None,
            label,
            lower: false,
        },
    }
}

/// The prefixes and suffixes with each hybrid one cut into a mod per line, when each line is a stat
/// of its own for the site: `64% increased Physical Damage` and `+130 to Accuracy Rating`, which the
/// site never asks for together. A mod the site lists as one text stays whole, and so does one with
/// a line the site does not know or a line nobody asks for at least (a drawback). Each mod comes
/// with whether it is a part of a hybrid.
pub fn split_hybrids(mods: Vec<Mod>, local: Local, stats: &Stats) -> Vec<(Mod, bool)> {
    mods.into_iter()
        .flat_map(|m| {
            if m.lines.len() < 2 || !matches!(m.kind, ModKind::Prefix | ModKind::Suffix) {
                return vec![(m, false)];
            }
            let Some(texts) = stats.get(group(&m)) else { return vec![(m, false)] };
            if find_joined(&m, local, texts).is_some() {
                return vec![(m, false)];
            }
            let mut ids: Vec<String> = Vec::new();
            for line in &m.lines {
                match find_text(&line.template, &numbers(line), texts, Place::Whole(local)) {
                    Some(found) if !ids.contains(&found.id) && found.value.is_none_or(|value| (value < 0.0) == found.lower) => ids.push(found.id),
                    _ => return vec![(m, false)],
                }
            }
            m.lines.iter().map(|line| (Mod { lines: vec![line.clone()], ..m.clone() }, true)).collect()
        })
        .collect()
}

/// Whether a line is the lesser half of a hybrid mod, there to switch on: it says little of what
/// the item is worth, or is the price of the other half (`You take +12% of damage from Blocked Hits`).
pub fn is_hybrid_filler(template: &str) -> bool {
    matches!(template, "+# to Accuracy Rating" | "+# to Stun Threshold" | "#% increased Light Radius") || template.starts_with("You take ")
}

/// Whether the value of a property filter is the one the item would have at 20% quality and
/// not the one it has now: a defence or a physical damage per second of an item under 20%
/// quality, unless one of its mods takes that number away from the quality. The total damage
/// per second is, as soon as a part of it is physical.
pub fn at_trade_quality(id: &str, props: &Properties) -> bool {
    match id {
        ARMOUR | EVASION | ENERGY_SHIELD => props.defences_raised(),
        PHYSICAL_DPS | TOTAL_DPS => props.physical.is_some() && props.physical_raised(),
        _ => false,
    }
}

/// A damage per second as it is read: one decimal under 100, a whole number from there.
fn shown_dps(value: f64) -> f64 {
    if value < 100.0 {
        (value * 10.0).round() / 10.0
    } else {
        value.round()
    }
}

/// The filters a search starts with: the defences (and a shield's chance to block, on) and, on a
/// weapon, the damage per second;
/// then the pseudo totals (see [`crate::pseudo`]); then every matched mod, switched on when it is of the first two tiers or fractured. A mod
/// in no list is not a filter.
///
/// The defences and the physical damage are the ones the item would have at 20% quality,
/// which is how the site compares them: see [`crate::props`]. Each is asked from that value:
/// see [`Slack`] for a looser start.
///
/// A weapon that deals one kind of damage has the filter of that kind, switched on. One that
/// deals several (physical, elemental, chaos) has the total, switched on, and the physical and
/// the elemental ones, switched off: such a weapon is wanted for all of its damage. A weapon
/// that deals chaos damage alone has the total alone.
pub fn default_filters(
    mods: &[Mod],
    props: &Properties,
    local: Local,
    stats: &Stats,
) -> Vec<Filter> {
    default_filters_for(Game::Poe1, mods, props, local, stats)
}

/// [`default_filters`] for an item of `game`: a repeated option stat is one filter in the
/// second game, where the legacies of a Mageblood are options, and a sum in the first.
pub fn default_filters_for(
    game: Game,
    mods: &[Mod],
    props: &Properties,
    local: Local,
    stats: &Stats,
) -> Vec<Filter> {
    let weapon = local == Local::Weapon;
    let kinds = [
        props.physical.is_some(),
        !props.elemental.is_empty(),
        props.chaos.is_some(),
    ];
    let physical_dps = props.pdps_q20().filter(|_| weapon);
    let elemental_dps = props.edps().filter(|_| weapon);
    // The larger of physical and elemental damage is the one a buyer is after; total, crit and
    // attack speed are there to switch on.
    let physical_leads = physical_dps.unwrap_or(0.0) >= elemental_dps.unwrap_or(0.0);
    let lone_chaos = kinds == [false, false, true];
    let whole = |value: Option<u32>| value.map(f64::from);
    let valuable_drops = props.more_currency.or(props.more_scarabs).or(props.more_cards);
    let is_map = props.atlas_drops.is_some() || props.map_tier.is_some();
    let affix_count = mods.iter().filter(|m| matches!(m.kind, ModKind::Prefix | ModKind::Suffix)).count();
    let affixes = (is_map && affix_count >= 8).then_some(affix_count as f64);
    let properties = [
        // A Facetor's Lens is asked for 90% of the experience it holds, and no less, counted in
        // millions so that the field stays short: 315 for 315,000,000.
        (STORED_EXPERIENCE, "Stored experience", props.stored_experience.map(|xp| (xp as f64 * 0.9 / 100_000.0).floor() / 10.0), true),
        (AREA_LEVEL, "Area level", whole(props.area_level), true),
        (ARMOUR, "Armour", whole(props.armour_q20()), true),
        (EVASION, "Evasion", whole(props.evasion_q20()), true),
        (
            ENERGY_SHIELD,
            "Energy shield",
            whole(props.energy_shield_q20()),
            true,
        ),
        (BLOCK, "Chance to block", whole(props.block).filter(|_| local == Local::Armour), true),
        // A map: what it adds, as the site's own players price it. The rarity starts off when the
        // map drops more of something that sells (currency, scarabs, cards), and more maps off.
        // A PoE 2 waystone: its tier and what it adds, only what it shows.
        (MAP_TIER, "Waystone tier", whole(props.map_tier).filter(|_| props.waystone), true),
        (MAP_RARE_MONSTERS, "Rare Monsters", whole(props.rare_monsters), true),
        (MAP_MAGIC_MONSTERS, "Magic Monsters", whole(props.magic_monsters), true),
        (MAP_REVIVES, "Revives", whole(props.revives), true),
        (MAP_QUANTITY, "Item Quantity", whole(props.item_quantity), true),
        (MAP_BONUS, if props.waystone { "Waystone Drop Chance" } else { "Atlas Drops" }, whole(props.atlas_drops.or(props.waystone_drop)), true),
        (MAP_RARITY, "Item Rarity", whole(props.item_rarity), valuable_drops.is_none()),
        (MAP_PACK_SIZE, "Pack Size", whole(props.pack_size), true),
        (MAP_MORE_MAPS, "More Maps", whole(props.more_maps), false),
        (MAP_MORE_SCARABS, "More Scarabs", whole(props.more_scarabs), true),
        (MAP_MORE_CURRENCY, "More Currency", whole(props.more_currency), true),
        (MAP_MORE_CARDS, "More Divination Cards", whole(props.more_cards), true),
        // Eight affixes or more: a map that many have not.
        (MAP_MODIFIERS, "Modifiers", affixes, true),
        (
            PHYSICAL_DPS,
            "Physical DPS",
            physical_dps,
            physical_leads,
        ),
        (
            ELEMENTAL_DPS,
            "Elemental DPS",
            elemental_dps,
            !physical_leads,
        ),
        (
            TOTAL_DPS,
            "Total DPS",
            props.dps_q20().filter(|_| weapon),
            lone_chaos,
        ),
        (
            CRITICAL_CHANCE,
            "Critical strike chance",
            props.critical_chance.filter(|_| weapon),
            false,
        ),
        (
            ATTACKS_PER_SECOND,
            "Attacks per second",
            props.attacks_per_second.filter(|_| weapon),
            false,
        ),
        // PoE 2 only: the parser fills it for no other game. The rune sockets are a chip, not a row.
        (SPIRIT, "Spirit", whole(props.spirit), false),
    ];
    let mut filters = Vec::new();
    for (id, name, value, on) in properties {
        if let Some(value) = value {
            filters.push(Filter {
                id: id.to_string(),
                min: Some(value),
                max: None,
                on,
                label: if id == STORED_EXPERIENCE {
                    format!("{name} {}", crate::props::short_number(props.stored_experience.unwrap_or(0)))
                } else if id == BLOCK {
                    format!("{name} {value}%")
                } else if MAP_PERCENTS.contains(&id) {
                    format!("{name} +{value}%")
                } else if id == AREA_LEVEL || id == MAP_MODIFIERS || id == MAP_TIER || id == MAP_REVIVES {
                    format!("{name} {value}")
                } else if id == CRITICAL_CHANCE || id == ATTACKS_PER_SECOND || id == SPIRIT {
                    format!("{name} {value}")
                } else {
                    format!("{name} {}", shown_dps(value))
                },
                tier: None,
            });
        }
    }
    // A word, not a number: the fate is asked for as it is.
    if let Some(hint) = props.trial_hint {
        filters.push(Filter { id: TRIAL_HINT.to_string(), min: None, max: None, on: true, label: hint.to_owned(), tier: None });
    }
    let heist = [
        (HEIST_WINGS, "Wings revealed", props.wings.map(|wings| wings.0), true),
        (HEIST_MAX_WINGS, "Total wings", props.wings.map(|wings| wings.1), true),
        (HEIST_ROOMS, "Reward rooms revealed", props.reward_rooms.map(|rooms| rooms.0), false),
        props.job.map_or((HEIST, "", None, false), |(id, job, level)| (id, job, Some(level), true)),
    ];
    for (id, name, value, on) in heist {
        if let Some(value) = value {
            filters.push(Filter { id: id.to_string(), min: Some(f64::from(value)), max: None, on, label: format!("{name} {value}"), tier: None });
        }
    }
    if let Some(worth) = props.target_value {
        filters.push(Filter { id: HEIST_VALUE.to_string(), min: None, max: None, on: true, label: worth.to_owned(), tier: None });
    }
    // The pseudo totals come before the mods, and the lines the switched-on ones add up start off.
    let pseudo = crate::pseudo::pseudo_totals(mods, local, stats);
    let covered: Vec<usize> = pseudo.iter().filter(|p| p.on).flat_map(|p| p.covers.clone()).collect();
    for p in pseudo {
        filters.push(Filter {
            id: p.id,
            min: Some(p.value),
            max: None,
            on: p.on,
            label: p.label,
            tier: None,
        });
    }
    // The unrevealed desecrated slots: asked for only on a unique, where they decide the value.
    filters.extend(crate::pseudo::unrevealed(mods, false).into_iter().map(unrevealed_filter));
    // The uses a tablet has left.
    filters.extend(crate::pseudo::uses_remaining(mods).map(unrevealed_filter));
    let first_mod = filters.len();
    let mut sums: Vec<(String, Option<f64>)> = Vec::new();
    for m in mods {
        let matched = match_mod(m, local, stats);
        let Some(id) = matched.id.clone() else { continue };
        // An enchant is what the item is, as the passives of a cluster jewel.
        // A legacy of a Mageblood decides its price.
        let legacy = m.kind == ModKind::Unique && m.lines.first().is_some_and(|line| line.template.starts_with("Legacy of "));
        let on = legacy || matches!(m.tier, Some(1 | 2)) || m.fractured || m.corruption || m.vestigial() || m.kind == ModKind::Enchant;
        match filters.iter_mut().find(|filter| filter.id == id) {
            // An option stat (`explicit.stat_264262054|4`): the option is the value, so a second
            // line of it is the same filter, not a sum, and not a second filter the site would
            // read as the same one twice.
            Some(filter) if game == Game::Poe2 && id.contains('|') => filter.on |= on,
            Some(filter) => {
                // The same stat on another line: the site adds them up.
                let sum = sums
                    .iter_mut()
                    .find(|(seen, _)| *seen == id)
                    .expect("recorded with its filter");
                sum.1 = add_values(sum.1, matched.value);
                if matched.lower {
                    filter.max = sum.1;
                } else {
                    filter.min = sum.1;
                }
                filter.on |= on;
                filter.label = format!("{} + {}", filter.label, matched.label);
            }
            None => {
                sums.push((id.clone(), matched.value));
                let (min, max, on) = match cluster_rule(&matched) {
                    Some(rule) => rule,
                    None => (matched.value.filter(|_| !matched.lower), matched.value.filter(|_| matched.lower), on),
                };
                filters.push(Filter {
                    id,
                    min,
                    max,
                    on,
                    label: matched.label,
                    tier: m.tier,
                });
            }
        }
    }
    // A mod covered by a total that is on starts off, whatever its tier.
    for index in covered {
        let id = mods.get(index).and_then(|m| match_mod(m, local, stats).id);
        if let Some(filter) = filters[first_mod..].iter_mut().find(|filter| Some(&filter.id) == id.as_ref()) {
            filter.on = false;
        }
    }
    filters
}

/// The words a `#% increased` defence line names, per defence: armour, evasion, energy shield, ward.
const DEFENCE_WORDS: [&[&str]; 4] = [&["Armour"], &["Evasion", "Evasion Rating"], &["Energy Shield"], &["Ward"]];

/// Whether a line is a `#% increased` line of the defence at `at` (a hybrid line counts for each
/// defence it names), and no other kind of line.
fn increases_defence(template: &str, at: usize) -> bool {
    let Some(names) = template.strip_prefix("#% increased ") else { return false };
    let words: Vec<&str> = names.split(", ").flat_map(|part| part.split(" and ")).collect();
    words.iter().all(|word| DEFENCE_WORDS.iter().any(|known| known.contains(word))) && words.iter().any(|word| DEFENCE_WORDS[at].contains(word))
}

/// The flat `+# to` line of the defence at `at`.
fn adds_defence(template: &str, at: usize) -> bool {
    template == ["+# to Armour", "+# to Evasion Rating", "+# to maximum Energy Shield", "+# to Ward"][at]
}

/// Where the first defence the item has (armour, evasion, energy shield, ward: the larger the
/// value, the more precise) lies in the range its base type rolls it in, from 0 to 100. The roll
/// is the defence taken back to no quality, no local increase and no local flat: the quality
/// counts for nothing on an item whose mods say it does not raise defences. `ranges` are those of
/// the base, in the order above; a defence without a range is skipped. `None` for an item without
/// a defence that has one.
pub fn base_percentile(mods: &[Mod], props: &Properties, ranges: [Option<(u32, u32)>; 4]) -> Option<u32> {
    let totals = [props.armour, props.evasion, props.energy_shield, props.ward];
    let (at, total, (low, high)) = (0..4).find_map(|at| Some((at, totals[at]?, ranges[at].filter(|(low, high)| low < high)?)))?;
    let sum = |wanted: fn(&str, usize) -> bool| -> f64 {
        mods.iter().flat_map(|m| &m.lines).filter(|line| wanted(&line.template, at)).filter_map(|line| line.values.first()).sum()
    };
    let (increase, flat) = (sum(increases_defence), sum(adds_defence));
    let quality = if props.quality_spares_defences { 0.0 } else { f64::from(props.quality) };
    let roll = f64::from(total) / (1.0 + quality / 100.0) / (1.0 + increase / 100.0) - flat;
    let percentile = (roll - f64::from(low)) / f64::from(high - low) * 100.0;
    Some(percentile.round().clamp(0.0, 100.0) as u32)
}

/// The filters of a unique item, which is searched by its name: every matched mod, switched
/// off, with the value the item has for the minimum it is asked from once it is switched
/// on. The same unique is wanted with this roll or a better one, so nothing is taken off the
/// value. A mod in no list is not a filter.
pub fn unique_filters(mods: &[Mod], local: Local, stats: &Stats) -> Vec<Filter> {
    crate::pseudo::unrevealed(mods, true)
        .into_iter()
        .chain(crate::pseudo::uses_remaining(mods))
        .map(unrevealed_filter)
        .chain(unique_mod_filters(mods, local, stats))
        .collect()
}

/// The level from which a skill an item grants is asked for: the last two an item can roll.
const SKILL_LEVEL_ASKED: f64 = 19.0;

/// Whether a filter id is the level of a skill the item grants.
pub fn is_granted_skill(id: &str) -> bool {
    id.starts_with("skill.")
}

/// The skills a PoE 2 item grants, as its lines `Grants Skill: Level 19 Unleash` say: each asked
/// at its level or above, on from [`SKILL_LEVEL_ASKED`]. A skill without a level (the Parry of a
/// shield) and one the site does not list are no filter.
pub fn granted_skills(item: &Item, stats: &Stats) -> Vec<Filter> {
    let Some(known) = stats.get("skill") else { return Vec::new() };
    let mut filters: Vec<Filter> = Vec::new();
    for line in item.sections.iter().skip(1).flatten() {
        let Some((level, name)) = line.trim().strip_prefix("Grants Skill: Level ").and_then(|rest| rest.split_once(' ')) else { continue };
        let Ok(value) = level.parse::<f64>() else { continue };
        let Some(id) = known.get(&format!("Grants Skill: Level # {name}")).and_then(|ids| ids.first()) else { continue };
        if filters.iter().all(|filter| filter.id != *id) {
            filters.push(Filter {
                id: id.clone(),
                min: Some(value),
                max: None,
                on: value >= SKILL_LEVEL_ASKED,
                label: format!("Level {level} {name}"),
                tier: None,
            });
        }
    }
    filters
}

/// The filter of a count (unrevealed desecrated mods, uses of a tablet): at least that many.
fn unrevealed_filter(p: crate::pseudo::Pseudo) -> Filter {
    Filter { id: p.id, min: Some(p.value), max: None, on: p.on, label: p.label, tier: None }
}

fn unique_mod_filters(mods: &[Mod], local: Local, stats: &Stats) -> Vec<Filter> {
    mods.iter()
        .filter_map(|m| {
            let matched = match_mod(m, local, stats);
            Some(Filter {
                id: matched.id?,
                min: matched.value.filter(|_| !matched.lower),
                max: matched.value.filter(|_| matched.lower),
                // What corrupting gave decides the price, and a Foulborn mod says which Foulborn
                // version the item is: asked for, with its exact value.
                on: m.corruption || m.foulborn() || m.vestigial() || m.kind == ModKind::Enchant,
                label: matched.label,
                tier: m.tier,
            })
        })
        .collect()
}

/// The sum of two values of one stat; a line without a number adds nothing.
fn add_values(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a + b),
        (a, b) => a.or(b),
    }
}

/// How far under its value a filter's minimum starts, as the player chose it: not at all by
/// default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Slack {
    #[default]
    Exact,
    Five,
    Ten,
    Twenty,
}

/// A value under this is never loosened: 90% of it rounded down would ask for a level less of
/// `+2 to Level of ...`.
const SMALL: f64 = 10.0;

impl Slack {
    pub const ALL: [Slack; 4] = [Slack::Exact, Slack::Five, Slack::Ten, Slack::Twenty];

    /// The share taken off, in percent.
    pub fn percent(self) -> u32 {
        match self {
            Slack::Exact => 0,
            Slack::Five => 5,
            Slack::Ten => 10,
            Slack::Twenty => 20,
        }
    }

    /// The minimum asked for a value: the value itself when exact or small; otherwise that much
    /// under it, rounded down, or for a negative value that much over it, rounded toward zero.
    pub fn lower(self, value: f64) -> f64 {
        let percent = f64::from(self.percent());
        if percent == 0.0 || value.abs() < SMALL {
            return value;
        }
        let bound = if value < 0.0 { (value * (100.0 + percent) / 100.0).trunc() } else { (value * (100.0 - percent) / 100.0).floor() };
        // Not "-0".
        bound + 0.0
    }
}

/// The stat a fractured, crafted or desecrated mod is asked for with. The explicit stats of the site
/// count these mods too, under the same number, while the group of such a mod leaves out every item
/// that has it as a plain one: the same stat for the buyer. `Mod::own_group` keeps the group.
fn plain_id(id: String) -> String {
    match id.split_once('.') {
        Some(("fractured" | "crafted" | "desecrated", stat)) => format!("explicit.{stat}"),
        _ => id,
    }
}

/// The group of the site a mod is looked up in. The marks win over the kind.
fn group(m: &Mod) -> &'static str {
    if m.fractured {
        return "fractured";
    }
    if m.kind == ModKind::Rune {
        return "rune";
    }
    if m.desecrated {
        return "desecrated";
    }
    if m.crafted {
        return "crafted";
    }
    match &m.kind {
        ModKind::Implicit => "implicit",
        ModKind::Enchant => "enchant",
        // A brace wording the parser keeps whole, as in "Searing Exarch Implicit".
        ModKind::Other(wording) if wording.ends_with("Implicit") => "implicit",
        ModKind::Prefix | ModKind::Suffix | ModKind::Unique | ModKind::Rune | ModKind::Other(_) => "explicit",
    }
}

/// One number of a text: its value, and the range it was rolled in when the item gives one.
#[derive(Debug, Clone, Copy)]
struct Number {
    value: f64,
    range: Option<(f64, f64)>,
}

impl Number {
    /// The two ends of its range, as written, when they differ: `15(20)` has none.
    fn ends(&self) -> Option<(f64, f64)> {
        self.range.filter(|(low, high)| low != high)
    }
}

/// The numbers of a line, in order.
fn numbers(line: &ModLine) -> Vec<Number> {
    line.values
        .iter()
        .enumerate()
        .map(|(index, value)| Number {
            value: *value,
            range: line.ranges.get(index).copied().flatten(),
        })
        .collect()
}

/// What the lists hold for a text: see [`Matched`].
#[derive(Clone)]
struct Found {
    id: String,
    value: Option<f64>,
    range: Option<(f64, f64)>,
    lower: bool,
}

/// The lines of a mod as one text of the lists. The site starts the second line of a few with a
/// space (`Increases and Reductions to\n Cold and Fire Damage in Radius are transformed...`).
fn find_joined(m: &Mod, local: Local, texts: &Texts) -> Option<Found> {
    let templates: Vec<&str> = m.lines.iter().map(|line| line.template.as_str()).collect();
    let all: Vec<Number> = m.lines.iter().flat_map(numbers).collect();
    ["\n", "\n "].iter().find_map(|between| find_text(&templates.join(between), &all, texts, Place::Whole(local)))
}

/// The id of a mod, its value and the range of it: the lines as one text, then each line,
/// then the first line as the start of a longer text.
fn find_mod(m: &Mod, local: Local, texts: &Texts) -> Option<Found> {
    if m.lines.len() > 1
        && let Some(found) = find_joined(m, local, texts)
    {
        return Some(found);
    }
    // Lines of their own stats: the first that is worth having, as `27% reduced Duration` is
    // not and `25% increased effect` is, else the first found.
    let found: Vec<Found> = m.lines
        .iter()
        .filter_map(|line| find_text(&line.template, &numbers(line), texts, Place::Whole(local)))
        .collect();
    found
        .iter()
        .find(|found| found.value.is_some_and(|value| (value < 0.0) == found.lower))
        .or(found.first())
        .cloned()
        .or_else(|| {
            let line = m.lines.first()?;
            find_text(&line.template, &numbers(line), texts, Place::FirstLine)
        })
        // Last, a looser reading of each line: see [`loose`].
        .or_else(|| m.lines.iter().find_map(|line| find_text(&line.template, &numbers(line), texts, Place::Loose)))
}

/// What a text of the lists must be for a text of the item to match it.
#[derive(Debug, Clone, Copy)]
enum Place {
    /// The same text, in its local form first where the item calls for it.
    Whole(Local),
    /// The only text that starts with it and goes on with other lines. The older format
    /// writes such a mod as lines that nothing ties together.
    FirstLine,
    /// The only text that reads the same once both are made [`loose`].
    Loose,
}

/// How the value of a stat follows from the numbers of the text that matched.
#[derive(Debug, Clone, Copy)]
enum Turn {
    /// The mean of the numbers.
    Kept,
    /// The list has the opposite wording: the mean, negated.
    Negated,
    /// The list counts what the item writes as `an`: one more number, 1.
    Counted,
    /// The list has a chance where the item writes a certainty: 100.
    Certain,
}

/// The id of one text, its value and the range of it. The text is tried with `#` for every
/// number, then with numbers written out, fewest first; each time as written, then in other
/// wordings.
fn find_text(text: &str, numbers: &[Number], texts: &Texts, place: Place) -> Option<Found> {
    numberings(text, numbers).find_map(|(text, open)| {
        wordings(&text).into_iter().find_map(|(text, turn)| {
            let id = match place {
                Place::Whole(local) => find_whole(&text, local, texts),
                Place::FirstLine => find_first_line(&text, texts),
                Place::Loose => find_loose(&text, texts),
            }?;
            // The value, or one end of its range: what `pick` takes of each open number.
            let counted = |pick: &dyn Fn(&Number) -> f64| {
                let picked: Vec<f64> = open.iter().map(pick).collect();
                match turn {
                    Turn::Kept => mean(&picked),
                    Turn::Negated => mean(&picked).map(|value| -value),
                    Turn::Counted => mean(&[picked.as_slice(), &[1.0]].concat()),
                    Turn::Certain => Some(100.0),
                }
            };
            let value = counted(&|number| number.value);
            let range = if open.iter().any(|number| number.ends().is_some()) {
                let low = counted(&|number| number.ends().map_or(number.value, |(low, _)| low));
                let high = counted(&|number| number.ends().map_or(number.value, |(_, high)| high));
                // Turned around, or written from the high end: from the lower to the higher.
                low.zip(high)
                    .map(|(low, high)| (low.min(high), low.max(high)))
            } else {
                None
            };
            Some(Found {
                id: id.clone(),
                value,
                range,
                lower: lower_is_better(&text),
            })
        })
    })
}

/// The bounds of the enchants of a cluster jewel, and whether they are asked for. Its number of
/// passives is worth most at the fewest a jewel of its size can have: 2, 4 or 8, 5 for a medium
/// one with a socket. A number in that best range is asked at most, one over it at least. Its
/// jewel sockets come with its size: not asked for.
fn cluster_rule(matched: &Matched) -> Option<(Option<f64>, Option<f64>, bool)> {
    let label = matched.label.as_str();
    if label.ends_with("Added Passive Skill is a Jewel Socket") || label.ends_with("Added Passive Skills are Jewel Sockets") {
        return Some((matched.value, None, false));
    }
    if !(label.starts_with("Adds ") && label.ends_with(" Passive Skills")) {
        return None;
    }
    let value = matched.value?;
    Some(match value as u32 {
        4 | 5 => (None, Some(5.0), true),
        2 | 8 | 9 => (None, Some(value), true),
        _ => (Some(value), None, true),
    })
}

/// Whether the less of a stat is the better, by the text of the lists it matched: more damage
/// taken, higher costs and requirements, stronger curses and ailments on the player, life or mana
/// lost. A "reduced" or "less" wording found as its "increased" or "more" one has a negative
/// value, which keeps the comparison right.
pub fn lower_is_better(text: &str) -> bool {
    let raised = (text.contains("increased") || text.contains("more ")) && !text.contains("reduced") && !text.contains("less ");
    let on_you = text.contains(" on you") || text.contains(" on You");
    let suffered = ["Curse", "Chill", "Shock", "Freeze", "Ignite", "Ailment", "Poison", "Bleed"].iter().any(|word| text.contains(word));
    (raised && text.contains("Damage taken"))
        || (raised && text.contains("Attribute Requirements"))
        || (text.contains("Cost") && !text.contains("Efficiency") && (raised || text.contains("to Total")))
        || (raised && text.contains("Charges used"))
        || (raised && on_you && suffered)
        || (on_you && text.contains("expire") && text.contains("slower"))
        || text.contains("% chance to be ")
        || text.starts_with("Lose ")
        || text.contains("Hiring Fee")
}

/// The most numbers of a text for which every way of writing some of them out is tried.
const MOST_NUMBERS: usize = 6;

/// A text with `#` for every number, then with some numbers written out as the item has
/// them, fewest first: the lists keep the numbers that never vary, as in
/// `#% chance to gain Onslaught for 4 seconds on Kill`. Each comes with the numbers its
/// `#` still stand for.
fn numberings<'a>(
    text: &'a str,
    numbers: &'a [Number],
) -> impl Iterator<Item = (String, Vec<Number>)> + 'a {
    let parts: Vec<&str> = text.split('#').collect();
    let count = numbers.len();
    // Bit `n` set: the number `n` is written out.
    let mut written_out: Vec<u32> = if parts.len() == count + 1 && count <= MOST_NUMBERS {
        (1..1 << count).collect()
    } else {
        Vec::new()
    };
    written_out.sort_by_key(|numbers| numbers.count_ones());
    std::iter::once(0).chain(written_out).map(move |written| {
        if written == 0 {
            return (text.to_string(), numbers.to_vec());
        }
        let mut numbered = String::with_capacity(text.len());
        let mut open = Vec::new();
        for (index, (part, number)) in parts.iter().zip(numbers).enumerate() {
            numbered.push_str(part);
            if written & (1 << index) != 0 {
                // The text keeps the sign.
                numbered.push_str(&number.value.abs().to_string());
            } else {
                numbered.push('#');
                open.push(*number);
            }
        }
        numbered.push_str(parts[count]);
        (numbered, open)
    })
}

/// A text as written, then in the wordings the lists may have instead.
fn wordings(text: &str) -> Vec<(String, Turn)> {
    let mut wordings = vec![(text.to_string(), Turn::Kept)];
    let turned = [
        swap_sign(text),
        replace_word(text, "reduced", "increased"),
        replace_word(text, "less", "more"),
        replace_word(text, "slower", "faster"),
    ];
    wordings.extend(
        turned
            .into_iter()
            .flatten()
            .map(|text| (text, Turn::Negated)),
    );
    wordings.extend(drop_plus(text).map(|text| (text, Turn::Kept)));
    wordings.extend(drop_legacy_range(text).map(|text| (text, Turn::Kept)));
    wordings.extend(drop_empty_parens(text).map(|text| (text, Turn::Kept)));
    wordings.extend(singular_slots(text).map(|text| (text, Turn::Kept)));
    wordings.extend(count_additional(text).map(|text| (text, Turn::Counted)));
    wordings.extend(one_additional(text).into_iter().map(|text| (text, Turn::Kept)));
    wordings.extend(certain_chance(text).map(|text| (text, Turn::Certain)));
    // A cluster jewel writes its one socket in the singular: `1 Added Passive Skill is a Jewel
    // Socket`, which the lists have in the plural.
    if text.contains("Added Passive Skill is a Jewel Socket") {
        wordings.push((text.replace("Added Passive Skill is a Jewel Socket", "Added Passive Skills are Jewel Sockets"), Turn::Kept));
    }
    wordings.extend(counted_nouns(text).into_iter().map(|text| (text, Turn::Kept)));
    wordings
}

/// `# Charges` as `# Charge`, and `# Charge` as `# Charges`: the game writes the word after a
/// number in the plural or not as the number calls for, where the lists have one of the two
/// (`Utility Flasks gain # Charge every 3 seconds`). One wording per such word.
fn counted_nouns(text: &str) -> Vec<String> {
    text.match_indices("# ")
        .filter_map(|(at, _)| {
            let start = at + 2;
            let end = text[start..].find(|c: char| !c.is_alphabetic()).map_or(text.len(), |len| start + len);
            let word = &text[start..end];
            if word.len() < 3 || !word.starts_with(char::is_uppercase) {
                return None;
            }
            let turned = match word.strip_suffix('s') {
                Some(one) => one.to_owned(),
                None => format!("{word}s"),
            };
            Some(format!("{}{turned}{}", &text[..start], &text[end..]))
        })
        .collect()
}

/// `text` with its first `-#` written `+#`. The lists write a sign as `+`, at the start as
/// in `+#% to Fire Resistance` or inside as in `Minions have +#% to Fire Resistance`. The
/// dash of `#-#` is not a sign.
fn swap_sign(text: &str) -> Option<String> {
    let at = text.match_indices("-#").map(|(at, _)| at).find(|&at| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace)
    })?;
    Some(format!("{}+{}", &text[..at], &text[at + 1..]))
}

/// `Legacy of Diamond(Amethyst-Topaz)` as `Legacy of Diamond`: the lists hold each legacy of a
/// Mageblood as an option, under the bare name; the advanced copy adds the range it rolled in.
fn drop_legacy_range(text: &str) -> Option<String> {
    let rest = text.strip_prefix("Legacy of ")?;
    let at = rest.find('(')?;
    rest.ends_with(')').then(|| format!("Legacy of {}", &rest[..at]))
}

/// `Allocates Total Incineration()` as `Allocates Total Incineration`: the advanced copy of a PoE 2
/// notable adds empty parentheses to its name, the lists do not have them.
fn drop_empty_parens(text: &str) -> Option<String> {
    let rest = text.strip_prefix("Allocates ")?;
    rest.strip_suffix("()").map(|name| format!("Allocates {name}"))
}

/// `Has # Charm Slots` as `Has # Charm Slot`: the lists write the count of slots in the singular.
fn singular_slots(text: &str) -> Option<String> {
    text.starts_with("Has #").then(|| text.strip_suffix("Slots").map(|head| format!("{head}Slot")))?
}

/// `text` with every `+#` that starts a line or follows a space written `#`. The lists of the
/// second game leave the sign out (`# to maximum Energy Shield`) where the item writes `+`.
fn drop_plus(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    for (at, c) in text.char_indices() {
        let signed = c == '+' && bytes.get(at + 1) == Some(&b'#') && (at == 0 || matches!(bytes[at - 1], b' ' | b'\n'));
        if signed {
            changed = true;
        } else {
            out.push(c);
        }
    }
    changed.then_some(out)
}

/// `... an additional Arrow` as `... # additional Arrows`: the item writes one of them in
/// words where the lists have a number.
fn count_additional(text: &str) -> Option<String> {
    const WORDS: &str = "an additional ";
    let at = find_word(text, WORDS.trim_end())?;
    let rest = text[at..].strip_prefix(WORDS)?;
    let end = rest
        .find(|c: char| !c.is_alphanumeric())
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    let (noun, after) = rest.split_at(end);
    Some(format!("{}# additional {noun}s{after}", &text[..at]))
}

/// `... # additional Strongboxes` as `... an additional Strongbox`: the lists may have only the
/// one in words (a map enchant). The number stays the value.
fn one_additional(text: &str) -> Vec<String> {
    const WORDS: &str = "# additional ";
    let Some(at) = text.find(WORDS) else { return Vec::new() };
    let rest = &text[at + WORDS.len()..];
    let end = rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len());
    let (noun, after) = rest.split_at(end);
    let mut out: Vec<String> = [noun.strip_suffix("es"), noun.strip_suffix('s')]
        .into_iter()
        .flatten()
        .map(|one| format!("{}an additional {one}{after}", &text[..at]))
        .collect();
    // A noun of several words is plural in its last: `# additional Rare Chests` as `an additional
    // Rare Chest`.
    let (words, last) = rest.rsplit_once(' ').unwrap_or(("", rest));
    if !words.is_empty() {
        for one in [last.strip_suffix("es"), last.strip_suffix('s')].into_iter().flatten() {
            out.push(format!("{}an additional {words} {one}", &text[..at]));
        }
    }
    out
}

/// `Monsters gain a Frenzy Charge on Hit` as `Monsters have #% chance to gain a Frenzy Charge on
/// Hit`: the game writes a chance of 100% as a certainty.
fn certain_chance(text: &str) -> Option<String> {
    if text.contains('#') {
        return None;
    }
    let at = find_word(text, "gain")?;
    let subject = text[..at].trim_end();
    let have = if subject.ends_with('s') { "have" } else { "has" };
    Some(format!("{subject} {have} #% chance to {}", &text[at..]))
}

/// The id of a text exactly as given, in its local form first where the item calls for it.
fn find_whole<'a>(text: &str, local: Local, texts: &'a Texts) -> Option<&'a String> {
    let local_first = match local {
        Local::Weapon => true,
        Local::Armour => DEFENCES.iter().any(|word| find_word(text, word).is_some()),
        Local::None => false,
    };
    local_first
        .then(|| texts.get(&format!("{text}{LOCAL}")))
        .flatten()
        .and_then(|ids| pick(ids))
        .or_else(|| texts.get(text).and_then(|ids| pick(ids)))
}

/// The id of the only text that starts with `text` and goes on with other lines; none when
/// several do.
fn find_first_line<'a>(text: &str, texts: &'a Texts) -> Option<&'a String> {
    let start = format!("{text}\n");
    let mut longer = texts
        .range::<str, _>((Bound::Included(start.as_str()), Bound::Unbounded))
        .take_while(|(longer, _)| longer.starts_with(&start));
    let (_, ids) = longer.next()?;
    if longer.next().is_some() {
        return None;
    }
    pick(ids)
}

/// The id of the only text of the lists that reads as `text` once both are [`loose`]; none when
/// texts of several stats do. The last try, as the game and the site differ in small ways the
/// other wordings take one at a time and not together: `Has +# Charm Slots` is the site's
/// `Has # Charm Slot`, `+# metres to Dodge Roll distance` its `# metre to Dodge Roll distance`.
fn find_loose<'a>(text: &str, texts: &'a Texts) -> Option<&'a String> {
    let wanted = loose(text);
    let mut found: Option<&String> = None;
    for (listed, ids) in texts {
        // A local stat is the item's own, never a looser reading of a global one.
        if listed.ends_with(LOCAL) || loose(listed) != wanted {
            continue;
        }
        let id = pick(ids)?;
        match found {
            Some(seen) if seen != id => return None,
            _ => found = Some(id),
        }
    }
    found
}

/// A text with what the game and the site write differently taken out: the sign before a number,
/// a note in parentheses at the end (`(Gold Piles)`), the case, the plural of every word, and a
/// count the site writes as 1 (`Expeditions contain 1 Vaal Relic in Map`, which an item writes
/// with its own number).
fn loose(text: &str) -> String {
    let text = text.trim_end();
    let text = match text.rfind(" (") {
        Some(at) if text.ends_with(')') && !text[at..].contains('#') => &text[..at],
        _ => text,
    };
    let text = text.replace("+#", "#").to_lowercase();
    text.split(' ')
        .map(|word| {
            if word == "1" {
                "#".to_owned()
            } else if let Some(one) = word.strip_suffix("ies").filter(|one| one.len() > 1) {
                format!("{one}y")
            } else if ["xes", "ches", "shes", "sses", "zes"].iter().any(|end| word.ends_with(end)) {
                word[..word.len() - 2].to_owned()
            } else if word.len() > 3 && word.ends_with('s') && !word.ends_with("ss") {
                word[..word.len() - 1].to_owned()
            } else {
                word.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Stats the site lists under one text, one per kind of item: the stat number and the item class
/// it belongs to. `#% more Spell Damage` is a wand's, a staff's or a focus's own stat.
const CLASS_STATS: [&[(&str, &str)]; 3] = [
    &[("stat_586295982", "Wands"), ("stat_2886964002", "Staves"), ("stat_3217704906", "Foci")],
    &[("stat_1727490735", "Wands"), ("stat_2819922232", "Staves")],
    &[("stat_1256719186", "Flasks"), ("stat_2541588185", "Charms")],
];

/// The id of the stat that shares `id`'s text and belongs to an item of `class`, when the site
/// has one stat of that text per kind of item and `id` is another kind's: `explicit.stat_2886964002`
/// (a staff's more Spell Damage) is `explicit.stat_586295982` on a wand. The group stays.
pub fn for_class(id: &str, class: &str) -> Option<String> {
    let (group, stat) = id.split_once('.')?;
    let set = CLASS_STATS.iter().find(|set| set.iter().any(|(number, _)| *number == stat))?;
    let (own, _) = set.iter().find(|(_, of)| class == *of || class.ends_with(&format!(" {of}")))?;
    (*own != stat).then(|| format!("{group}.{own}"))
}

/// Which id to search with when a text has several: the first the site lists.
fn pick(ids: &[String]) -> Option<&String> {
    ids.first()
}

/// The mean of the numbers as the text writes them: a sign is part of the text, as in
/// `-#% to Fire Resistance`, so the number itself is taken without it.
fn mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let sum: f64 = values.iter().map(|value| value.abs()).sum();
    Some(sum / values.len() as f64)
}

/// Where `word` first stands in `text` as a word of its own, not inside a longer one.
fn find_word(text: &str, word: &str) -> Option<usize> {
    text.match_indices(word).map(|(at, _)| at).find(|&at| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// `text` with the first `from` that is a word of its own replaced by `to`.
fn replace_word(text: &str, from: &str, to: &str) -> Option<String> {
    let at = find_word(text, from)?;
    Some(format!("{}{to}{}", &text[..at], &text[at + from.len()..]))
}

fn label(m: &Mod) -> String {
    let lines: Vec<String> = m.lines.iter().map(|line| without_empty_parens(readable(line))).collect();
    lines.join("\n")
}

/// `Allocates Total Incineration()` as `Allocates Total Incineration`, `Legacy of Diamond(Amethyst-Topaz)`
/// as `Legacy of Diamond`: the empty parentheses the advanced copy of a PoE 2 notable adds, and the
/// range of named options it gives a Mageblood legacy, are not shown. A range of numbers stays.
fn without_empty_parens(text: String) -> String {
    let Some(open) = text.strip_suffix(')').and_then(|head| head.rfind('(')) else { return text };
    if text[open..].chars().any(|c| c.is_ascii_digit()) {
        return text;
    }
    text[..open].trim_end().to_owned()
}

/// The line with its numbers and without its roll ranges: the template, filled in.
fn readable(line: &ModLine) -> String {
    if line.template.matches('#').count() != line.values.len() {
        return line.text.clone();
    }
    let mut values = line.values.iter();
    let mut filled = String::with_capacity(line.text.len());
    for part in line.template.split_inclusive('#') {
        match (part.strip_suffix('#'), values.next()) {
            // The template keeps the sign.
            (Some(before), Some(value)) => {
                filled.push_str(before);
                filled.push_str(&value.abs().to_string());
            }
            _ => filled.push_str(part),
        }
    }
    filled
}
