use crate::types::{SteamId64, INDIVIDUAL_STEAM_ID_64_PREFIX, STEAM_ID_64_LEN};
use super::ParseError;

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
        if trimmed.len() == STEAM_ID_64_LEN && trimmed.starts_with(INDIVIDUAL_STEAM_ID_64_PREFIX) {
            if let Ok(id) = trimmed.parse::<u64>() {
                return Ok(ProfileInput::Resolved(SteamId64(id)));
            }
        }
        return Err(ParseError::InvalidProfile(input.to_string()));
    }

    // 2. Если это просто текст без слэшей и точек — отклоняем как неподдерживаемый никнейм
    if !trimmed.contains('/') && !trimmed.contains('.') {
        return Err(ParseError::PlainNicknameNotSupported(input.to_string()));
    }

    // 3. Если в строке есть домен (точка), проверяем, что это именно steamcommunity.com
    if trimmed.contains('.') && !trimmed.contains("steamcommunity.com") {
        return Err(ParseError::InvalidProfile(input.to_string()));
    }

    // 4. Отрезаем query-хвосты (?, #) и разбиваем по слэшам
    let clean = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    let segments: Vec<&str> = clean.split('/').filter(|s| !s.is_empty()).collect();

    for window in segments.windows(2) {
        match window[0] {
            "profiles" | "SteamIDPage" => {
                let id_str = window[1];
                if id_str.len() == STEAM_ID_64_LEN && id_str.starts_with(INDIVIDUAL_STEAM_ID_64_PREFIX) {
                    if let Ok(id) = id_str.parse::<u64>() {
                        return Ok(ProfileInput::Resolved(SteamId64(id)));
                    }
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
    }

    #[test]
    fn test_vanity_url() {
        assert_eq!(
            parse_profile_input("https://steamcommunity.com/id/gaben/").unwrap(),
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
            Err(ParseError::PlainNicknameNotSupported("s1mple_king".to_string()))
        );
    }

    #[test]
    fn test_invalid_urls() {
        assert!(matches!(parse_profile_input(""), Err(ParseError::InvalidProfile(_))));
        assert!(matches!(parse_profile_input("12345"), Err(ParseError::InvalidProfile(_))));
        assert!(matches!(
            parse_profile_input("https://vk.com/id12345"),
            Err(ParseError::InvalidProfile(_))
        ));
    }
}
