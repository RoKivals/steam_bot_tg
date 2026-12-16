pub mod client;
pub mod errors;
pub mod resolver;
pub mod types;

// Реэкспорт для удобного доступа к публичному API библиотеки
pub use client::{SteamClient, SteamClientConfig};
pub use errors::SteamError;
pub use resolver::{parse_app_id, parse_profile_input, ParseError, ProfileInput};
pub use types::{
    AppId, AppPriceStatus, GameDetails, GamePrice, SteamId64, INDIVIDUAL_STEAM_ID_64_PREFIX,
    STEAM_ID_64_LEN,
};

