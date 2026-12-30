use anyhow::{Context, bail};

const DEFAULT_DATABASE_URL: &str = "sqlite://steam_bot.db?mode=rwc";
const DEFAULT_REGION_CODE: &str = "KZ";
const DEFAULT_PRICE_CHECK_INTERVAL_SECS: u64 = 900;
const MIN_PRICE_CHECK_INTERVAL_SECS: u64 = 30;

/// Конфигурация приложения, загружаемая из переменных окружения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub bot_token: String,
    pub database_url: String,
    pub default_region: String,
    pub steam_api_key: Option<String>,
    pub price_check_interval_secs: u64,
}

impl Config {
    /// Загружает и валидирует конфигурацию из переменных окружения.
    pub fn from_env() -> anyhow::Result<Self> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Разбирает конфигурацию из произвольного источника (используется в unit-тестах).
    pub(crate) fn from_lookup<F>(lookup: F) -> anyhow::Result<Self>
    where
        F: Fn(&str) -> Option<String>,
    {
        let bot_token = lookup("BOT_TOKEN")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .context("Переменная окружения BOT_TOKEN не задана или пуста")?;

        let database_url = lookup("DATABASE_URL")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string());

        let raw_region = lookup("DEFAULT_REGION")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| DEFAULT_REGION_CODE.to_string());

        let default_region = raw_region.to_ascii_uppercase();
        if default_region.len() != 2 || !default_region.bytes().all(|b| b.is_ascii_alphabetic()) {
            bail!(
                "Некорректный DEFAULT_REGION '{}': ожидается 2-буквенный ISO-код страны (например, KZ, RU, US)",
                raw_region
            );
        }

        let steam_api_key = lookup("STEAM_API_KEY")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        let price_check_interval_secs = match lookup("PRICE_CHECK_INTERVAL_SECS")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        {
            Some(raw) => raw.parse::<u64>().with_context(|| {
                format!(
                    "Некорректный PRICE_CHECK_INTERVAL_SECS '{}': ожидается целое число секунд",
                    raw
                )
            })?,
            None => DEFAULT_PRICE_CHECK_INTERVAL_SECS,
        };

        if price_check_interval_secs < MIN_PRICE_CHECK_INTERVAL_SECS {
            bail!(
                "PRICE_CHECK_INTERVAL_SECS ({}) не может быть меньше {} секунд",
                price_check_interval_secs,
                MIN_PRICE_CHECK_INTERVAL_SECS
            );
        }

        Ok(Self {
            bot_token,
            database_url,
            default_region,
            steam_api_key,
            price_check_interval_secs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup_from<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        let map: HashMap<&str, &str> = pairs.iter().copied().collect();
        move |key| map.get(key).map(|v| (*v).to_string())
    }

    #[test]
    fn test_missing_or_empty_bot_token_fails() {
        assert!(Config::from_lookup(lookup_from(&[])).is_err());
        assert!(Config::from_lookup(lookup_from(&[("BOT_TOKEN", "   ")])).is_err());
    }

    #[test]
    fn test_minimal_valid_config_uses_defaults() {
        let cfg = Config::from_lookup(lookup_from(&[("BOT_TOKEN", "123:abc")])).unwrap();
        assert_eq!(cfg.bot_token, "123:abc");
        assert_eq!(cfg.database_url, DEFAULT_DATABASE_URL);
        assert_eq!(cfg.default_region, "KZ");
        assert_eq!(cfg.steam_api_key, None);
        assert_eq!(
            cfg.price_check_interval_secs,
            DEFAULT_PRICE_CHECK_INTERVAL_SECS
        );
    }

    #[test]
    fn test_custom_price_check_interval_and_validation() {
        let cfg = Config::from_lookup(lookup_from(&[
            ("BOT_TOKEN", "123:abc"),
            ("PRICE_CHECK_INTERVAL_SECS", "120"),
        ]))
        .unwrap();
        assert_eq!(cfg.price_check_interval_secs, 120);

        let err = Config::from_lookup(lookup_from(&[
            ("BOT_TOKEN", "123:abc"),
            ("PRICE_CHECK_INTERVAL_SECS", "10"),
        ]))
        .unwrap_err();
        assert!(err.to_string().contains("PRICE_CHECK_INTERVAL_SECS"));
    }

    #[test]
    fn test_region_is_normalized_to_uppercase() {
        let cfg = Config::from_lookup(lookup_from(&[
            ("BOT_TOKEN", "123:abc"),
            ("DEFAULT_REGION", "kz"),
            ("STEAM_API_KEY", "   "),
        ]))
        .unwrap();
        assert_eq!(cfg.default_region, "KZ");
        assert_eq!(cfg.steam_api_key, None);
    }

    #[test]
    fn test_invalid_region_fails() {
        let err = Config::from_lookup(lookup_from(&[
            ("BOT_TOKEN", "123:abc"),
            ("DEFAULT_REGION", "KAZ"),
        ]))
        .unwrap_err();
        assert!(err.to_string().contains("DEFAULT_REGION"));
    }
}
