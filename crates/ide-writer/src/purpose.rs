//! What a model writes for and what comes of it, for the parts that ask one.

use std::io;
use std::path::PathBuf;

use ide_agent::{ApiKey, Endpoint, ModelChoice, ProviderError};
use ide_core::settings::{Key, Settings};

/// The consent's name for `claude -p`.
pub const CLAUDE: &str = "claude";

/// What a model answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub ended: Ended,
}

/// How an answer came to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// The model said it is done.
    Done,
    /// The answer reached the longest one allowed and misses its rest.
    Cut,
    /// The provider or the model declined.
    Refused,
}

/// Why a request ends without a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Cancelled,
    /// What went wrong, in the user's words.
    Failed(String),
}

/// What a model writes for: the settings that name the model and keep the consent, and how it is asked.
pub struct Purpose {
    /// The model the user chose; `claude -p` when none is chosen.
    pub model: Key<Option<ModelChoice>>,
    /// The providers the user allowed to get the request, one of the lists in [`crate::consent`].
    pub consent: Key<Vec<String>>,
    /// The instruction every request goes with; the request's own text carries everything else.
    pub system: &'static str,
    /// The longest answer, in tokens.
    pub max_tokens: u64,
    /// The model `claude` knows by this alias, used when the user chose none.
    pub claude_model: &'static str,
    /// What is written, in English, for the names of the process and its folder.
    pub label: &'static str,
    pub words: fn() -> Words,
}

/// Why no model can write, in the user's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Words {
    /// The chosen provider is not set up any more.
    pub provider_gone: &'static str,
    /// The chosen provider has no key.
    pub key_missing: &'static str,
    /// No model is chosen and `claude` is not installed.
    pub no_model: &'static str,
}

/// Who writes; `provider` and `model` are the names the user knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Writer {
    pub provider: String,
    pub model: String,
    /// Where a request to it goes; `None` for `claude -p`.
    pub endpoint: Option<Endpoint>,
}

/// What the app knows of its providers and of this Mac.
pub trait Surroundings {
    /// The provider set up under `id`.
    fn endpoint(&self, id: &str) -> Option<Endpoint>;
    /// The key kept for `endpoint`.
    fn key(&self, endpoint: &Endpoint) -> Option<ApiKey>;
    /// What a provider's error says, in the user's words.
    fn provider_error(&self, error: &ProviderError) -> String;
    /// The login shell's environment, empty until it is known.
    fn environment(&self) -> Vec<(String, String)>;
    /// `claude` as `environment` finds it.
    fn claude_program(&self, environment: &[(String, String)]) -> Option<PathBuf>;
}

impl Purpose {
    /// Whether the user allowed `id` to get the request.
    pub fn consented(&self, id: &str) -> bool {
        Settings::load_user().get(&self.consent).iter().any(|c| c == id)
    }

    /// Keeps the user's consent for `id`.
    pub fn consent(&self, id: &str) -> io::Result<()> {
        let mut settings = Settings::load_user();
        let mut all = settings.get(&self.consent);
        if all.iter().any(|c| c == id) {
            return Ok(());
        }
        all.push(id.to_string());
        settings.set(&self.consent, &all)
    }

    /// Takes every consent back.
    pub fn revoke_all(&self) -> io::Result<()> {
        Settings::load_user().set(&self.consent, &Vec::new())
    }
}
