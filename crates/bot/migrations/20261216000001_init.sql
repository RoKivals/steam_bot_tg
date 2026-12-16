-- Начальная схема базы данных Steam Bot TG

CREATE TABLE IF NOT EXISTS users (
    tg_id INTEGER PRIMARY KEY NOT NULL,
    steam_id TEXT NULL,
    region TEXT NOT NULL DEFAULT 'KZ',
    min_discount INTEGER NOT NULL DEFAULT 85,
    notify_global_deals BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS games (
    app_id INTEGER PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    header_image_url TEXT NOT NULL DEFAULT '',
    is_free BOOLEAN NOT NULL DEFAULT FALSE,
    review_score INTEGER NULL,
    reviews_count INTEGER NULL,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS game_prices (
    app_id INTEGER NOT NULL,
    region TEXT NOT NULL,
    initial_price INTEGER NOT NULL,
    final_price INTEGER NOT NULL,
    discount_percent INTEGER NOT NULL,
    currency TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (app_id, region),
    FOREIGN KEY (app_id) REFERENCES games(app_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS user_wishlist (
    tg_id INTEGER NOT NULL,
    app_id INTEGER NOT NULL,
    target_price INTEGER NULL,
    last_notified_discount INTEGER NOT NULL DEFAULT 0,
    added_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (tg_id, app_id),
    FOREIGN KEY (tg_id) REFERENCES users(tg_id) ON DELETE CASCADE,
    FOREIGN KEY (app_id) REFERENCES games(app_id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_user_wishlist_app_id ON user_wishlist(app_id);
CREATE INDEX IF NOT EXISTS idx_game_prices_region ON game_prices(region);
