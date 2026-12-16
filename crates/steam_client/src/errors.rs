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

    #[error("Неожиданный HTTP-статус от Steam API ({status}): {body}")]
    HttpStatus { status: u16, body: String },

    #[error("Игра с AppId {0} не найдена в Steam Store")]
    AppNotFound(AppId),

    #[error("Некорректный ответ Steam API: {0}")]
    InvalidResponse(String),
}

impl SteamError {
    /// Возвращает `true`, если ошибку имеет смысл повторить (rate limit, 5xx, сетевые таймауты/сбои соединения).
    pub fn is_retryable(&self) -> bool {
        match self {
            SteamError::RateLimited => true,
            SteamError::HttpStatus { status, .. } => {
                *status == 429 || (500..600).contains(status)
            }
            SteamError::Network(err) => err.is_timeout() || err.is_connect(),
            _ => false,
        }
    }
}
