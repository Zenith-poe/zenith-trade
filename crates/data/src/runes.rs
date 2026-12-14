//! The PoE 2 socketables, from `runes.json`: see `tools/gen-runes.py` and THIRD_PARTY_NOTICES.

use std::sync::OnceLock;
use zenith_core::runes::{RuneDef, RuneEffect, RuneLine, RuneTab};

const RUNES: &str = include_str!("../runes.json");

/// One line: the stat, the text, the numbers.
type RawLine = (String, String, Vec<f64>);
/// A row: name, tab, tier, level, icon, and the effects (classes and lines).
type RawRow = (String, String, String, Option<u32>, String, Vec<(Vec<String>, Vec<RawLine>)>);

#[derive(serde::Deserialize)]
struct File {
    runes: Vec<RawRow>,
}

fn tab(name: &str) -> RuneTab {
    match name {
        "rune" => RuneTab::Rune,
        "soulcore" => RuneTab::SoulCore,
        "idol" => RuneTab::Idol,
        "talisman" => RuneTab::Talisman,
        "legacy" => RuneTab::Legacy,
        _ => RuneTab::Other,
    }
}

/// Every rune, soul core, idol and talisman that can sit in a socket.
pub fn runes() -> &'static [RuneDef] {
    static ALL: OnceLock<Vec<RuneDef>> = OnceLock::new();
    ALL.get_or_init(|| {
        let file: File = serde_json::from_str(RUNES).unwrap_or(File { runes: Vec::new() });
        file.runes
            .into_iter()
            .map(|(name, tab_name, tier, level, icon, effects)| RuneDef {
                name,
                tab: tab(&tab_name),
                tier,
                level,
                icon,
                effects: effects
                    .into_iter()
                    .map(|(classes, lines)| RuneEffect {
                        classes,
                        lines: lines.into_iter().map(|(stat, text, values)| RuneLine { stat, text, values }).collect(),
                    })
                    .collect(),
            })
            .collect()
    })
}
