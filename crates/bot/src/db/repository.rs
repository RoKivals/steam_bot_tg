use std::collections::BTreeMap;

use sqlx::{Row, SqlitePool};
use steam_client::{AppId, GameDetails, GamePrice};

use super::models::{UserRow, WishlistItemView, WishlistSubscriber};

/// Репозиторий для работы с SQLite поверх `SqlitePool`.
#[derive(Debug, Clone)]
pub struct DbRepository {
    pool: SqlitePool,
}

impl DbRepository {
    /// Создает новый экземпляр репозитория.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Гарантирует существование пользователя в таблице `users` (идемпотентно) и возвращает его запись.
    pub async fn ensure_user(
        &self,
        tg_id: i64,
        default_region: &str,
    ) -> Result<UserRow, sqlx::Error> {
        let region_upper = default_region.to_ascii_uppercase();

        sqlx::query(
            r#"
            INSERT OR IGNORE INTO users (tg_id, region)
            VALUES (?, ?)
            "#,
        )
        .bind(tg_id)
        .bind(&region_upper)
        .execute(&self.pool)
        .await?;

        sqlx::query_as::<_, UserRow>(
            r#"
            SELECT tg_id, steam_id, region, min_discount, notify_global_deals, created_at
            FROM users
            WHERE tg_id = ?
            "#,
        )
        .bind(tg_id)
        .fetch_one(&self.pool)
        .await
    }

    /// Сохраняет или обновляет метаданные игры и её цену (если она задана) для указанного региона в одной транзакции.
    pub async fn upsert_game_details(
        &self,
        details: &GameDetails,
        region: &str,
    ) -> Result<(), sqlx::Error> {
        let app_id = i64::from(details.app_id.0);
        let region_upper = region.to_ascii_uppercase();

        let mut tx = self.pool.begin().await?;

        sqlx::query(
            r#"
            INSERT INTO games (app_id, title, header_image_url, is_free, updated_at)
            VALUES (?, ?, ?, ?, datetime('now'))
            ON CONFLICT(app_id) DO UPDATE SET
                title = excluded.title,
                header_image_url = excluded.header_image_url,
                is_free = excluded.is_free,
                updated_at = datetime('now')
            "#,
        )
        .bind(app_id)
        .bind(&details.name)
        .bind(&details.header_image)
        .bind(details.is_free)
        .execute(&mut *tx)
        .await?;

        if let Some(price) = &details.price {
            sqlx::query(
                r#"
                INSERT INTO game_prices (
                    app_id, region, initial_price, final_price, discount_percent, currency, updated_at
                )
                VALUES (?, ?, ?, ?, ?, ?, datetime('now'))
                ON CONFLICT(app_id, region) DO UPDATE SET
                    initial_price = excluded.initial_price,
                    final_price = excluded.final_price,
                    discount_percent = excluded.discount_percent,
                    currency = excluded.currency,
                    updated_at = datetime('now')
                "#,
            )
            .bind(app_id)
            .bind(&region_upper)
            .bind(i64::from(price.initial_price))
            .bind(i64::from(price.final_price))
            .bind(i64::from(price.discount_percent))
            .bind(&price.currency)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Ok(())
    }

    /// Добавляет игру в вишлист пользователя. Возвращает `true`, если запись создана, или `false`, если уже была.
    pub async fn add_to_wishlist(&self, tg_id: i64, app_id: AppId) -> Result<bool, sqlx::Error> {
        let res = sqlx::query(
            r#"
            INSERT OR IGNORE INTO user_wishlist (tg_id, app_id)
            VALUES (?, ?)
            "#,
        )
        .bind(tg_id)
        .bind(i64::from(app_id.0))
        .execute(&self.pool)
        .await?;

        Ok(res.rows_affected() > 0)
    }

    /// Удаляет игру из вишлиста пользователя. Возвращает `true`, если запись была удалена.
    pub async fn remove_from_wishlist(
        &self,
        tg_id: i64,
        app_id: AppId,
    ) -> Result<bool, sqlx::Error> {
        let res = sqlx::query(
            r#"
            DELETE FROM user_wishlist
            WHERE tg_id = ? AND app_id = ?
            "#,
        )
        .bind(tg_id)
        .bind(i64::from(app_id.0))
        .execute(&self.pool)
        .await?;

        Ok(res.rows_affected() > 0)
    }

    /// Возвращает список игр в вишлисте пользователя с ценами для его региона.
    pub async fn get_user_wishlist(
        &self,
        tg_id: i64,
    ) -> Result<Vec<WishlistItemView>, sqlx::Error> {
        sqlx::query_as::<_, WishlistItemView>(
            r#"
            SELECT
                g.app_id,
                g.title,
                g.header_image_url,
                g.is_free,
                w.target_price,
                p.initial_price,
                p.final_price,
                p.discount_percent,
                p.currency
            FROM user_wishlist w
            JOIN users u ON u.tg_id = w.tg_id
            JOIN games g ON g.app_id = w.app_id
            LEFT JOIN game_prices p ON p.app_id = w.app_id AND p.region = u.region
            WHERE w.tg_id = ?
            ORDER BY w.added_at DESC, w.app_id ASC
            "#,
        )
        .bind(tg_id)
        .fetch_all(&self.pool)
        .await
    }

    /// Возвращает уникальные отслеживаемые игры (`is_free = FALSE`), сгруппированные по региону пользователя.
    pub async fn get_tracked_apps_by_region(
        &self,
    ) -> Result<BTreeMap<String, Vec<AppId>>, sqlx::Error> {
        let rows = sqlx::query(
            r#"
            SELECT DISTINCT u.region, w.app_id
            FROM user_wishlist w
            JOIN users u ON u.tg_id = w.tg_id
            JOIN games g ON g.app_id = w.app_id
            WHERE g.is_free = FALSE
            ORDER BY u.region ASC, w.app_id ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        let mut grouped: BTreeMap<String, Vec<AppId>> = BTreeMap::new();
        for row in rows {
            let region: String = row.try_get("region")?;
            let app_id_raw: i64 = row.try_get("app_id")?;
            if let Ok(app_id_u32) = u32::try_from(app_id_raw) {
                grouped.entry(region).or_default().push(AppId(app_id_u32));
            }
        }

        Ok(grouped)
    }

    /// Пакетно обновляет или вставляет цены игр в `game_prices` для указанного региона в одной транзакции.
    pub async fn upsert_game_prices_batch(
        &self,
        region: &str,
        prices: &[(AppId, GamePrice)],
    ) -> Result<usize, sqlx::Error> {
        if prices.is_empty() {
            return Ok(0);
        }

        let region_upper = region.to_ascii_uppercase();
        let mut tx = self.pool.begin().await?;

        for (app_id, price) in prices {
            sqlx::query(
                r#"
                INSERT INTO game_prices (
                    app_id, region, initial_price, final_price, discount_percent, currency, updated_at
                )
                VALUES (?, ?, ?, ?, ?, ?, datetime('now'))
                ON CONFLICT(app_id, region) DO UPDATE SET
                    initial_price = excluded.initial_price,
                    final_price = excluded.final_price,
                    discount_percent = excluded.discount_percent,
                    currency = excluded.currency,
                    updated_at = datetime('now')
                "#,
            )
            .bind(i64::from(app_id.0))
            .bind(&region_upper)
            .bind(i64::from(price.initial_price))
            .bind(i64::from(price.final_price))
            .bind(i64::from(price.discount_percent))
            .bind(&price.currency)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Ok(prices.len())
    }

    /// Сбрасывает `last_notified_discount = 0` для игры только у пользователей из указанного региона.
    pub async fn reset_notified_discount_for_app_in_region(
        &self,
        app_id: AppId,
        region: &str,
    ) -> Result<u64, sqlx::Error> {
        let region_upper = region.to_ascii_uppercase();
        let res = sqlx::query(
            r#"
            UPDATE user_wishlist
            SET last_notified_discount = 0
            WHERE app_id = ?
              AND last_notified_discount > 0
              AND tg_id IN (SELECT tg_id FROM users WHERE region = ?)
            "#,
        )
        .bind(i64::from(app_id.0))
        .bind(&region_upper)
        .execute(&self.pool)
        .await?;

        Ok(res.rows_affected())
    }

    /// Возвращает всех подписчиков игры в заданном регионе.
    pub async fn get_subscribers_for_app_in_region(
        &self,
        app_id: AppId,
        region: &str,
    ) -> Result<Vec<WishlistSubscriber>, sqlx::Error> {
        let region_upper = region.to_ascii_uppercase();
        sqlx::query_as::<_, WishlistSubscriber>(
            r#"
            SELECT
                w.tg_id,
                w.app_id,
                g.title,
                g.header_image_url,
                w.target_price,
                w.last_notified_discount
            FROM user_wishlist w
            JOIN users u ON u.tg_id = w.tg_id
            JOIN games g ON g.app_id = w.app_id
            WHERE w.app_id = ? AND u.region = ?
            ORDER BY w.tg_id ASC
            "#,
        )
        .bind(i64::from(app_id.0))
        .bind(&region_upper)
        .fetch_all(&self.pool)
        .await
    }

    /// Фиксирует процент скидки, о котором пользователь уже был уведомлён.
    pub async fn mark_notified_discount(
        &self,
        tg_id: i64,
        app_id: AppId,
        discount_percent: u32,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            UPDATE user_wishlist
            SET last_notified_discount = ?
            WHERE tg_id = ? AND app_id = ?
            "#,
        )
        .bind(i64::from(discount_percent))
        .bind(tg_id)
        .bind(i64::from(app_id.0))
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    /// Задаёт или сбрасывает целевую цену уведомления для игры в вишлисте пользователя.
    pub async fn set_target_price(
        &self,
        tg_id: i64,
        app_id: AppId,
        target_price: Option<u32>,
    ) -> Result<bool, sqlx::Error> {
        let res = sqlx::query(
            r#"
            UPDATE user_wishlist
            SET target_price = ?
            WHERE tg_id = ? AND app_id = ?
            "#,
        )
        .bind(target_price.map(i64::from))
        .bind(tg_id)
        .bind(i64::from(app_id.0))
        .execute(&self.pool)
        .await?;

        Ok(res.rows_affected() > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_pool;
    use steam_client::GamePrice;

    async fn setup_repo() -> DbRepository {
        let pool = init_pool("sqlite::memory:").await.unwrap();
        DbRepository::new(pool)
    }

    #[tokio::test]
    async fn test_ensure_user_is_idempotent() {
        let repo = setup_repo().await;
        let first = repo.ensure_user(1001, "kz").await.unwrap();
        let second = repo.ensure_user(1001, "ru").await.unwrap();

        assert_eq!(first.tg_id, 1001);
        assert_eq!(first.region, "KZ");
        assert_eq!(second.region, "KZ");
    }

    #[tokio::test]
    async fn test_wishlist_lifecycle_with_priced_and_unpriced_games() {
        let repo = setup_repo().await;
        repo.ensure_user(42, "KZ").await.unwrap();

        let priced = GameDetails {
            app_id: AppId(292030),
            name: "The Witcher 3".to_string(),
            is_free: false,
            header_image: "https://example.com/w3.jpg".to_string(),
            price: Some(GamePrice {
                currency: "KZT".to_string(),
                initial_price: 1_250_000,
                final_price: 312_500,
                discount_percent: 75,
            }),
        };

        let coming_soon = GameDetails {
            app_id: AppId(999001),
            name: "Upcoming Indie".to_string(),
            is_free: false,
            header_image: String::new(),
            price: None,
        };

        repo.upsert_game_details(&priced, "kz").await.unwrap();
        repo.upsert_game_details(&coming_soon, "kz").await.unwrap();

        assert!(repo.add_to_wishlist(42, AppId(292030)).await.unwrap());
        assert!(!repo.add_to_wishlist(42, AppId(292030)).await.unwrap());
        assert!(repo.add_to_wishlist(42, AppId(999001)).await.unwrap());

        let items = repo.get_user_wishlist(42).await.unwrap();
        assert_eq!(items.len(), 2);

        let w3 = items.iter().find(|i| i.app_id == 292030).unwrap();
        assert_eq!(w3.final_price, Some(312_500));
        assert_eq!(w3.discount_percent, Some(75));
        assert_eq!(w3.currency.as_deref(), Some("KZT"));

        let upcoming = items.iter().find(|i| i.app_id == 999001).unwrap();
        assert_eq!(upcoming.final_price, None);
        assert_eq!(upcoming.currency, None);

        assert!(repo.remove_from_wishlist(42, AppId(292030)).await.unwrap());
        assert!(!repo.remove_from_wishlist(42, AppId(292030)).await.unwrap());
        assert_eq!(repo.get_user_wishlist(42).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn test_foreign_key_constraint_rejects_unknown_app_id() {
        let repo = setup_repo().await;
        repo.ensure_user(77, "KZ").await.unwrap();

        let err = repo.add_to_wishlist(77, AppId(123456)).await.unwrap_err();
        assert!(err.to_string().contains("FOREIGN KEY"));
    }

    #[tokio::test]
    async fn test_tracked_apps_batch_prices_and_region_scoped_reset() {
        let repo = setup_repo().await;
        repo.ensure_user(1, "KZ").await.unwrap();
        repo.ensure_user(2, "KZ").await.unwrap();
        repo.ensure_user(3, "US").await.unwrap();

        let paid_game = GameDetails {
            app_id: AppId(292030),
            name: "The Witcher 3".to_string(),
            is_free: false,
            header_image: "https://example.com/w3.jpg".to_string(),
            price: None,
        };
        let free_game = GameDetails {
            app_id: AppId(730),
            name: "CS2".to_string(),
            is_free: true,
            header_image: String::new(),
            price: None,
        };

        repo.upsert_game_details(&paid_game, "KZ").await.unwrap();
        repo.upsert_game_details(&free_game, "KZ").await.unwrap();

        repo.add_to_wishlist(1, AppId(292030)).await.unwrap();
        repo.add_to_wishlist(2, AppId(292030)).await.unwrap();
        repo.add_to_wishlist(3, AppId(292030)).await.unwrap();
        repo.add_to_wishlist(1, AppId(730)).await.unwrap();

        let grouped = repo.get_tracked_apps_by_region().await.unwrap();
        assert_eq!(grouped.get("KZ"), Some(&vec![AppId(292030)]));
        assert_eq!(grouped.get("US"), Some(&vec![AppId(292030)]));

        let updated = repo
            .upsert_game_prices_batch(
                "kz",
                &[(
                    AppId(292030),
                    GamePrice {
                        currency: "KZT".to_string(),
                        initial_price: 1_200_000,
                        final_price: 300_000,
                        discount_percent: 75,
                    },
                )],
            )
            .await
            .unwrap();
        assert_eq!(updated, 1);

        repo.mark_notified_discount(1, AppId(292030), 75)
            .await
            .unwrap();
        repo.mark_notified_discount(3, AppId(292030), 50)
            .await
            .unwrap();

        let reset_kz = repo
            .reset_notified_discount_for_app_in_region(AppId(292030), "KZ")
            .await
            .unwrap();
        assert_eq!(reset_kz, 1);

        let subs_kz = repo
            .get_subscribers_for_app_in_region(AppId(292030), "KZ")
            .await
            .unwrap();
        assert_eq!(subs_kz.len(), 2);
        assert!(subs_kz.iter().all(|s| s.last_notified_discount == 0));

        let subs_us = repo
            .get_subscribers_for_app_in_region(AppId(292030), "US")
            .await
            .unwrap();
        assert_eq!(subs_us.len(), 1);
        assert_eq!(subs_us[0].last_notified_discount, 50);
    }
}
