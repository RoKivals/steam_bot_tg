pub mod client;
pub mod resolver;
pub mod types;

// Реэкспорт для удобного доступа к публичному API библиотеки
pub use client::{GameDetails, GamePrice, SteamClient, SteamError};
pub use resolver::{parse_app_id, parse_profile_input, ParseError, ProfileInput};
pub use types::{AppId, SteamId64, INDIVIDUAL_STEAM_ID_64_PREFIX, STEAM_ID_64_LEN};

