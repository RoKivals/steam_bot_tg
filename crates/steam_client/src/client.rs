use std::collections::HashMap;

use crate::types::AppId;
use serde::{Deserialize, Serialize};

/// Публичные данные об игре, очищенные от кривизны Steam Store API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameDetails {
    pub app_id: AppId,
    pub name: String,
    pub is_free: bool,
    pub header_image: String,
    pub price: Option<GamePrice>,
}

/// Информация о цене игры в определенном регионе.
/// Все цены выражены в минимальных единицах валюты (копейки, центы, тиыны) во избежание проблем с округлением f64.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GamePrice {
    pub currency: String,
    pub initial_price: u32,
    pub final_price: u32,
    pub discount_percent: u32,
}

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

// --- Внутренние DTO для разбора специфического формата JSON от Valve ---

#[derive(Debug, Deserialize)]
struct AppDetailsContainerDto {
    success: bool,
    data: Option<AppDetailsDataDto>,
}

#[derive(Debug, Deserialize)]
struct AppDetailsDataDto {
    name: String,
    #[serde(default)]
    is_free: bool,
    #[serde(default)]
    header_image: String,
    price_overview: Option<PriceOverviewDto>,
}

#[derive(Debug, Deserialize)]
struct PriceOverviewDto {
    currency: String,
    initial: u32,
    #[serde(rename = "final")]
    final_price: u32,
    discount_percent: u32,
}

/// Парсит сырой JSON-ответ эндпоинта /api/appdetails для конкретного AppId.
/// Вынесено в отдельную функцию для изолированного unit-тестирования без сетевых запросов.
pub(crate) fn parse_app_details_json(json_str: &str, app_id: AppId) -> Result<GameDetails, SteamError> {
    let mut map: HashMap<String, AppDetailsContainerDto> = serde_json::from_str(json_str)?;

    let app_id_str = app_id.to_string();
    let container = map
        .remove(&app_id_str)
        .ok_or_else(|| SteamError::InvalidResponse(format!("В ответе отсутствует ключ {}", app_id)))?;

    if !container.success {
        return Err(SteamError::AppNotFound(app_id));
    }

    let data = container.data.ok_or_else(|| {
        SteamError::InvalidResponse(format!("Флаг success=true, но поле data отсутствует для {}", app_id))
    })?;

    let price = data.price_overview.map(|p| GamePrice {
        currency: p.currency,
        initial_price: p.initial,
        final_price: p.final_price,
        discount_percent: p.discount_percent,
    });

    Ok(GameDetails {
        app_id,
        name: data.name,
        is_free: data.is_free,
        header_image: data.header_image,
        price,
    })
}

/// Асинхронный HTTP-клиент для взаимодействия со Steam Store API.
#[derive(Debug, Clone)]
pub struct SteamClient {
    client: reqwest::Client,
}

impl Default for SteamClient {
    fn default() -> Self {
        Self::new()
    }
}

impl SteamClient {
    /// Создает новый экземпляр SteamClient с настроенным User-Agent.
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
            .build()
            .expect("Не удалось инициализировать reqwest::Client");

        Self { client }
    }

    /// Получает детали и цену игры по AppId и региону (ISO 3166-1 alpha-2, например "kz", "ru", "us").
    pub async fn get_app_details(&self, app_id: AppId, region: &str) -> Result<GameDetails, SteamError> {
        let url = "https://store.steampowered.com/api/appdetails";
        let response = self
            .client
            .get(url)
            .query(&[
                ("appids", app_id.to_string()),
                ("cc", region.to_lowercase()),
                ("filters", "price_overview,basic".to_string()),
            ])
            .send()
            .await?;

        if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(SteamError::RateLimited);
        }

        let text = response.text().await?;
        parse_app_details_json(&text, app_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_paid_game_with_discount() {
        let json = r#"{
            "292030": {
                "success": true,
                "data": {
                    "type": "game",
                    "name": "The Witcher 3: Wild Hunt",
                    "steam_appid": 292030,
                    "is_free": false,
                    "header_image": "https://steamcdn-a.akamaihd.net/steam/apps/292030/header.jpg",
                    "price_overview": {
                        "currency": "KZT",
                        "initial": 1250000,
                        "final": 312500,
                        "discount_percent": 75,
                        "initial_formatted": "",
                        "final_formatted": ""
                    }
                }
            }
        }"#;

        let details = parse_app_details_json(json, AppId(292030)).unwrap();
        assert_eq!(details.app_id, AppId(292030));
        assert_eq!(details.name, "The Witcher 3: Wild Hunt");
        assert!(!details.is_free);
        assert_eq!(
            details.header_image,
            "https://steamcdn-a.akamaihd.net/steam/apps/292030/header.jpg"
        );

        let price = details.price.unwrap();
        assert_eq!(price.currency, "KZT");
        assert_eq!(price.initial_price, 1250000);
        assert_eq!(price.final_price, 312500);
        assert_eq!(price.discount_percent, 75);
    }

    #[test]
    fn test_parse_free_game_without_price_overview() {
        let json = r#"{
            "730": {
                "success": true,
                "data": {
                    "type": "game",
                    "name": "Counter-Strike 2",
                    "steam_appid": 730,
                    "is_free": true,
                    "header_image": "https://steamcdn-a.akamaihd.net/steam/apps/730/header.jpg"
                }
            }
        }"#;

        let details = parse_app_details_json(json, AppId(730)).unwrap();
        assert_eq!(details.app_id, AppId(730));
        assert_eq!(details.name, "Counter-Strike 2");
        assert!(details.is_free);
        assert!(details.price.is_none());
    }

    #[test]
    fn test_parse_non_existent_app_not_found() {
        let json = r#"{
            "99999999": {
                "success": false
            }
        }"#;

        let result = parse_app_details_json(json, AppId(99999999));
        assert!(matches!(result, Err(SteamError::AppNotFound(AppId(99999999)))));
    }
}
