/// Запись пользователя из таблицы `users`.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct UserRow {
    pub tg_id: i64,
    pub steam_id: Option<String>,
    pub region: String,
    pub min_discount: i64,
    pub notify_global_deals: bool,
    pub created_at: String,
}

/// Запись игры из таблицы `games`.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct GameRow {
    pub app_id: i64,
    pub title: String,
    pub header_image_url: String,
    pub is_free: bool,
    pub review_score: Option<i64>,
    pub reviews_count: Option<i64>,
    pub updated_at: String,
}

/// Представление элемента вишлиста пользователя с актуальной ценой в его регионе.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct WishlistItemView {
    pub app_id: i64,
    pub title: String,
    pub header_image_url: String,
    pub is_free: bool,
    pub target_price: Option<i64>,
    pub initial_price: Option<i64>,
    pub final_price: Option<i64>,
    pub discount_percent: Option<i64>,
    pub currency: Option<String>,
}

/// Подписчик на игру в конкретном регионе (для расчёта триггеров уведомлений).
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct WishlistSubscriber {
    pub tg_id: i64,
    pub app_id: i64,
    pub title: String,
    pub header_image_url: String,
    pub target_price: Option<i64>,
    pub last_notified_discount: i64,
}
