pub mod price_checker;

use steam_client::{AppId, GamePrice};

pub use price_checker::{CheckCycleStats, PriceChecker, PriceFetcher};

/// Событие срабатывания скидки или целевой цены для отправки уведомления пользователю.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscountAlert {
    pub tg_id: i64,
    pub app_id: AppId,
    pub title: String,
    pub header_image_url: String,
    pub region: String,
    pub price: GamePrice,
    pub target_price: Option<u32>,
}
