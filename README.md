# Steam Bot TG

[![CI](https://github.com/RoKivals/steam_bot_tg/actions/workflows/ci.yml/badge.svg)](https://github.com/RoKivals/steam_bot_tg/actions/workflows/ci.yml)

Асинхронный сервис мониторинга цен и скидок в Steam с Telegram-интерфейсом на **Rust** (`tokio`, `teloxide`, `sqlx` + SQLite, `reqwest`, `governor`).

---

## Возможности

### Уже реализовано
- **Типизированный клиент Steam Store API (`steam_client`):**
  - Получение деталей игры (`/api/appdetails`) с ценами в минимальных единицах валюты (без ошибок округления `f64`).
  - Батчинг цен (`get_prices_batch`, до 50 `AppId` за запрос) с корректной обработкой бесплатных и недоступных игр (`"data": []`).
  - Встроенный GCRA rate limiter на базе `governor` (общая квота между клонами клиента, burst-окно для интерактивных команд).
  - Резолвер пользовательского ввода: числовые `AppId`, ссылки `store.steampowered.com/app/...`, `steamcommunity.com/profiles/...`, `/id/...` и протоколы `steam://`.
- **Telegram-бот (`bot`) и SQLite (`sqlx`):**
  - Автоматическая регистрация пользователя (`KZ` по умолчанию), миграции SQLite (`WAL`, `foreign_keys`, `busy_timeout`).
  - Команды `/start`, `/help`, `/add <id/ссылка>`, `/list`, `/remove <id/ссылка>` и прямое распознавание ссылок Steam без `/add`.
  - Отправка обложек (`send_photo` с fallback на HTML-текст) и инлайн-кнопки удаления в `/list` (`CallbackQuery`).

### В планах (Roadmap)
- Фоновый `price_checker` (дедуплицированный опрос уникальных пар `(app_id, region)`).
- Очередь уведомлений `notifier` с троттлингом под лимиты Telegram Bot API и защитой от повторного спама.
- Импорт вишлиста Steam (`/sync` через `IWishlistService/GetWishlist/v1` и `ResolveVanityURL`).
- Инлайн-меню настроек (смена региона, порог скидки, `target_price`) и проверка исторического минимума цены (IsThereAnyDeal).

---

## Архитектура

```mermaid
flowchart LR
    TG["Telegram User"] <-->|"Commands & Callbacks"| Bot["crates/bot (teloxide)"]
    Bot <-->|"SQLite (WAL + sqlx)"| DB[("SQLite DB")]
    Bot -->|"Interactive /add"| Steam["crates/steam_client (governor)"]
    Steam -->|"HTTPS /appdetails"| API["Steam Store API"]
    Worker["price_checker (planned)"] -->|"Batch prices"| Steam
    Worker -->|"mpsc channel"| Notifier["notifier (planned)"]
    Notifier -->|"Rate-limited send"| TG
```

---

## Структура Workspace

```text
.
├── .github/                  # CI workflow и шаблоны Issue / PR
├── crates/
│   ├── steam_client/         # Библиотечный крейт: Steam Store API, батчинг, governor, резолвер ссылок
│   └── bot/                  # Бинарный крейт: конфиг, миграции SQLite, репозиторий, teloxide-бот
├── .env.example              # Шаблон переменных окружения
└── Cargo.toml                # Корневой Cargo Workspace
```

---

## Локальный запуск

1. Скопируй `.env.example` в `.env` и укажи токен от `@BotFather`:
   ```bash
   cp .env.example .env
   ```
2. Запусти бота (SQLite-файл и миграции применятся автоматически при старте):
   ```bash
   cargo run -p bot
   ```

### Проверки (как в CI)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
