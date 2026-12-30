use steam_client::{AppId, SteamError, parse_app_id};
use teloxide::prelude::*;
use teloxide::types::{BotCommand, InputFile, LinkPreviewOptions, ParseMode};
use teloxide::utils::command::{BotCommands, CommandDescription, CommandDescriptions, ParseError};
use tracing::{error, warn};
use url::Url;

use crate::bot::AppState;
use crate::bot::formatting::{
    build_wishlist_keyboard, escape_html, format_game_card, format_wishlist,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Start,
    Help,
    Add(String),
    List,
    Remove(String),
}

const COMMAND_DESCRIPTIONS: &[CommandDescription<'static>] = &[
    CommandDescription {
        prefix: "/",
        command: "start",
        aliases: &[],
        description: "запуск и краткая справка",
    },
    CommandDescription {
        prefix: "/",
        command: "help",
        aliases: &[],
        description: "список команд",
    },
    CommandDescription {
        prefix: "/",
        command: "add",
        aliases: &[],
        description: "добавить игру по AppId или ссылке Steam",
    },
    CommandDescription {
        prefix: "/",
        command: "list",
        aliases: &[],
        description: "показать отслеживаемые игры",
    },
    CommandDescription {
        prefix: "/",
        command: "remove",
        aliases: &[],
        description: "удалить игру по AppId или ссылке Steam",
    },
];

impl BotCommands for Command {
    fn parse(s: &str, bot_username: &str) -> Result<Self, ParseError> {
        let trimmed = s.trim();
        if !trimmed.starts_with('/') {
            return Err(ParseError::UnknownCommand(trimmed.to_string()));
        }

        let (head, rest) = match trimmed.find(char::is_whitespace) {
            Some(idx) => (&trimmed[..idx], trimmed[idx..].trim()),
            None => (trimmed, ""),
        };

        let without_slash = &head[1..];
        let cmd_name = match without_slash.split_once('@') {
            Some((cmd, target_bot)) => {
                if !target_bot.eq_ignore_ascii_case(bot_username) {
                    return Err(ParseError::WrongBotName(target_bot.to_string()));
                }
                cmd
            }
            None => without_slash,
        };

        match cmd_name.to_ascii_lowercase().as_str() {
            "start" => Ok(Self::Start),
            "help" => Ok(Self::Help),
            "add" => Ok(Self::Add(rest.to_string())),
            "list" => Ok(Self::List),
            "remove" => Ok(Self::Remove(rest.to_string())),
            _ => Err(ParseError::UnknownCommand(head.to_string())),
        }
    }

    fn descriptions() -> CommandDescriptions<'static> {
        CommandDescriptions::new(COMMAND_DESCRIPTIONS).global_description("Доступные команды:")
    }

    fn bot_commands() -> Vec<BotCommand> {
        COMMAND_DESCRIPTIONS
            .iter()
            .map(|d| BotCommand::new(d.command, d.description))
            .collect()
    }
}

/// Извлекает `AppId` из прямого текстового сообщения (только ссылки Steam, без голых чисел и команд).
pub(crate) fn extract_bare_game_link(text: &str) -> Option<AppId> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') {
        return None;
    }

    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    parse_app_id(trimmed).ok()
}

fn disabled_link_preview() -> LinkPreviewOptions {
    LinkPreviewOptions {
        is_disabled: true,
        url: None,
        prefer_small_media: false,
        prefer_large_media: false,
        show_above_text: false,
    }
}

fn sender_tg_id(msg: &Message) -> i64 {
    msg.from
        .as_ref()
        .and_then(|u| i64::try_from(u.id.0).ok())
        .unwrap_or(msg.chat.id.0)
}

async fn send_game_card(
    bot: &Bot,
    chat_id: ChatId,
    header_image: &str,
    caption: &str,
) -> ResponseResult<()> {
    if !header_image.is_empty()
        && let Ok(url) = Url::parse(header_image)
    {
        match bot
            .send_photo(chat_id, InputFile::url(url))
            .caption(caption)
            .parse_mode(ParseMode::Html)
            .await
        {
            Ok(_) => return Ok(()),
            Err(err) => {
                warn!(error = %err, "Не удалось отправить обложку игры, используем текстовый fallback");
            }
        }
    }

    bot.send_message(chat_id, caption)
        .parse_mode(ParseMode::Html)
        .link_preview_options(disabled_link_preview())
        .await?;
    Ok(())
}

async fn add_game_flow(
    bot: &Bot,
    chat_id: ChatId,
    tg_id: i64,
    app_id: AppId,
    state: &AppState,
) -> ResponseResult<()> {
    let user = match state.db.ensure_user(tg_id, &state.default_region).await {
        Ok(u) => u,
        Err(err) => {
            error!(error = %err, tg_id, "Ошибка чтения/создания пользователя в БД");
            bot.send_message(
                chat_id,
                "⚠️ Внутренняя ошибка базы данных. Попробуй чуть позже.",
            )
            .await?;
            return Ok(());
        }
    };

    let details = match state.steam.get_app_details(app_id, &user.region).await {
        Ok(d) => d,
        Err(SteamError::AppNotFound(id)) => {
            bot.send_message(
                chat_id,
                format!(
                    "❌ Игра с AppId <code>{}</code> не найдена в Steam Store.",
                    id
                ),
            )
            .parse_mode(ParseMode::Html)
            .await?;
            return Ok(());
        }
        Err(SteamError::RateLimited) => {
            bot.send_message(
                chat_id,
                "⏳ Steam временно ограничил количество запросов. Попробуй через минуту.",
            )
            .await?;
            return Ok(());
        }
        Err(err) => {
            warn!(error = %err, %app_id, "Ошибка получения данных игры от Steam");
            bot.send_message(
                chat_id,
                "⚠️ Не удалось получить данные об игре от Steam. Попробуй позже.",
            )
            .await?;
            return Ok(());
        }
    };

    if let Err(err) = state.db.upsert_game_details(&details, &user.region).await {
        error!(error = %err, %app_id, "Ошибка сохранения игры в БД");
        bot.send_message(chat_id, "⚠️ Не удалось сохранить игру в базу данных.")
            .await?;
        return Ok(());
    }

    if details.is_free {
        let caption = format_game_card(
            &details,
            &user.region,
            "🎁 Игра уже бесплатная в Steam — отслеживать скидки не нужно.",
        );
        send_game_card(bot, chat_id, &details.header_image, &caption).await?;
        return Ok(());
    }

    let added = match state.db.add_to_wishlist(tg_id, app_id).await {
        Ok(added) => added,
        Err(err) => {
            error!(error = %err, tg_id, %app_id, "Ошибка добавления игры в вишлист");
            bot.send_message(chat_id, "⚠️ Не удалось добавить игру в вишлист.")
                .await?;
            return Ok(());
        }
    };

    let status_line = match (added, details.price.is_some()) {
        (true, true) => "✅ Добавлено в твой список отслеживания.",
        (true, false) => "⏳ Цена в регионе пока не указана — добавлено в список отслеживания.",
        (false, true) => "ℹ️ Эта игра уже есть в твоём списке отслеживания.",
        (false, false) => "ℹ️ Игра уже в твоём списке (цена в регионе пока не указана).",
    };

    let caption = format_game_card(&details, &user.region, status_line);
    send_game_card(bot, chat_id, &details.header_image, &caption).await
}

/// Обрабатывает слэш-команды бота.
pub async fn handle_command(
    bot: Bot,
    msg: Message,
    cmd: Command,
    state: AppState,
) -> ResponseResult<()> {
    let tg_id = sender_tg_id(&msg);

    match cmd {
        Command::Start => {
            let region = match state.db.ensure_user(tg_id, &state.default_region).await {
                Ok(u) => u.region,
                Err(err) => {
                    error!(error = %err, tg_id, "Ошибка регистрации пользователя на /start");
                    state.default_region.clone()
                }
            };

            let text = format!(
                "👋 Привет! Я помогаю отслеживать скидки на игры в Steam.\n\n\
                Твой регион по умолчанию: <b>{}</b>\n\n\
                Просто отправь мне ссылку на игру из Steam (или <code>/add 292030</code>), и я добавлю её в твой список.\n\
                Команды: /list — твой список, /help — подробная справка.",
                escape_html(&region)
            );
            bot.send_message(msg.chat.id, text)
                .parse_mode(ParseMode::Html)
                .await?;
        }
        Command::Help => {
            let desc = escape_html(&Command::descriptions().to_string());
            let text = format!(
                "{desc}\n\n💡 Также можно просто прислать ссылку на игру (<code>store.steampowered.com/app/...</code> или <code>steam://store/...</code>) без команды /add."
            );
            bot.send_message(msg.chat.id, text)
                .parse_mode(ParseMode::Html)
                .await?;
        }
        Command::Add(arg) => {
            let trimmed = arg.trim();
            if trimmed.is_empty() {
                bot.send_message(
                    msg.chat.id,
                    "Укажи AppId или ссылку на игру: <code>/add 292030</code> или <code>/add https://store.steampowered.com/app/292030/</code>",
                )
                .parse_mode(ParseMode::Html)
                .link_preview_options(disabled_link_preview())
                .await?;
                return Ok(());
            }

            match parse_app_id(trimmed) {
                Ok(app_id) => add_game_flow(&bot, msg.chat.id, tg_id, app_id, &state).await?,
                Err(err) => {
                    bot.send_message(msg.chat.id, format!("❌ {}", escape_html(&err.to_string())))
                        .parse_mode(ParseMode::Html)
                        .await?;
                }
            }
        }
        Command::List => {
            let user = match state.db.ensure_user(tg_id, &state.default_region).await {
                Ok(u) => u,
                Err(err) => {
                    error!(error = %err, tg_id, "Ошибка чтения пользователя на /list");
                    bot.send_message(msg.chat.id, "⚠️ Ошибка базы данных.")
                        .await?;
                    return Ok(());
                }
            };

            match state.db.get_user_wishlist(tg_id).await {
                Ok(items) => {
                    let text = format_wishlist(&items, &user.region);
                    let kb = build_wishlist_keyboard(&items);
                    bot.send_message(msg.chat.id, text)
                        .parse_mode(ParseMode::Html)
                        .link_preview_options(disabled_link_preview())
                        .reply_markup(kb)
                        .await?;
                }
                Err(err) => {
                    error!(error = %err, tg_id, "Ошибка чтения вишлиста");
                    bot.send_message(msg.chat.id, "⚠️ Не удалось загрузить список игр.")
                        .await?;
                }
            }
        }
        Command::Remove(arg) => {
            let trimmed = arg.trim();
            if trimmed.is_empty() {
                bot.send_message(
                    msg.chat.id,
                    "Укажи AppId или ссылку на игру: <code>/remove 292030</code>",
                )
                .parse_mode(ParseMode::Html)
                .await?;
                return Ok(());
            }

            let app_id = match parse_app_id(trimmed) {
                Ok(id) => id,
                Err(err) => {
                    bot.send_message(msg.chat.id, format!("❌ {}", escape_html(&err.to_string())))
                        .parse_mode(ParseMode::Html)
                        .await?;
                    return Ok(());
                }
            };

            match state.db.remove_from_wishlist(tg_id, app_id).await {
                Ok(true) => {
                    bot.send_message(
                        msg.chat.id,
                        format!("🗑 Игра <code>{}</code> удалена из твоего списка.", app_id),
                    )
                    .parse_mode(ParseMode::Html)
                    .await?;
                }
                Ok(false) => {
                    bot.send_message(
                        msg.chat.id,
                        format!("ℹ️ Игры <code>{}</code> нет в твоём списке.", app_id),
                    )
                    .parse_mode(ParseMode::Html)
                    .await?;
                }
                Err(err) => {
                    error!(error = %err, tg_id, %app_id, "Ошибка удаления игры на /remove");
                    bot.send_message(msg.chat.id, "⚠️ Ошибка базы данных.")
                        .await?;
                }
            }
        }
    }

    Ok(())
}

/// Обрабатывает обычные текстовые сообщения: распознаёт прямые ссылки на игры Steam.
pub async fn handle_text_message(bot: Bot, msg: Message, state: AppState) -> ResponseResult<()> {
    let Some(text) = msg.text() else {
        return Ok(());
    };

    if let Some(app_id) = extract_bare_game_link(text) {
        let tg_id = sender_tg_id(&msg);
        add_game_flow(&bot, msg.chat.id, tg_id, app_id, &state).await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_bare_game_link() {
        assert_eq!(
            extract_bare_game_link("https://store.steampowered.com/app/292030/The_Witcher_3/"),
            Some(AppId(292030))
        );
        assert_eq!(
            extract_bare_game_link("steam://store/730"),
            Some(AppId(730))
        );
        assert_eq!(extract_bare_game_link("730"), None);
        assert_eq!(extract_bare_game_link("/add 730"), None);
        assert_eq!(extract_bare_game_link("привет бот"), None);
    }

    #[test]
    fn test_command_parse_and_descriptions() {
        assert_eq!(Command::parse("/start", "my_bot").unwrap(), Command::Start);
        assert_eq!(
            Command::parse("/start@MY_BOT", "my_bot").unwrap(),
            Command::Start
        );
        assert!(matches!(
            Command::parse("/start@other_bot", "my_bot"),
            Err(ParseError::WrongBotName(_))
        ));
        assert_eq!(
            Command::parse("/add 292030", "my_bot").unwrap(),
            Command::Add("292030".to_string())
        );
        assert_eq!(
            Command::parse("/add", "my_bot").unwrap(),
            Command::Add(String::new())
        );
        assert_eq!(
            Command::parse("/remove https://store.steampowered.com/app/730/", "my_bot").unwrap(),
            Command::Remove("https://store.steampowered.com/app/730/".to_string())
        );
        assert!(matches!(
            Command::parse("/unknown", "my_bot"),
            Err(ParseError::UnknownCommand(_))
        ));

        assert_eq!(Command::bot_commands().len(), 5);
        assert!(Command::descriptions().to_string().contains("/add"));
    }
}
