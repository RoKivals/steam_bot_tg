pub mod callbacks;
pub mod commands;
pub mod formatting;

use steam_client::SteamClient;
use teloxide::dispatching::UpdateHandler;
use teloxide::prelude::*;

use crate::db::DbRepository;
use callbacks::handle_callback;
use commands::{Command, handle_command, handle_text_message};

/// Общее состояние бота, передаваемое в хендлеры через `dptree::deps!`.
#[derive(Clone)]
pub struct AppState {
    pub db: DbRepository,
    pub steam: SteamClient,
    pub default_region: String,
}

/// Строит дерево обработки входящих обновлений Telegram.
pub fn schema() -> UpdateHandler<teloxide::RequestError> {
    let message_handler = Update::filter_message()
        .branch(
            dptree::entry()
                .filter_command::<Command>()
                .endpoint(handle_command),
        )
        .branch(dptree::endpoint(handle_text_message));

    let callback_handler = Update::filter_callback_query().endpoint(handle_callback);

    dptree::entry()
        .branch(message_handler)
        .branch(callback_handler)
}
