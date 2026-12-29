//! Signing in through the browser (E12): GitHub's device flow, and GitLab's authorization code with PKCE for a
//! public client, whose browser comes back to a one-shot listener on the loopback address. Both give a [`Grant`].

use std::net::TcpListener;
use std::time::Duration;

use ide_oauth::Halt;
use serde::Deserialize;

use crate::api::encode;
use crate::error::Error;
use crate::http::{Method, Request, Response, Transport, now};

pub use ide_oauth::{Grant, challenge, redirect_uri};

/// The scopes GitHub's device flow asks for: reading and re-running Actions of private repositories needs both.
pub const GITHUB_SCOPES: &str = "repo workflow";

/// The scope GitLab's login asks for: retrying and cancelling pipelines needs the full API.
pub const GITLAB_SCOPES: &str = "api";

/// The loopback port GitLab sends the browser back to; the redirect URI registered with the application names it.
pub const CALLBACK_PORT: u16 = 47819;

/// How long the browser has to come back.
pub const CALLBACK_TIMEOUT: Duration = Duration::from_secs(300);

/// Why signing in did not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginError {
    /// The user declined in the browser.
    Denied,
    /// The code ran out, or the browser did not come back in time.
    Expired,
    /// The browser came back with another sign-in's state, so the answer is not taken.
    StateMismatch,
    /// Another program uses the loopback port the browser comes back to.
    PortInUse(u16),
    /// The user stopped it.
    Cancelled,
    /// The service refused, with its reason.
    Refused(String),
    /// The service could not be asked.
    Api(Error),
}

impl From<Error> for LoginError {
    fn from(error: Error) -> LoginError {
        LoginError::Api(error)
    }
}

impl From<Halt> for LoginError {
    fn from(halt: Halt) -> LoginError {
        match halt {
            Halt::Denied => LoginError::Denied,
            Halt::Expired => LoginError::Expired,
            Halt::StateMismatch => LoginError::StateMismatch,
            Halt::PortInUse(port) => LoginError::PortInUse(port),
            Halt::Cancelled => LoginError::Cancelled,
            Halt::Refused(why) => LoginError::Refused(why),
        }
    }
}

/// What a token endpoint answers, a token or an error.
#[derive(Deserialize)]
struct TokenAnswer {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    error: Option<String>,
    error_description: Option<String>,
    interval: Option<u64>,
}

impl TokenAnswer {
    fn grant(self) -> Option<Grant> {
        Some(Grant {
            token: self.access_token?,
            refresh: self.refresh_token,
            expires: self.expires_in.map(|seconds| now() + seconds),
        })
    }

    fn refused(&self) -> LoginError {
        LoginError::Refused(
            self.error_description
                .clone()
                .or_else(|| self.error.clone())
                .unwrap_or_else(|| "no token".into()),
        )
    }
}

/// POSTs `fields` as a form to `url`, asking for JSON.
fn post_form(transport: &dyn Transport, url: &str, fields: &[(&str, &str)]) -> Result<Response, Error> {
    if !crate::forge::may_carry_secrets(url) {
        return Err(Error::Network(format!(
            "{url} is not an HTTPS address, so it gets no credentials"
        )));
    }
    let body = fields
        .iter()
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let request = Request {
        method: Method::Post,
        url: url.to_string(),
        headers: vec![
            ("Accept".into(), "application/json".into()),
            ("Content-Type".into(), "application/x-www-form-urlencoded".into()),
        ],
        body: body.into_bytes(),
    };
    transport.send(&request)
}

fn answer(response: &Response) -> Result<TokenAnswer, LoginError> {
    serde_json::from_slice(&response.body).map_err(|e| LoginError::Api(Error::Decode(e.to_string())))
}

/// What GitHub hands out to start a device flow.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DeviceCode {
    /// The code the app polls with.
    pub(crate) device_code: String,
    /// The code the user types in the browser, such as `WDJB-MJHT`.
    pub user_code: String,
    /// Where the user types it.
    pub verification_uri: String,
    /// How many seconds both codes stay valid.
    #[serde(default = "default_expiry")]
    pub(crate) expires_in: u64,
    /// How many seconds to wait between polls at least.
    #[serde(default = "default_interval")]
    pub interval: u64,
}

/// RFC 8628's defaults, and GitHub's.
fn default_expiry() -> u64 {
    900
}

fn default_interval() -> u64 {
    5
}

/// Asks GitHub at `web`, such as `https://github.com`, for a device code of the OAuth app `client_id`.
pub fn device_code(
    transport: &dyn Transport,
    web: &str,
    client_id: &str,
    scopes: &str,
) -> Result<DeviceCode, LoginError> {
    let response = post_form(
        transport,
        &format!("{web}/login/device/code"),
        &[("client_id", client_id), ("scope", scopes)],
    )?;
    if !(200..300).contains(&response.status) {
        return Err(answer(&response).map_or_else(|e| e, |a| a.refused()));
    }
    serde_json::from_slice(&response.body).map_err(|_| answer(&response).map_or_else(|e| e, |a| a.refused()))
}

/// Polls GitHub until the user confirmed `code` in the browser, waiting with `wait` between polls as the server asks;
/// `wait` returns false when the user cancels.
pub fn device_token(
    transport: &dyn Transport,
    web: &str,
    client_id: &str,
    code: &DeviceCode,
    wait: &mut dyn FnMut(Duration) -> bool,
) -> Result<Grant, LoginError> {
    let url = format!("{web}/login/oauth/access_token");
    let mut interval = code.interval.max(1);
    let mut waited = 0;
    loop {
        if waited >= code.expires_in {
            return Err(LoginError::Expired);
        }
        if !wait(Duration::from_secs(interval)) {
            return Err(LoginError::Cancelled);
        }
        waited += interval;
        let response = post_form(
            transport,
            &url,
            &[
                ("client_id", client_id),
                ("device_code", &code.device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
        )?;
        let answer = answer(&response)?;
        match answer.error.as_deref() {
            None => return answer.grant().ok_or(LoginError::Refused("no token".into())),
            Some("authorization_pending") => {}
            Some("slow_down") => interval = answer.interval.unwrap_or(interval + 5).max(1),
            Some("expired_token" | "token_expired") => return Err(LoginError::Expired),
            Some("access_denied") => return Err(LoginError::Denied),
            Some(_) => return Err(answer.refused()),
        }
    }
}

/// The secrets of one sign-in at a GitLab.
#[derive(Clone, PartialEq, Eq)]
pub struct Pkce(ide_oauth::Pkce);

impl Pkce {
    pub fn new() -> Result<Pkce, LoginError> {
        Ok(Pkce(ide_oauth::Pkce::new()?))
    }

    pub fn with(verifier: &str, state: &str) -> Pkce {
        Pkce(ide_oauth::Pkce::with(verifier, state))
    }

    /// What the browser must bring back.
    pub fn state(&self) -> &str {
        &self.0.state
    }

    /// Where the browser goes to sign in to the GitLab at `web`.
    pub fn authorize_url(&self, web: &str, client_id: &str, redirect: &str, scopes: &str) -> String {
        let query = ide_oauth::form(&[
            ("client_id", client_id),
            ("redirect_uri", redirect),
            ("response_type", "code"),
            ("state", &self.0.state),
            ("scope", scopes),
            ("code_challenge", &self.0.challenge),
            ("code_challenge_method", "S256"),
        ]);
        format!("{web}/oauth/authorize?{query}")
    }
}

/// Listens on the loopback `port` for the browser's return.
pub fn listen(port: u16) -> Result<TcpListener, LoginError> {
    Ok(ide_oauth::listen(port)?)
}

/// Waits on `listener` for the browser to come back to `/callback`, shows it `page`, and gives the code, once its
/// state is `state`.
pub fn callback_code(
    listener: &TcpListener,
    state: &str,
    timeout: Duration,
    cancelled: &dyn Fn() -> bool,
    page: &str,
) -> Result<String, LoginError> {
    Ok(ide_oauth::callback(listener, state, timeout, cancelled, page)?.code)
}

/// Exchanges the browser's `code` for a token at the GitLab at `web`.
pub fn exchange_code(
    transport: &dyn Transport,
    web: &str,
    client_id: &str,
    code: &str,
    pkce: &Pkce,
    redirect: &str,
) -> Result<Grant, LoginError> {
    let response = post_form(
        transport,
        &format!("{web}/oauth/token"),
        &[
            ("client_id", client_id),
            ("code", code),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect),
            ("code_verifier", &pkce.0.verifier),
        ],
    )?;
    let answer = answer(&response)?;
    if answer.error.is_some() {
        return Err(answer.refused());
    }
    answer.grant().ok_or(LoginError::Refused("no token".into()))
}

/// A new token for `refresh` at the GitLab at `web`; the old token and refresh token stop working.
pub fn refresh_grant(
    transport: &dyn Transport,
    web: &str,
    client_id: &str,
    refresh: &str,
    redirect: &str,
) -> Result<Grant, LoginError> {
    let response = post_form(
        transport,
        &format!("{web}/oauth/token"),
        &[
            ("client_id", client_id),
            ("refresh_token", refresh),
            ("grant_type", "refresh_token"),
            ("redirect_uri", redirect),
        ],
    )?;
    let answer = answer(&response)?;
    if answer.error.is_some() {
        return Err(answer.refused());
    }
    answer.grant().ok_or(LoginError::Refused("no token".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refresh_token_never_goes_to_a_plain_address_off_this_mac() {
        let recorded = crate::http::Recorded::new();
        let refused = refresh_grant(
            &recorded,
            "http://gitlab.example.com",
            "app",
            "refresh",
            "http://127.0.0.1/",
        );
        assert!(matches!(refused, Err(LoginError::Api(Error::Network(_)))));
        let pkce = Pkce::new().unwrap();
        let refused = exchange_code(
            &recorded,
            "http://gitlab.example.com",
            "app",
            "code",
            &pkce,
            "http://127.0.0.1/",
        );
        assert!(matches!(refused, Err(LoginError::Api(Error::Network(_)))));
        assert!(recorded.asked().is_empty());
        let local = refresh_grant(&recorded, "http://127.0.0.1:9", "app", "refresh", "http://127.0.0.1/");
        assert!(local.is_err());
        assert_eq!(recorded.asked()[0].url, "http://127.0.0.1:9/oauth/token");
    }

    #[test]
    fn a_slow_down_without_a_wait_still_waits_a_second() {
        let url = "https://github.com/login/oauth/access_token";
        let recorded = crate::http::Recorded::new()
            .answer(Method::Post, url, 200, r#"{"error":"slow_down","interval":0}"#, &[])
            .answer(Method::Post, url, 200, r#"{"access_token":"t"}"#, &[]);
        let code = DeviceCode {
            device_code: "d".into(),
            user_code: "WDJB-MJHT".into(),
            verification_uri: "https://github.com/login/device".into(),
            expires_in: 900,
            interval: 5,
        };
        let mut waits = Vec::new();
        let grant = device_token(&recorded, "https://github.com", "id", &code, &mut |wait| {
            waits.push(wait);
            true
        })
        .unwrap();
        assert_eq!(grant.token, "t");
        assert_eq!(waits, [Duration::from_secs(5), Duration::from_secs(1)]);
    }

    #[test]
    fn the_authorize_url_carries_every_parameter_encoded() {
        let pkce = Pkce::with("verifier", "st/ate");
        let url = pkce.authorize_url(
            "https://gitlab.com",
            "app id",
            &redirect_uri(CALLBACK_PORT),
            GITLAB_SCOPES,
        );
        assert!(url.starts_with("https://gitlab.com/oauth/authorize?client_id=app%20id&"));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A47819%2Fcallback"));
        assert!(url.contains("state=st%2Fate&scope=api&code_challenge="));
        assert!(url.ends_with("&code_challenge_method=S256"));
    }
}
