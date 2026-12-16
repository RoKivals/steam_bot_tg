use std::fmt;
use serde::{Deserialize, Serialize};

/// Длина строки SteamID64 (всегда ровно 17 десятичных цифр).
pub const STEAM_ID_64_LEN: usize = 17;

/// Префикс 17-значного SteamID64 для индивидуальных аккаунтов публичного Steam.
/// Образуется сложением битовых флагов: Universe=Public (1), AccountType=Individual (1), Instance=Desktop (1).
/// Соответствует базовому числу 76561197960265728.
pub const INDIVIDUAL_STEAM_ID_64_PREFIX: &str = "7656119";

/// Числовой идентификатор игры в Steam (например, 730 для CS2).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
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
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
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

/// Публичные данные об игре, очищенные от специфики Steam Store API.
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

/// Результат пакетного запроса цены для конкретной игры.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppPriceStatus {
    /// Игра найдена и имеет цену в запрошенном регионе.
    Priced(GamePrice),
    /// Игра найдена (success=true), но цена отсутствует (бесплатная или недоступна в регионе).
    NoPrice,
    /// Игра не найдена в Steam Store (success=false).
    NotFound,
}

