//! What the keychain keeps of a token the app signed in with.

use serde::{Deserialize, Serialize};

use crate::http::now;
use crate::oauth::Grant;

/// What the keychain keeps for one account of a host.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Kept {
    pub(crate) token: String,
    #[serde(default)]
    pub(crate) refresh: Option<String>,
    #[serde(default)]
    pub(crate) expires: Option<i64>,
    /// The OAuth client the token came from, which renews it.
    #[serde(default)]
    pub(crate) client: Option<String>,
}

/// How long before it expires a kept token is renewed.
const RENEW_BEFORE: i64 = 300;

impl Kept {
    /// What `grant` gave through the OAuth client `client`.
    pub(crate) fn of(grant: &Grant, client: &str) -> Kept {
        Kept {
            token: grant.token.clone(),
            refresh: grant.refresh.clone(),
            expires: grant.expires,
            client: Some(client.to_string()),
        }
    }

    pub(crate) fn is_due(&self) -> bool {
        self.refresh.is_some() && self.client.is_some() && self.expires.is_some_and(|at| at - now() < RENEW_BEFORE)
    }
}
