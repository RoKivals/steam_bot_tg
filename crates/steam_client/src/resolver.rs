use std::fmt;

/// Длина строки SteamID64 (всегда ровно 17 десятичных цифр).
pub const STEAM_ID_64_LEN: usize = 17;

/// Префикс 17-значного SteamID64 для индивидуальных аккаунтов публичного Steam.
/// Образуется сложением битовых флагов: Universe=Public (1), AccountType=Individual (1), Instance=Desktop (1).
/// Соответствует базовому числу 76561197960265728.
pub const INDIVIDUAL_STEAM_ID_64_PREFIX: &str = "7656119";

/// Числовой идентификатор игры в Steam (например, 730 для CS2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub struct AppId(pub u32);

impl fmt::Display for AppId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<u32> for AppId {
    fn from(id: u32) -> Self {
        Self(id)
    }
}

/// 17-значный уникальный идентификатор профиля Steam (SteamID64).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub struct SteamId64(pub u64);

impl fmt::Display for SteamId64 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<u64> for SteamId64 {
    fn from(id: u64) -> Self {
        Self(id)
    }
}

/// Результат разбора входных данных профиля от пользователя.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileInput {
    /// Точный SteamID64 (прямой ввод или ссылка /profiles/<id>). Сетевой запрос не требуется.
    Resolved(SteamId64),
    /// Персональный URL (ссылка /id/<vanity>). Требуется вызов Steam Web API ResolveVanityURL.
    VanityUrl(String),
}

/// Ошибки при парсинге пользовательского ввода.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("Некорректный идентификатор или ссылка на игру: \"{0}\"")]
    InvalidApp(String),

    #[error("Некорректная ссылка на профиль Steam: \"{0}\"")]
    InvalidProfile(String),

    #[error("Отображаемые никнеймы не поддерживаются: \"{0}\". Ники в Steam не уникальны — отправьте ссылку на профиль или 17-значный SteamID64")]
    PlainNicknameNotSupported(String),
}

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

    mod app_id_tests {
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

    mod profile_tests {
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
}
