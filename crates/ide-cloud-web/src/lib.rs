//! The private CloudKit database of one container through CloudKit Web Services (E298), for a server without Apple's
//! frameworks such as Dango's Linux server: records queried, looked up, saved and deleted by name in the default zone,
//! with the same [`ide_cloud::Value`]s, [`ide_cloud::Priority`] lanes and waits after busy answers as `ide-cloud`.
//!
//! Every request carries the container's API token, which is compiled in ([`api_token`]), and the user's web auth
//! token, which a Mac fetched for this server (`CKFetchWebAuthTokenOperation`) and which lives in a [`TokenFile`] with
//! rights 0600. CloudKit treats a web auth token as good for one round trip and returns the next with each answer;
//! the client keeps that one. An answer that the token is no longer accepted marks the file stale, and nothing goes
//! out until a Mac pairs again. [`Cadence`] says how often a server polls for the iPhone's commands.

#![forbid(unsafe_code)]

mod cadence;
mod client;
mod pace;
mod token;
mod transport;
mod wire;

pub use cadence::Cadence;
pub use client::{Error, Save, WebCloud};
pub use pace::Pacer;
pub use token::{Pairing, TokenFile};
pub use transport::Transport;
pub use wire::Found;

use serde::Deserialize;

/// Where the web services answer.
/// Why a pairing went stale when the account keeps its private data off the web, as Advanced Data Protection does
/// until "Access iCloud Data on the Web" is turned on; a new token does not help until then.
pub const WEB_ACCESS_OFF: &str = "web-access-off";

pub const API_BASE: &str = "https://api.apple-cloudkit.com";

/// The CloudKit environment of a container, which a web auth token and its API token belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Environment {
    /// The schema still being changed, which debug builds use.
    Development,
    /// The deployed schema, which the distributed apps use.
    Production,
}

impl Environment {
    /// The name the web services' paths use.
    pub fn name(self) -> &'static str {
        match self {
            Environment::Development => "development",
            Environment::Production => "production",
        }
    }

    /// The environment named `name`, as [`Environment::name`] gives it.
    pub fn of(name: &str) -> Option<Environment> {
        match name.trim().to_ascii_lowercase().as_str() {
            "development" => Some(Environment::Development),
            "production" => Some(Environment::Production),
            _ => None,
        }
    }
}

/// The API tokens the owner created for the container in the CloudKit Dashboard; they are meant to ship in clients.
#[derive(Debug, Deserialize)]
struct ApiTokens {
    container: String,
    production: String,
    development: String,
}

const TOKENS: &str = include_str!("../../../assets/cloudkit/web-tokens.json");

fn tokens() -> Option<ApiTokens> {
    serde_json::from_str(TOKENS).ok()
}

/// The container the compiled-in API tokens are for, such as `iCloud.app.dango`.
pub fn container() -> String {
    tokens().map(|tokens| tokens.container).unwrap_or_default()
}

/// The compiled-in API token of `environment`.
pub fn api_token(environment: Environment) -> String {
    tokens()
        .map(|tokens| match environment {
            Environment::Development => tokens.development,
            Environment::Production => tokens.production,
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_api_tokens_are_compiled_in_for_both_environments() {
        assert!(container().starts_with("iCloud."));
        assert!(!api_token(Environment::Production).is_empty());
        assert_ne!(api_token(Environment::Production), api_token(Environment::Development));
    }

    #[test]
    fn environments_read_back_by_name() {
        for environment in [Environment::Development, Environment::Production] {
            assert_eq!(Environment::of(environment.name()), Some(environment));
        }
        assert_eq!(Environment::of(" Production\n"), Some(Environment::Production));
        assert_eq!(Environment::of("staging"), None);
    }
}
