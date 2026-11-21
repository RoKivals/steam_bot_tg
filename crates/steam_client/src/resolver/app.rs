use crate::types::AppId;
use super::ParseError;

/// Парсит ввод пользователя, определяя AppId игры.
///
/// Поддерживает:
/// - Числовые ID: `"730"`, `"  1086940 "`
/// - Ссылки на магазин: `"https://store.steampowered.com/app/730/CounterStrike_2/"`
/// - Ссылки без схемы: `"store.steampowered.com/app/730?snr=1_4_4_"`
/// - Протоколы клиента Steam: `"steam://store/730"`, `"steam://run/730"`
pub fn parse_app_id(input: &str) -> Result<AppId, ParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ParseError::InvalidApp(input.to_string()));
    }

    // 1. Попытка распарсить как чистое число
    if let Ok(id) = trimmed.parse::<u32>() {
        if id > 0 {
            return Ok(AppId(id));
        } else {
            return Err(ParseError::InvalidApp(input.to_string()));
        }
    }

    // 2. Если в строке есть домен (точка), проверяем, что это именно steampowered.com
    if trimmed.contains('.') && !trimmed.contains("steampowered.com") {
        return Err(ParseError::InvalidApp(input.to_string()));
    }

    // 3. Отрезаем query-хвосты (?, #) и разбиваем по слэшам
    let clean = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    let segments: Vec<&str> = clean.split('/').filter(|s| !s.is_empty()).collect();

    for window in segments.windows(2) {
        match window[0] {
            "app" | "store" | "run" => {
                if let Ok(id) = window[1].parse::<u32>() {
                    if id > 0 {
                        return Ok(AppId(id));
                    }
                }
            }
            _ => {}
        }
    }

    Err(ParseError::InvalidApp(input.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_ids_and_urls() {
        assert_eq!(parse_app_id("730").unwrap(), AppId(730));
        assert_eq!(parse_app_id("  1086940\n").unwrap(), AppId(1086940));
        assert_eq!(
            parse_app_id("https://store.steampowered.com/app/730/CounterStrike_2/").unwrap(),
            AppId(730)
        );
        assert_eq!(
            parse_app_id("http://store.steampowered.com/app/730").unwrap(),
            AppId(730)
        );
        assert_eq!(
            parse_app_id("store.steampowered.com/app/1086940?snr=1_4_4_#details").unwrap(),
            AppId(1086940)
        );
        assert_eq!(parse_app_id("steam://store/730").unwrap(), AppId(730));
        assert_eq!(parse_app_id("steam://run/730").unwrap(), AppId(730));
    }

    #[test]
    fn test_invalid_inputs_and_domains() {
        assert!(matches!(parse_app_id(""), Err(ParseError::InvalidApp(_))));
        assert!(matches!(parse_app_id("0"), Err(ParseError::InvalidApp(_))));
        assert!(matches!(parse_app_id("-5"), Err(ParseError::InvalidApp(_))));
        assert!(matches!(parse_app_id("abc"), Err(ParseError::InvalidApp(_))));
        assert!(matches!(
            parse_app_id("https://google.com/app/730"),
            Err(ParseError::InvalidApp(_))
        ));
        assert!(matches!(
            parse_app_id("https://store.steampowered.com/news/123"),
            Err(ParseError::InvalidApp(_))
        ));
    }
}
