//! The price check itself: the league, one search, then the listings in one or two fetches. It runs on
//! a thread of its own, since every request blocks, and reports each step: the item as it is
//! read, then where the search stands.
//!
//! The same `Checker` serves the hotkey and "Search again" (through `spawn`) and `--price`
//! (through `price_file`). Nothing here is retried by itself: a refusal ends the check and is
//! shown.
//!
//! The data pack is read here too, on this thread, and built here when a piece of gear is
//! checked and there is none; `--update-data` (through `update_data`) builds it on demand.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use zenith_core::Game;
use zenith_data::{Pack, PackError};
use zenith_prices::{FileError, PriceList};
use zenith_trade::client::{BASE_URL, Budget, CONTACT, FETCH_MAX_IDS};
use zenith_trade::{Bulk, Client, Listing, TradeError};

use crate::check::{self, Check, Outcome, Way};
use crate::config::Config;
use crate::panel::icons;
use crate::quote::{self, Quote};
use crate::state::{self, Plan, Step, View};

/// Listings are fetched in this many requests of `FETCH_MAX_IDS` ids. PoE 1 counts fetches apart
/// from searches: 20 listings cost nothing more. PoE 2 counts every request together, some thirty
/// in ten minutes: 10 listings there, so that a check is two requests.
const fn fetches(game: Game) -> usize {
    match game {
        Game::Poe1 => 2,
        Game::Poe2 => 1,
    }
}

/// Upper bound on the whole exchange for the league list.
const LEAGUES_TIMEOUT: Duration = Duration::from_secs(15);

/// The league the site named is asked for again after this long: the tray icon stays for days,
/// and a league may start meanwhile.
const LEAGUE_AGE: Duration = Duration::from_secs(60 * 60);

/// The same when the last answer named no league, and the last known one stands in.
const LEAGUE_RETRY: Duration = Duration::from_secs(60);

/// PoE 2's pack is built again after this long: its site rewords mods and adds bases with every
/// patch, league or not.
const PACK_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// No other attempt to renew a pack this soon after a failed one.
const PACK_RETRY: Duration = Duration::from_secs(10 * 60);

/// PoE 2's pack is built again for a piece of gear whose base or mods it does not know, when it
/// is at least this old: the site keeps adding them for hours after a patch.
const UNKNOWN_GAP: Duration = Duration::from_secs(10 * 60);

/// Names the league to search in, whatever the league list says.
const LEAGUE_VARIABLE: &str = "ZENITH_LEAGUE";

/// Names the file of the data pack, in place of `Pack::default_path()`.
const PACK_VARIABLE: &str = "ZENITH_PACK";

pub enum Job {
    /// Price the item of this copied text, starting from these pinned settings. `seq` is the
    /// number of the check it belongs to.
    Check { seq: u64, game: Game, text: String, pins: Config },
    /// Search again for check number `seq`: send this request, as `check::request` made it.
    Search { seq: u64, game: Game, request: serde_json::Value },
    /// The league of this game was changed in Settings: `None` goes back to the current trade league.
    League(Game, Option<String>),
}

/// A step of check number `seq`, for the view on screen to take.
pub struct Update {
    pub seq: u64,
    pub step: Step,
}

/// How many searches the limits allow, now and as time passes without another request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forecast {
    at: Instant,
    /// Seconds after `at`, and the searches left from then on. The first entry is at zero.
    steps: Vec<(u32, u32)>,
}

/// The panel shows three pips: what is left beyond that is not looked for.
pub const PIPS: u32 = 3;

/// How far ahead a forecast looks, in seconds: past the longest window the site has had.
const FORECAST_HORIZON: u32 = 1800;

impl Forecast {
    /// What a client allows before any answer told it the site's rules: one search.
    pub fn fresh(at: Instant) -> Self {
        Self { at, steps: vec![(0, 1)] }
    }

    /// The budget at `at` and at each later second where it changes, until `PIPS` searches are
    /// left or the horizon is reached.
    pub fn of(client: &Client, at: Instant) -> Self {
        let mut steps: Vec<(u32, u32)> = Vec::new();
        let mut second = 0;
        loop {
            let budget = client.search_budget(at + Duration::from_secs(second.into()));
            let left = budget.left.min(PIPS);
            if steps.last().is_none_or(|(_, before)| *before != left) {
                steps.push((second, left));
            }
            // Past the horizon only to where a wait ends: a forecast never ends on "none left".
            if left >= PIPS || second > FORECAST_HORIZON {
                break;
            }
            // With none left the client says when the next one is; otherwise look second by second.
            second += budget.wait_s.max(1);
        }
        Self { at, steps }
    }

    /// The budget at `now`: what is left, and when none is, the seconds until one is.
    pub fn budget(&self, now: Instant) -> Budget {
        let elapsed = now.saturating_duration_since(self.at).as_secs_f64();
        let reached = self.steps.iter().rposition(|(second, _)| f64::from(*second) <= elapsed).unwrap_or(0);
        let left = self.steps.get(reached).map_or(1, |(_, left)| *left);
        if left > 0 {
            return Budget { left, wait_s: 0 };
        }
        // Nothing ahead says when: past the horizon. A second at a time, then.
        let until = self.steps.get(reached + 1).map_or(elapsed + 1.0, |(second, _)| f64::from(*second));
        Budget { left: 0, wait_s: ((until - elapsed).ceil() as u32).max(1) }
    }

    /// How long until `budget` gives something else; `None` when it no longer changes.
    pub fn next_change(&self, now: Instant) -> Option<Duration> {
        let elapsed = now.saturating_duration_since(self.at).as_secs_f64();
        let next = self.steps.iter().map(|(second, _)| f64::from(*second)).find(|second| *second > elapsed)?;
        // The wait is shown in whole seconds: while there is one, a second at a time.
        let whole = if self.budget(now).left == 0 { 1.0 } else { f64::INFINITY };
        Some(Duration::from_secs_f64((next - elapsed).min(whole).max(0.05)))
    }
}

/// The forecast the worker last made, for whoever draws the budget.
pub type BudgetSlot = Arc<Mutex<Forecast>>;

/// The data pack as the worker last read or built it, for whoever shows an item before the
/// worker gets to it. Empty until the worker has read the file, and for as long as there is none.
pub type PackSlot = Arc<RwLock<Option<Arc<Pack>>>>;

/// The pack in the slot, if any.
pub fn pack_in(slot: &PackSlot) -> Option<Arc<Pack>> {
    slot.read().ok()?.clone()
}

pub fn league_override() -> Option<String> {
    std::env::var(LEAGUE_VARIABLE)
        .ok()
        .map(|league| league.trim().to_owned())
        .filter(|league| !league.is_empty())
        // The league of the Settings window, when the variable names none.
        .or_else(|| crate::CONFIG.lock().ok().and_then(|config| config.league).map(|league| league.as_str().to_owned()))
}

/// The league override of PoE 2: the one of the Settings window, if any.
pub fn league_override_poe2() -> Option<String> {
    crate::CONFIG.lock().ok().and_then(|config| config.league_poe2).map(|league| league.as_str().to_owned())
}

/// Where the last league of `game` the site named is remembered.
fn league_file_for(game: Game) -> PathBuf {
    pack_path_for(game).with_file_name(if game == Game::Poe1 { "last-league.txt" } else { "last-league-poe2.txt" })
}

/// Where the data pack of PoE 1 is kept: the file `ZENITH_PACK` names, or the one in the data folder.
pub fn pack_path() -> PathBuf {
    pack_path_for(Game::Poe1)
}

/// Where the data pack of `game` is kept. `ZENITH_PACK` only names the PoE 1 one.
pub fn pack_path_for(game: Game) -> PathBuf {
    let named = if game == Game::Poe1 { std::env::var_os(PACK_VARIABLE).filter(|path| !path.is_empty()) } else { None };
    named.map_or_else(|| Pack::default_path_for(game), PathBuf::from)
}

/// The same identity as the trade client's requests.
/// The pictures of the drops named in `names`: the uniques, currencies, fragments and skill gems
/// of every overview type, as poe.ninja lists them, those of Standard filling in what the league lacks.
fn loot_icons(dir: &Path, league: &str, names: &[String]) -> std::collections::HashMap<String, String> {
    const KINDS: [&str; 9] = ["UniqueAccessory", "UniqueArmour", "UniqueJewel", "UniqueFlask", "UniqueWeapon", "UniqueMap", "Currency", "Fragment", "SkillGem"];
    let mut found = std::collections::HashMap::new();
    for pass in [league, "Standard"] {
        if pass == "Standard" && league == "Standard" {
            break;
        }
        for kind in KINDS {
            if names.iter().all(|name| found.contains_key(name)) {
                return found;
            }
            for (name, icon) in icons::unique_icons(dir, Game::Poe1, pass, kind, &user_agent()) {
                found.entry(name).or_insert(icon);
            }
        }
    }
    found
}

fn user_agent() -> String {
    format!("zenith/{} (contact: {CONTACT})", env!("CARGO_PKG_VERSION"))
}

/// Asks the site for its leagues and returns the current trade league.
fn fetch_league(base_url: &str) -> Result<String, String> {
    fetch_league_for(Game::Poe1, base_url)
}

/// [`fetch_league`] for one game.
fn fetch_league_for(game: Game, base_url: &str) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent(user_agent())
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(LEAGUES_TIMEOUT))
        .build()
        .into();
    let path = match game {
        Game::Poe1 => "api/leagues?type=main&realm=pc",
        Game::Poe2 => "api/trade2/data/leagues",
    };
    let url = format!("{}/{path}", base_url.trim_end_matches('/'));
    let mut response = agent.get(&url).call().map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("status {status}"));
    }
    let body = response.body_mut().read_to_string().map_err(|error| error.to_string())?;
    let picked = match game {
        Game::Poe1 => state::pick_league(&body),
        Game::Poe2 => state::pick_league_poe2(&body),
    };
    picked.ok_or_else(|| "no current league in the answer".to_owned())
}

/// Gets the three lists of the site, builds a pack stamped with the time `now` and saves it at
/// `path`: three requests, two seconds apart. On any failure the file is left as it was.
fn build_pack(game: Game, base_url: &str, path: &Path, now: i64) -> Result<Pack, String> {
    let (stats, items, filters) = zenith_data::fetch_for(base_url, &user_agent(), game).map_err(|error| error.to_string())?;
    let pack = zenith_data::build_for(game, &stats, &items, &filters, &state::utc_text(now)).map_err(|error| error.to_string())?;
    pack.save(path).map_err(|error| error.to_string())?;
    Ok(pack)
}

/// When the file was last written; `None` when there is no file.
fn written(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|file| file.modified()).ok()
}

/// The price list of the league, as the worker holds it.
#[derive(Default)]
struct Prices {
    /// Where lists are fetched from. `None` for a checker that never asks: the tests of the trade
    /// requests, and anything that must stay off the network.
    source: Option<String>,
    /// The file of the list, in place of `PriceList::path_for(league)`.
    file: Option<PathBuf>,
    /// The league `list` is of.
    league: Option<String>,
    list: Option<PriceList>,
    /// When `list`'s file was written, as of the last time it was read or saved.
    written: Option<SystemTime>,
    /// When the last fetch failed: no other before `quote::BACKOFF_S` has passed.
    failed: Option<Instant>,
    /// A fetch going on in the background, so that no search waits for it: the second game's
    /// list is 23 requests a second apart.
    pending: Option<std::thread::JoinHandle<Result<PriceList, String>>>,
}

/// Fetches the list of `league` from `source`, parses it and saves it in `path`. A list that
/// cannot be saved is still returned: it is good for this run.
fn fetch_prices(game: Game, source: &str, league: &str, path: &Path) -> Result<PriceList, String> {
    let fetched = state::utc_text(state::now_unix());
    let list = match game {
        Game::Poe1 => {
            let body = zenith_prices::fetch(source, league, &user_agent()).map_err(|error| error.to_string())?;
            zenith_prices::parse(&body, league, &fetched).map_err(|error| error.to_string())?
        }
        Game::Poe2 => {
            let parts = zenith_prices::poe2::fetch(league, &user_agent()).map_err(|error| error.to_string())?;
            zenith_prices::poe2::parse(&parts, league, &fetched).map_err(|error| error.to_string())?
        }
    };
    if let Err(error) = list.save(path) {
        log!("prices: could not save {}: {error}", path.display());
    }
    Ok(list)
}

/// Whether the first check of a session refreshes the price list before anything else. Only the
/// first game's list is one request; the second's is a few dozen seconds of requests, and is
/// asked for by `run` once the search is done.
fn warm_refreshes_prices(game: Game) -> bool {
    game == Game::Poe1
}

/// How long after a failed fetch no other is made: the second game's list costs many requests.
fn price_backoff_s(game: Game) -> u64 {
    match game {
        Game::Poe1 => quote::BACKOFF_S,
        Game::Poe2 => 6 * quote::BACKOFF_S,
    }
}

/// The command line that rebuilds the data pack of `game`.
fn update_command(game: Game) -> &'static str {
    match game {
        Game::Poe1 => "zenith --update-data",
        Game::Poe2 => "zenith --poe2 --update-data",
    }
}

/// Holds what lasts from one check to the next: the client, whose limits must be remembered, the
/// league and the data pack.
pub struct Checker {
    game: Game,
    /// Whether the league and the price list were asked for already (the network part of the start).
    warmed: bool,
    client: Client,
    base_url: String,
    league: Option<String>,
    /// Whether `league` is the player's choice: the site is then never asked for one.
    pinned: bool,
    /// When the site was last asked for the league, and whether it named one.
    league_asked: Option<(Instant, bool)>,
    /// Where the last league the site named is remembered, for when the list cannot be loaded.
    league_file: Option<PathBuf>,
    /// The site named another league than the one of `league_file`, or the first one: a patch may
    /// have come, and a pack already there is built again before the next piece of gear is searched.
    league_changed: bool,
    pack: PackSlot,
    /// Where the pack is kept. Without a file no pack is ever read or built.
    pack_file: Option<PathBuf>,
    /// When the pack file was written, as of the last time it was read or saved.
    pack_written: Option<SystemTime>,
    /// When renewing the pack last failed.
    pack_failed: Option<Instant>,
    /// Bases and mods still unknown right after a pack was built: the site does not list them,
    /// and they are no reason to build it again.
    settled: HashSet<String>,
    budget: BudgetSlot,
    prices: Prices,
    /// What the price list says of the item being checked, for the estimates of its search.
    quote: Option<Quote>,
}

impl Checker {
    /// `league`, when given, is used as it is and the league list is never asked for.
    pub fn new(base_url: &str, league: Option<String>) -> Self {
        Self::for_game(Game::Poe1, base_url, league)
    }

    /// The checker of `game`: its trade API, its pack and its price list.
    pub fn for_game(game: Game, base_url: &str, league: Option<String>) -> Self {
        Self {
            game,
            warmed: false,
            client: Client::for_game(base_url, game),
            base_url: base_url.to_owned(),
            pinned: league.is_some(),
            league,
            league_asked: None,
            league_file: None,
            league_changed: false,
            pack: PackSlot::default(),
            pack_file: None,
            pack_written: None,
            pack_failed: None,
            settled: HashSet::new(),
            budget: Arc::new(Mutex::new(Forecast::fresh(Instant::now()))),
            prices: Prices::default(),
            quote: None,
        }
    }

    /// The last league the site named is kept in this file and used when the list cannot be loaded.
    pub fn with_league_file(mut self, path: PathBuf) -> Self {
        self.league_file = Some(path);
        self
    }

    /// Prices stackables and uniques from the cached price list, fetched from `source` when it is
    /// missing or old.
    pub fn with_prices(mut self, source: &str) -> Self {
        self.prices.source = Some(source.to_owned());
        self
    }

    /// The price list is kept in this file, whatever the league.
    #[cfg(test)]
    fn with_price_file(mut self, path: PathBuf) -> Self {
        self.prices.file = Some(path);
        self
    }

    fn price_path(&self, league: &str) -> PathBuf {
        self.prices.file.clone().unwrap_or_else(|| PriceList::path_for_game(self.game, league))
    }

    /// Reads the list of the league from its file, unless it is as it was the last time. Another
    /// league has its own list: the previous league's prices are never used. No request.
    pub fn load_prices(&mut self) {
        let Some(league) = self.league.clone() else {
            return;
        };
        if self.prices.league.as_deref() != Some(&league) {
            self.prices = Prices {
                source: self.prices.source.take(),
                file: self.prices.file.take(),
                league: Some(league.clone()),
                ..Prices::default()
            };
        }
        let path = self.price_path(&league);
        // A fetch done in the background: its list, or the failure that holds off the next one.
        if self.prices.pending.as_ref().is_some_and(std::thread::JoinHandle::is_finished) {
            self.take_fetched(&league);
        }
        let now = written(&path);
        if now.is_none() || now == self.prices.written {
            return;
        }
        self.prices.written = now;
        match PriceList::load(&path) {
            Ok(list) if list.league == league => self.prices.list = Some(list),
            Ok(_) => log!("prices: {} is of another league", path.display()),
            Err(FileError::Missing) => {}
            Err(error) => log!("prices: {} could not be used: {error}", path.display()),
        }
    }

    /// Whether the list is missing or old, and no attempt failed lately. An empty list counts
    /// as a list: a league nobody prices yet is not asked for again within 30 minutes.
    fn prices_due(&self) -> bool {
        let fresh = self.prices.list.as_ref().is_some_and(|list| list.age_s(SystemTime::now()) < quote::FRESH_S);
        let waiting = self.prices.failed.is_some_and(|at| at.elapsed().as_secs() < price_backoff_s(self.game));
        !(fresh || waiting)
    }

    /// Fetches the list when there is none or it is older than 30 minutes, and not within five
    /// minutes of a failed attempt; `force` skips both. One fetch at a time. Waits for it, and
    /// for one already going on, and says whether there is a newer list.
    fn refresh_prices(&mut self, force: bool) -> bool {
        self.fetch_prices_then(force, true)
    }

    /// The same without waiting: the fetch goes on in the background and its list is taken in
    /// by the next check (`load_prices`). Never a second fetch while one is going on.
    fn refresh_prices_later(&mut self) {
        self.fetch_prices_then(false, false);
    }

    fn fetch_prices_then(&mut self, force: bool, wait: bool) -> bool {
        let Some(source) = self.prices.source.clone() else {
            return false;
        };
        self.load_league();
        self.load_prices();
        let Some(league) = self.league.clone() else {
            return false;
        };
        if self.prices.pending.is_some() {
            return wait && self.take_fetched(&league);
        }
        if !force && !self.prices_due() {
            return false;
        }
        let (game, path, of) = (self.game, self.price_path(&league), league.clone());
        let started = std::thread::Builder::new()
            .name("prices".into())
            .spawn(move || fetch_prices(game, &source, &of, &path));
        match started {
            Ok(handle) => self.prices.pending = Some(handle),
            Err(error) => {
                log!("prices: the fetch did not start: {error}");
                return false;
            }
        }
        wait && self.take_fetched(&league)
    }

    /// Waits for the fetch going on, if any, and takes in what it brought: a list of `league`,
    /// or the failure that holds off the next attempt. Says whether there is a newer list.
    fn take_fetched(&mut self, league: &str) -> bool {
        let Some(handle) = self.prices.pending.take() else {
            return false;
        };
        match handle.join().unwrap_or_else(|_| Err("the fetch stopped".into())) {
            Ok(list) if list.league == league => {
                log!("prices: {} prices for {league}", list.len());
                self.prices.written = written(&self.price_path(league));
                self.prices.list = Some(list);
                self.prices.failed = None;
                true
            }
            Ok(list) => {
                log!("prices: the list of {} came after the league changed", list.league);
                false
            }
            Err(reason) => {
                log!("prices: could not be fetched: {reason}");
                self.prices.failed = Some(Instant::now());
                false
            }
        }
    }

    /// The live bulk offers for `name`, against chaos and, when it is `dear` (worth a divine or
    /// more), against divine too.
    fn bulk_of(&mut self, name: &str, dear: bool) -> Vec<Bulk> {
        let Some(league) = self.league.clone() else {
            return Vec::new();
        };
        let mut haves = vec!["chaos"];
        if dear {
            haves.push("divine");
        }
        let id = match self.client.exchange_id(name) {
            Ok(Some(id)) => id,
            Ok(None) => return Vec::new(),
            Err(error) => {
                log!("bulk: no exchange id: {error}");
                return Vec::new();
            }
        };
        let mut sets = Vec::new();
        for have in haves {
            if self.client.exchange_budget(Instant::now()).left == 0 {
                log!("bulk: no request left in the budget");
                break;
            }
            match self.client.exchange(&league, have, &id) {
                Ok(Some(bulk)) => sets.push(bulk),
                Ok(None) => {}
                Err(error) => {
                    log!("bulk: {error}");
                    break;
                }
            }
        }
        sets
    }

    /// A check priced on the bulk exchange (a map, see `check::bulk_name`): its outcome, whole.
    fn bulk_outcome(&mut self, name: &str) -> crate::check::Outcome {
        self.load_league();
        if self.league.is_none() {
            return crate::check::Outcome { problem: Some(state::NO_LEAGUE_LIST.into()), quote: self.quote.clone(), ..crate::check::Outcome::default() };
        }
        let bulk = self.bulk_of(name, false);
        let problem = bulk.is_empty().then(|| format!("No bulk offers for {name}"));
        crate::check::Outcome { league: self.league.clone(), quote: self.quote.clone(), bulk, problem, ..crate::check::Outcome::default() }
    }

    /// The view of a copied text with the price list's say in it.
    fn read_view(&self, text: &str, pins: &Config, way: Option<Way>) -> View {
        let view = state::priced_as(state::read_pinned_for(text, self.game, self.pack().as_deref(), pins), way);
        state::quoted(view, self.prices.list.as_ref(), self.league.as_deref())
    }

    /// Shares one slot between checkers: the last search of either game writes it.
    pub fn with_budget(mut self, slot: BudgetSlot) -> Self {
        self.budget = slot;
        self
    }

    /// Where this checker says how many searches are left: renewed after every search.
    pub fn budget_slot(&self) -> BudgetSlot {
        self.budget.clone()
    }

    fn forecast(&self) {
        let forecast = Forecast::of(&self.client, Instant::now());
        if let Ok(mut slot) = self.budget.lock() {
            *slot = forecast;
        }
    }

    /// The data pack is kept in this file: read from it, and built into it when missing.
    pub fn with_pack_file(mut self, path: PathBuf) -> Self {
        self.pack_file = Some(path);
        self
    }

    /// Where this checker puts its pack.
    pub fn pack_slot(&self) -> PackSlot {
        self.pack.clone()
    }

    pub fn pack(&self) -> Option<Arc<Pack>> {
        pack_in(&self.pack)
    }

    fn set_pack(&mut self, pack: Pack) {
        if let Ok(mut slot) = self.pack.write() {
            *slot = Some(Arc::new(pack));
        }
    }

    /// Switches to another league (`None`: the current trade league) and loads its prices.
    pub fn set_league(&mut self, league: Option<String>) {
        self.warmed = true;
        self.pinned = league.is_some();
        self.league = league;
        self.load_league();
        self.load_prices();
        self.refresh_prices_later();
    }

    /// What the worker does at start. The pack and price files already on disk are read. PoE 1
    /// also asks for its league and prices now; PoE 2 waits for its first check (`warm`), so that
    /// a player who never plays it costs no request.
    fn start(&mut self) {
        self.load_pack();
        if self.pack().is_none() {
            log!("game data: none yet for {}; the first piece of gear checked builds it, or run {}", self.game.tag(), update_command(self.game));
        }
        self.load_prices();
        if self.game == Game::Poe1 {
            self.warm();
        }
    }

    /// The league and the prices, asked for the first time this is called.
    fn warm(&mut self) {
        if std::mem::replace(&mut self.warmed, true) {
            return;
        }
        self.load_league();
        self.load_prices();
        // PoE 2's list is 23 requests a second apart: `run` asks for it at its own two points
        // (stackables before the search, gear after it), never before the first search.
        if warm_refreshes_prices(self.game) {
            self.refresh_prices(false);
        }
    }

    /// Whether the league is to be asked for: it is not known, or was asked for long ago.
    fn league_due(&self) -> bool {
        if self.league.is_none() {
            return true;
        }
        !self.pinned && self.league_asked.is_none_or(|(at, named)| at.elapsed() >= if named { LEAGUE_AGE } else { LEAGUE_RETRY })
    }

    /// One request for the league list, unless the league is the player's choice or was asked for
    /// lately. When the site names none, the league already known stays.
    pub fn load_league(&mut self) {
        if !self.league_due() {
            return;
        }
        let answer = fetch_league_for(self.game, &self.base_url);
        self.league_asked = Some((Instant::now(), answer.is_ok()));
        match answer {
            Ok(league) => {
                log!("league: {league}");
                if let Some(path) = &self.league_file {
                    let before = std::fs::read_to_string(path).ok().map(|text| text.trim().to_owned()).filter(|text| !text.is_empty());
                    if before.as_ref() != Some(&league) {
                        log!("league: the last one was {}", before.as_deref().unwrap_or("not known"));
                        self.league_changed = true;
                    }
                    let _ = std::fs::write(path, &league);
                }
                self.league = Some(league);
            }
            Err(reason) => {
                log!("could not load the league list: {reason}");
                if self.league.is_some() {
                    return;
                }
                let last = self.league_file.as_ref().and_then(|path| std::fs::read_to_string(path).ok());
                let last = last.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty());
                if let Some(last) = last {
                    log!("league: using the last known, {last}");
                    self.league = Some(last);
                }
            }
        }
    }

    /// Reads the pack file, unless it is as it was the last time: at start, and again before each
    /// check, so that a pack `--update-data` wrote meanwhile is the one used. No request.
    pub fn load_pack(&mut self) {
        let Some(path) = &self.pack_file else {
            return;
        };
        let now = written(path);
        if now.is_none() || now == self.pack_written {
            return;
        }
        // Whatever the file holds, it is not read again until it changes.
        self.pack_written = now;
        match Pack::load(path) {
            Ok(pack) => {
                log!("game data: built {}, from {}", pack.built, path.display());
                self.set_pack(pack);
            }
            Err(PackError::Missing) => {}
            Err(error) => log!("game data: {} could not be used: {error}", path.display()),
        }
    }

    /// Whether the pack there is may miss mods or bases of the game: the league changed, or it is
    /// PoE 2's and a day old. Not right after a failed attempt.
    #[cfg(test)]
    fn pack_due(&self) -> bool {
        self.pack_due_for(&[])
    }

    /// [`Self::pack_due`], or PoE 2's pack is not new and does not know `unknown`, the bases and
    /// mods of the item checked, unless a pack built since they were first met did not either.
    fn pack_due_for(&self, unknown: &[String]) -> bool {
        let age = self.pack_written.and_then(|at| at.elapsed().ok());
        let poe2_older = |than| self.game == Game::Poe2 && age.is_some_and(|age| age >= than);
        let new_to_it = unknown.iter().any(|what| !self.settled.contains(what));
        let waiting = self.pack_failed.is_some_and(|at| at.elapsed() < PACK_RETRY);
        self.pack_file.is_some()
            && self.pack().is_some()
            && (self.league_changed || poe2_older(PACK_AGE) || (new_to_it && poe2_older(UNKNOWN_GAP)))
            && !waiting
    }

    /// What of the piece of gear in `view` the pack does not know: its base, then each mod no
    /// stat matched. Nothing for what is not searched by category and base.
    fn unknown_to_pack(&self, view: &View) -> Vec<String> {
        let (Some(check), Some(pack)) = (view.check(), self.pack()) else {
            return Vec::new();
        };
        let (Plan::Gear { category, base } | Plan::Exact { category, base }) = &check.plan else {
            return Vec::new();
        };
        if category.is_empty() || category.starts_with("map") {
            return Vec::new();
        }
        let known = |name: &str| pack.bases.values().flatten().any(|known| known == name);
        let base = base.as_deref().filter(|base| known(base)).is_none().then(|| check.item.base.clone());
        base.into_iter().chain(check.rows.iter().filter(|row| row.unmatched).map(|row| row.lines.join("\n"))).collect()
    }

    /// Builds the pack from the site's lists and saves it. Says whether there is one now.
    fn update_pack(&mut self) -> bool {
        let Some(path) = self.pack_file.clone() else {
            return false;
        };
        match build_pack(self.game, &self.base_url, &path, state::now_unix()) {
            Ok(pack) => {
                log!("game data: built {}, saved in {}", pack.built, path.display());
                self.pack_written = written(&path);
                self.set_pack(pack);
                self.league_changed = false;
                self.pack_failed = None;
                true
            }
            Err(reason) => {
                log!("game data: could not be built: {reason}");
                self.pack_failed = Some(Instant::now());
                false
            }
        }
    }

    /// Prices the item of `text`, handing every state of the check to `emit` as a whole view, the
    /// first one before any request. `alive` is asked before each request: once it says no, the
    /// check is abandoned without a word. `way` is as for `run`.
    pub fn check(&mut self, text: &str, way: Option<Way>, alive: &dyn Fn() -> bool, emit: &mut dyn FnMut(View)) {
        let mut view: Option<View> = None;
        self.run(text, &Config::default(), way, alive, &mut |step| {
            let shown = match (view.take(), step) {
                (None, Step::Read(read)) => read,
                (None, Step::Found(_)) => return,
                (Some(mut shown), step) => {
                    shown.take(step);
                    shown
                }
            };
            emit(shown.clone());
            view = Some(shown);
        });
    }

    /// The same check as its steps: the item as it is read, the first time before any request,
    /// then where the search stands. The check starts from `pins`, the settings the player
    /// pinned: its first search asks for them. It prices a piece of gear the way the item opens
    /// on, or the way `way` names.
    pub fn run(&mut self, text: &str, pins: &Config, way: Option<Way>, alive: &dyn Fn() -> bool, emit: &mut dyn FnMut(Step)) {
        self.load_pack();
        self.load_prices();
        let mut view = self.read_view(text, pins, way);
        if let Some(check) = view.check() {
            let on: Vec<&str> = check.filters.iter().filter(|filter| filter.on).map(|filter| filter.id.as_str()).collect();
            log!("read: {:?} {}, {} rows, filters on: {}", check.plan, check.item.base, check.rows.len(), on.join(", "));
        }
        self.quote = view.check().and_then(|check| check.result.quote.clone());
        emit(Step::Read(view.clone()));

        // An unidentified unique waits for its pick: get the pictures of its candidates, then show
        // the picker again with them.
        if let View::Item(check) = &mut view
            && check.picking()
        {
            let Some(kind) = icons::unique_type_for(check.item.game, &check.item.class).filter(|_| alive()) else { return };
            let dir = self.price_path(self.league.as_deref().unwrap_or("Standard")).parent().map(Path::to_path_buf).unwrap_or_default();
            let league = self.league.as_deref().unwrap_or("Standard");
            let mut found = icons::unique_icons(&dir, check.item.game, league, kind, &user_agent());
            // A league lists only the uniques sold in it: Standard has nearly all of them.
            if league != "Standard" && check.candidates.iter().any(|name| !found.contains_key(name)) && alive() {
                for (name, icon) in icons::unique_icons(&dir, check.item.game, "Standard", kind, &user_agent()) {
                    found.entry(name).or_insert(icon);
                }
            }
            if !found.is_empty() && alive() {
                check.set_candidate_icons(&found);
                emit(Step::Read(View::Item(check.clone())));
            }
            return;
        }

        // A stackable is only its price: when the list is missing or old, get it before saying
        // more, and show the item again with the new one.
        if view.check().is_some_and(|check| check.plan == Plan::Stack) {
            if alive() && self.refresh_prices(false) {
                view = self.read_view(text, pins, way);
                emit(Step::Read(view.clone()));
            }
        }
        // Read again with the list, a support gem that it lacks is no stackable any more.
        if view.check().is_some_and(|check| check.plan == Plan::Stack) {
            // The pictures of what its boss drops come after the first reading.
            if let View::Item(check) = &mut view
                && check.loot.is_some()
                && alive()
            {
                let dir = self.price_path(self.league.as_deref().unwrap_or("Standard")).parent().map(Path::to_path_buf).unwrap_or_default();
                let league = self.league.clone().unwrap_or_else(|| "Standard".into());
                let names: Vec<String> = check.loot.iter().flat_map(|loot| loot.drops.iter().map(|drop| drop.name.clone())).collect();
                let found = loot_icons(&dir, &league, &names);
                if !found.is_empty() && alive() {
                    check.set_loot_icons(&found);
                    emit(Step::Read(view.clone()));
                }
            }
            // An Eldritch invitation is not on the exchange: its cheapest listings come last, from
            // an ordinary search by its type.
            if let Some(request) = view.check().filter(|check| check::is_trade_listed(&check.item)).and_then(check::request)
                && alive()
            {
                self.quote = view.check().and_then(|check| check.result.quote.clone());
                self.search(&request, alive, &mut |outcome| emit(Step::Found(outcome)));
            }
            return;
        }

        // A patch changes the mods and the bases, so the pack is built again before the first
        // piece of gear after it is searched, and for one it does not know. When that fails, the
        // one there is still serves.
        if view.check().and_then(check::request).is_some() && self.pack().is_some() && alive() {
            self.load_league();
            let unknown = self.unknown_to_pack(&view);
            if self.pack_due_for(&unknown) {
                if !unknown.is_empty() {
                    log!("game data: {} unknown to it: {}", unknown.len(), unknown.join(" | "));
                }
                let mut waiting = view.clone();
                if let View::Item(check) = &mut waiting {
                    check.result.note = Some(state::LOADING_DATA.into());
                    check.result.loading = true;
                }
                emit(Step::Read(waiting));
                if self.update_pack() {
                    view = self.read_view(text, pins, way);
                    let still = self.unknown_to_pack(&view);
                    self.settled.extend(still);
                }
                emit(Step::Read(view.clone()));
            }
        }

        if view.check().is_some_and(|check| check.plan == Plan::NeedsData) {
            // A piece of gear and no data pack: build one first, as `--update-data` does.
            if !alive() {
                return;
            }
            let mut waiting = view.clone();
            if let View::Item(check) = &mut waiting {
                check.result.note = Some(state::LOADING_DATA.into());
            }
            emit(Step::Read(waiting));
            if !self.update_pack() {
                emit(Step::Read(state::without_data(view)));
                return;
            }
            view = self.read_view(text, pins, way);
            emit(Step::Read(view.clone()));
        }
        if view.check().is_some_and(Check::waits_for_player) {
            // The player picks the mods first, then sends the search from the panel.
            if alive() {
                self.refresh_prices_later();
            }
            return;
        }
        let Some(request) = view.check().and_then(check::request) else {
            return;
        };
        if let Some(name) = check::bulk_name(&request) {
            if alive() {
                emit(Step::Found(self.bulk_outcome(name)));
            }
            return;
        }
        // What is on is asked for, and only that: no listing is no listing. Nothing is ever
        // relaxed behind the player's back (a mod they ticked would then go missing from the
        // listings); "Any N" is theirs to choose.
        self.search(&request, alive, &mut |outcome| emit(Step::Found(outcome)));
        // The next check starts from a fresh list, fetched meanwhile: a search asked for in the
        // panel does not wait for it.
        if alive() {
            self.refresh_prices_later();
        }
    }

    /// Sends one search and fetches its first listings, handing `emit` where it stands after each
    /// answer. `alive` is asked before each request.
    pub fn search(&mut self, request: &serde_json::Value, alive: &dyn Fn() -> bool, emit: &mut dyn FnMut(Outcome)) {
        let mut draft = Draft::default();
        if !alive() {
            return;
        }
        // The list could not be loaded at startup, or this is `--price`: ask now.
        self.load_league();
        let Some(league) = self.league.clone() else {
            emit(draft.stopped(state::NO_LEAGUE_LIST.into()));
            return;
        };
        draft.league = Some(league.clone());
        draft.quote = self.quote.clone();

        if !alive() {
            return;
        }
        let mut found = self.client.search(&league, request);
        // Sent or refused, the limits have moved.
        self.forecast();
        // The site may no longer know one stat (a patch removes some): ask again without it, once.
        if let Err(TradeError::Api { message, .. }) = &found {
            let retry = zenith_trade::unknown_stat(message).and_then(|id| zenith_trade::without_stat(request, &id));
            if let Some(retry) = retry {
                log!("search: {message}; asking again without that filter");
                draft.note = Some("1 filter skipped: not known to the trade site".into());
                found = self.client.search(&league, &retry);
                self.forecast();
            }
        }
        let found = match found {
            Ok(found) => found,
            Err(error) => {
                log!("search: {error}");
                emit(draft.stopped(state::problem_for(&error)));
                return;
            }
        };
        log!("search: {} listings, {} ids", found.total, found.ids.len());
        draft.total = Some(found.total);
        draft.query_id = Some(found.query_id.clone());
        if found.ids.is_empty() {
            emit(draft.stopped(state::NO_LISTINGS.into()));
            return;
        }
        emit(draft.outcome(true));

        let pages: Vec<&[String]> = found.ids.chunks(FETCH_MAX_IDS).take(fetches(self.game)).collect();
        for (index, page) in pages.iter().enumerate() {
            if !alive() {
                return;
            }
            let fetched = self.client.fetch(&found.query_id, page);
            // A fetch counts too where the endpoints share a limit.
            self.forecast();
            match fetched {
                Ok(listings) => draft.listings.extend(listings),
                Err(error) => {
                    log!("fetch: {error}");
                    emit(draft.stopped(state::problem_for(&error)));
                    return;
                }
            }
            let last = index + 1 == pages.len();
            if last && draft.listings.is_empty() {
                // Every listing fetched was without a price.
                emit(draft.stopped(state::NO_LISTINGS.into()));
            } else {
                emit(draft.outcome(!last));
            }
        }
    }
}

/// The search in progress.
#[derive(Default)]
struct Draft {
    league: Option<String>,
    listings: Vec<Listing>,
    total: Option<u32>,
    query_id: Option<String>,
    quote: Option<Quote>,
    note: Option<String>,
}

impl Draft {
    fn outcome(&self, loading: bool) -> Outcome {
        Outcome {
            league: self.league.clone(),
            listings: self.listings.clone(),
            total: self.total,
            loading,
            estimate: state::estimate_of(&self.listings),
            problem: None,
            note: self.note.clone(),
            bulk: Vec::new(),
            query_id: self.query_id.clone(),
            quote: self.quote.clone(),
        }
    }

    /// The search ends here: what was received stays, with the reason under it.
    fn stopped(&self, problem: String) -> Outcome {
        Outcome { problem: Some(problem), ..self.outcome(false) }
    }
}

/// What `spawn` hands back: where to send jobs, where their steps come from, and where the worker
/// puts its pack and its forecast of the request budget.
pub struct Worker {
    pub jobs: Sender<Job>,
    pub updates: Receiver<Update>,
    /// The pack slot of each game, by `Game::index`.
    pub pack: [PackSlot; 2],
    pub budget: BudgetSlot,
}

/// Starts the worker thread. It reads the data pack and asks for the league list once, then
/// waits for jobs. `current` holds the number of the check the panel is showing: a job or an
/// update of any other number is dropped, and no further request is made for it. After each
/// update sent, the panel is asked to repaint.
pub fn spawn(ctx: egui::Context, current: &'static AtomicU64) -> std::io::Result<Worker> {
    let (job_sender, jobs) = channel::<Job>();
    let (updates, update_receiver) = channel::<Update>();
    // Both games search the same host with the same account limits: one gauge for both.
    let budget: BudgetSlot = Arc::new(Mutex::new(Forecast::fresh(Instant::now())));
    let mut checkers = Game::ALL.map(|game| {
        let league = if game == Game::Poe1 { league_override() } else { league_override_poe2() };
        Checker::for_game(game, BASE_URL, league).with_pack_file(pack_path_for(game)).with_league_file(league_file_for(game)).with_prices(zenith_prices::SOURCE).with_budget(budget.clone())
    });
    let pack = checkers.each_ref().map(Checker::pack_slot);
    std::thread::Builder::new().name("price-check".into()).spawn(move || {
        for checker in &mut checkers {
            checker.start();
        }
        log!("data and prices loaded: {}", crate::memory());
        for job in jobs {
            let seq = match &job {
                Job::Check { seq, .. } | Job::Search { seq, .. } => *seq,
                Job::League(game, league) => {
                    checkers[game.index()].set_league(league.clone());
                    continue;
                }
            };
            let alive = || current.load(SeqCst) == seq;
            if !alive() {
                continue;
            }
            let mut send = |step: Step| {
                if alive() && updates.send(Update { seq, step }).is_ok() {
                    ctx.request_repaint();
                }
            };
            let checker = &mut checkers[match &job {
                Job::Check { game, .. } | Job::Search { game, .. } => game.index(),
                Job::League(game, _) => game.index(),
            }];
            checker.warm();
            match job {
                Job::Check { text, pins, .. } => checker.run(&text, &pins, None, &alive, &mut send),
                Job::Search { request, .. } => match check::bulk_name(&request) {
                    Some(name) => send(Step::Found(checker.bulk_outcome(name))),
                    None => checker.search(&request, &alive, &mut |outcome| send(Step::Found(outcome))),
                },
                Job::League(..) => {}
            }
        }
    })?;
    Ok(Worker { jobs: job_sender, updates: update_receiver, pack, budget })
}

/// `--update-prices [league]`: fetches the price list of the league (the current trade league
/// when none is named), saves it, and says what it holds. Returns the exit code: 0 when the
/// list was saved, 1 otherwise.
pub fn update_prices(game: Game, league: Option<String>) -> i32 {
    let known = if game == Game::Poe1 { league_override() } else { league_override_poe2() };
    let league = league.or(known).or_else(|| match fetch_league_for(game, BASE_URL) {
        Ok(league) => Some(league),
        Err(reason) => {
            println!("could not load the league list: {reason}");
            None
        }
    });
    let Some(league) = league else {
        return 1;
    };
    println!("Downloading the prices of {league} from {}...", quote::SOURCE_NAME);
    let (report, code) = prices_report(game, zenith_prices::SOURCE, &league, &PriceList::path_for_game(game, &league));
    print!("{report}");
    code
}

/// What `update_prices` prints after its first line, with the exit code.
fn prices_report(game: Game, source: &str, league: &str, path: &Path) -> (String, i32) {
    match fetch_prices(game, source, league, path) {
        Ok(list) => {
            let rate = list.divine.map_or_else(|| "no divine rate".to_owned(), |rate| format!("1 div = {} chaos", state::estimate_text(rate)));
            (format!("{} prices for {league}, {rate}.\nSaved in {}.\n", list.len(), path.display()), 0)
        }
        Err(reason) => (format!("The prices could not be updated: {reason}.\nThe list already on this computer, if any, is still there.\n"), 1),
    }
}

/// `--update-data`: builds the data pack from the site's lists, saves it, and says on the console
/// what it holds and what changed. Returns the exit code: 0 when the pack was saved, 1 otherwise.
pub fn update_data(game: Game) -> i32 {
    println!("Downloading the game data from the trade site: three lists, a few seconds...");
    let (report, code) = update_report(game, BASE_URL, &pack_path_for(game), state::now_unix());
    print!("{report}");
    code
}

/// What `update_data` prints after its first line, with the exit code.
fn update_report(game: Game, base_url: &str, path: &Path, now: i64) -> (String, i32) {
    let mut report = String::new();
    let old = match Pack::load(path) {
        Ok(pack) => Some(pack),
        Err(PackError::Missing) => None,
        Err(error) => {
            report.push_str(&format!("The previous game data could not be read ({error}): it is replaced.\n"));
            None
        }
    };
    match build_pack(game, base_url, path, now) {
        Ok(new) => {
            report.push_str(&state::update_summary(old.as_ref(), &new, &path.display().to_string()));
            (report, 0)
        }
        Err(reason) => (
            format!(
                "The game data could not be updated: {reason}.\nNothing was changed: the game data already on this computer, if any, is still there.\n"
            ),
            1,
        ),
    }
}

/// `--price <file>`: the check of the hotkey on the text of a file, written to the console.
/// With `search` off, the item is only read: its mods and the filters a search would use, without
/// any request. `way` is what `--way` asks a piece of gear to be priced as; without it, the way
/// the item opens on. Returns the exit code: 0 when the item was priced (or read), 1 when
/// something stood in the way, 2 when the file could not be read.
pub fn price_file(path: &str, search: bool, way: Option<Way>, game: Game) -> i32 {
    let text = match std::fs::read(path).map(|bytes| decode(&bytes)) {
        Ok(Some(text)) => text,
        Ok(None) => {
            println!("could not read {path}: neither UTF-8 nor UTF-16 text");
            return 2;
        }
        Err(error) => {
            println!("could not read {path}: {error}");
            return 2;
        }
    };
    // The pinned leagues are read by the window's start; this run has no window, so read them here.
    crate::adopt_config(&crate::config::path());
    let mut checker = Checker::for_game(game, BASE_URL, if game == Game::Poe1 { league_override() } else { league_override_poe2() }).with_pack_file(pack_path_for(game));
    if search {
        // A stackable is priced from the list, fetched when there is none: it needs the league.
        checker = checker.with_prices(zenith_prices::SOURCE);
        checker.load_league();
    }
    let (report, code) = if search {
        price_text(&mut checker, &text, state::now_unix(), way)
    } else {
        read_text(&mut checker, &text, state::now_unix(), way)
    };
    print!("{report}");
    code
}

/// The panel of the item a file holds, as the program would show it once its search is done:
/// with the data pack and the price list on disk, and a real search. For `--render --view
/// file:<path>`.
#[cfg(feature = "dev")]
pub fn checked_view(path: &str) -> Option<View> {
    let text = std::fs::read(path).ok().and_then(|bytes| decode(&bytes))?;
    let mut checker = Checker::new(BASE_URL, league_override()).with_pack_file(pack_path()).with_prices(zenith_prices::SOURCE);
    checker.load_league();
    let mut last = None;
    checker.check(&text, None, &|| true, &mut |view| last = Some(view));
    last
}

/// The text of a file saved as UTF-8, or as UTF-16 with its byte order mark (what a redirection
/// in Windows PowerShell writes). The mark is dropped.
fn decode(bytes: &[u8]) -> Option<String> {
    let utf16 = |unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|pair| unit(*pair)).collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => utf16(u16::from_be_bytes),
        _ => {
            let text = std::str::from_utf8(bytes).ok()?;
            Some(text.strip_prefix('\u{feff}').unwrap_or(text).to_owned())
        }
    }
}

/// The report of a view, which says what a piece of gear is priced as. A way that was asked for
/// an item that has none to choose is said to be left aside.
fn report_of(view: &View, now: i64, way: Option<Way>) -> String {
    let mut report = state::report(view, now);
    if way.is_some() && view.check().is_some_and(|check| !check.has_ways()) {
        report.push_str("way:      none to choose for this item (--way left aside)\n");
    }
    report
}

/// Runs one whole check and returns its last state as text, with the exit code.
fn price_text(checker: &mut Checker, text: &str, now: i64, way: Option<Way>) -> (String, i32) {
    let mut last = None;
    checker.check(text, way, &|| true, &mut |view| last = Some(view));
    // Nobody is there to press the button: what waits for the player is searched as it stands.
    if let Some(view) = &mut last
        && let Some(request) = view.check().filter(|check| check.unsearched()).and_then(check::request)
    {
        checker.search(&request, &|| true, &mut |outcome| view.take(Step::Found(outcome)));
    }
    match last {
        Some(view) => (report_of(&view, now, way), if view.problem().is_some() { 1 } else { 0 }),
        None => ("problem: nothing was checked\n".to_owned(), 1),
    }
}

/// Reads the item with the pack on disk and returns it as text, with the exit code. No request:
/// a pack that is missing is not built.
fn read_text(checker: &mut Checker, text: &str, now: i64, way: Option<Way>) -> (String, i32) {
    checker.load_pack();
    let view = state::priced_as(state::read_for(text, checker.game, checker.pack().as_deref()), way);
    let view = match view.check().map(|check| &check.plan) {
        Some(Plan::NeedsData) => state::without_data(view),
        _ => view,
    };
    let mut report = report_of(&view, now, way);
    let code = if view.problem().is_some() {
        1
    } else {
        report.push_str("search:   not made (--no-search)\n");
        0
    };
    (report, code)
}
