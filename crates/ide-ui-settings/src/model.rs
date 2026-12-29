//! What the tabs show and store, decided without AppKit (E98): the texts of states, the rows of lists and the
//! entries the forms write back.

pub mod agents;
pub mod app_tools;
pub mod ci;
#[cfg(feature = "dictation")]
pub mod dictation;
pub mod extension_languages;
pub mod general;
pub mod kept;
pub mod language_choices;
pub mod languages;
pub mod links;
pub mod moving;
pub mod named;
pub mod orders;
pub mod own_agent;
pub mod predict;
pub mod server;
pub mod servers;
pub mod shortcuts;
pub mod stored_rules;
pub mod sync;
pub mod terminal;
pub mod whereabouts;
pub mod writer;

pub fn without<T: PartialEq>(mut entries: Vec<T>, gone: &T) -> Vec<T> {
    entries.retain(|entry| entry != gone);
    entries
}

/// `entries` with those of `more` they do not have yet, at the end.
pub fn with_each<T: PartialEq>(mut entries: Vec<T>, more: impl IntoIterator<Item = T>) -> Vec<T> {
    for entry in more {
        if !entries.contains(&entry) {
            entries.push(entry);
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_goes_by_its_value_and_what_came_since_stays() {
        assert_eq!(without(vec!["new", "a", "b"], &"a"), ["new", "b"]);
        assert_eq!(without(vec!["new", "b"], &"a"), ["new", "b"], "it is gone already");
        assert_eq!(with_each(vec!["new", "a"], ["a", "c", "c"]), ["new", "a", "c"]);
    }
}
