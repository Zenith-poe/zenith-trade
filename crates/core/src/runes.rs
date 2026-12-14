//! PoE 2 socketables (runes, soul cores, idols, talismans): what each one gives an item, and
//! which ones sit in an item's sockets.

use crate::item::Item;
use crate::mods::{ModKind, parse_mods};
use crate::props::parse_properties;

/// The picker tab a socketable is listed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuneTab {
    Rune,
    SoulCore,
    Idol,
    Talisman,
    /// No longer drops; kept so the lines of older items are still recognised.
    Legacy,
    Other,
}

/// One line a socketable gives an item.
#[derive(Debug, Clone, PartialEq)]
pub struct RuneLine {
    /// The trade stat, `rune.stat_*`.
    pub stat: String,
    /// The text with `#` for each number, as a mod line's template: `#% increased Physical Damage`.
    pub text: String,
    /// The numbers, in order.
    pub values: Vec<f64>,
}

/// What a socketable gives to items of some classes.
#[derive(Debug, Clone, PartialEq)]
pub struct RuneEffect {
    /// The item classes, as the copied text names them: `Body Armours`, `Bows`.
    pub classes: Vec<String>,
    pub lines: Vec<RuneLine>,
}

/// A rune, soul core, idol or talisman.
#[derive(Debug, Clone, PartialEq)]
pub struct RuneDef {
    pub name: String,
    pub tab: RuneTab,
    /// The row of its tab it is listed in: `lesser`, `normal`, `greater`, `perfect`, `special`...
    pub tier: String,
    /// The level an item needs to take it, when it has one.
    pub level: Option<u32>,
    /// The picture's address.
    pub icon: String,
    pub effects: Vec<RuneEffect>,
}

impl RuneDef {
    /// What it gives an item of this class; `None` when it cannot go in one.
    pub fn effect_for(&self, class: &str) -> Option<&RuneEffect> {
        self.effects.iter().find(|effect| effect.classes.iter().any(|c| c == class))
    }
}

/// The classes that can hold sockets, as the copied text names them.
const SOCKETED: [&str; 29] = [
    "Body Armours", "Helmets", "Gloves", "Boots", "Shields", "Tower Shields", "Crest Shields", "Targes", "Bucklers", "Foci", "Quivers", "Claws", "Daggers", "Bows", "Crossbows", "Staves", "Quarterstaves", "Wands", "Sceptres",
    "Spears", "Flails", "Traps", "Talismans", "One Hand Maces", "Two Hand Maces", "One Hand Swords", "Two Hand Swords", "One Hand Axes", "Two Hand Axes",
];

/// The sockets a base of this class normally has at most: two on a body armour and on every
/// two-handed weapon, one on the other classes. More comes from a corruption.
pub fn normal_sockets(class: &str) -> u32 {
    const TWO: [&str; 9] = ["Body Armours", "Two Hand Swords", "Two Hand Axes", "Two Hand Maces", "Quarterstaves", "Staves", "Bows", "Crossbows", "Talismans"];
    if TWO.contains(&class) { 2 } else { 1 }
}

/// One filled socket.
#[derive(Debug, Clone, PartialEq)]
pub enum Socket {
    /// A socketable of the list given to `read_sockets`, by its index.
    Known(usize),
    /// A line no socketable explains, as written.
    Unknown(Vec<String>),
}

/// What sits in an item's sockets.
#[derive(Debug, Clone, PartialEq)]
pub struct Sockets {
    pub filled: Vec<Socket>,
    /// The sockets with nothing in them.
    pub empty: u32,
}

/// The rune lines of an item, merged by template: each one with its summed values and the lines
/// as written.
struct Merged {
    template: String,
    values: Vec<f64>,
    written: Vec<String>,
}

fn tier_rank(tier: &str) -> u32 {
    match tier {
        "lesser" => 1,
        "normal" => 2,
        "greater" => 3,
        "perfect" => 4,
        _ => 0,
    }
}

fn same_values(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

/// What an item's sockets hold, and how many are empty.
///
/// Identical socketables show as one line with the summed values (two 18% runes give 36%), and
/// two different ones with the same text merge too. So the fewest socketables whose lines add up
/// exactly to the item's rune lines are looked for, up to the socket count plus two. When two
/// splits need as many socketables, the one with the higher tiers wins. A line no split explains
/// is one `Unknown` socket. An item with no `Sockets:` line has none, unless it is gear that is
/// not corrupted: it has the normal count of its class.
pub fn read_sockets(item: &Item, defs: &[RuneDef]) -> Sockets {
    let shown = parse_properties(item).rune_sockets;
    let gear = SOCKETED.contains(&item.class.as_str());
    let total = match shown {
        Some(shown) if item.corrupted => shown,
        Some(shown) => shown.max(normal_sockets(&item.class)),
        None if gear && !item.corrupted => normal_sockets(&item.class),
        None => 0,
    };

    let mut merged: Vec<Merged> = Vec::new();
    for m in parse_mods(item).iter().filter(|m| m.kind == ModKind::Rune) {
        for line in &m.lines {
            match merged.iter_mut().find(|g| g.template == line.template && g.values.len() == line.values.len()) {
                Some(g) => {
                    for (sum, value) in g.values.iter_mut().zip(&line.values) {
                        *sum += value;
                    }
                    g.written.push(line.text.clone());
                }
                None => merged.push(Merged { template: line.template.clone(), values: line.values.clone(), written: vec![line.text.clone()] }),
            }
        }
    }

    // Only socketables whose every line is one of the item's.
    let candidates: Vec<usize> = (0..defs.len())
        .filter(|&i| {
            defs[i].effect_for(&item.class).is_some_and(|e| !e.lines.is_empty() && e.lines.iter().all(|l| merged.iter().any(|g| g.template == l.text && g.values.len() == l.values.len())))
        })
        .collect();

    let cap = (total as usize + 2).min(8);
    let mut best: Option<(usize, usize, u32, Vec<usize>)> = None; // (covered, count, tiers, picks)
    let mut picks: Vec<usize> = Vec::new();
    search(item, defs, &merged, &candidates, 0, cap, &mut picks, &mut best);

    let picks = best.map(|b| b.3).unwrap_or_default();
    let mut explained = vec![false; merged.len()];
    let mut filled: Vec<Socket> = picks.iter().map(|&i| Socket::Known(i)).collect();
    for &i in &picks {
        for line in &defs[i].effect_for(&item.class).unwrap().lines {
            if let Some(at) = merged.iter().position(|g| g.template == line.text) {
                explained[at] = true;
            }
        }
    }
    for (g, done) in merged.iter().zip(&explained) {
        if !done {
            filled.extend(g.written.iter().map(|text| Socket::Unknown(vec![text.clone()])));
        }
    }
    let empty = total.saturating_sub(filled.len() as u32);
    Sockets { filled, empty }
}

/// Tries every set of socketables, in increasing order of index, and keeps the best: the most
/// item lines explained, then the fewest socketables, then the highest tiers.
#[allow(clippy::too_many_arguments)]
fn search(item: &Item, defs: &[RuneDef], merged: &[Merged], candidates: &[usize], from: usize, cap: usize, picks: &mut Vec<usize>, best: &mut Option<(usize, usize, u32, Vec<usize>)>) {
    if let Some(covered) = covered_lines(item, defs, merged, picks) {
        let tiers: u32 = picks.iter().map(|&i| tier_rank(&defs[i].tier)).sum();
        let key = (covered, picks.len(), tiers);
        let better = match best {
            None => true,
            Some((c, n, t, _)) => covered > *c || (covered == *c && (picks.len() < *n || (picks.len() == *n && tiers > *t))),
        };
        if better {
            *best = Some((key.0, key.1, key.2, picks.clone()));
        }
    }
    if picks.len() >= cap {
        return;
    }
    for at in from..candidates.len() {
        picks.push(candidates[at]);
        search(item, defs, merged, candidates, at, cap, picks, best);
        picks.pop();
    }
}

/// How many item lines the picks explain; `None` when they do not add up exactly to any line
/// they touch.
fn covered_lines(item: &Item, defs: &[RuneDef], merged: &[Merged], picks: &[usize]) -> Option<usize> {
    let mut sums: Vec<Vec<f64>> = merged.iter().map(|g| vec![0.0; g.values.len()]).collect();
    let mut touched = vec![false; merged.len()];
    for &i in picks {
        for line in &defs[i].effect_for(&item.class)?.lines {
            let at = merged.iter().position(|g| g.template == line.text && g.values.len() == line.values.len())?;
            for (sum, value) in sums[at].iter_mut().zip(&line.values) {
                *sum += value;
            }
            touched[at] = true;
        }
    }
    let mut covered = 0;
    for at in 0..merged.len() {
        if touched[at] {
            if !same_values(&sums[at], &merged[at].values) {
                return None;
            }
            covered += 1;
        }
    }
    Some(covered)
}
