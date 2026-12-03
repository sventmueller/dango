//! The search engines the browser tabs can send words to, as each app's settings name them.

use serde::{Deserialize, Serialize};

/// A search engine the browser can send words to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchEngine {
    /// duckduckgo.com.
    #[default]
    DuckDuckGo,
    /// google.com.
    Google,
    /// bing.com.
    Bing,
    /// startpage.com.
    Startpage,
}

impl SearchEngine {
    /// Every engine, in the order the settings list them.
    pub const ALL: [SearchEngine; 4] = [
        SearchEngine::DuckDuckGo,
        SearchEngine::Google,
        SearchEngine::Bing,
        SearchEngine::Startpage,
    ];

    /// Its name, which no language translates.
    pub fn name(self) -> &'static str {
        match self {
            SearchEngine::DuckDuckGo => "DuckDuckGo",
            SearchEngine::Google => "Google",
            SearchEngine::Bing => "Bing",
            SearchEngine::Startpage => "Startpage",
        }
    }

    /// The word a settings file uses.
    pub fn id(self) -> &'static str {
        match self {
            SearchEngine::DuckDuckGo => "duckduckgo",
            SearchEngine::Google => "google",
            SearchEngine::Bing => "bing",
            SearchEngine::Startpage => "startpage",
        }
    }
}
