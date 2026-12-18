//! Item class to trade category, written by hand.
//!
//! The classes are the plural names the game writes after `Item Class:` in
//! a copied item. The category ids come from the `filters` list of the
//! trade site; a test checks each one against a saved copy of that list.

use zenith_core::Game;

/// Item class, exactly as the game writes it in a copied item, to the id of
/// a trade item category. Gear, jewels, flasks, grafts, viscera, relics and what rogues wear only.
pub const CLASSES: &[(&str, &str)] = &[
    // One-handed weapons.
    ("Claws", "weapon.claw"),
    ("Daggers", "weapon.basedagger"),
    ("Rune Daggers", "weapon.runedagger"),
    ("One Hand Swords", "weapon.basesword"),
    ("Thrusting One Hand Swords", "weapon.rapier"),
    ("One Hand Axes", "weapon.oneaxe"),
    ("One Hand Maces", "weapon.basemace"),
    ("Sceptres", "weapon.sceptre"),
    ("Wands", "weapon.wand"),
    // Two-handed weapons.
    ("Bows", "weapon.bow"),
    ("Staves", "weapon.basestaff"),
    ("Warstaves", "weapon.warstaff"),
    ("Two Hand Swords", "weapon.twosword"),
    ("Two Hand Axes", "weapon.twoaxe"),
    ("Two Hand Maces", "weapon.twomace"),
    ("Fishing Rods", "weapon.rod"),
    // Armour and what the site files with it.
    ("Body Armours", "armour.chest"),
    ("Helmets", "armour.helmet"),
    ("Gloves", "armour.gloves"),
    ("Boots", "armour.boots"),
    ("Shields", "armour.shield"),
    ("Quivers", "armour.quiver"),
    // Accessories.
    ("Rings", "accessory.ring"),
    ("Amulets", "accessory.amulet"),
    ("Belts", "accessory.belt"),
    ("Trinkets", "accessory.trinket"),
    // Jewels. A cluster jewel is of class `Jewels` too, so the wide category.
    ("Jewels", "jewel"),
    ("Abyss Jewels", "jewel.abyss"),
    // Flasks and tinctures.
    ("Life Flasks", "flask"),
    ("Mana Flasks", "flask"),
    ("Hybrid Flasks", "flask"),
    ("Utility Flasks", "flask"),
    ("Tinctures", "tincture"),
    // What a league adds to a character. A viscera names its body part on a line of its
    // own, not in its class, so the wide category.
    ("Grafts", "graft"),
    ("Viscera", "viscera"),
    // What rogues wear on a heist, and the relics of the Sanctum.
    ("Heist Gear", "heistequipment.heistweapon"),
    ("Heist Tools", "heistequipment.heisttool"),
    ("Heist Cloaks", "heistequipment.heistutility"),
    ("Heist Brooches", "heistequipment.heistreward"),
    ("Relics", "sanctum.relic"),
];

/// The PoE 2 table: the same, for the classes of Path of Exile 2 (no grafts, no tinctures; it
/// adds foci, bucklers, talismans, charms, waystones, tablets, relics and omens).
pub const CLASSES_POE2: &[(&str, &str)] = &[
    ("Claws", "weapon.claw"),
    ("Daggers", "weapon.dagger"),
    ("One Hand Swords", "weapon.onesword"),
    ("One Hand Axes", "weapon.oneaxe"),
    ("One Hand Maces", "weapon.onemace"),
    ("Spears", "weapon.spear"),
    ("Flails", "weapon.flail"),
    ("Two Hand Swords", "weapon.twosword"),
    ("Two Hand Axes", "weapon.twoaxe"),
    ("Two Hand Maces", "weapon.twomace"),
    ("Quarterstaves", "weapon.warstaff"),
    ("Talismans", "weapon.talisman"),
    ("Bows", "weapon.bow"),
    ("Crossbows", "weapon.crossbow"),
    ("Wands", "weapon.wand"),
    ("Sceptres", "weapon.sceptre"),
    ("Staves", "weapon.staff"),
    ("Fishing Rods", "weapon.rod"),
    ("Traps", "weapon.trap"),
    ("Helmets", "armour.helmet"),
    ("Body Armours", "armour.chest"),
    ("Gloves", "armour.gloves"),
    ("Boots", "armour.boots"),
    ("Quivers", "armour.quiver"),
    ("Shields", "armour.shield"),
    // The 1.0 patch split shields in three classes; the site keeps one category for them.
    ("Tower Shields", "armour.shield"),
    ("Crest Shields", "armour.shield"),
    ("Targes", "armour.shield"),
    ("Foci", "armour.focus"),
    ("Bucklers", "armour.buckler"),
    ("Amulets", "accessory.amulet"),
    ("Belts", "accessory.belt"),
    ("Rings", "accessory.ring"),
    ("Jewels", "jewel"),
    ("Life Flasks", "flask.life"),
    ("Mana Flasks", "flask.mana"),
    ("Charms", "flask.charm"),
    ("Waystones", "map.waystone"),
    ("Tablet", "map.tablet"),
    ("Relics", "sanctum.relic"),
    ("Skill Gems", "gem.activegem"),
    ("Support Gems", "gem.supportgem"),
    ("Omen", "currency.omen"),
];

/// The class table of a game.
pub fn classes_for(game: Game) -> &'static [(&'static str, &'static str)] {
    match game {
        Game::Poe1 => CLASSES,
        Game::Poe2 => CLASSES_POE2,
    }
}

/// The class whose trade category is under armour although none of its
/// modifiers is local: a quiver has neither defences nor damage of its own.
const QUIVERS: &str = "Quivers";

/// The trade category of an item class, when the table has it. The class
/// is compared as written: `Body Armours`, not `Body Armour`.
pub fn category(class: &str) -> Option<&'static str> {
    category_for(Game::Poe1, class)
}

/// [`category`] in the table of a game.
pub fn category_for(game: Game, class: &str) -> Option<&'static str> {
    classes_for(game)
        .iter()
        .find(|(known, _)| *known == class)
        .map(|(_, id)| *id)
}

/// Whether items of this class can carry local modifiers, the ones the
/// site writes with ` (Local)`: true for the weapon and armour classes of
/// the table, quivers excepted.
pub fn is_local_class(class: &str) -> bool {
    is_local_class_for(Game::Poe1, class)
}

/// [`is_local_class`] in the table of a game.
pub fn is_local_class_for(game: Game, class: &str) -> bool {
    class != QUIVERS
        && category_for(game, class).is_some_and(|id| id.starts_with("weapon.") || id.starts_with("armour."))
}
