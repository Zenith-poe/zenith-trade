//! The mods of a copied item.
//!
//! The game writes mods in two ways, and one item can hold both.
//!
//! Described: a line in braces introduces each mod and gives its kind, its name, its tier and
//! its tags, as in `{ Prefix Modifier "Fecund" (Tier: 1) — Life }`. The lines up to the next
//! brace line or the end of the section are the mod's lines.
//!
//! Marked: no brace line; every line is a mod of its own and may end in a mark in
//! parentheses, as in `35% increased Movement Speed (fractured)`. These sections come after
//! the item level. A section where a line is marked `(implicit)` or `(enchant)` holds only
//! such mods; its other lines (the area names of a logbook) are not mods. Any other mark
//! shows the section of the explicit mods. When no line is marked and the item has no brace
//! line, the explicit mods are taken to be the first section after the item level that is
//! not a list of properties, on an identified magic, rare or unique item only: elsewhere,
//! and on an item without a rarity line, that section is help text or the item's story.
//! Nothing in this format ties the lines of one mod together.
//!
//! On catalysed jewellery, the brace line of a mod the catalyst raises says by how much, as in
//! `— 20% Increased`, over the numbers as they were rolled. The item itself and the trade site
//! show the raised ones: those are the ones kept here, ranges included.
//!
//! In both, a line wholly in parentheses explains a word of the mod and is left out.

use crate::item::{Item, Rarity};

/// What follows some lines whose value does not grow with other bonuses.
const UNSCALABLE: &str = " — Unscalable Value";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModKind {
    Implicit,
    Prefix,
    Suffix,
    Unique,
    Enchant,
    /// A rune or soul core socketed in the item (PoE 2): a line marked `(rune)`.
    Rune,
    /// Anything else: the words before `Modifier` of a brace line this version does not
    /// know, as written; without brace lines, the mark of the line (`mutated`), or
    /// `explicit` for a line with no mark, with `(crafted)` or with `(fractured)`.
    Other(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModLine {
    /// The line as copied.
    pub text: String,
    /// The line with `#` for each number, without the roll ranges, the ` — Unscalable Value`
    /// tail and the mark. A sign stays where it is written: `+# to maximum Mana`.
    pub template: String,
    /// The numbers, in order. A number written with `-` in front is negative.
    pub values: Vec<f64>,
    /// For each number, the range it was rolled in when the line gives one.
    pub ranges: Vec<Option<(f64, f64)>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mod {
    pub kind: ModKind,
    pub name: Option<String>,
    pub tier: Option<u32>,
    pub tags: Vec<String>,
    pub crafted: bool,
    pub fractured: bool,
    /// A modifier the Well of Souls gave the item (`Desecrated Prefix Modifier`).
    pub desecrated: bool,
    /// An implicit that corrupting the item gave it: it decides the price, so it is never a
    /// fixed line of a unique.
    pub corruption: bool,
    /// The mod is looked up as what it is (a fractured mod that a crafter buys the item for), not
    /// as the plain stat it gives.
    pub own_group: bool,
    pub lines: Vec<ModLine>,
}

impl Mod {
    /// Whether the Foulborn mechanic changed this mod: its lines are marked `(mutated)`, or its brace line says `Foulborn Unique Modifier`.
    /// The implicit a vestigial item has: as an enchant, it is what the item is sold for.
    pub fn vestigial(&self) -> bool {
        matches!(&self.kind, ModKind::Other(kind) if kind.starts_with("Vestigial"))
    }

    pub fn foulborn(&self) -> bool {
        matches!(&self.kind, ModKind::Other(kind) if kind == "mutated" || kind.starts_with("Foulborn")) || self.tags.iter().any(|tag| tag == "mutated")
    }
}

/// The prefixes and the suffixes a rare or magic item can still take, in that order: three of
/// each on a rare, two on a rare jewel, one on a magic item. A crafted or fractured mod fills its
/// slot like any other. `None` for an item that is not an identified rare or magic item.
pub fn open_affixes(item: &Item, mods: &[Mod]) -> Option<(u32, u32)> {
    if !item.identified {
        return None;
    }
    let cap: u32 = match item.rarity {
        crate::item::Rarity::Magic => 1,
        crate::item::Rarity::Rare if item.class.contains("Jewel") => 2,
        crate::item::Rarity::Rare => 3,
        _ => return None,
    };
    let count = |kind: ModKind| mods.iter().filter(|parsed| parsed.kind == kind).count() as u32;
    Some((cap.saturating_sub(count(ModKind::Prefix)), cap.saturating_sub(count(ModKind::Suffix))))
}

pub fn parse_mods(item: &Item) -> Vec<Mod> {
    let sections = item.sections.get(1..).unwrap_or_default();
    let described = sections.iter().flatten().any(|line| is_brace_line(line));
    // Marked mods come after the item level; before it, `(augmented)` and `(unmet)` end
    // properties and requirements.
    let item_level = sections
        .iter()
        .position(|section| section.iter().any(|line| line.starts_with("Item Level: ")));
    let after_item_level = |index: usize| item_level.is_some_and(|at| index > at);
    let marked_explicit = sections
        .iter()
        .enumerate()
        .any(|(index, section)| after_item_level(index) && marks_of(section) == Marks::Explicit);
    let mut unmarked_explicit = !described
        && !marked_explicit
        && item.identified
        && matches!(item.rarity, Rarity::Magic | Rarity::Rare | Rarity::Unique);

    let mut mods = Vec::new();
    for (index, section) in sections.iter().enumerate() {
        if section.iter().any(|line| is_brace_line(line)) {
            described_mods(section, item.catalyst.is_some(), &mut mods);
        } else if after_item_level(index) {
            match marks_of(section) {
                Marks::Own => marked_mods(section, true, &mut mods),
                Marks::Explicit => marked_mods(section, false, &mut mods),
                Marks::None if unmarked_explicit && !is_properties(section) => {
                    marked_mods(section, false, &mut mods);
                    unmarked_explicit = false;
                }
                Marks::None => {}
            }
        }
    }
    // A corrupted PoE 2 item writes what corrupting gave it as an enchant: it is its corruption
    // mod. Not a notable a jewel allocates, which comes from elsewhere.
    if item.game == crate::game::Game::Poe2 && item.corrupted {
        for m in mods.iter_mut().filter(|m| m.kind == ModKind::Enchant) {
            m.corruption = !m.lines.iter().any(|line| line.template.starts_with("Allocates "));
        }
    }
    mods
}

/// The lines of a section without the reminder text the game writes over several lines in
/// brackets, under a keystone mod: `(You can only have one Herald` ... `Your Aura Skills are
/// Disabled)`. A reminder on one line is left out by `parse_line`.
fn without_reminders(section: &[String]) -> Vec<&String> {
    let mut inside = false;
    section
        .iter()
        .filter(|line| {
            let text = line.trim();
            if inside {
                inside = !text.ends_with(')');
                return false;
            }
            if text.starts_with('(') && !text.ends_with(')') {
                inside = true;
                return false;
            }
            true
        })
        .collect()
}

fn is_brace_line(line: &str) -> bool {
    line.starts_with('{')
}

/// The mods of a section that has brace lines. Lines before the first brace line belong to
/// no mod; a brace line that no line follows gives no mod. `catalysed`: the numbers are raised by
/// what the brace line says.
fn described_mods(section: &[String], catalysed: bool, mods: &mut Vec<Mod>) {
    let mut current: Option<Mod> = None;
    let mut increase = None;
    for line in without_reminders(section) {
        let raised = increase.filter(|_| !line.trim_end().ends_with(UNSCALABLE)).map(|percent| raised(line, percent));
        let line = raised.as_deref().unwrap_or(line);
        if let Some(described) = parse_brace_line(line) {
            increase = increase_of(line).filter(|_| catalysed);
            mods.extend(current.replace(described).filter(has_lines));
        } else if let Some(current) = current.as_mut()
            && let Some((line, mark)) = parse_line(line)
        {
            current.crafted |= mark == Some("crafted");
            current.fractured |= mark == Some("fractured");
            if mark == Some("mutated") && !current.tags.iter().any(|tag| tag == "mutated") {
                current.tags.push("mutated".to_owned());
            }
            current.lines.push(line);
        }
    }
    mods.extend(current.filter(has_lines));
}

/// The number of `— 20% Increased` in a brace line.
fn increase_of(line: &str) -> Option<f64> {
    line.split('—').find_map(|part| part.trim().trim_end_matches('}').trim_end().strip_suffix("% Increased")?.parse().ok())
}

/// A line with its rolls raised by `percent`, and the ranges they were rolled in with them: each
/// number that gives its range, or the only number of a line without any. The game drops what is
/// under the last digit it shows. A brace line is left as it is.
fn raised(line: &str, percent: f64) -> String {
    if is_brace_line(line) || line.trim_start().starts_with('(') {
        return line.to_owned();
    }
    let up = |number: f64, whole: bool| {
        let digits = if whole { 1.0 } else { 100.0 };
        // The small part keeps 50 raised by 10% from coming out as 54.
        let value = (number.abs() * (100.0 + percent) / 100.0 * digits + 1e-6).floor() / digits;
        if number < 0.0 { -value } else { value }
    };
    let alone = line.chars().fold((0, false), |(count, inside), c| (count + usize::from(c.is_ascii_digit() && !inside), c.is_ascii_digit() || (inside && c == '.'))).0 == 1;
    let mut out = String::with_capacity(line.len() + 8);
    let mut rest = line;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let (before, from_number) = rest.split_at(start);
        let (number, after_number) = take_number(from_number);
        let (range, after) = take_range(after_number);
        out.push_str(before);
        match range {
            Some((low, high)) => {
                let whole = [number, low, high].iter().all(|value| value.fract() == 0.0);
                out.push_str(&up(number, whole).to_string());
                out.push_str(&if low == high { format!("({})", up(low, whole)) } else { format!("({}-{})", up(low, whole), up(high, whole)) });
            }
            None if alone => out.push_str(&up(number, number.fract() == 0.0).to_string()),
            None => out.push_str(&from_number[..from_number.len() - after_number.len()]),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn has_lines(parsed: &Mod) -> bool {
    !parsed.lines.is_empty()
}

/// `{ <words> Modifier "<name>" (Tier: <n>) — <tag>, <tag> }`, where the name, the tier and
/// the tags may each be missing.
fn parse_brace_line(line: &str) -> Option<Mod> {
    let inner = line.trim_end().strip_prefix('{')?;
    let inner = inner.strip_suffix('}').unwrap_or(inner).trim();
    let (wording, rest) = match inner.split_once("Modifier") {
        Some((wording, rest)) => (wording.trim(), rest.trim_start()),
        // `Corruption Enhancement — Speed` has no such word: its tags start at the dash.
        None => inner.find('—').map_or((inner, ""), |dash| (inner[..dash].trim_end(), &inner[dash..])),
    };

    let mut known = wording;
    let crafted = strip_words(&mut known, "Master Crafted ") || strip_words(&mut known, "Crafted ");
    let fractured = strip_words(&mut known, "Fractured ");
    let desecrated = strip_words(&mut known, "Desecrated ");
    let kind = match known {
        "Prefix" => ModKind::Prefix,
        "Suffix" => ModKind::Suffix,
        "Unique" => ModKind::Unique,
        // PoE 2 writes the enchant group `Enhancement`.
        "Enchant" | "Enhancement" | "Corruption Enhancement" => ModKind::Enchant,
        // An implicit that corrupting the item gave it.
        "Implicit" | "Corruption Implicit" => ModKind::Implicit,
        _ => ModKind::Other(wording.to_string()),
    };

    let (name, rest) = match rest.strip_prefix('"').and_then(|rest| rest.split_once('"')) {
        Some((name, rest)) => (Some(name), rest),
        None => (None, rest),
    };
    let mut parts = rest.split('—');
    let tier = parts
        .next()
        .and_then(|details| details.split_once("(Tier: "))
        .and_then(|(_, tier)| tier.split_once(')'))
        .and_then(|(tier, _)| tier.trim().parse().ok());
    // A part with a number, as in "— 178% Increased", is a note on the mod, not its tags.
    let tags = parts
        .filter(|part| !part.contains(|c: char| c.is_ascii_digit()))
        .flat_map(|part| part.split(','))
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_string)
        .collect();

    Some(Mod {
        kind,
        // Some mods are written with the name "".
        name: name.filter(|name| !name.is_empty()).map(str::to_string),
        tier,
        tags,
        crafted,
        fractured,
        desecrated,
        corruption: matches!(known, "Corruption Implicit" | "Corruption Enhancement"),
        own_group: false,
        lines: Vec::new(),
    })
}

fn strip_words(text: &mut &str, words: &str) -> bool {
    match text.strip_prefix(words) {
        Some(rest) => {
            *text = rest;
            true
        }
        None => false,
    }
}

/// What the marks of a section without brace lines say about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marks {
    /// No line is marked.
    None,
    /// A line is marked `(implicit)` or `(enchant)`: these mods have a section of their own.
    Own,
    /// A line carries another mark: the section of the explicit mods.
    Explicit,
}

fn marks_of(section: &[String]) -> Marks {
    let mut marks = Marks::None;
    for line in section {
        match split_mark(without_unscalable(line.trim())).1 {
            Some("implicit" | "enchant") => return Marks::Own,
            Some(_) => marks = Marks::Explicit,
            None => {}
        }
    }
    marks
}

/// Every line of the section as a mod of its own; with `marked_only`, the marked lines only.
fn marked_mods(section: &[String], marked_only: bool, mods: &mut Vec<Mod>) {
    for line in without_reminders(section) {
        let Some((line, mark)) = parse_line(line) else {
            continue;
        };
        if marked_only && mark.is_none() {
            continue;
        }
        if mark == Some("rune")
            && let Some(last) = mods.last_mut()
            && last.kind == ModKind::Rune
            && last.lines.len() == 1
            && ends_unfinished(&last.lines[0].template)
        {
            // A rune mod the game wrapped over two lines, each with its own mark.
            let first = last.lines[0].text.trim_end_matches(" (rune)");
            if let Some((joined, _)) = parse_line(&format!("{first} {}", line.text)) {
                last.lines[0] = joined;
                continue;
            }
        }
        let kind = match mark {
            Some("implicit") => ModKind::Implicit,
            Some("enchant") => ModKind::Enchant,
            Some("rune") => ModKind::Rune,
            Some("crafted" | "fractured") | None => ModKind::Other("explicit".to_string()),
            Some(other) => ModKind::Other(other.to_string()),
        };
        mods.push(Mod {
            kind,
            name: None,
            tier: None,
            tags: Vec::new(),
            crafted: mark == Some("crafted"),
            fractured: mark == Some("fractured"),
            desecrated: false,
            corruption: false,
            own_group: false,
            lines: vec![line],
        });
    }
}

/// Whether a mod line stops on a connecting word, so the next line goes on with it.
fn ends_unfinished(template: &str) -> bool {
    template
        .rsplit(' ')
        .next()
        .is_some_and(|word| matches!(word, "of" | "to" | "for" | "per" | "than" | "every" | "a" | "the"))
}

/// Whether every line is `<name>: <value>`, as in `Monster Level: 83`.
fn is_properties(section: &[String]) -> bool {
    section
        .iter()
        .all(|line| line.contains(": ") || line.trim_end().ends_with(':'))
}

/// A line of a mod and its mark, or `None` for an empty line or a help line.
fn parse_line(line: &str) -> Option<(ModLine, Option<&str>)> {
    let text = line.trim();
    if crate::item::Influence::from_line(text).is_some() {
        return None;
    }
    let (body, mark) = split_mark(without_unscalable(text));
    let body = without_unscalable(body);
    if body.is_empty() || (body.starts_with('(') && body.ends_with(')')) {
        return None;
    }

    let mut template = String::with_capacity(body.len());
    let mut values = Vec::new();
    let mut ranges = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let (before, from_number) = rest.split_at(start);
        let (number, after) = take_number(from_number);
        let (range, after) = take_range(after);
        template.push_str(before);
        template.push('#');
        values.push(if is_minus(before) { -number } else { number });
        ranges.push(range);
        rest = after;
    }
    template.push_str(rest);

    let line = ModLine {
        text: text.to_string(),
        template,
        values,
        ranges,
    };
    Some((line, mark))
}

fn without_unscalable(line: &str) -> &str {
    let line = line.strip_suffix(UNSCALABLE).unwrap_or(line).trim_end();
    // A reminder the game cut short: `Map is occupied by The Purifier(...)`.
    line.strip_suffix("(...)").unwrap_or(line).trim_end()
}

/// Splits `<text> (<mark>)`, where the mark is one word in lower case, as in `(implicit)`.
fn split_mark(line: &str) -> (&str, Option<&str>) {
    line.strip_suffix(')')
        .and_then(|line| line.rsplit_once(" ("))
        .filter(|(_, mark)| !mark.is_empty() && mark.chars().all(|c| c.is_ascii_lowercase()))
        .map_or((line, None), |(text, mark)| (text.trim_end(), Some(mark)))
}

/// Whether the text before a number ends in a minus sign rather than in the dash of a word
/// or of `8-15`.
fn is_minus(before: &str) -> bool {
    before
        .strip_suffix('-')
        .is_some_and(|before| !before.ends_with(|c: char| c.is_alphanumeric() || c == ')'))
}

/// The number `text` starts with, digits then an optional `.` and digits, and what follows.
fn take_number(text: &str) -> (f64, &str) {
    let digits = |text: &str| {
        text.find(|c: char| !c.is_ascii_digit())
            .unwrap_or(text.len())
    };
    let mut end = digits(text);
    if let Some(fraction) = text[end..].strip_prefix('.')
        && digits(fraction) > 0
    {
        end += 1 + digits(fraction);
    }
    (text[..end].parse().unwrap_or(0.0), &text[end..])
}

/// The roll range right after a number, `(92-100)` or `(20)`, and what follows it.
fn take_range(text: &str) -> (Option<(f64, f64)>, &str) {
    let parsed = text.strip_prefix('(').and_then(|inner| {
        let (low, inner) = take_bound(inner)?;
        if let Some(after) = inner.strip_prefix(')') {
            return Some(((low, low), after));
        }
        let (high, inner) = take_bound(inner.strip_prefix('-')?)?;
        Some(((low, high), inner.strip_prefix(')')?))
    });
    match parsed {
        Some((range, after)) => (Some(range), after),
        None => (None, text),
    }
}

/// One end of a roll range, which may be negative.
fn take_bound(text: &str) -> Option<(f64, &str)> {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(digits) => (-1.0, digits),
        None => (1.0, text),
    };
    if !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let (number, after) = take_number(digits);
    Some((sign * number, after))
}
