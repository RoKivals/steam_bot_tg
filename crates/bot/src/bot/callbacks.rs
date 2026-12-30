use steam_client::AppId;
use teloxide::prelude::*;
use teloxide::types::{LinkPreviewOptions, ParseMode};
use tracing::warn;

use crate::bot::AppState;
use crate::bot::formatting::{build_wishlist_keyboard, format_wishlist};

/// Типизированные действия для inline-кнопок Telegram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackAction {
    RemoveGame(AppId),
}

impl CallbackAction {
    /// Сериализует действие в строку `callback_data`.
    pub fn encode(&self) -> String {
        match self {
            CallbackAction::RemoveGame(app_id) => format!("rm:{}", app_id.0),
        }
    }

    /// Разбирает `callback_data` в типизированное действие.
    pub fn decode(data: &str) -> Option<Self> {
        let id_str = data.strip_prefix("rm:")?;
        let id = id_str.parse::<u32>().ok()?;
        if id == 0 {
            return None;
        }
        Some(CallbackAction::RemoveGame(AppId(id)))
    }
}

/// Обрабатывает нажатия на inline-кнопки.
pub async fn handle_callback(bot: Bot, q: CallbackQuery, state: AppState) -> ResponseResult<()> {
    let Some(data) = q.data.as_deref() else {
        bot.answer_callback_query(q.id).await?;
        return Ok(());
    };

    let Some(action) = CallbackAction::decode(data) else {
        bot.answer_callback_query(q.id)
            .text("Неизвестное действие")
            .await?;
        return Ok(());
    };

    let tg_id = i64::try_from(q.from.id.0).unwrap_or(i64::MAX);

    match action {
        CallbackAction::RemoveGame(app_id) => {
            let removed = match state.db.remove_from_wishlist(tg_id, app_id).await {
                Ok(removed) => removed,
                Err(err) => {
                    warn!(error = %err, tg_id, %app_id, "Ошибка удаления игры из вишлиста по callback");
                    bot.answer_callback_query(q.id)
                        .text("Ошибка базы данных, попробуйте позже")
                        .await?;
                    return Ok(());
                }
            };

            let answer_text = if removed {
                "Игра удалена из списка"
            } else {
                "Игры уже нет в списке"
            };
            bot.answer_callback_query(q.id.clone())
                .text(answer_text)
                .await?;

            if let Some(msg) = q.regular_message() {
                let region = match state.db.ensure_user(tg_id, &state.default_region).await {
                    Ok(user) => user.region,
                    Err(err) => {
                        warn!(error = %err, tg_id, "Не удалось получить пользователя при обновлении списка");
                        state.default_region.clone()
                    }
                };

                match state.db.get_user_wishlist(tg_id).await {
                    Ok(items) => {
                        let text = format_wishlist(&items, &region);
                        let kb = build_wishlist_keyboard(&items);
                        let link_preview = LinkPreviewOptions {
                            is_disabled: true,
                            url: None,
                            prefer_small_media: false,
                            prefer_large_media: false,
                            show_above_text: false,
                        };

                        if let Err(err) = bot
                            .edit_message_text(msg.chat.id, msg.id, text)
                            .parse_mode(ParseMode::Html)
                            .link_preview_options(link_preview)
                            .reply_markup(kb)
                            .await
                        {
                            warn!(error = %err, tg_id, "Не удалось обновить сообщение со списком");
                        }
                    }
                    Err(err) => {
                        warn!(error = %err, tg_id, "Не удалось перечитать вишлист после удаления");
                    }
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_callback_action_encode_decode() {
        let action = CallbackAction::RemoveGame(AppId(292030));
        let encoded = action.encode();
        assert_eq!(encoded, "rm:292030");
        assert_eq!(CallbackAction::decode(&encoded), Some(action));
    }

    #[test]
    fn test_callback_action_decode_rejects_invalid() {
        assert_eq!(CallbackAction::decode("rm:0"), None);
        assert_eq!(CallbackAction::decode("rm:abc"), None);
        assert_eq!(CallbackAction::decode("other:123"), None);
        assert_eq!(CallbackAction::decode(""), None);
    }
}
