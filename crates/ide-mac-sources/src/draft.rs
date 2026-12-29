//! A reply the central workspace wrote, which only the user sends: it opens in Messages or WhatsApp with its text in
//! the field, and nothing goes out before the user presses Return there.

use serde::{Deserialize, Serialize};

use crate::wire::{Chat, MessageApp};

/// The longest text of a draft; apps cut a much longer address off.
pub const LONGEST: usize = 4000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageDraft {
    pub id: String,
    pub app: MessageApp,
    /// The chat's name.
    pub to: String,
    /// The number or mail address it goes to; none for a group, which the user picks in the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub text: String,
}

impl MessageDraft {
    pub fn to(chat: &Chat, id: String, text: String) -> MessageDraft {
        MessageDraft {
            id,
            app: chat.app,
            to: chat.name.clone(),
            address: chat.address.clone(),
            text,
        }
    }

    /// The address that opens the draft with `text`, which the user may have changed.
    pub fn url(&self, text: &str) -> String {
        let text = encoded(text);
        match (self.app, self.address.as_deref()) {
            (MessageApp::IMessage, Some(to)) => {
                let scheme = if to.contains('@') { "imessage" } else { "sms" };
                format!("{scheme}:{}&body={text}", encoded(to))
            }
            (MessageApp::IMessage, None) => format!("sms:&body={text}"),
            (MessageApp::WhatsApp, Some(to)) => {
                let digits: String = to.chars().filter(char::is_ascii_digit).collect();
                format!("whatsapp://send?phone={digits}&text={text}")
            }
            (MessageApp::WhatsApp, None) => format!("whatsapp://send?text={text}"),
        }
    }
}

/// `text` with every byte but letters, digits and `-._~` as a percent code, so nothing in it ends its part of an
/// address.
fn encoded(text: &str) -> String {
    use std::fmt::Write;
    let mut said = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            said.push(char::from(byte));
        } else {
            let _ = write!(said, "%{byte:02X}");
        }
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(app: MessageApp, address: Option<&str>) -> MessageDraft {
        MessageDraft {
            id: "d".into(),
            app,
            to: "Anna".into(),
            address: address.map(str::to_owned),
            text: String::new(),
        }
    }

    #[test]
    fn a_draft_opens_in_its_app_with_the_text_and_the_other_side() {
        let text = "Ja, 15 Uhr & bis dann?\nSven";
        let encoded = "Ja%2C%2015%20Uhr%20%26%20bis%20dann%3F%0ASven";
        assert_eq!(
            draft(MessageApp::WhatsApp, Some("+49 170 1")).url(text),
            format!("whatsapp://send?phone=491701&text={encoded}")
        );
        assert_eq!(
            draft(MessageApp::IMessage, Some("+491701")).url(text),
            format!("sms:%2B491701&body={encoded}")
        );
        assert!(
            draft(MessageApp::IMessage, Some("anna@example.com"))
                .url("x")
                .starts_with("imessage:anna%40example.com&")
        );
    }

    #[test]
    fn a_group_is_left_to_the_user() {
        assert_eq!(draft(MessageApp::WhatsApp, None).url("x"), "whatsapp://send?text=x");
        assert_eq!(draft(MessageApp::IMessage, None).url("x"), "sms:&body=x");
    }

    #[test]
    fn a_text_cannot_add_a_part_of_its_own_to_the_address() {
        let url = draft(MessageApp::WhatsApp, Some("491")).url("x&phone=492#y");
        assert_eq!(url.matches("phone=").count(), 1);
        assert!(!url.contains('#'));
    }
}
