//! The two games the app prices, told apart by the title of the game window.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Game {
    #[default]
    Poe1,
    Poe2,
}

impl Game {
    pub const ALL: [Game; 2] = [Game::Poe1, Game::Poe2];

    /// The game whose window has exactly this title.
    pub fn from_title(title: &str) -> Option<Game> {
        Game::ALL.into_iter().find(|game| game.title() == title)
    }

    pub fn title(self) -> &'static str {
        match self {
            Game::Poe1 => "Path of Exile",
            Game::Poe2 => "Path of Exile 2",
        }
    }

    /// What names the game in a file or a key: empty for the first game.
    pub fn tag(self) -> &'static str {
        match self {
            Game::Poe1 => "",
            Game::Poe2 => "poe2",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}
