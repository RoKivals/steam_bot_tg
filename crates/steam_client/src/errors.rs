use crate::types::AppId;

/// Ошибки при взаимодействии со Steam Store API.
#[derive(Debug, thiserror::Error)]
pub enum SteamError {
    #[error("Сетевая ошибка при запросе к Steam: {0}")]
    Network(#[from] reqwest::Error),

    #[error("Ошибка сериализации/десериализации данных Steam: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Превышен лимит запросов к Steam API (HTTP 429 Too Many Requests)")]
    RateLimited,

    #[error("Игра с AppId {0} не найдена в Steam Store")]
    AppNotFound(AppId),

    #[error("Некорректный ответ Steam API: {0}")]
    InvalidResponse(String),
}
