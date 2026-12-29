//! What signing in through the browser takes with any service (docs/phase-42.md, E607): the secrets of one sign-in
//! ([`Pkce`]), the listener on the loopback address the browser comes back to ([`callback`]) and the tokens a service
//! hands out ([`Grant`]). The requests themselves are the caller's.

#![forbid(unsafe_code)]

mod callback;
mod form;
mod pkce;

use serde::{Deserialize, Serialize};

pub use callback::{Returned, callback, listen, redirect_uri};
pub use form::{decode, encode, form, query};
pub use pkce::{Pkce, challenge, random};

/// A token from signing in, with what renews it where the service hands that out.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub token: String,
    /// The refresh token, which many services replace on every refresh.
    pub refresh: Option<String>,
    /// When the access token expires, in seconds since 1970.
    pub expires: Option<i64>,
}

impl std::fmt::Debug for Grant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Grant")
            .field("refresh", &self.refresh.as_ref().map(|_| "…"))
            .field("expires", &self.expires)
            .finish_non_exhaustive()
    }
}

/// Why the browser brought no code back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Halt {
    /// The user declined in the browser.
    Denied,
    /// The browser did not come back in time.
    Expired,
    /// The browser came back with another sign-in's state, so the answer is not taken.
    StateMismatch,
    /// Another program uses the loopback port the browser comes back to.
    PortInUse(u16),
    /// The user stopped it.
    Cancelled,
    /// It was refused, with the reason.
    Refused(String),
}
