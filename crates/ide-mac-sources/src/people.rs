//! Whom a number or mail address belongs to, out of the user's contacts.

use std::collections::HashMap;

/// A contact as far as names go: what it is called and its numbers and mail addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub addresses: Vec<String>,
}

/// The digits a number is known by. A contact often lacks the country's code, which the apps always write.
const DIGITS: usize = 9;
/// Below this a number is a short one of a service, which is only itself.
const SHORT: usize = 7;

#[derive(Debug, Default)]
pub struct Book {
    /// None where two people share the address.
    names: HashMap<String, Option<String>>,
}

impl Book {
    pub fn of(people: &[Person]) -> Book {
        let mut names: HashMap<String, Option<String>> = HashMap::new();
        for person in people.iter().filter(|person| !person.name.trim().is_empty()) {
            for key in person.addresses.iter().filter_map(|address| key(address)) {
                names
                    .entry(key)
                    .and_modify(|known| {
                        if known.as_deref() != Some(person.name.as_str()) {
                            *known = None;
                        }
                    })
                    .or_insert_with(|| Some(person.name.clone()));
            }
        }
        Book { names }
    }

    pub fn name(&self, address: &str) -> Option<&str> {
        self.names.get(&key(address)?)?.as_deref()
    }
}

fn key(address: &str) -> Option<String> {
    if address.contains('@') {
        return Some(address.trim().to_lowercase());
    }
    let digits: Vec<char> = address.chars().filter(char::is_ascii_digit).collect();
    match digits.len() {
        0 => None,
        short @ 1..SHORT => digits
            .get(..short)
            .map(|digits| format!("short:{}", digits.iter().collect::<String>())),
        length => digits
            .get(length.saturating_sub(DIGITS)..)
            .map(|digits| digits.iter().collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(people: &[(&str, &[&str])]) -> Book {
        let people: Vec<Person> = people
            .iter()
            .map(|(name, addresses)| Person {
                name: (*name).into(),
                addresses: addresses.iter().map(|&address| address.into()).collect(),
            })
            .collect();
        Book::of(&people)
    }

    #[test]
    fn a_number_is_the_same_however_it_is_written() {
        let book = book(&[("Anna", &["0170 123 45 67", "Anna@Example.com"])]);
        for address in ["+491701234567", "0049 170 1234567", "anna@example.com"] {
            assert_eq!(book.name(address), Some("Anna"), "{address}");
        }
        assert_eq!(book.name("+491701234568"), None);
        assert_eq!(book.name(""), None);
    }

    #[test]
    fn a_number_of_two_people_is_nobodys() {
        let book = book(&[("Anna", &["+491701234567"]), ("Bernd", &["0170 1234567"])]);
        assert_eq!(book.name("+491701234567"), None);
    }

    #[test]
    fn a_short_number_is_only_itself() {
        let book = book(&[("Bank", &["22395"])]);
        assert_eq!(book.name("22395"), Some("Bank"));
        assert_eq!(book.name("122395"), None);
    }
}
