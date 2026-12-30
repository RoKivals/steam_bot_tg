use steam_client::SteamClient;
use teloxide::prelude::*;
use teloxide::utils::command::BotCommands;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use bot::bot::{self as tg_bot, AppState, commands::Command};
use bot::config::Config;
use bot::db::{self, DbRepository};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,bot=debug,steam_client=debug"));

    tracing_subscriber::fmt().with_env_filter(env_filter).init();

    let config = Config::from_env()?;
    info!(
        default_region = %config.default_region,
        price_check_interval_secs = config.price_check_interval_secs,
        "Конфигурация загружена"
    );

    let pool = db::init_pool(&config.database_url).await?;
    info!("База данных инициализирована и миграции применены");

    let state = AppState {
        db: DbRepository::new(pool),
        steam: SteamClient::new(),
        default_region: config.default_region,
    };

    let bot = Bot::new(config.bot_token);

    if let Err(err) = bot.set_my_commands(Command::bot_commands()).await {
        warn!(error = %err, "Не удалось зарегистрировать меню команд в Telegram");
    }

    info!("Запуск Steam Bot TG...");
    Dispatcher::builder(bot, tg_bot::schema())
        .dependencies(dptree::deps![state])
        .enable_ctrlc_handler()
        .build()
        .dispatch()
        .await;

    info!("Бот остановлен");
    Ok(())
}
