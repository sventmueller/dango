//! What the window shows and what a click in it means, without AppKit.

use ide_mac_sources::choice::{Choice, Known, Reach};
use ide_mac_sources::wire::{Chat, MessageApp, Refused};

/// How much of an app's chats is released, in the order of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    Nothing,
    Only,
    All,
}

impl Extent {
    pub const EACH: [Extent; 3] = [Extent::Nothing, Extent::Only, Extent::All];

    pub fn of(reach: &Reach) -> Extent {
        match reach {
            Reach::Nothing => Extent::Nothing,
            Reach::Only { .. } => Extent::Only,
            Reach::All { .. } => Extent::All,
        }
    }

    pub fn place(self) -> usize {
        Extent::EACH
            .iter()
            .position(|extent| *extent == self)
            .unwrap_or_default()
    }
}

/// The chats of an app as far as they are read.
#[derive(Debug, Clone, Default)]
pub enum Chats {
    #[default]
    Reading,
    Read(Vec<Chat>),
    Refused(Refused),
}

/// One app's part of the window.
#[derive(Debug, Clone)]
pub struct Pane {
    pub app: MessageApp,
    pub chats: Chats,
    pub search: String,
    /// The reaches the user left by another choice in the menu, which come back with it.
    left: Vec<Reach>,
}

impl Pane {
    pub fn of(app: MessageApp) -> Pane {
        Pane {
            app,
            chats: Chats::Reading,
            search: String::new(),
            left: Vec::new(),
        }
    }

    /// The chats that fit the search.
    pub fn shown(&self) -> Vec<&Chat> {
        let Chats::Read(chats) = &self.chats else {
            return Vec::new();
        };
        let wanted = self.search.trim().to_lowercase();
        let fits = |chat: &&Chat| {
            wanted.is_empty()
                || chat.name.to_lowercase().contains(&wanted)
                || (chat.unverified_name.as_ref()).is_some_and(|name| name.to_lowercase().contains(&wanted))
                || chat.address.as_deref().is_some_and(|address| address.contains(&wanted))
        };
        chats.iter().filter(fits).collect()
    }

    /// How many of the chats `choice` releases, and how many there are.
    pub fn counted(&self, choice: &Choice) -> (usize, usize) {
        let Chats::Read(chats) = &self.chats else {
            return (0, 0);
        };
        let reach = choice.of(self.app);
        (chats.iter().filter(|chat| reach.allows(chat)).count(), chats.len())
    }

    /// `choice` with `extent` for this app.
    pub fn widened(&mut self, choice: &Choice, extent: Extent) -> Choice {
        let mut choice = choice.clone();
        let reach = choice.of_mut(self.app);
        if Extent::of(reach) == extent {
            return choice;
        }
        let back = self.left.iter().position(|left| Extent::of(left) == extent);
        let next = match (back, extent) {
            (Some(place), _) => self.left.remove(place),
            (None, Extent::Nothing) => Reach::Nothing,
            (None, Extent::Only) => Reach::Only { chats: Vec::new() },
            (None, Extent::All) => Reach::All {
                except: Vec::new(),
                allowed: Vec::new(),
            },
        };
        self.left.push(std::mem::replace(reach, next));
        choice
    }

    /// `choice` with `chat` released or not. No other chat is released by that, not even one of the same name.
    pub fn turned(&self, choice: &Choice, chat: &Chat, on: bool) -> Choice {
        let mut choice = choice.clone();
        let reach = choice.of_mut(self.app);
        match reach {
            Reach::Nothing => {}
            Reach::Only { chats } => {
                chats.retain(|kept| kept.id != chat.id);
                if on {
                    chats.push(Known::of(chat));
                }
            }
            Reach::All { .. } if on => self.release(reach, chat),
            Reach::All { except, allowed } => {
                except.retain(|kept| kept.id != chat.id);
                allowed.retain(|kept| kept.id != chat.id);
                except.push(Known::of(chat));
            }
        }
        choice
    }

    /// Releases `chat` out of all but the exceptions. Those its own exception kept out by name get one of their own.
    fn release(&self, reach: &mut Reach, chat: &Chat) {
        let before = reach.clone();
        if let Reach::All { except, .. } = reach {
            except.retain(|kept| kept.id != chat.id);
        }
        let chats = match &self.chats {
            Chats::Read(chats) => chats.as_slice(),
            _ => &[],
        };
        let others = chats.iter().filter(|other| other.id != chat.id);
        for other in others.filter(|other| !before.allows(other)) {
            if reach.allows(other)
                && let Reach::All { except, .. } = reach
            {
                except.push(Known::of(other));
            }
        }
        let is_kept_out = !reach.allows(chat);
        if let Reach::All { except, allowed } = reach {
            if is_kept_out {
                allowed.push(Known::of(chat));
            }
            if except.is_empty() {
                allowed.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(id: &str, name: &str) -> Chat {
        Chat {
            app: MessageApp::WhatsApp,
            id: id.into(),
            name: name.into(),
            unverified_name: None,
            address: Some(id.into()),
            group: false,
            last: 0,
        }
    }

    fn pane() -> Pane {
        let chats = vec![chat("+491", "Anna"), chat("+492", "Dr. Weiß"), chat("+493", "dr. weiß")];
        Pane {
            chats: Chats::Read(chats),
            ..Pane::of(MessageApp::WhatsApp)
        }
    }

    #[test]
    fn a_ticked_off_chat_of_all_is_an_exception_and_comes_back_alone() {
        let mut pane = pane();
        let all = pane.widened(&Choice::default(), Extent::All);
        assert_eq!(pane.counted(&all), (3, 3));
        let without = pane.turned(&all, &chat("+492", "Dr. Weiß"), false);
        assert_eq!(pane.counted(&without), (1, 3));
        assert_eq!(without.imessage, Reach::Nothing);
        let released = |choice: &Choice| {
            let Chats::Read(chats) = &pane.chats else { panic!() };
            let released = chats.iter().filter(|chat| choice.whatsapp.allows(chat));
            released.map(|chat| chat.id.clone()).collect::<Vec<_>>()
        };
        let second = pane.turned(&without, &chat("+493", "dr. weiß"), true);
        assert_eq!(released(&second), ["+491", "+493"]);
        let first = pane.turned(&without, &chat("+492", "Dr. Weiß"), true);
        assert_eq!(released(&first), ["+491", "+492"]);
        assert_eq!(first.whatsapp.released().count, 1);
        assert_eq!(pane.turned(&second, &chat("+492", "Dr. Weiß"), true), all);
        assert_eq!(pane.turned(&first, &chat("+493", "dr. weiß"), true), all);
    }

    #[test]
    fn a_chat_the_search_hides_stays_kept_out() {
        let mut pane = pane();
        let all = pane.widened(&Choice::default(), Extent::All);
        let without = pane.turned(&all, &chat("+492", "Dr. Weiß"), false);
        pane.search = "493".into();
        let second = pane.turned(&without, &chat("+493", "dr. weiß"), true);
        assert!(!second.whatsapp.allows(&chat("+492", "Dr. Weiß")));
    }

    #[test]
    fn a_ticked_chat_of_chosen_ones_is_added_once() {
        let mut pane = pane();
        let only = pane.widened(&Choice::default(), Extent::Only);
        assert_eq!(pane.counted(&only), (0, 3));
        let anna = chat("+491", "Anna");
        let once = pane.turned(&only, &anna, true);
        assert_eq!(pane.turned(&once, &anna, true), once);
        assert_eq!(pane.counted(&once), (1, 3));
        assert_eq!(pane.turned(&once, &anna, false), only);
    }

    #[test]
    fn exceptions_survive_a_look_at_another_extent() {
        let mut pane = pane();
        let all = pane.widened(&Choice::default(), Extent::All);
        let without = pane.turned(&all, &chat("+491", "Anna"), false);
        let nothing = pane.widened(&without, Extent::Nothing);
        assert_eq!(pane.counted(&nothing).0, 0);
        assert_eq!(pane.widened(&nothing, Extent::All), without);
    }

    #[test]
    fn the_search_finds_names_and_numbers() {
        let mut pane = pane();
        pane.search = " WEISS".into();
        assert!(pane.shown().is_empty());
        pane.search = "weiß".into();
        assert_eq!(pane.shown().len(), 2);
        pane.search = "491".into();
        assert_eq!(pane.shown().len(), 1);
    }
}
