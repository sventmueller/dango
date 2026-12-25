//! The names a package goes by: its id, its version and the digest of its files. All three name folders in the store and
//! come from outside, so each holds only characters that are safe there.

use std::cmp::Ordering;
use std::fmt;

use serde::{Deserialize, Serialize};

/// The most characters an id or a version may have.
const LONGEST: usize = 100;

/// A text that is no id, version or digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadName(String);

impl fmt::Display for BadName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is no id, version or digest of an extension", self.0)
    }
}

impl std::error::Error for BadName {}

/// Makes the three names behave alike: checked when made or read from a file, and shown as their text.
macro_rules! checked_text {
    ($name:ident) => {
        impl $name {
            /// The text as it was given.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl TryFrom<String> for $name {
            type Error = BadName;

            fn try_from(text: String) -> Result<$name, BadName> {
                $name::new(&text).ok_or(BadName(text))
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> String {
                value.0
            }
        }
    };
}

/// The id of an extension, such as `quiet-dusk`: lower-case letters, digits, `-` and `_`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ExtensionId(String);

checked_text!(ExtensionId);

impl ExtensionId {
    /// The id `text`; none if it is not one.
    pub fn new(text: &str) -> Option<ExtensionId> {
        let safe = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
        let fits = !text.is_empty() && text.len() <= LONGEST && !text.starts_with('-') && text.chars().all(safe);
        fits.then(|| ExtensionId(text.to_string()))
    }

    /// The id a package called `name` gets whose manifest has none, as the older ones: `Quiet Dusk` is `quiet-dusk`.
    pub(crate) fn from_name(name: &str) -> Option<ExtensionId> {
        let words: Vec<String> = name
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        ExtensionId::new(&words.join("-"))
    }
}

/// The version of a package, such as `1.4.0`: letters, digits, `.`, `-`, `+` and `_`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version(String);

checked_text!(Version);

/// What versions are compared by: the numbers, then a pre-release's parts, which come before the release itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Order {
    numbers: Vec<u64>,
    before: Option<Vec<String>>,
}

impl Version {
    /// The version `text`; none if it is not one.
    pub fn new(text: &str) -> Option<Version> {
        let safe = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_');
        let fits =
            text.len() <= LONGEST && text.starts_with(|c: char| c.is_ascii_alphanumeric()) && text.chars().all(safe);
        fits.then(|| Version(text.to_string()))
    }

    /// Whether this version comes after `other`, as semantic versioning orders them.
    pub fn is_newer_than(&self, other: &Version) -> bool {
        self.order() > other.order()
    }

    pub(crate) fn order(&self) -> Order {
        Version::order_of(&self.0)
    }

    pub(crate) fn order_of(text: &str) -> Order {
        let text = text.split('+').next().unwrap_or(text);
        let (release, before) = match text.split_once('-') {
            Some((release, before)) => (release, Some(before)),
            None => (text, None),
        };
        let mut numbers: Vec<u64> = release
            .trim_start_matches('v')
            .split('.')
            .map(|part| part.parse().unwrap_or(0))
            .collect();
        while numbers.last() == Some(&0) {
            numbers.pop();
        }
        Order {
            numbers,
            before: before.map(|parts| parts.split('.').map(str::to_string).collect()),
        }
    }
}

impl Ord for Order {
    fn cmp(&self, other: &Order) -> Ordering {
        let before = || match (&self.before, &other.before) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(own), Some(theirs)) => own
                .iter()
                .zip(theirs)
                .map(|(a, b)| part(a, b))
                .find(|order| order.is_ne())
                .unwrap_or_else(|| own.len().cmp(&theirs.len())),
        };
        self.numbers.cmp(&other.numbers).then_with(before)
    }
}

impl PartialOrd for Order {
    fn partial_cmp(&self, other: &Order) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// One part of a pre-release against another: numbers by value and before words.
fn part(a: &str, b: &str) -> Ordering {
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    }
}

/// The SHA-256 over all files of a package with their names, in lowercase hex.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Digest(String);

checked_text!(Digest);

impl Digest {
    /// The digest `text`; none if it is not 64 lower-case hexadecimal digits.
    pub fn new(text: &str) -> Option<Digest> {
        let fits = text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        fits.then(|| Digest(text.to_string()))
    }

    pub(crate) fn of(hasher: sha2::Sha256) -> Digest {
        use sha2::Digest as _;
        Digest(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
    }
}

/// One installed version, which never changes: the same id and version with other files is another one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Key {
    pub id: ExtensionId,
    pub version: Version,
    pub sha256: Digest,
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.id, self.version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_could_leave_a_folder_is_no_name() {
        for bad in [
            "",
            ".",
            "..",
            "a/b",
            "../x",
            "A",
            "a b",
            "-rf",
            "a\0",
            "ä",
            &"a".repeat(101),
        ] {
            assert_eq!(ExtensionId::new(bad), None, "{bad:?}");
        }
        for bad in ["", ".", "..", ".1", "1/2", "-1", "1 2", &"1".repeat(101)] {
            assert_eq!(Version::new(bad), None, "{bad:?}");
        }
        assert!(Digest::new(&"a".repeat(64)).is_some());
        assert!(Digest::new(&"A".repeat(64)).is_none() && Digest::new("..").is_none());
        assert!(serde_json::from_str::<ExtensionId>("\"../../x\"").is_err());
        assert!(serde_json::from_str::<ExtensionId>("\"quiet-dusk\"").is_ok());
    }

    #[test]
    fn a_name_makes_an_id() {
        assert_eq!(ExtensionId::from_name("Quiet  Dusk!").unwrap().as_str(), "quiet-dusk");
        assert_eq!(ExtensionId::from_name("!!"), None);
    }

    #[test]
    fn versions_are_ordered_by_number_and_a_release_follows_its_previews() {
        let rising = [
            "0.9",
            "1.0.0-alpha",
            "1.0.0-alpha.2",
            "1.0.0-alpha.10",
            "1.0.0-beta",
            "1.0.0",
            "1.0.1",
            "1.10.0",
        ];
        for pair in rising.windows(2) {
            let [old, new] = [0, 1].map(|at: usize| Version::new(pair[at]).unwrap());
            assert!(new.is_newer_than(&old) && !old.is_newer_than(&new), "{pair:?}");
        }
        let same = Version::new("v1.0").unwrap();
        assert!(!same.is_newer_than(&Version::new("1.0.0+build").unwrap()));
    }
}
