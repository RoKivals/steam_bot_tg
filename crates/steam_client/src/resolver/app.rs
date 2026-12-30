use super::ParseError;
use crate::types::AppId;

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

    // 2. Сначала отрезаем query/fragment параметры (?, #)
    let clean = trimmed.split(['?', '#']).next().unwrap_or(trimmed);

    // 3. Обработка протокола клиента Steam (steam://store/<id>, steam://run/<id>)
    if let Some(rest) = strip_prefix_ignore_ascii_case(clean, "steam://") {
        let segments: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        for window in segments.windows(2) {
            match window[0] {
                "store" | "run" => {
                    if let Ok(id) = window[1].parse::<u32>()
                        && id > 0
                    {
                        return Ok(AppId(id));
                    }
                }
                _ => {}
            }
        }
        return Err(ParseError::InvalidApp(input.to_string()));
    }

    // 4. Снимаем необязательную схему http:// или https:// и проверяем хост строго
    let without_scheme = strip_prefix_ignore_ascii_case(clean, "https://")
        .or_else(|| strip_prefix_ignore_ascii_case(clean, "http://"))
        .unwrap_or(clean);

    let segments: Vec<&str> = without_scheme
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let Some((raw_host, path_segments)) = segments.split_first() else {
        return Err(ParseError::InvalidApp(input.to_string()));
    };

    let host = raw_host.to_ascii_lowercase();
    if host != "steampowered.com" && !host.ends_with(".steampowered.com") {
        return Err(ParseError::InvalidApp(input.to_string()));
    }

    // 5. Ищем сегмент "app" и следующий за ним валидный AppId
    for window in path_segments.windows(2) {
        if window[0] == "app"
            && let Ok(id) = window[1].parse::<u32>()
            && id > 0
        {
            return Ok(AppId(id));
        }
    }

    Err(ParseError::InvalidApp(input.to_string()))
}

fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s.is_char_boundary(prefix.len()) {
        let (head, tail) = s.split_at(prefix.len());
        if head.eq_ignore_ascii_case(prefix) {
            return Some(tail);
        }
    }
    None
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
        assert_eq!(parse_app_id("steam://store/730?v=1.0").unwrap(), AppId(730));
        assert_eq!(parse_app_id("steam://run/730").unwrap(), AppId(730));
        assert_eq!(
            parse_app_id("https://store.steampowered.com/app/730?ref=1.2.3").unwrap(),
            AppId(730)
        );
    }

    #[test]
    fn test_invalid_inputs_and_domains() {
        assert!(matches!(parse_app_id(""), Err(ParseError::InvalidApp(_))));
        assert!(matches!(parse_app_id("0"), Err(ParseError::InvalidApp(_))));
        assert!(matches!(parse_app_id("-5"), Err(ParseError::InvalidApp(_))));
        assert!(matches!(
            parse_app_id("abc"),
            Err(ParseError::InvalidApp(_))
        ));
        assert!(matches!(
            parse_app_id("https://google.com/app/730"),
            Err(ParseError::InvalidApp(_))
        ));
        assert!(matches!(
            parse_app_id("https://evil.com/steampowered.com/app/730"),
            Err(ParseError::InvalidApp(_))
        ));
        assert!(matches!(
            parse_app_id("https://fake-steampowered.com/app/730"),
            Err(ParseError::InvalidApp(_))
        ));
        assert!(matches!(
            parse_app_id("https://store.steampowered.com/news/123"),
            Err(ParseError::InvalidApp(_))
        ));
    }
}
