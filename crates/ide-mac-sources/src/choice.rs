//! Which chats the user released. The choice lies in the protected keychain of the reading program, where no other
//! program reads or changes it; every query reads it anew.

use ide_secrets::SecretStore;
use serde::{Deserialize, Serialize};

use crate::wire::{Chat, MessageApp, Refused, Released};

const ACCOUNT: &str = "mac-sources.chats";

/// A chat as the choice remembers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    pub id: String,
    /// As the user saw it when they chose.
    pub name: String,
}

impl Known {
    pub fn of(chat: &Chat) -> Known {
        let name = chat.unverified_name.as_ref().unwrap_or(&chat.name);
        Known {
            id: chat.id.clone(),
            name: name.clone(),
        }
    }
}

/// The released chats of one app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reach", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reach {
    #[default]
    Nothing,
    /// Also those that come later.
    All {
        except: Vec<Known>,
        /// Chats the user released one by one although they go by the name of an exception.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        allowed: Vec<Known>,
    },
    Only {
        chats: Vec<Known>,
    },
}

impl Reach {
    /// Whether the agent may read `chat`. An exception also counts by name, for a person writes from a number and a
    /// mail address, and each is a chat of its own; only one that is `allowed` by its id is spared that.
    pub fn allows(&self, chat: &Chat) -> bool {
        match self {
            Reach::Nothing => false,
            Reach::All { except, allowed } => {
                let of_id = |known: &Known| known.id == chat.id;
                let of_name = |known: &Known| {
                    let names = [Some(&chat.name), chat.unverified_name.as_ref()];
                    names.into_iter().flatten().any(|name| same_name(&known.name, name))
                };
                !except.iter().any(of_id) && (allowed.iter().any(of_id) || !except.iter().any(of_name))
            }
            Reach::Only { chats } => chats.iter().any(|known| known.id == chat.id),
        }
    }

    /// Whether a chat with `id` may be released, as far as its id tells.
    pub(crate) fn may_allow(&self, id: &str) -> bool {
        let is_in = |chats: &[Known]| chats.iter().any(|known| known.id == id);
        match self {
            Reach::Nothing => false,
            Reach::All { except, .. } => !is_in(except),
            Reach::Only { chats } => is_in(chats),
        }
    }

    /// Whether no chat is released, whatever chats there are.
    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Reach::Nothing => true,
            Reach::All { .. } => false,
            Reach::Only { chats } => chats.is_empty(),
        }
    }

    pub fn released(&self) -> Released {
        match self {
            Reach::Nothing => Released::default(),
            Reach::All { except, .. } => Released {
                all: true,
                count: except.len(),
            },
            Reach::Only { chats } => Released {
                all: false,
                count: chats.len(),
            },
        }
    }
}

fn same_name(a: &str, b: &str) -> bool {
    !a.trim().is_empty() && a.trim().to_lowercase() == b.trim().to_lowercase()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub imessage: Reach,
    pub whatsapp: Reach,
}

impl Choice {
    pub fn of(&self, app: MessageApp) -> &Reach {
        match app {
            MessageApp::IMessage => &self.imessage,
            MessageApp::WhatsApp => &self.whatsapp,
        }
    }

    pub fn of_mut(&mut self, app: MessageApp) -> &mut Reach {
        match app {
            MessageApp::IMessage => &mut self.imessage,
            MessageApp::WhatsApp => &mut self.whatsapp,
        }
    }

    /// What is kept; nothing is released before the user chose. A choice that cannot be read is an error, so that lost
    /// exceptions do not open a chat.
    pub fn kept(secrets: &dyn SecretStore) -> Result<Choice, Refused> {
        match secrets.get(ACCOUNT).map_err(|_| Refused::NotKept)? {
            None => Ok(Choice::default()),
            Some(text) => serde_json::from_str(&text).map_err(|_| Refused::NotKept),
        }
    }

    pub fn keep(&self, secrets: &dyn SecretStore) -> Result<(), Refused> {
        let text = serde_json::to_string(self).map_err(|_| Refused::NotKept)?;
        secrets.set(ACCOUNT, &text).map_err(|_| Refused::NotKept)
    }
}

#[cfg(test)]
mod tests {
    use ide_secrets::Memory;

    use super::*;

    fn chat(id: &str, name: &str) -> Chat {
        Chat {
            app: MessageApp::IMessage,
            id: id.into(),
            name: name.into(),
            unverified_name: None,
            address: Some(id.into()),
            group: false,
            last: 0,
        }
    }

    fn known(id: &str, name: &str) -> Known {
        Known {
            id: id.into(),
            name: name.into(),
        }
    }

    #[test]
    fn an_exception_holds_for_a_persons_other_address_too() {
        let reach = Reach::All {
            except: vec![known("+491", "Dr. Weiß")],
            allowed: Vec::new(),
        };
        assert!(!reach.allows(&chat("+491", "+491")));
        assert!(!reach.allows(&chat("weiss@example.com", "Dr. Weiß ")));
        let mut unknown = chat("+493", "+493");
        unknown.unverified_name = Some("dr. weiß".into());
        assert!(!reach.allows(&unknown));
        assert!(reach.allows(&chat("+492", "Anna")));
    }

    #[test]
    fn a_chat_allowed_by_its_id_is_spared_the_exception_by_name_and_no_other_is() {
        let reach = Reach::All {
            except: vec![known("+491", "Dr. Weiß")],
            allowed: vec![known("+492", "Dr. Weiß"), known("+491", "Dr. Weiß")],
        };
        assert!(reach.allows(&chat("+492", "Dr. Weiß")));
        assert!(!reach.allows(&chat("+491", "Dr. Weiß")));
        assert!(!reach.allows(&chat("+493", "Dr. Weiß")));
    }

    #[test]
    fn a_single_chat_is_released_by_its_id_alone() {
        let reach = Reach::Only {
            chats: vec![known("+491", "Anna")],
        };
        assert!(reach.allows(&chat("+491", "Anna")));
        assert!(!reach.allows(&chat("+499", "Anna")));
        assert!(!Reach::Nothing.allows(&chat("+491", "Anna")));
    }

    #[test]
    fn nothing_is_released_before_the_choice_nor_with_a_damaged_one() {
        let secrets = Memory::default();
        assert_eq!(Choice::kept(&secrets), Ok(Choice::default()));
        let choice = Choice {
            whatsapp: Reach::All {
                except: vec![known("1@g.us", "Familie")],
                allowed: Vec::new(),
            },
            ..Choice::default()
        };
        choice.keep(&secrets).unwrap();
        assert_eq!(Choice::kept(&secrets), Ok(choice));
        for damaged in ["{", r#"{"imessage":{"reach":"all"},"whatsapp":{"reach":"nothing"}}"#] {
            secrets.set(ACCOUNT, damaged).unwrap();
            assert_eq!(Choice::kept(&secrets), Err(Refused::NotKept), "{damaged}");
        }
    }
}
