//! The prices of the second game, from poe.ninja: one answer per type, put
//! together into one list whose amounts are in exalted orbs.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;

use crate::fetch::{FetchError, get};
use crate::list::{Base, ParseError, Price, PriceList};

/// Where the answers come from.
const HOST: &str = "https://poe.ninja";
const EXCHANGE_PATH: &str = "/poe2/api/economy/exchange/current/overview";
const STASH_PATH: &str = "/poe2/api/economy/stash/current/item/overview";

/// The wait between two requests: the source is asked politely.
const PAUSE: Duration = Duration::from_secs(1);

/// The types of stackable items, one request each.
pub const EXCHANGE_TYPES: [&str; 15] = [
    "Currency",
    "Fragments",
    "Runes",
    "SoulCores",
    "Ritual",
    "Essences",
    "UncutGems",
    "LineageSupportGems",
    "Idols",
    "Abyss",
    "Expedition",
    "Delirium",
    "Breach",
    "Verisium",
    "Forgemarks",
];

/// The types of unique items, one request each.
pub const UNIQUE_TYPES: [&str; 8] = [
    "UniqueWeapons",
    "UniqueArmours",
    "UniqueAccessories",
    "UniqueFlasks",
    "UniqueCharms",
    "UniqueJewels",
    "UniqueTablets",
    "UniqueSanctumRelics",
];

/// Gets every type for `league`: the type and the body of each answer, as
/// received. A type that answers with an HTTP error is left out; a
/// rate limit, a browser check or a network failure ends the download. One request per second.
pub fn fetch(league: &str, user_agent: &str) -> Result<Vec<(String, String)>, FetchError> {
    fetch_from(HOST, league, user_agent, PAUSE)
}

/// [`fetch`] over another host, with another pause: what the tests use.
pub(crate) fn fetch_from(
    host: &str,
    league: &str,
    user_agent: &str,
    pause: Duration,
) -> Result<Vec<(String, String)>, FetchError> {
    let types = EXCHANGE_TYPES
        .iter()
        .map(|kind| (*kind, EXCHANGE_PATH))
        .chain(UNIQUE_TYPES.iter().map(|kind| (*kind, STASH_PATH)));
    let mut parts = Vec::new();
    for (at, (kind, path)) in types.enumerate() {
        if at > 0 && !pause.is_zero() {
            std::thread::sleep(pause);
        }
        match get(
            &format!("{host}{path}"),
            &[("league", league), ("type", kind)],
            user_agent,
        ) {
            Ok(body) => parts.push((kind.to_owned(), body)),
            // A type the source cannot give (404, 5xx, 400) costs only itself: the others are good.
            Err(FetchError::Http(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(parts)
}

// ---- the answers as the source gives them -----------------------------------

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    core: Core,
    #[serde(default)]
    lines: Vec<Line>,
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Deserialize, Default)]
struct Core {
    #[serde(default)]
    rates: Rates,
    /// The currency the values are in: `divine` in the leagues before 1.0, `exalted` since. None
    /// is `divine`.
    primary: Option<String>,
}

/// How many of each currency one of the primary one is worth.
#[derive(Deserialize, Default)]
struct Rates {
    exalted: Option<f64>,
    divine: Option<f64>,
}

impl Core {
    /// Exalted orbs for one of the primary currency, and for one divine orb.
    fn exalted_rates(&self) -> (Option<f64>, Option<f64>) {
        let good = |rate: Option<f64>| rate.filter(|rate| rate.is_finite() && *rate > 0.0);
        let (exalted, divine) = match self.primary.as_deref().unwrap_or("divine") {
            "exalted" => (Some(1.0), good(self.rates.divine).map(|divine| 1.0 / divine)),
            "divine" => (good(self.rates.exalted), Some(1.0)),
            _ => (good(self.rates.exalted), good(self.rates.divine)),
        };
        let exalted = good(exalted);
        (exalted, exalted.zip(good(divine)).map(|(exalted, divine)| exalted * divine).and_then(|rate| good(Some(rate))))
    }
}

#[derive(Deserialize)]
struct Item {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct Line {
    /// Of a stackable: names the item in `items`. A stash answer numbers its lines instead.
    #[serde(default, deserialize_with = "text_or_number")]
    id: Option<String>,
    /// Of a unique.
    name: Option<String>,
    #[serde(rename = "baseType")]
    base_type: Option<String>,
    /// In the answer's primary currency.
    #[serde(rename = "primaryValue")]
    value: Option<f64>,
    sparkline: Option<Spark>,
    #[serde(rename = "sparkLine")]
    spark_line: Option<Spark>,
}

/// An id the source writes as text in one answer and as a number in another.
fn text_or_number<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Id {
        Text(String),
        Number(i64),
    }
    Ok(Option::<Id>::deserialize(deserializer)?.map(|id| match id {
        Id::Text(text) => text,
        Id::Number(number) => number.to_string(),
    }))
}

#[derive(Deserialize)]
struct Spark {
    #[serde(default)]
    data: Vec<Option<f64>>,
}

/// Reads the answers of [`fetch`] into a list for `league`, stamped
/// `fetched`, with every amount in exalted orbs: a value in the answer's
/// primary currency (divine orbs before 1.0, exalted orbs since) times the
/// answer's own rate. `divine` is the exalted orbs for one divine orb, from
/// the first answer that gives the rate. A line with no name or no
/// value above zero is left out. A league with no price gives an empty list.
pub fn parse(
    parts: &[(String, String)],
    league: &str,
    fetched: &str,
) -> Result<PriceList, ParseError> {
    let mut answers = Vec::with_capacity(parts.len());
    for (kind, body) in parts {
        let answer: Answer = serde_json::from_str(body)
            .map_err(|error| ParseError::Format(format!("{kind}: {error}")))?;
        answers.push((kind, answer));
    }
    let divine = answers.iter().find_map(|(_, answer)| answer.core.exalted_rates().1);

    let mut list = PriceList::new(league, fetched, divine, Base::Exalted);
    for (kind, answer) in answers {
        let Some(rate) = answer.core.exalted_rates().0 else {
            continue;
        };
        let kind: Arc<str> = Arc::from(kind.as_str());
        let names: HashMap<&str, &str> = answer
            .items
            .iter()
            .map(|item| (item.id.as_str(), item.name.as_str()))
            .collect();
        for line in &answer.lines {
            let name = match (&line.name, &line.id) {
                (Some(name), _) => name.as_str(),
                (None, Some(id)) => names.get(id.as_str()).copied().unwrap_or_default(),
                (None, None) => "",
            };
            let amount = line.value.map(|value| value * rate);
            let Some(amount) = amount.filter(|amount| amount.is_finite() && *amount > 0.0) else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            let trend = line
                .sparkline
                .as_ref()
                .or(line.spark_line.as_ref())
                .map(|spark| spark.data.clone())
                .unwrap_or_default();
            list.push(Price {
                name: name.to_owned(),
                kind: Arc::clone(&kind),
                // Tells apart the uniques of one name, such as the three
                // Grand Spectrum.
                variant: line.base_type.clone().filter(|base| !base.is_empty()),
                chaos: amount,
                trend,
            });
        }
    }
    list.shrink();
    Ok(list)
}
