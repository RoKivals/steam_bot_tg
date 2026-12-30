use super::ParseError;
use crate::types::{INDIVIDUAL_STEAM_ID_64_PREFIX, STEAM_ID_64_LEN, SteamId64};

/// Результат разбора входных данных профиля от пользователя.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileInput {
    /// Точный SteamID64 (прямой ввод или ссылка /profiles/<id>). Сетевой запрос не требуется.
    Resolved(SteamId64),
    /// Персональный URL (ссылка /id/<vanity>). Требуется вызов Steam Web API ResolveVanityURL.
    VanityUrl(String),
}

/// Парсит ввод пользователя, определяя способ идентификации профиля Steam.
///
/// Поддерживает:
/// - Чистый 17-значный SteamID64: `"76561198012345678"`
/// - Ссылку вида /profiles/: `"https://steamcommunity.com/profiles/76561198012345678/"`
/// - Ссылку вида /id/: `"https://steamcommunity.com/id/gaben/"`
/// - Протокол клиента Steam: `"steam://url/SteamIDPage/76561198012345678"`
///
/// Отклоняет произвольные имена пользователей без контекста ссылки для защиты от ложных привязок.
pub fn parse_profile_input(input: &str) -> Result<ProfileInput, ParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ParseError::InvalidProfile(input.to_string()));
    }

    // 1. Проверка на чистый SteamID64 (17 цифр, начинается на INDIVIDUAL_STEAM_ID_64_PREFIX)
    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        if trimmed.len() == STEAM_ID_64_LEN
            && trimmed.starts_with(INDIVIDUAL_STEAM_ID_64_PREFIX)
            && let Ok(id) = trimmed.parse::<u64>()
        {
            return Ok(ProfileInput::Resolved(SteamId64(id)));
        }
        return Err(ParseError::InvalidProfile(input.to_string()));
    }

    // 2. Если это просто текст без слэшей и точек — отклоняем как неподдерживаемый никнейм
    if !trimmed.contains('/') && !trimmed.contains('.') {
        return Err(ParseError::PlainNicknameNotSupported(input.to_string()));
    }

    // 3. Сначала отрезаем query/fragment параметры (?, #)
    let clean = trimmed.split(['?', '#']).next().unwrap_or(trimmed);

    // 4. Обработка протокола клиента Steam (steam://url/SteamIDPage/<id>)
    if let Some(rest) = strip_prefix_ignore_ascii_case(clean, "steam://") {
        let segments: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        for window in segments.windows(2) {
            if window[0] == "SteamIDPage" {
                let id_str = window[1];
                if id_str.len() == STEAM_ID_64_LEN
                    && id_str.starts_with(INDIVIDUAL_STEAM_ID_64_PREFIX)
                    && let Ok(id) = id_str.parse::<u64>()
                {
                    return Ok(ProfileInput::Resolved(SteamId64(id)));
                }
                return Err(ParseError::InvalidProfile(input.to_string()));
            }
        }
        return Err(ParseError::InvalidProfile(input.to_string()));
    }

    // 5. Снимаем необязательную схему http:// или https:// и проверяем хост строго
    let without_scheme = strip_prefix_ignore_ascii_case(clean, "https://")
        .or_else(|| strip_prefix_ignore_ascii_case(clean, "http://"))
        .unwrap_or(clean);

    let segments: Vec<&str> = without_scheme
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let Some((raw_host, path_segments)) = segments.split_first() else {
        return Err(ParseError::InvalidProfile(input.to_string()));
    };

    let host = raw_host.to_ascii_lowercase();
    if host != "steamcommunity.com" && !host.ends_with(".steamcommunity.com") {
        return Err(ParseError::InvalidProfile(input.to_string()));
    }

    // 6. Ищем сегмент "profiles" или "id" в пути после хоста
    for window in path_segments.windows(2) {
        match window[0] {
            "profiles" => {
                let id_str = window[1];
                if id_str.len() == STEAM_ID_64_LEN
                    && id_str.starts_with(INDIVIDUAL_STEAM_ID_64_PREFIX)
                    && let Ok(id) = id_str.parse::<u64>()
                {
                    return Ok(ProfileInput::Resolved(SteamId64(id)));
                }
                return Err(ParseError::InvalidProfile(input.to_string()));
            }
            "id" => {
                let vanity = window[1].trim();
                if !vanity.is_empty() {
                    return Ok(ProfileInput::VanityUrl(vanity.to_string()));
                }
            }
            _ => {}
        }
    }

    Err(ParseError::InvalidProfile(input.to_string()))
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
    fn test_steam_id_64_raw() {
        let valid_id = "76561198012345678";
        assert_eq!(
            parse_profile_input(valid_id).unwrap(),
            ProfileInput::Resolved(SteamId64(76561198012345678))
        );
        assert_eq!(
            parse_profile_input("  76561198012345678  ").unwrap(),
            ProfileInput::Resolved(SteamId64(76561198012345678))
        );
    }

    #[test]
    fn test_profiles_url() {
        assert_eq!(
            parse_profile_input("https://steamcommunity.com/profiles/76561198012345678/").unwrap(),
            ProfileInput::Resolved(SteamId64(76561198012345678))
        );
        assert_eq!(
            parse_profile_input("steamcommunity.com/profiles/76561198012345678?tab=all").unwrap(),
            ProfileInput::Resolved(SteamId64(76561198012345678))
        );
        assert_eq!(
            parse_profile_input("steam://url/SteamIDPage/76561198012345678").unwrap(),
            ProfileInput::Resolved(SteamId64(76561198012345678))
        );
        assert_eq!(
            parse_profile_input("steam://url/SteamIDPage/76561198012345678?foo=1.2").unwrap(),
            ProfileInput::Resolved(SteamId64(76561198012345678))
        );
    }

    #[test]
    fn test_vanity_url() {
        assert_eq!(
            parse_profile_input("https://steamcommunity.com/id/gaben/").unwrap(),
            ProfileInput::VanityUrl("gaben".to_string())
        );
        assert_eq!(
            parse_profile_input("https://steamcommunity.com/id/gaben?tab=1.0").unwrap(),
            ProfileInput::VanityUrl("gaben".to_string())
        );
        assert_eq!(
            parse_profile_input("steamcommunity.com/id/my_custom_nickname/").unwrap(),
            ProfileInput::VanityUrl("my_custom_nickname".to_string())
        );
    }

    #[test]
    fn test_plain_nickname_rejected() {
        assert_eq!(
            parse_profile_input("gaben"),
            Err(ParseError::PlainNicknameNotSupported("gaben".to_string()))
        );
        assert_eq!(
            parse_profile_input("s1mple_king"),
            Err(ParseError::PlainNicknameNotSupported(
                "s1mple_king".to_string()
            ))
        );
    }

    #[test]
    fn test_invalid_urls() {
        assert!(matches!(
            parse_profile_input(""),
            Err(ParseError::InvalidProfile(_))
        ));
        assert!(matches!(
            parse_profile_input("12345"),
            Err(ParseError::InvalidProfile(_))
        ));
        assert!(matches!(
            parse_profile_input("https://vk.com/id12345"),
            Err(ParseError::InvalidProfile(_))
        ));
        assert!(matches!(
            parse_profile_input("https://evil.com/steamcommunity.com/profiles/76561198012345678"),
            Err(ParseError::InvalidProfile(_))
        ));
        assert!(matches!(
            parse_profile_input("https://fake-steamcommunity.com/id/gaben"),
            Err(ParseError::InvalidProfile(_))
        ));
    }
}
