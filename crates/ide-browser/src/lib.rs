//! The browser tab without a window: what the text of its address field asks for and how two addresses compare
//! ([`address`]), and the search engines it can send words to.

#![forbid(unsafe_code)]

pub mod address;
mod search_engine;

use ide_core::settings::{Declared, Key, Sharing};

pub use search_engine::SearchEngine;

/// The settings this crate declares, for the app's registry of every setting.
pub const SETTINGS: &[Declared] = &[SEARCH_ENGINE.declared()];

/// Where the browser's address field sends words that are no address.
pub const SEARCH_ENGINE: Key<SearchEngine> = Key::user("searchEngine", Sharing::Shared, || SearchEngine::DuckDuckGo);

#[cfg(test)]
mod tests {
    use ide_core::settings::Settings;

    use super::*;

    #[test]
    fn a_search_engine_is_stored_by_a_lasting_name() {
        let dir = ide_core::testing::scratch("search-engine");
        let mut settings = Settings::load(dir.join("user.json"));
        assert_eq!(settings.get(&SEARCH_ENGINE), SearchEngine::DuckDuckGo);
        settings.set(&SEARCH_ENGINE, &SearchEngine::Startpage).unwrap();
        let text = std::fs::read_to_string(dir.join("user.json")).unwrap();
        assert!(text.contains(r#""searchEngine": "startpage""#), "{text}");
        std::fs::write(dir.join("user.json"), r#"{"searchEngine": "altavista"}"#).unwrap();
        let settings = Settings::load(dir.join("user.json"));
        assert_eq!(settings.get(&SEARCH_ENGINE), SearchEngine::DuckDuckGo);
    }
}
