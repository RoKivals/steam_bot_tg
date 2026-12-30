use steam_client::GameDetails;
use teloxide::types::{InlineKeyboardButton, InlineKeyboardMarkup};

use crate::bot::callbacks::CallbackAction;
use crate::db::WishlistItemView;

const MAX_BUTTON_TITLE_CHARS: usize = 30;

/// Экранирует спецсимволы HTML для безопасной отправки в Telegram ParseMode::Html.
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Форматирует цену из минимальных единиц валюты (копейки/центы/тиыны) в человекочитаемый вид.
pub fn format_price_minor(minor_units: u32, currency: &str) -> String {
    let whole = minor_units / 100;
    let frac = minor_units % 100;
    let whole_str = format_thousands(whole);

    let amount = if frac == 0 {
        whole_str
    } else {
        format!("{}.{:02}", whole_str, frac)
    };

    match currency.to_ascii_uppercase().as_str() {
        "KZT" => format!("{} ₸", amount),
        "RUB" => format!("{} ₽", amount),
        "UAH" => format!("{} ₴", amount),
        "USD" => format!("${}", amount),
        "EUR" => format!("€{}", amount),
        other => format!("{} {}", amount, escape_html(other)),
    }
}

fn format_thousands(value: u32) -> String {
    let s = value.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(' ');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

/// Формирует HTML-подпись для карточки игры при добавлении или проверке.
pub fn format_game_card(details: &GameDetails, region: &str, status_line: &str) -> String {
    let title = escape_html(&details.name);
    let url = format!("https://store.steampowered.com/app/{}", details.app_id);

    let price_line = if details.is_free {
        "💰 <b>Цена:</b> Бесплатно".to_string()
    } else if let Some(price) = &details.price {
        let final_str = format_price_minor(price.final_price, &price.currency);
        if price.discount_percent > 0 {
            let initial_str = format_price_minor(price.initial_price, &price.currency);
            format!(
                "💰 <b>Цена ({}):</b> <s>{}</s> → <b>{}</b> (-{}%)",
                escape_html(region),
                initial_str,
                final_str,
                price.discount_percent
            )
        } else {
            format!(
                "💰 <b>Цена ({}):</b> <b>{}</b>",
                escape_html(region),
                final_str
            )
        }
    } else {
        format!("💰 <b>Цена ({}):</b> не указана", escape_html(region))
    };

    format!(
        "🎮 <b><a href=\"{url}\">{title}</a></b>\n🆔 AppId: <code>{}</code>\n{price_line}\n\n{status_line}",
        details.app_id
    )
}

/// Формирует HTML-текст списка отслеживаемых игр пользователя.
pub fn format_wishlist(items: &[WishlistItemView], region: &str) -> String {
    if items.is_empty() {
        return "📭 Твой вишлист пуст.\n\nОтправь мне ссылку на игру в Steam или команду <code>/add &lt;app_id или ссылка&gt;</code>, чтобы начать отслеживание.".to_string();
    }

    let mut out = format!(
        "📋 <b>Отслеживаемые игры ({}, регион {}):</b>\n\n",
        items.len(),
        escape_html(region)
    );

    for (idx, item) in items.iter().enumerate() {
        let title = escape_html(&item.title);
        let url = format!("https://store.steampowered.com/app/{}", item.app_id);

        let price_info = match (
            item.initial_price.and_then(|v| u32::try_from(v).ok()),
            item.final_price.and_then(|v| u32::try_from(v).ok()),
            item.discount_percent.and_then(|v| u32::try_from(v).ok()),
            item.currency.as_deref(),
        ) {
            (Some(initial), Some(final_p), Some(discount), Some(currency)) if discount > 0 => {
                format!(
                    "<s>{}</s> → <b>{}</b> (-{}%)",
                    format_price_minor(initial, currency),
                    format_price_minor(final_p, currency),
                    discount
                )
            }
            (_, Some(final_p), _, Some(currency)) => {
                format!("<b>{}</b>", format_price_minor(final_p, currency))
            }
            _ => "<i>цена не указана</i>".to_string(),
        };

        out.push_str(&format!(
            "{}. <a href=\"{url}\">{title}</a> (<code>{}</code>) — {price_info}\n",
            idx + 1,
            item.app_id
        ));
    }

    out.push_str("\nНажми на кнопку ниже, чтобы убрать игру из списка.");
    out
}

/// Строит инлайн-клавиатуру для удаления игр из вишлиста.
pub fn build_wishlist_keyboard(items: &[WishlistItemView]) -> InlineKeyboardMarkup {
    let rows: Vec<Vec<InlineKeyboardButton>> = items
        .iter()
        .filter_map(|item| {
            let app_id_u32 = u32::try_from(item.app_id).ok()?;
            let mut short_title: String = item.title.chars().take(MAX_BUTTON_TITLE_CHARS).collect();
            if item.title.chars().count() > MAX_BUTTON_TITLE_CHARS {
                short_title.push('…');
            }
            let callback = CallbackAction::RemoveGame(steam_client::AppId(app_id_u32)).encode();
            Some(vec![InlineKeyboardButton::callback(
                format!("❌ {}", short_title),
                callback,
            )])
        })
        .collect();

    InlineKeyboardMarkup::new(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use steam_client::{AppId, GamePrice};

    #[test]
    fn test_escape_html() {
        assert_eq!(
            escape_html(r#"<script>"Tom & Jerry"</script>"#),
            "&lt;script&gt;&quot;Tom &amp; Jerry&quot;&lt;/script&gt;"
        );
    }

    #[test]
    fn test_format_price_minor() {
        assert_eq!(format_price_minor(312_500, "KZT"), "3 125 ₸");
        assert_eq!(format_price_minor(1999, "USD"), "$19.99");
        assert_eq!(format_price_minor(120_000, "RUB"), "1 200 ₽");
        assert_eq!(format_price_minor(50_000, "TRY"), "500 TRY");
    }

    #[test]
    fn test_format_game_card_with_discount() {
        let details = GameDetails {
            app_id: AppId(292030),
            name: "The Witcher 3 <GOTY>".to_string(),
            is_free: false,
            header_image: String::new(),
            price: Some(GamePrice {
                currency: "KZT".to_string(),
                initial_price: 1_250_000,
                final_price: 312_500,
                discount_percent: 75,
            }),
        };

        let card = format_game_card(&details, "KZ", "✅ Добавлено в вишлист");
        assert!(card.contains("The Witcher 3 &lt;GOTY&gt;"));
        assert!(card.contains("<s>12 500 ₸</s> → <b>3 125 ₸</b> (-75%)"));
        assert!(card.contains("✅ Добавлено в вишлист"));
    }

    #[test]
    fn test_format_wishlist_empty_and_filled() {
        let empty = format_wishlist(&[], "KZ");
        assert!(empty.contains("пуст"));

        let items = vec![WishlistItemView {
            app_id: 730,
            title: "Counter-Strike".to_string(),
            header_image_url: String::new(),
            is_free: false,
            target_price: None,
            initial_price: Some(100_000),
            final_price: Some(50_000),
            discount_percent: Some(50),
            currency: Some("KZT".to_string()),
        }];
        let list = format_wishlist(&items, "KZ");
        assert!(list.contains("Counter-Strike"));
        assert!(list.contains("-50%"));
    }
}
