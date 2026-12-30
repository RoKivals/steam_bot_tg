use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use steam_client::{AppId, AppPriceStatus, GamePrice, SteamClient, SteamError};
use tokio::sync::mpsc;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

use crate::db::DbRepository;
use crate::workers::DiscountAlert;

/// Абстракция получения пакетных цен, позволяющая тестировать `PriceChecker` без реальных HTTP-запросов.
pub trait PriceFetcher: Send + Sync {
    fn fetch_prices_batch(
        &self,
        app_ids: &[AppId],
        region: &str,
    ) -> impl Future<Output = Result<HashMap<AppId, AppPriceStatus>, SteamError>> + Send;
}

impl PriceFetcher for SteamClient {
    fn fetch_prices_batch(
        &self,
        app_ids: &[AppId],
        region: &str,
    ) -> impl Future<Output = Result<HashMap<AppId, AppPriceStatus>, SteamError>> + Send {
        self.get_prices_batch(app_ids, region)
    }
}

/// Определяет, нужно ли отправлять уведомление подписчику по текущей цене и состоянию дедупликации.
pub fn should_notify(
    discount_percent: u32,
    final_price: u32,
    target_price: Option<u32>,
    last_notified_discount: u32,
) -> bool {
    if discount_percent == 0 || discount_percent <= last_notified_discount {
        return false;
    }

    match target_price {
        Some(target) => final_price <= target,
        None => true,
    }
}

/// Метрики одного цикла проверки цен.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CheckCycleStats {
    pub regions_checked: usize,
    pub prices_updated: usize,
    pub discounts_reset: u64,
    pub alerts_sent: usize,
}

/// Фоновый воркер периодического обновления цен и генерации алертов о скидках.
pub struct PriceChecker<F = SteamClient> {
    db: DbRepository,
    fetcher: F,
    alert_tx: mpsc::Sender<DiscountAlert>,
    interval: Duration,
}

impl<F> PriceChecker<F>
where
    F: PriceFetcher,
{
    /// Создает новый экземпляр воркера проверки цен.
    pub fn new(
        db: DbRepository,
        fetcher: F,
        alert_tx: mpsc::Sender<DiscountAlert>,
        interval: Duration,
    ) -> Self {
        Self {
            db,
            fetcher,
            alert_tx,
            interval,
        }
    }

    /// Выполняет один полный цикл проверки цен по всем регионам.
    pub async fn run_once(&self, cancel: &CancellationToken) -> anyhow::Result<CheckCycleStats> {
        let mut stats = CheckCycleStats::default();
        if cancel.is_cancelled() {
            return Ok(stats);
        }

        let tracked = self.db.get_tracked_apps_by_region().await?;
        if tracked.is_empty() {
            debug!("Нет отслеживаемых игр для проверки цен");
            return Ok(stats);
        }

        for (region, app_ids) in tracked {
            if cancel.is_cancelled() {
                break;
            }

            let mut fetched = match self.fetcher.fetch_prices_batch(&app_ids, &region).await {
                Ok(map) => map,
                Err(err) => {
                    warn!(error = %err, %region, "Не удалось получить батч цен от Steam, пропускаем регион в этом цикле");
                    continue;
                }
            };

            stats.regions_checked += 1;

            let mut priced_updates: Vec<(AppId, GamePrice)> = Vec::new();
            for &app_id in &app_ids {
                if let Some(AppPriceStatus::Priced(price)) = fetched.remove(&app_id) {
                    priced_updates.push((app_id, price));
                }
            }

            if !priced_updates.is_empty() {
                stats.prices_updated += self
                    .db
                    .upsert_game_prices_batch(&region, &priced_updates)
                    .await?;
            }

            for (app_id, price) in priced_updates {
                if cancel.is_cancelled() {
                    break;
                }

                if price.discount_percent == 0 {
                    stats.discounts_reset += self
                        .db
                        .reset_notified_discount_for_app_in_region(app_id, &region)
                        .await?;
                    continue;
                }

                let subscribers = self
                    .db
                    .get_subscribers_for_app_in_region(app_id, &region)
                    .await?;

                for sub in subscribers {
                    let target_price = sub.target_price.and_then(|v| u32::try_from(v).ok());
                    let last_notified = u32::try_from(sub.last_notified_discount).unwrap_or(0);

                    if !should_notify(
                        price.discount_percent,
                        price.final_price,
                        target_price,
                        last_notified,
                    ) {
                        continue;
                    }

                    let alert = DiscountAlert {
                        tg_id: sub.tg_id,
                        app_id,
                        title: sub.title,
                        header_image_url: sub.header_image_url,
                        region: region.clone(),
                        price: price.clone(),
                        target_price,
                    };

                    tokio::select! {
                        _ = cancel.cancelled() => return Ok(stats),
                        send_res = self.alert_tx.send(alert) => {
                            if send_res.is_err() {
                                warn!("Канал уведомлений закрыт, прерываем отправку алертов");
                                return Ok(stats);
                            }
                            stats.alerts_sent += 1;
                        }
                    }
                }
            }
        }

        Ok(stats)
    }

    /// Запускает бесконечный цикл проверки цен до отмены через `CancellationToken`.
    pub async fn run(self, cancel: CancellationToken) {
        let mut ticker = tokio::time::interval(self.interval);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

        info!(
            interval_secs = self.interval.as_secs(),
            "Запущен фоновый воркер проверки цен"
        );

        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    info!("Остановка воркера проверки цен по сигналу завершения");
                    break;
                }
                _ = ticker.tick() => {
                    match self.run_once(&cancel).await {
                        Ok(stats) => {
                            debug!(?stats, "Цикл проверки цен завершён");
                        }
                        Err(err) => {
                            error!(error = %err, "Ошибка в цикле проверки цен");
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_pool;
    use std::sync::{Arc, Mutex};
    use steam_client::GameDetails;

    type RegionResponses = HashMap<String, HashMap<AppId, AppPriceStatus>>;
    type FetchCallLog = Vec<(String, Vec<AppId>)>;

    #[derive(Clone, Default)]
    struct FakePriceFetcher {
        responses: Arc<Mutex<RegionResponses>>,
        calls: Arc<Mutex<FetchCallLog>>,
    }

    impl FakePriceFetcher {
        fn set_region_response(&self, region: &str, map: HashMap<AppId, AppPriceStatus>) {
            self.responses
                .lock()
                .unwrap()
                .insert(region.to_ascii_uppercase(), map);
        }

        fn calls(&self) -> Vec<(String, Vec<AppId>)> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl PriceFetcher for FakePriceFetcher {
        async fn fetch_prices_batch(
            &self,
            app_ids: &[AppId],
            region: &str,
        ) -> Result<HashMap<AppId, AppPriceStatus>, SteamError> {
            self.calls
                .lock()
                .unwrap()
                .push((region.to_ascii_uppercase(), app_ids.to_vec()));

            let map = self
                .responses
                .lock()
                .unwrap()
                .get(&region.to_ascii_uppercase())
                .cloned()
                .unwrap_or_default();

            Ok(map)
        }
    }

    #[test]
    fn test_should_notify_rules() {
        assert!(!should_notify(0, 1000, None, 0));
        assert!(should_notify(50, 5000, None, 0));
        assert!(!should_notify(50, 5000, None, 50));
        assert!(should_notify(75, 2500, None, 50));

        assert!(!should_notify(50, 5000, Some(4000), 0));
        assert!(should_notify(50, 4000, Some(4000), 0));
        assert!(should_notify(75, 2500, Some(4000), 0));
    }

    #[tokio::test]
    async fn test_run_once_dedup_alerts_and_reset_cycle() {
        let pool = init_pool("sqlite::memory:").await.unwrap();
        let db = DbRepository::new(pool);

        db.ensure_user(1, "KZ").await.unwrap();
        db.ensure_user(2, "KZ").await.unwrap();
        db.ensure_user(3, "US").await.unwrap();

        let witcher = GameDetails {
            app_id: AppId(292030),
            name: "The Witcher 3".to_string(),
            is_free: false,
            header_image: "https://example.com/w3.jpg".to_string(),
            price: None,
        };
        let cs2 = GameDetails {
            app_id: AppId(730),
            name: "Counter-Strike 2".to_string(),
            is_free: true,
            header_image: String::new(),
            price: None,
        };

        db.upsert_game_details(&witcher, "KZ").await.unwrap();
        db.upsert_game_details(&cs2, "KZ").await.unwrap();

        db.add_to_wishlist(1, AppId(292030)).await.unwrap();
        db.add_to_wishlist(2, AppId(292030)).await.unwrap();
        db.set_target_price(2, AppId(292030), Some(300_000))
            .await
            .unwrap();
        db.add_to_wishlist(3, AppId(292030)).await.unwrap();
        // Бесплатная игра не должна запрашиваться
        db.add_to_wishlist(1, AppId(730)).await.unwrap();

        let fetcher = FakePriceFetcher::default();
        let (tx, mut rx) = mpsc::channel(16);
        let checker = PriceChecker::new(db.clone(), fetcher.clone(), tx, Duration::from_secs(60));
        let cancel = CancellationToken::new();

        // Тик 1: в KZ скидка 50% (цена 500_000 — выше target_price юзера 2), в US скидка 0%
        fetcher.set_region_response(
            "KZ",
            HashMap::from([(
                AppId(292030),
                AppPriceStatus::Priced(GamePrice {
                    currency: "KZT".to_string(),
                    initial_price: 1_000_000,
                    final_price: 500_000,
                    discount_percent: 50,
                }),
            )]),
        );
        fetcher.set_region_response(
            "US",
            HashMap::from([(
                AppId(292030),
                AppPriceStatus::Priced(GamePrice {
                    currency: "USD".to_string(),
                    initial_price: 3999,
                    final_price: 3999,
                    discount_percent: 0,
                }),
            )]),
        );

        let stats1 = checker.run_once(&cancel).await.unwrap();
        assert_eq!(stats1.regions_checked, 2);
        assert_eq!(stats1.prices_updated, 2);
        assert_eq!(stats1.alerts_sent, 1);

        let alert1 = rx.try_recv().unwrap();
        assert_eq!(alert1.tg_id, 1);
        assert_eq!(alert1.app_id, AppId(292030));
        assert_eq!(alert1.price.discount_percent, 50);
        assert!(rx.try_recv().is_err());

        // Проверяем, что бесплатная игра 730 не запрашивалась
        let calls = fetcher.calls();
        assert_eq!(
            calls,
            vec![
                ("KZ".to_string(), vec![AppId(292030)]),
                ("US".to_string(), vec![AppId(292030)]),
            ]
        );

        // Имитируем успешную доставку notifier-ом → Тик 2 с той же скидкой не должен слать алерт
        db.mark_notified_discount(1, AppId(292030), 50)
            .await
            .unwrap();
        let stats2 = checker.run_once(&cancel).await.unwrap();
        assert_eq!(stats2.alerts_sent, 0);

        // Тик 3: скидка в KZ закончилась (0%) → last_notified_discount сбрасывается
        fetcher.set_region_response(
            "KZ",
            HashMap::from([(
                AppId(292030),
                AppPriceStatus::Priced(GamePrice {
                    currency: "KZT".to_string(),
                    initial_price: 1_000_000,
                    final_price: 1_000_000,
                    discount_percent: 0,
                }),
            )]),
        );
        let stats3 = checker.run_once(&cancel).await.unwrap();
        assert_eq!(stats3.discounts_reset, 1);
        assert_eq!(stats3.alerts_sent, 0);

        // Тик 4: скидка 50% вернулась → алерт снова отправлен
        fetcher.set_region_response(
            "KZ",
            HashMap::from([(
                AppId(292030),
                AppPriceStatus::Priced(GamePrice {
                    currency: "KZT".to_string(),
                    initial_price: 1_000_000,
                    final_price: 500_000,
                    discount_percent: 50,
                }),
            )]),
        );
        let stats4 = checker.run_once(&cancel).await.unwrap();
        assert_eq!(stats4.alerts_sent, 1);
        assert_eq!(rx.try_recv().unwrap().tg_id, 1);
    }

    #[tokio::test]
    async fn test_run_once_respects_cancellation_token() {
        let pool = init_pool("sqlite::memory:").await.unwrap();
        let db = DbRepository::new(pool);
        let fetcher = FakePriceFetcher::default();
        let (tx, _rx) = mpsc::channel(4);
        let checker = PriceChecker::new(db, fetcher.clone(), tx, Duration::from_secs(60));

        let cancel = CancellationToken::new();
        cancel.cancel();

        let stats = checker.run_once(&cancel).await.unwrap();
        assert_eq!(stats, CheckCycleStats::default());
        assert!(fetcher.calls().is_empty());
    }
}
