pub mod app;
pub mod profile;

pub use app::parse_app_id;
pub use profile::{ProfileInput, parse_profile_input};

/// Ошибки при парсинге пользовательского ввода.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("Некорректный идентификатор или ссылка на игру: \"{0}\"")]
    InvalidApp(String),

    #[error("Некорректная ссылка на профиль Steam: \"{0}\"")]
    InvalidProfile(String),

    #[error(
        "Отображаемые никнеймы не поддерживаются: \"{0}\". Ники в Steam не уникальны — отправьте ссылку на профиль или 17-значный SteamID64"
    )]
    PlainNicknameNotSupported(String),
}
