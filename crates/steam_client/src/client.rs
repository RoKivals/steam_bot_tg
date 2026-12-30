use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use serde::Deserialize;

use crate::errors::SteamError;
use crate::types::{AppId, AppPriceStatus, GameDetails, GamePrice};

const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const DEFAULT_BATCH_CHUNK_SIZE: usize = 50;
const DEFAULT_RATE_LIMIT_PER_MINUTE: u32 = 36; // 180 запросов за 5 минут
const DEFAULT_RATE_LIMIT_BURST: u32 = 8;
const MAX_ERROR_BODY_PREVIEW_CHARS: usize = 200;
const STEAM_APPDETAILS_URL: &str = "https://store.steampowered.com/api/appdetails";
const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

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

impl From<PriceOverviewDto> for GamePrice {
    fn from(p: PriceOverviewDto) -> Self {
        Self {
            currency: p.currency,
            initial_price: p.initial,
            final_price: p.final_price,
            discount_percent: p.discount_percent,
        }
    }
}

#[derive(Debug, Deserialize)]
struct BatchAppContainerDto {
    success: bool,
    data: Option<BatchAppDataDto>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum BatchAppDataDto {
    Object {
        price_overview: Option<PriceOverviewDto>,
    },
    EmptyArray(#[allow(dead_code)] Vec<serde_json::Value>),
}

/// Парсит сырой JSON-ответ эндпоинта /api/appdetails для конкретного AppId.
/// Вынесено в отдельную функцию для изолированного unit-тестирования без сетевых запросов.
pub(crate) fn parse_app_details_json(
    json_str: &str,
    app_id: AppId,
) -> Result<GameDetails, SteamError> {
    let mut map: HashMap<String, AppDetailsContainerDto> = serde_json::from_str(json_str)?;

    let app_id_str = app_id.to_string();
    let container = map.remove(&app_id_str).ok_or_else(|| {
        SteamError::InvalidResponse(format!("В ответе отсутствует ключ {}", app_id))
    })?;

    if !container.success {
        return Err(SteamError::AppNotFound(app_id));
    }

    let data = container.data.ok_or_else(|| {
        SteamError::InvalidResponse(format!(
            "Флаг success=true, но поле data отсутствует для {}",
            app_id
        ))
    })?;

    let price = data.price_overview.map(GamePrice::from);

    Ok(GameDetails {
        app_id,
        name: data.name,
        is_free: data.is_free,
        header_image: data.header_image,
        price,
    })
}

/// Парсит сырой JSON-ответ пакетного запроса `/api/appdetails?filters=price_overview`.
/// Учитывает особенность Valve API: у бесплатных или недоступных игр поле `data` может приходить как `[]`.
pub(crate) fn parse_batch_prices_json(
    json_str: &str,
    requested_ids: &[AppId],
) -> Result<HashMap<AppId, AppPriceStatus>, SteamError> {
    let mut map: HashMap<String, BatchAppContainerDto> = serde_json::from_str(json_str)?;

    if map.is_empty() && !requested_ids.is_empty() {
        return Err(SteamError::InvalidResponse(
            "Пустой JSON-ответ от Steam Store API при непустом запросе".to_string(),
        ));
    }

    let mut result = HashMap::with_capacity(requested_ids.len());
    for &app_id in requested_ids {
        let status = match map.remove(&app_id.to_string()) {
            Some(container) if container.success => match container.data {
                Some(BatchAppDataDto::Object {
                    price_overview: Some(price),
                }) => AppPriceStatus::Priced(GamePrice::from(price)),
                _ => AppPriceStatus::NoPrice,
            },
            _ => AppPriceStatus::NotFound,
        };
        result.insert(app_id, status);
    }

    Ok(result)
}

/// Конфигурация HTTP-клиента и встроенного rate limiter для Steam Store API.
#[derive(Debug, Clone)]
pub struct SteamClientConfig {
    pub connect_timeout: Duration,
    pub request_timeout: Duration,
    pub batch_chunk_size: usize,
    pub rate_limit_per_minute: Option<NonZeroU32>,
    pub rate_limit_burst: NonZeroU32,
}

impl Default for SteamClientConfig {
    fn default() -> Self {
        Self {
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            batch_chunk_size: DEFAULT_BATCH_CHUNK_SIZE,
            rate_limit_per_minute: NonZeroU32::new(DEFAULT_RATE_LIMIT_PER_MINUTE),
            rate_limit_burst: NonZeroU32::new(DEFAULT_RATE_LIMIT_BURST)
                .expect("DEFAULT_RATE_LIMIT_BURST не должен быть равен 0"),
        }
    }
}

impl SteamClientConfig {
    /// Создает конфигурацию со стандартными таймаутами, но без встроенного rate limiter (для тестов или внешнего троттлинга).
    pub fn without_rate_limit() -> Self {
        Self {
            rate_limit_per_minute: None,
            ..Self::default()
        }
    }
}

/// Асинхронный HTTP-клиент для взаимодействия со Steam Store API.
#[derive(Debug, Clone)]
pub struct SteamClient {
    client: reqwest::Client,
    rate_limiter: Option<Arc<DefaultDirectRateLimiter>>,
    batch_chunk_size: usize,
}

impl Default for SteamClient {
    fn default() -> Self {
        Self::new()
    }
}

impl SteamClient {
    /// Создает новый экземпляр SteamClient со стандартной конфигурацией (таймауты и GCRA rate limiter).
    pub fn new() -> Self {
        Self::with_config(SteamClientConfig::default())
    }

    /// Создает экземпляр SteamClient с явной конфигурацией.
    pub fn with_config(config: SteamClientConfig) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(DEFAULT_USER_AGENT)
            .connect_timeout(config.connect_timeout)
            .timeout(config.request_timeout)
            .build()
            .expect("Не удалось инициализировать reqwest::Client");

        let rate_limiter = config.rate_limit_per_minute.map(|rpm| {
            let quota = Quota::per_minute(rpm).allow_burst(config.rate_limit_burst);
            Arc::new(RateLimiter::direct(quota))
        });

        Self {
            client,
            rate_limiter,
            batch_chunk_size: config.batch_chunk_size.max(1),
        }
    }

    /// Создает экземпляр SteamClient без встроенного rate limiter.
    pub fn without_rate_limit() -> Self {
        Self::with_config(SteamClientConfig::without_rate_limit())
    }

    async fn send_appdetails_request(
        &self,
        query: &[(&str, String)],
    ) -> Result<String, SteamError> {
        if let Some(limiter) = &self.rate_limiter {
            limiter.until_ready().await;
        }

        let response = self
            .client
            .get(STEAM_APPDETAILS_URL)
            .query(query)
            .send()
            .await?;

        let status = response.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(SteamError::RateLimited);
        }

        if !status.is_success() {
            let raw_body = response.text().await.unwrap_or_default();
            let preview: String = raw_body
                .chars()
                .take(MAX_ERROR_BODY_PREVIEW_CHARS)
                .collect();
            return Err(SteamError::HttpStatus {
                status: status.as_u16(),
                body: preview,
            });
        }

        Ok(response.text().await?)
    }

    /// Получает детали и цену игры по AppId и региону (ISO 3166-1 alpha-2, например "kz", "ru", "us").
    pub async fn get_app_details(
        &self,
        app_id: AppId,
        region: &str,
    ) -> Result<GameDetails, SteamError> {
        let query = [
            ("appids", app_id.to_string()),
            ("cc", region.to_lowercase()),
            ("filters", "price_overview,basic".to_string()),
        ];
        let text = self.send_appdetails_request(&query).await?;
        parse_app_details_json(&text, app_id)
    }

    /// Пакетно получает статусы и цены для списка AppId в заданном регионе.
    /// Дедуплицирует идентификаторы и разбивает запрос на чанки для экономии рейт-лимита Steam API.
    pub async fn get_prices_batch(
        &self,
        app_ids: &[AppId],
        region: &str,
    ) -> Result<HashMap<AppId, AppPriceStatus>, SteamError> {
        if app_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let mut seen = HashSet::with_capacity(app_ids.len());
        let mut unique_ids = Vec::with_capacity(app_ids.len());
        for &id in app_ids {
            if seen.insert(id) {
                unique_ids.push(id);
            }
        }

        let region_lower = region.to_lowercase();
        let mut results = HashMap::with_capacity(unique_ids.len());

        for chunk in unique_ids.chunks(self.batch_chunk_size) {
            let appids_param = chunk
                .iter()
                .map(|id| id.to_string())
                .collect::<Vec<_>>()
                .join(",");

            let query = [
                ("appids", appids_param),
                ("cc", region_lower.clone()),
                ("filters", "price_overview".to_string()),
            ];

            let text = self.send_appdetails_request(&query).await?;
            let chunk_map = parse_batch_prices_json(&text, chunk)?;
            results.extend(chunk_map);
        }

        Ok(results)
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
        assert!(matches!(
            result,
            Err(SteamError::AppNotFound(AppId(99999999)))
        ));
    }

    #[test]
    fn test_parse_batch_prices_mixed_steam_response() {
        let json = r#"{
            "292030": {
                "success": true,
                "data": {
                    "price_overview": {
                        "currency": "KZT",
                        "initial": 1599900,
                        "final": 1599900,
                        "discount_percent": 0,
                        "initial_formatted": "",
                        "final_formatted": "15 999₸"
                    }
                }
            },
            "1086940": {
                "success": true,
                "data": {
                    "price_overview": {
                        "currency": "KZT",
                        "initial": 1800000,
                        "final": 900000,
                        "discount_percent": 50
                    }
                }
            },
            "730": {
                "success": true,
                "data": []
            },
            "12345": {
                "success": true,
                "data": {}
            },
            "99999999": {
                "success": false
            }
        }"#;

        let requested = [
            AppId(292030),
            AppId(1086940),
            AppId(730),
            AppId(12345),
            AppId(99999999),
        ];
        let parsed = parse_batch_prices_json(json, &requested).unwrap();

        assert_eq!(
            parsed.get(&AppId(292030)),
            Some(&AppPriceStatus::Priced(GamePrice {
                currency: "KZT".to_string(),
                initial_price: 1599900,
                final_price: 1599900,
                discount_percent: 0,
            }))
        );
        assert_eq!(
            parsed.get(&AppId(1086940)),
            Some(&AppPriceStatus::Priced(GamePrice {
                currency: "KZT".to_string(),
                initial_price: 1800000,
                final_price: 900000,
                discount_percent: 50,
            }))
        );
        assert_eq!(parsed.get(&AppId(730)), Some(&AppPriceStatus::NoPrice));
        assert_eq!(parsed.get(&AppId(12345)), Some(&AppPriceStatus::NoPrice));
        assert_eq!(
            parsed.get(&AppId(99999999)),
            Some(&AppPriceStatus::NotFound)
        );
    }

    #[tokio::test]
    async fn test_get_prices_batch_empty_input_without_network() {
        let client = SteamClient::without_rate_limit();
        let result = client.get_prices_batch(&[], "kz").await.unwrap();
        assert!(result.is_empty());
    }

    #[test]
    fn test_steam_error_is_retryable() {
        assert!(SteamError::RateLimited.is_retryable());
        assert!(
            SteamError::HttpStatus {
                status: 503,
                body: "Service Unavailable".to_string(),
            }
            .is_retryable()
        );
        assert!(
            !SteamError::HttpStatus {
                status: 400,
                body: "Bad Request".to_string(),
            }
            .is_retryable()
        );
        assert!(!SteamError::AppNotFound(AppId(730)).is_retryable());
    }

    #[tokio::test]
    async fn test_rate_limiter_config_and_shared_arc_on_clone() {
        let default_client = SteamClient::new();
        let cloned_client = default_client.clone();

        let l1 = default_client
            .rate_limiter
            .as_ref()
            .expect("rate limiter expected");
        let l2 = cloned_client
            .rate_limiter
            .as_ref()
            .expect("rate limiter expected");
        assert!(Arc::ptr_eq(l1, l2));

        // Первый запрос в burst-окне проходит без задержки
        l1.until_ready().await;

        let no_limit_client = SteamClient::without_rate_limit();
        assert!(no_limit_client.rate_limiter.is_none());
    }
}
