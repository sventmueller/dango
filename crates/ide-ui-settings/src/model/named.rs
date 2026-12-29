//! A server within a sentence. This Mac has sentences of its own, as the words for it bend and a name does not.

use splat_i18n::{t, tf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    ThisMac,
    Server(String),
}

impl Named {
    /// The server the app calls `name`, whose key is `key` as in [`super::links::Place::key`].
    pub fn new(key: Option<&str>, name: &str) -> Named {
        key.map_or(Named::ThisMac, |_| Named::Server(name.to_owned()))
    }

    /// The name by itself.
    pub fn shown(&self) -> String {
        match self {
            Named::ThisMac => t("Dieser Mac").to_owned(),
            Named::Server(name) => name.clone(),
        }
    }

    /// The sentence `mac` for this Mac, and what `server` makes of the name of any other one.
    pub fn say(&self, mac: &str, server: impl FnOnce(&str) -> String) -> String {
        match self {
            Named::ThisMac => mac.to_owned(),
            Named::Server(name) => server(name),
        }
    }
}

/// The sentences of what goes from one server to another.
pub struct Ways<A, B, C> {
    /// From this Mac to the named one.
    pub from_mac: A,
    /// From the named one to this Mac.
    pub to_mac: B,
    pub between: C,
}

impl<A: Fn(&str) -> String, B: Fn(&str) -> String, C: Fn(&str, &str) -> String> Ways<A, B, C> {
    pub fn say(&self, from: &Named, to: &Named) -> String {
        match (from, to) {
            (Named::ThisMac, Named::Server(to)) => (self.from_mac)(to),
            (Named::Server(from), Named::ThisMac) => (self.to_mac)(from),
            (Named::Server(from), Named::Server(to)) => (self.between)(from, to),
            // Nothing goes from this Mac to itself.
            (Named::ThisMac, Named::ThisMac) => from.shown(),
        }
    }
}

pub fn no_project(at: &Named) -> String {
    at.say(t("Auf diesem Mac gibt es noch kein Projekt."), |name| {
        tf("Auf {} gibt es noch kein Projekt.", &[name])
    })
}

/// What `asker` may do at `asked`, as a heading.
pub fn may_do(asker: &Named, asked: &Named) -> String {
    let ways = Ways {
        from_mac: |to: &str| tf("Was dieser Mac auf {} darf", &[to]),
        to_mac: |from: &str| tf("Was {} auf diesem Mac darf", &[from]),
        between: |from: &str, to: &str| tf("Was {} auf {} darf", &[from, to]),
    };
    ways.say(asker, asked)
}

/// The question before `one` and `other` are parted.
pub fn part_question(one: &Named, other: &Named) -> String {
    let with_mac = |name: &str| tf("Diesen Mac und {} trennen?", &[name]);
    let ways = Ways {
        from_mac: with_mac,
        to_mac: with_mac,
        between: |one: &str, other: &str| tf("{} und {} trennen?", &[one, other]),
    };
    ways.say(one, other)
}

/// What the button that parts `one` and `other` is called for VoiceOver.
pub fn part_label(one: &Named, other: &Named) -> String {
    let with_mac = |name: &str| tf("Diesen Mac und {} trennen", &[name]);
    let ways = Ways {
        from_mac: with_mac,
        to_mac: with_mac,
        between: |one: &str, other: &str| tf("{} und {} trennen", &[one, other]),
    };
    ways.say(one, other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_mac_has_sentences_of_its_own() {
        let (mac, linux) = (Named::new(None, "Dieser Mac"), Named::new(Some("l"), "linux-1"));
        let nas = Named::new(Some("n"), "nas");
        assert_eq!(may_do(&linux, &mac), tf("Was {} auf diesem Mac darf", &["linux-1"]));
        assert_eq!(may_do(&mac, &linux), tf("Was dieser Mac auf {} darf", &["linux-1"]));
        assert_eq!(may_do(&linux, &nas), tf("Was {} auf {} darf", &["linux-1", "nas"]));
        assert_eq!(part_question(&mac, &linux), part_question(&linux, &mac));
        assert_ne!(no_project(&mac), no_project(&linux));
    }
}
