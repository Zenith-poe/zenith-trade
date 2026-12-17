//! Currency icons, fetched at run time from the game's content network and kept in
//! `%APPDATA%\Zenith Trade\icons\<id>.png`. None is part of the repository. A key is an exchange
//! id (`chaos`) or an item name (`Divine Orb`). The download goes on its own thread and the panel
//! asks again every frame: until the picture is there, the text stands in its place.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, TextureHandle, TextureId, TextureOptions};
use zenith_core::Game;
use zenith_trade::exchange::{image_url, images};

enum Slot {
    Loading,
    Ready(Arc<ColorImage>),
    /// Not found; `by_url` when the picture's own address was tried too.
    Missing { by_url: bool },
}

/// Whether a call should start a download: nothing was tried for the key yet, or only the static
/// data was and the picture's own address has come since (a boss's loot is drawn before its
/// addresses arrive).
fn starts(slot: Option<&Slot>, url: Option<&str>) -> bool {
    match slot {
        None => true,
        Some(Slot::Missing { by_url: false }) => url.is_some(),
        Some(_) => false,
    }
}

static SLOTS: Mutex<Option<HashMap<String, Slot>>> = Mutex::new(None);
/// The static data's images, fetched once.
type Index = HashMap<String, (String, String)>;
static INDEX: OnceLock<Mutex<Option<Index>>> = OnceLock::new();
/// The second game's, fetched at its first icon only.
static INDEX_POE2: OnceLock<Mutex<Option<Index>>> = OnceLock::new();

/// The exchange id a name of the panel stands for (`div` is `divine`).
pub fn id_of(unit: &str) -> &str {
    match unit {
        "div" => "divine",
        "c" => "chaos",
        "ex" => "exalted",
        other => other,
    }
}

pub fn cache_dir() -> Option<PathBuf> {
    Some(crate::config::data_dir().join("icons"))
}

/// The file of a key's icon: its name lowercased, any character that is no letter, digit, `-` or
/// `_` turned into `_`. `None` for a key with nothing in it.
pub fn cache_path(dir: &Path, key: &str) -> Option<PathBuf> {
    let name: String = key
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if name.is_empty() || name.chars().all(|c| c == '_') {
        return None;
    }
    Some(dir.join(format!("{name}.png")))
}

/// The trade site's static data of a game: where its currency pictures are listed.
fn static_path(game: Game) -> &'static str {
    match game {
        Game::Poe1 => "/api/trade/data/static",
        Game::Poe2 => "/api/trade2/data/static",
    }
}

/// The key a game keeps a picture under, apart from the other game's even for one name. The
/// first game's keys (and cache files) are as they always were.
fn scoped(game: Game, key: &str) -> String {
    match game {
        Game::Poe1 => key.to_owned(),
        Game::Poe2 => format!("poe2:{key}"),
    }
}

/// The game and the plain key of a [`scoped`] one.
fn split(key: &str) -> (Game, &str) {
    match key.strip_prefix("poe2:") {
        Some(plain) => (Game::Poe2, plain),
        None => (Game::Poe1, key),
    }
}

/// The icon of `key` as a texture of `ctx`, once it is there. The first call starts the
/// download if the cache has no file; `None` until then, and for good when it failed.
pub fn get(ctx: &egui::Context, game: Game, key: &str) -> Option<TextureId> {
    get_with(ctx, game, key, None)
}

/// The same for an item that is not in the static data (a unique): `url` is the picture's own
/// address, as the trade site's listings give it, and `key` the name it is kept under.
pub fn get_url(ctx: &egui::Context, game: Game, key: &str, url: &str) -> Option<TextureId> {
    get_with(ctx, game, key, Some(url))
}

/// Where poe.ninja lists the pictures of the uniques, by overview type.
const UNIQUE_SOURCE: &str = "https://poe.ninja/poe1/api/economy/stash/current/item/overview";
/// The same for the second game.
const UNIQUE_SOURCE_POE2: &str = "https://poe.ninja/poe2/api/economy/stash/current/item/overview";
/// A cached map of pictures is fetched again after this long.
const UNIQUE_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// The poe.ninja overview that lists the uniques of an item class, in `game` (the second game's
/// types are plural, and it has classes the first does not).
pub fn unique_type_for(game: Game, class: &str) -> Option<&'static str> {
    if game == Game::Poe1 {
        return unique_type(class);
    }
    Some(match class {
        "Rings" | "Amulets" | "Belts" => "UniqueAccessories",
        "Helmets" | "Body Armours" | "Gloves" | "Boots" | "Shields" | "Tower Shields" | "Crest Shields" | "Targes" | "Quivers" | "Foci" | "Bucklers" => "UniqueArmours",
        "Jewels" => "UniqueJewels",
        "Life Flasks" | "Mana Flasks" => "UniqueFlasks",
        "Charms" => "UniqueCharms",
        "Tablet" | "Tablets" => "UniqueTablets",
        "Relics" => "UniqueSanctumRelics",
        "Bows" | "Claws" | "Daggers" | "Wands" | "Sceptres" | "Staves" | "Quarterstaves" | "Spears" | "Crossbows" | "Flails" | "Talismans" | "One Hand Swords"
        | "Two Hand Swords" | "One Hand Axes" | "Two Hand Axes" | "One Hand Maces" | "Two Hand Maces" | "Fishing Rods" | "Traps" => "UniqueWeapons",
        _ => return None,
    })
}

/// The poe.ninja overview that lists the uniques of a first-game item class.
pub fn unique_type(class: &str) -> Option<&'static str> {
    Some(match class {
        "Rings" | "Amulets" | "Belts" => "UniqueAccessory",
        "Helmets" | "Body Armours" | "Gloves" | "Boots" | "Shields" | "Quivers" => "UniqueArmour",
        "Jewels" | "Abyss Jewels" => "UniqueJewel",
        "Life Flasks" | "Mana Flasks" | "Hybrid Flasks" | "Utility Flasks" => "UniqueFlask",
        "Maps" => "UniqueMap",
        "Bows" | "Claws" | "Daggers" | "Rune Daggers" | "Wands" | "Sceptres" | "Staves" | "Warstaves" | "One Hand Swords" | "Thrusting One Hand Swords" | "Two Hand Swords"
        | "One Hand Axes" | "Two Hand Axes" | "One Hand Maces" | "Two Hand Maces" | "Fishing Rods" => "UniqueWeapon",
        _ => return None,
    })
}

/// The picture address of each name in a per-type overview (`{"lines": [{"name", "icon"}]}`): the
/// first one a name has.
pub fn parse_unique_icons(body: &str) -> std::collections::HashMap<String, String> {
    let mut icons = std::collections::HashMap::new();
    let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    for line in value["lines"].as_array().into_iter().flatten() {
        if let (Some(name), Some(icon)) = (line["name"].as_str(), line["icon"].as_str())
            && !name.is_empty()
            && !icon.is_empty()
        {
            icons.entry(name.to_owned()).or_insert_with(|| icon.to_owned());
        }
    }
    icons
}

/// The picture address of each currency in a currency overview
/// (`{"currencyDetails": [{"name", "icon"}]}`): the first one a name has.
pub fn parse_currency_icons(body: &str) -> std::collections::HashMap<String, String> {
    let mut icons = std::collections::HashMap::new();
    let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    for line in value["currencyDetails"].as_array().into_iter().flatten() {
        if let (Some(name), Some(icon)) = (line["name"].as_str(), line["icon"].as_str())
            && !name.is_empty()
            && !icon.is_empty()
        {
            icons.entry(name.to_owned()).or_insert_with(|| icon.to_owned());
        }
    }
    icons
}

/// Where poe.ninja lists the pictures of the currencies and fragments, by overview type.
const CURRENCY_SOURCE: &str = "https://poe.ninja/poe1/api/economy/stash/current/currency/overview";

/// The kinds of the currency endpoint; every other kind is an item overview.
fn is_currency_kind(kind: &str) -> bool {
    matches!(kind, "Currency" | "Fragment")
}

/// The overview address of the uniques of a game.
fn unique_source(game: Game) -> &'static str {
    match game {
        Game::Poe1 => UNIQUE_SOURCE,
        Game::Poe2 => UNIQUE_SOURCE_POE2,
    }
}

/// The cache file of the pictures of one overview type and league; the second game's has its own.
fn cache_name(game: Game, league: &str, kind: &str) -> String {
    let safe: String = league.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    match game {
        Game::Poe1 => format!("unique-icons-{kind}-{safe}.json"),
        Game::Poe2 => format!("unique-icons-poe2-{kind}-{safe}.json"),
    }
}

/// The pictures of one overview type (uniques, skill gems, currencies, fragments), read from the
/// cache file in `dir` when it is under a day old, else fetched (and the file written): one
/// request per kind and league. Empty when it can be neither.
pub fn unique_icons(dir: &Path, game: Game, league: &str, kind: &str, user_agent: &str) -> std::collections::HashMap<String, String> {
    unique_icons_with(dir, game, league, kind, || fetch_overview(game, league, kind, user_agent))
}

type IconMap = std::collections::HashMap<String, String>;

/// `unique_icons` with the download as `fetch`: `None` when the request failed (nothing is kept,
/// the next check asks again), a map, empty or not, when it was answered (kept for a day, so a
/// type nobody lists is not asked for at every check).
fn unique_icons_with(dir: &Path, game: Game, league: &str, kind: &str, fetch: impl FnOnce() -> Option<IconMap>) -> IconMap {
    let file = dir.join(cache_name(game, league, kind));
    let fresh = std::fs::metadata(&file).and_then(|meta| meta.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age < UNIQUE_MAX_AGE);
    if fresh && let Some(map) = std::fs::read_to_string(&file).ok().and_then(|text| serde_json::from_str(&text).ok()) {
        return map;
    }
    let Some(map) = fetch() else { return IconMap::default() };
    let _ = std::fs::create_dir_all(dir);
    if let Ok(text) = serde_json::to_string(&map) {
        let _ = std::fs::write(&file, text);
    }
    map
}

fn fetch_overview(game: Game, league: &str, kind: &str, user_agent: &str) -> Option<IconMap> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent(user_agent)
        .max_redirects(0)
        .timeout_global(Some(std::time::Duration::from_secs(8)))
        .build()
        .into();
    let currency = is_currency_kind(kind);
    let source = if currency { CURRENCY_SOURCE } else { unique_source(game) };
    let body = agent.get(source).query("league", league).query("type", kind).call().ok().and_then(|mut response| response.body_mut().with_config().limit(16 * 1024 * 1024).read_to_string().ok())?;
    Some(if currency { parse_currency_icons(&body) } else { parse_unique_icons(&body) })
}

/// The wiki file of an influence's item symbol (or of the Breach logo, for `Breach`), by the label
/// the panel gives it.
pub fn symbol_file(label: &str) -> Option<&'static str> {
    Some(match label {
        "Shaper" => "Shaper-item-symbol.png",
        "Elder" => "Elder-item-symbol.png",
        "Crusader" => "Crusader-item-symbol.png",
        "Redeemer" => "Redeemer-item-symbol.png",
        "Hunter" => "Hunter-item-symbol.png",
        "Warlord" => "Warlord-item-symbol.png",
        "Searing Exarch" => "Searing-exarch-item-symbol.png",
        "Eater of Worlds" => "Eater-of-worlds-item-symbol.png",
        "Synthesised" => "Synthesised-item-symbol.png",
        "Breach" => "Breach_logo.png",
        "Veiled" => "Veiled_Chaos_Orb_inventory_icon.png",
        "Unveiled" => "Veiled_Chaos_Orb_inventory_icon.png",
        "Essence" => "Deafening_Essence_of_Greed_inventory_icon.png",
        "Delve" => "Pristine_Fossil_inventory_icon.png",
        _ => return None,
    })
}

/// The symbol of an influence (or `Breach`) as a texture, once it is there. It comes from the
/// community wiki, once, and is kept in the cache like the other icons.
pub fn symbol(ctx: &egui::Context, label: &str) -> Option<TextureId> {
    let file = symbol_file(label)?;
    get_with(ctx, Game::Poe1, &format!("wiki-{}", label.to_lowercase().replace(' ', "-")), Some(&format!("wiki:{file}")))
}

/// The address that tells where a wiki file is.
fn wiki_api_url(file: &str) -> String {
    format!("https://www.poewiki.net/w/api.php?action=query&titles=File:{file}&prop=imageinfo&iiprop=url&format=json")
}

/// The file's address in the wiki's answer.
fn wiki_image_url(answer: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_str(answer).ok()?;
    let pages = json.pointer("/query/pages")?.as_object()?;
    pages.values().find_map(|page| page.pointer("/imageinfo/0/url")?.as_str().map(str::to_owned)).filter(|url| url.starts_with("https://"))
}

fn get_with(ctx: &egui::Context, game: Game, key: &str, url: Option<&str>) -> Option<TextureId> {
    if cfg!(test) {
        return None;
    }
    let scoped_key = scoped(game, id_of(key));
    let key = scoped_key.as_str();
    let id = egui::Id::unique(("zenith-icon", key));
    if let Some(handle) = ctx.data(|data| data.get_temp::<TextureHandle>(id)) {
        return Some(handle.id());
    }
    let mut guard = SLOTS.lock().ok()?;
    let slots = guard.get_or_insert_with(HashMap::new);
    if starts(slots.get(key), url) {
        // A file already in the cache is a few kilobytes: read here. Only the network waits.
        let cached = cache_dir()
            .and_then(|dir| cache_path(&dir, key))
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| decode(&bytes).ok())
            .map(|image| fit(split(key).1, trimmed(key, url, image)));
        if let Some(image) = cached {
            slots.insert(key.to_owned(), Slot::Ready(Arc::new(image)));
        } else {
            slots.insert(key.to_owned(), Slot::Loading);
            let by_url = url.is_some();
            let (ctx, key, url) = (ctx.clone(), key.to_owned(), url.map(str::to_owned));
            let started = std::thread::Builder::new().name("zenith-icon".into()).spawn(move || {
                let slot = match download_from(&key, url.as_deref()) {
                    // Only the static data's pictures (currency) are trimmed: item art keeps its frame.
                    Ok(image) => Slot::Ready(Arc::new(fit(split(&key).1, trimmed(&key, url.as_deref(), image)))),
                    Err(error) => {
                        log!("icon {key}: {error}");
                        Slot::Missing { by_url }
                    }
                };
                if let Ok(mut slots) = SLOTS.lock() {
                    slots.get_or_insert_with(HashMap::new).insert(key, slot);
                }
                ctx.request_repaint();
            });
            if started.is_err() {
                log!("icon thread did not start");
            }
        }
    }
    match slots.get(key) {
        Some(Slot::Ready(image)) => {
            let handle = ctx.load_texture(format!("icon-{key}"), image.as_ref().clone(), TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)));
            let texture = handle.id();
            ctx.data_mut(|data| data.insert_temp(id, handle));
            Some(texture)
        }
        Some(Slot::Loading | Slot::Missing { .. }) | None => None,
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(zenith_trade::client::user_agent())
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into()
}

fn fetch(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let mut response = agent.get(url).call().map_err(|error| error.to_string())?;
    response.body_mut().read_to_vec().map_err(|error| error.to_string())
}

/// The site's static data is not asked for again this soon after a failure.
const STATIC_RETRY: Duration = Duration::from_secs(10 * 60);

/// Downloads the icon of `key` (unless the cache has it), writes it to the cache and decodes it.
fn download_from(key: &str, url: Option<&str>) -> Result<ColorImage, String> {
    let dir = cache_dir().ok_or("no cache folder")?;
    let path = cache_path(&dir, key).ok_or("no key")?;
    if let Some(image) = std::fs::read(&path).ok().and_then(|bytes| decode(&bytes).ok()) {
        return Ok(image);
    }
    let agent = agent();
    let resolved = match url.and_then(|url| url.strip_prefix("wiki:")) {
        Some(file) => {
            let answer = String::from_utf8(fetch(&agent, &wiki_api_url(file))?).map_err(|_| "wiki answer is not text")?;
            Some(wiki_image_url(&answer).ok_or("not on the wiki")?)
        }
        None => None,
    };
    if let Some(url) = resolved.as_deref().or(url).filter(|url| url.starts_with("https://")) {
        let bytes = fetch(&agent, url)?;
        let decoded = decode(&bytes)?;
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        let _ = std::fs::write(&path, &bytes);
        return Ok(decoded);
    }
    let (game, name) = split(key);
    let index = match game {
        Game::Poe1 => &INDEX,
        Game::Poe2 => &INDEX_POE2,
    }
    .get_or_init(|| Mutex::new(None));
    let (id, image) = {
        let mut index = index.lock().map_err(|_| "poisoned")?;
        if index.is_none() {
            // Asked again a while after a failure, not at every icon: the site may be refusing
            // all requests, and each one more would count.
            static FAILED: Mutex<[Option<Instant>; 2]> = Mutex::new([None; 2]);
            let mut failed = FAILED.lock().map_err(|_| "poisoned")?;
            let failed = &mut failed[game.index()];
            if failed.is_some_and(|at| at.elapsed() < STATIC_RETRY) {
                return Err("the static data failed a moment ago".into());
            }
            *failed = Some(Instant::now());
            let url = format!("{}{}", zenith_trade::client::BASE_URL, static_path(game));
            let text = String::from_utf8(fetch(&agent, &url)?).map_err(|_| "static data is not text")?;
            let json = serde_json::from_str(&text).map_err(|_| "static data is not JSON")?;
            *index = Some(images(&json));
        }
        index.as_ref().and_then(|index| index.get(&name.to_lowercase())).cloned().ok_or("not in the static data")?
    };
    let bytes = fetch(&agent, &image_url(&image))?;
    let decoded = decode(&bytes)?;
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    // Written under the key and under the exchange id, so the next run finds either.
    for name in [path.clone(), cache_path(&dir, &scoped(game, &id)).unwrap_or(path)] {
        let _ = std::fs::write(name, &bytes);
    }
    Ok(decoded)
}

/// The part of an image that makes a square symbol. The Breach logo is a wide banner: only its
/// hand and violet flame, centred on a square, read at pill size. Any other image that is not
/// square, as a belt or a two-handed weapon, is centred on a clear square, so that it keeps its
/// shape where icons are drawn square.
fn fit(key: &str, image: ColorImage) -> ColorImage {
    let [width, height] = image.size;
    if key != "wiki-breach" || width < 420 || height < 275 {
        return squared(image);
    }
    // The hand and its flame, in the 662 × 375 logo, scaled if the file is another size.
    let scale = width as f32 / 662.0;
    let (x0, w, h) = ((250.0 * scale) as usize, (170.0 * scale) as usize, ((275.0 * scale) as usize).min(height));
    let side = h.max(w);
    let left = (side - w) / 2;
    let mut out = ColorImage::new([side, side], vec![egui::Color32::TRANSPARENT; side * side]);
    for y in 0..h {
        for x in 0..w {
            out.pixels[y * side + left + x] = image.pixels[y * width + x0 + x];
        }
    }
    out
}

/// The alpha up to which a pixel is the faint glow around an icon, not the icon.
const FAINT: u8 = 32;

/// The picture of the second game's static data, trimmed; anything else as it is. The first game's
/// icons already fill their slot (trimming would make chaos 14 % larger than it has always been),
/// and a picture with its own address is item art, which keeps its frame.
fn trimmed(key: &str, url: Option<&str>, image: ColorImage) -> ColorImage {
    if url.is_none() && split(key).0 == Game::Poe2 {
        trim(image)
    } else {
        image
    }
}

/// `image` cut to the box of its visible pixels, with one clear pixel around it, so that an icon
/// with wide transparent margins fills its slot as the others do. An image with nothing visible
/// is left as it is, and the margin never goes past the edges.
fn trim(image: ColorImage) -> ColorImage {
    let [width, height] = image.size;
    let (mut x0, mut y0, mut x1, mut y1) = (width, height, 0, 0);
    for y in 0..height {
        for x in 0..width {
            if image.pixels[y * width + x].a() > FAINT {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    if x0 >= x1 {
        return image;
    }
    let (x0, y0, x1, y1) = (x0.saturating_sub(1), y0.saturating_sub(1), (x1 + 1).min(width), (y1 + 1).min(height));
    if (x0, y0, x1, y1) == (0, 0, width, height) {
        return image;
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let mut out = ColorImage::new([w, h], vec![egui::Color32::TRANSPARENT; w * h]);
    for y in 0..h {
        let from = (y0 + y) * width + x0;
        out.pixels[y * w..(y + 1) * w].copy_from_slice(&image.pixels[from..from + w]);
    }
    out
}

/// `image` centred on a clear square as wide as its longer side.
fn squared(image: ColorImage) -> ColorImage {
    let [width, height] = image.size;
    if width == height {
        return image;
    }
    let side = width.max(height);
    let (left, top) = ((side - width) / 2, (side - height) / 2);
    let mut out = ColorImage::new([side, side], vec![egui::Color32::TRANSPARENT; side * side]);
    for y in 0..height {
        let row = (top + y) * side + left;
        out.pixels[row..row + width].copy_from_slice(&image.pixels[y * width..(y + 1) * width]);
    }
    out
}

/// A PNG as an egui image.
pub fn decode(bytes: &[u8]) -> Result<ColorImage, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|error| error.to_string())?;
    let mut buffer = vec![0; reader.output_buffer_size().ok_or("too large")?];
    let info = reader.next_frame(&mut buffer).map_err(|error| error.to_string())?;
    let data = &buffer[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => data.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        png::ColorType::Indexed => return Err("indexed colour was not expanded".into()),
    };
    Ok(ColorImage::from_rgba_unmultiplied([info.width as usize, info.height as usize], &rgba))
}
