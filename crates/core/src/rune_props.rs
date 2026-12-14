//! An item's numbers (defences, physical damage) with other runes in its sockets.
//!
//! The numbers a copied item shows already hold its runes. [`with_runes`] takes the old runes
//! out and puts the new ones in, with the same maths as [`crate::matching::base_percentile`]:
//! the quality is a multiplier of its own, the local increases of the item and its runes add up
//! in another, and the local flats come before both.

use crate::mods::{Mod, ModKind};
use crate::props::Properties;
use crate::runes::RuneLine;

/// The elements a weapon adds damage of, in the order the game lists them.
const ELEMENTS: [&str; 3] = ["Fire", "Cold", "Lightning"];

/// What a set of lines gives to the numbers of an item.
#[derive(Debug, Clone, PartialEq, Default)]
struct Sums {
    /// The local `#% increased` of armour, evasion, energy shield and ward.
    defence_increase: [f64; 4],
    /// The local flat of the same four.
    defence_flat: [f64; 4],
    physical_increase: f64,
    physical_flat: (f64, f64),
    attack_speed_increase: f64,
    /// The flat damage of each element, in `ELEMENTS` order.
    elemental_flat: [(f64, f64); 3],
    /// Which elements a line named.
    elemental_named: [bool; 3],
}

impl Sums {
    fn add(&mut self, template: &str, values: &[f64]) {
        for at in 0..4 {
            if increases_defence(template, at) {
                self.defence_increase[at] += values.first().copied().unwrap_or(0.0);
            }
            if template == FLAT_DEFENCES[at] {
                self.defence_flat[at] += values.first().copied().unwrap_or(0.0);
            }
        }
        let range = || Some((*values.first()?, *values.get(1)?));
        match template {
            "#% increased Physical Damage" => self.physical_increase += values.first().copied().unwrap_or(0.0),
            "#% increased Attack Speed" => self.attack_speed_increase += values.first().copied().unwrap_or(0.0),
            "Adds # to # Physical Damage" => {
                if let Some((low, high)) = range() {
                    self.physical_flat = (self.physical_flat.0 + low, self.physical_flat.1 + high);
                }
            }
            _ => {
                for (at, element) in ELEMENTS.iter().enumerate() {
                    if template == format!("Adds # to # {element} Damage") {
                        self.elemental_named[at] = true;
                        if let Some((low, high)) = range() {
                            self.elemental_flat[at] = (self.elemental_flat[at].0 + low, self.elemental_flat[at].1 + high);
                        }
                    }
                }
            }
        }
    }
}

const FLAT_DEFENCES: [&str; 4] = ["+# to Armour", "+# to Evasion Rating", "+# to maximum Energy Shield", "+# to Ward"];

/// The words a `#% increased` defence line names, per defence: armour, evasion, energy shield, ward.
const DEFENCE_WORDS: [&[&str]; 4] = [&["Armour"], &["Evasion", "Evasion Rating"], &["Energy Shield"], &["Ward"]];

/// Whether a line is a `#% increased` line of the defence at `at` (a hybrid line counts for each
/// defence it names), and no other kind of line.
fn increases_defence(template: &str, at: usize) -> bool {
    let Some(names) = template.strip_prefix("#% increased ") else { return false };
    let words: Vec<&str> = names.split(", ").flat_map(|part| part.split(" and ")).collect();
    words.iter().all(|word| DEFENCE_WORDS.iter().any(|known| known.contains(word))) && words.iter().any(|word| DEFENCE_WORDS[at].contains(word))
}

/// A value taken back to its base (no quality, no increase, no old rune flat) and built up again.
fn rebuild(value: f64, quality: f64, old: (f64, f64, f64), new: (f64, f64)) -> f64 {
    let (rune_flat, other_increase, rune_increase) = old;
    let base = value / (1.0 + quality / 100.0) / (1.0 + (other_increase + rune_increase) / 100.0) - rune_flat;
    (base + new.0).max(0.0) * (1.0 + quality / 100.0) * (1.0 + (other_increase + new.1) / 100.0)
}

/// The properties as if the item's rune lines were `new`; an empty `new` is empty sockets.
/// Changed: the defences, the physical damage, the elemental damage a rune adds and the attacks per
/// second a rune speeds up. A line that touches none of these changes nothing.
pub fn with_runes(props: &Properties, mods: &[Mod], new: &[RuneLine]) -> Properties {
    let (mut explicit, mut old, mut added) = (Sums::default(), Sums::default(), Sums::default());
    for m in mods {
        let sums = if m.kind == ModKind::Rune { &mut old } else { &mut explicit };
        for line in &m.lines {
            sums.add(&line.template, &line.values);
        }
    }
    for line in new {
        added.add(&line.text, &line.values);
    }
    if old == added {
        return props.clone();
    }
    let mut out = props.clone();

    let quality = if props.quality_spares_defences { 0.0 } else { f64::from(props.quality) };
    let fields = [&mut out.armour, &mut out.evasion, &mut out.energy_shield, &mut out.ward];
    for (at, field) in fields.into_iter().enumerate() {
        if let Some(total) = *field {
            let value = rebuild(
                f64::from(total),
                quality,
                (old.defence_flat[at], explicit.defence_increase[at], old.defence_increase[at]),
                (added.defence_flat[at], added.defence_increase[at]),
            );
            *field = Some(value.round() as u32);
        }
    }

    if let Some((low, high)) = props.physical {
        let quality = if props.quality_spares_physical { 0.0 } else { f64::from(props.quality) };
        let scale = |value: f64, old_flat: f64, new_flat: f64| {
            rebuild(value, quality, (old_flat, explicit.physical_increase, old.physical_increase), (new_flat, added.physical_increase)).round()
        };
        out.physical = Some((scale(low, old.physical_flat.0, added.physical_flat.0), scale(high, old.physical_flat.1, added.physical_flat.1)));
    }

    if let Some(speed) = props.attacks_per_second {
        if old.attack_speed_increase != added.attack_speed_increase {
            let pool = 100.0 + explicit.attack_speed_increase;
            let value = speed / (pool + old.attack_speed_increase) * (pool + added.attack_speed_increase);
            out.attacks_per_second = Some((value * 100.0).round() / 100.0);
        }
    }

    out.elemental = elemental_with(&props.elemental, &explicit, &old, &added);
    out
}

/// The elemental ranges with the old runes' damage taken out and the new runes' put in. The ranges
/// are listed in the game's element order, so the elements the item's lines name tell which range
/// is which; when they do not fit the ranges, the new damage is only added as it is.
fn elemental_with(ranges: &[(f64, f64)], explicit: &Sums, old: &Sums, added: &Sums) -> Vec<(f64, f64)> {
    let named_by = |sums: &Sums, at: usize| sums.elemental_named[at];
    let present: Vec<usize> = (0..3).filter(|&at| named_by(explicit, at) || named_by(old, at)).collect();
    if present.len() != ranges.len() {
        let mut out = ranges.to_vec();
        out.extend((0..3).filter(|&at| added.elemental_named[at]).map(|at| added.elemental_flat[at]));
        return out;
    }
    let mut by_element: [Option<(f64, f64)>; 3] = [None; 3];
    for (&at, &range) in present.iter().zip(ranges) {
        by_element[at] = Some(range);
    }
    (0..3)
        .filter_map(|at| {
            let (old_low, old_high) = old.elemental_flat[at];
            let (new_low, new_high) = added.elemental_flat[at];
            let (low, high) = match by_element[at] {
                Some((low, high)) => (low - old_low + new_low, high - old_high + new_high),
                None if added.elemental_named[at] => (new_low, new_high),
                None => return None,
            };
            // An element only the removed runes gave is gone.
            let kept = named_by(explicit, at) || named_by(added, at);
            kept.then_some((low.max(0.0), high.max(0.0)))
        })
        .collect()
}
