//! Signing in at a service with OAuth as the Model Context Protocol asks for it: who signs users in for the service,
//! who the app is there, the address the browser goes to, and the tokens. The browser itself is the app's part; the
//! secrets of a sign-in stay where it began.

use ide_net::{Net, Request};
use ide_oauth::{Grant, Pkce, Returned, form};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::address::{belongs, is_https, is_outward, split};
use crate::mcp::Challenge;

/// The most of an answer that is read.
const MOST: u64 = 1024 * 1024;
/// How often a description may lead to another place of its origin.
const HOPS: usize = 2;

/// Why a sign-in did not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotSignedIn {
    /// The service could not be asked.
    Network(String),
    /// The service does not say who signs its users in, or says something that contradicts itself.
    Unknown(String),
    /// It takes no app it does not know, so the user has to register one or use a key.
    NeedsClient,
    /// The answer came from another issuer than the one the user was sent to.
    OtherIssuer,
    /// The service refused, in its words.
    Refused(String),
}

/// Who signs users in for a service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issuer {
    pub issuer: String,
    pub authorize: String,
    pub token: String,
    #[serde(default)]
    pub register: Option<String>,
    #[serde(default)]
    pub revoke: Option<String>,
    /// Whether it takes the address of a document as the app's id.
    #[serde(default)]
    pub takes_documents: bool,
    /// Whether it names itself in every answer.
    #[serde(default)]
    pub names_itself: bool,
    /// Whether it hands out what renews a token when asked for `offline_access`.
    #[serde(default)]
    pub offline: bool,
}

/// What a sign-in is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    /// The service as its tokens name it.
    pub resource: String,
    pub issuer: Issuer,
    /// The rights to ask for; none leaves them to the service.
    pub scopes: Vec<String>,
}

/// The app as an issuer knows it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registered {
    /// The issuer that knows it, with which alone it is used.
    pub issuer: String,
    pub id: String,
    /// Some hand one out although a native app cannot keep it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
}

impl std::fmt::Debug for Registered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registered")
            .field("issuer", &self.issuer)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// A sign-in whose browser is under way.
#[derive(Clone)]
pub struct Pending {
    pub target: Target,
    pub client: Registered,
    pub redirect: String,
    pkce: Pkce,
}

/// Finds who signs users in for the service at `url`, which answered with `challenge`; `scopes` are those a recipe
/// names, which count before those of the service.
pub fn find(net: &dyn Net, url: &str, challenge: &Challenge, scopes: &[String]) -> Result<Target, NotSignedIn> {
    let described = described(net, url, challenge)?;
    let resource = described.get("resource").and_then(Value::as_str).unwrap_or(url);
    if !belongs(url, resource) {
        return Err(NotSignedIn::Unknown(format!("it calls itself {resource}")));
    }
    let named = (described.pointer("/authorization_servers/0").and_then(Value::as_str))
        .ok_or_else(|| NotSignedIn::Unknown("it names nobody who signs users in".into()))?;
    let issuer = issuer(net, named)?;
    let wanted = || challenge.scope.as_deref().map(words);
    let offered = || described.get("scopes_supported").map(texts);
    let scopes = Some(scopes.to_vec()).filter(|scopes| !scopes.is_empty());
    Ok(Target {
        resource: resource.to_owned(),
        issuer,
        scopes: scopes.or_else(wanted).or_else(offered).unwrap_or_default(),
    })
}

/// What the service at `url` says of itself. Servers before the protocol of 2025-06-18 say nothing and sign users in
/// themselves.
fn described(net: &dyn Net, url: &str, challenge: &Challenge) -> Result<Value, NotSignedIn> {
    let (origin, path) = split(url).ok_or_else(|| NotSignedIn::Unknown(format!("{url} is no address")))?;
    let known = format!("{origin}/.well-known/oauth-protected-resource");
    let mut places = vec![format!("{known}{path}"), known];
    places.dedup();
    if let Some(told) = &challenge.metadata {
        places = vec![told.clone()];
    }
    for place in &places {
        if let Some(found) = document(net, place)? {
            return Ok(found);
        }
    }
    Ok(json!({"resource": url, "authorization_servers": [origin]}))
}

fn issuer(net: &dyn Net, named: &str) -> Result<Issuer, NotSignedIn> {
    let (origin, path) = split(named).ok_or_else(|| NotSignedIn::Unknown(format!("{named} is no address")))?;
    let path = path.trim_end_matches('/');
    let mut places = vec![
        format!("{origin}/.well-known/oauth-authorization-server{path}"),
        format!("{origin}/.well-known/openid-configuration{path}"),
    ];
    if !path.is_empty() {
        places.push(format!("{origin}{path}/.well-known/openid-configuration"));
    }
    for place in &places {
        let Some(found) = document(net, place)? else {
            continue;
        };
        return read_issuer(&found, named);
    }
    Err(NotSignedIn::Unknown(format!("{named} does not describe itself")))
}

fn read_issuer(found: &Value, named: &str) -> Result<Issuer, NotSignedIn> {
    let unknown = |why: String| NotSignedIn::Unknown(why);
    let text = |name: &str| found.get(name).and_then(Value::as_str).map(str::to_owned);
    let own = text("issuer").unwrap_or_default();
    if own != named {
        return Err(unknown(format!("{named} calls itself {own}")));
    }
    let address = |name: &str| match text(name) {
        Some(url) if !is_https(&url) => Err(unknown(format!("its {name} is not an HTTPS address"))),
        found => Ok(found),
    };
    let authorize = address("authorization_endpoint")?;
    if authorize.as_ref().is_some_and(|url| !is_outward(url)) {
        return Err(unknown("its authorization_endpoint is in a private network".into()));
    }
    let must = |name: &str| address(name)?.ok_or_else(|| unknown(format!("it names no {name}")));
    let methods = found
        .get("code_challenge_methods_supported")
        .map(texts)
        .unwrap_or_default();
    if !methods.iter().any(|method| method == "S256") {
        return Err(unknown("it does not protect sign-ins with PKCE".into()));
    }
    let flag = |name: &str| found.get(name) == Some(&Value::Bool(true));
    let scopes = found.get("scopes_supported").map(texts).unwrap_or_default();
    Ok(Issuer {
        issuer: own,
        authorize: must("authorization_endpoint")?,
        token: must("token_endpoint")?,
        register: address("registration_endpoint")?,
        revoke: address("revocation_endpoint")?,
        takes_documents: flag("client_id_metadata_document_supported"),
        names_itself: flag("authorization_response_iss_parameter_supported"),
        offline: scopes.iter().any(|scope| scope == "offline_access"),
    })
}

/// Who the app is at `issuer`: what was `fixed` or registered there before, the address of its `document` where that
/// is taken, else a registration of its own.
pub fn client(
    net: &dyn Net,
    issuer: &Issuer,
    before: Option<&Registered>,
    document: Option<&str>,
    redirect: &str,
) -> Result<Registered, NotSignedIn> {
    if let Some(before) = before.filter(|before| before.issuer == issuer.issuer) {
        return Ok(before.clone());
    }
    let of = |id: String, secret: Option<String>| Registered {
        issuer: issuer.issuer.clone(),
        id,
        secret,
    };
    if let Some(document) = document.filter(|_| issuer.takes_documents) {
        return Ok(of(document.to_owned(), None));
    }
    let Some(register) = &issuer.register else {
        return Err(NotSignedIn::NeedsClient);
    };
    let body = json!({
        "client_name": ide_product::NAME,
        "redirect_uris": [redirect],
        "application_type": "native",
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    let (status, answer) = send(net, "POST", register, "application/json", body.to_string().as_bytes())?;
    let id = answer.get("client_id").and_then(Value::as_str);
    match id.filter(|_| (200..300).contains(&status)) {
        Some(id) => {
            let secret = answer.get("client_secret").and_then(Value::as_str);
            Ok(of(
                id.to_owned(),
                secret.filter(|secret| !secret.is_empty()).map(str::to_owned),
            ))
        }
        None => Err(refused(status, &answer)),
    }
}

impl Pending {
    pub fn new(target: Target, client: Registered, redirect: &str) -> Result<Pending, NotSignedIn> {
        let pkce = Pkce::new().map_err(|why| NotSignedIn::Network(format!("no random numbers: {why:?}")))?;
        Ok(Pending {
            target,
            client,
            redirect: redirect.to_owned(),
            pkce,
        })
    }

    /// What the browser must bring back.
    pub fn state(&self) -> &str {
        &self.pkce.state
    }

    /// Where the browser goes.
    pub fn address(&self) -> String {
        let mut scopes = self.target.scopes.clone();
        if self.target.issuer.offline && !scopes.iter().any(|scope| scope == "offline_access") {
            scopes.push("offline_access".into());
        }
        let scope = scopes.join(" ");
        let mut fields = vec![
            ("response_type", "code"),
            ("client_id", &self.client.id),
            ("redirect_uri", &self.redirect),
            ("state", &self.pkce.state),
            ("code_challenge", &self.pkce.challenge),
            ("code_challenge_method", "S256"),
            ("resource", &self.target.resource),
        ];
        if !self.target.scopes.is_empty() {
            fields.push(("scope", &scope));
        }
        let authorize = &self.target.issuer.authorize;
        let joined = if authorize.contains('?') { '&' } else { '?' };
        format!("{authorize}{joined}{}", form(&fields))
    }

    /// Exchanges what the browser brought back for a token.
    pub fn finish(&self, net: &dyn Net, back: &Returned) -> Result<Grant, NotSignedIn> {
        let issuer = &self.target.issuer;
        match &back.issuer {
            Some(named) if *named != issuer.issuer => return Err(NotSignedIn::OtherIssuer),
            None if issuer.names_itself => return Err(NotSignedIn::OtherIssuer),
            _ => {}
        }
        let fields = [
            ("grant_type", "authorization_code"),
            ("code", back.code.as_str()),
            ("redirect_uri", &self.redirect),
            ("code_verifier", &self.pkce.verifier),
        ];
        grant(net, &self.target, &self.client, &fields)
    }
}

/// A new token for `refresh`; a service that hands out no new refresh token goes on with the old one.
pub fn renew(net: &dyn Net, target: &Target, client: &Registered, refresh: &str) -> Result<Grant, NotSignedIn> {
    let fields = [("grant_type", "refresh_token"), ("refresh_token", refresh)];
    let mut grant = grant(net, target, client, &fields)?;
    grant.refresh.get_or_insert_with(|| refresh.to_owned());
    Ok(grant)
}

/// Has the service forget `grant`; whether it was asked at all, as not every service offers it.
pub fn revoke(net: &dyn Net, target: &Target, client: &Registered, grant: &Grant) -> Result<bool, NotSignedIn> {
    let Some(revoke) = &target.issuer.revoke else {
        return Ok(false);
    };
    let (token, hint) = match &grant.refresh {
        Some(refresh) => (refresh, "refresh_token"),
        None => (&grant.token, "access_token"),
    };
    let fields = [("token", token.as_str()), ("token_type_hint", hint)];
    let (status, answer) = post(net, revoke, client, &fields)?;
    if (200..300).contains(&status) {
        Ok(true)
    } else {
        Err(refused(status, &answer))
    }
}

fn grant(net: &dyn Net, target: &Target, client: &Registered, fields: &[(&str, &str)]) -> Result<Grant, NotSignedIn> {
    let mut fields = fields.to_vec();
    fields.push(("resource", &target.resource));
    let (status, answer) = post(net, &target.issuer.token, client, &fields)?;
    let text = |name: &str| answer.get(name).and_then(Value::as_str).map(str::to_owned);
    let token = text("access_token").filter(|_| (200..300).contains(&status));
    let Some(token) = token else {
        return Err(refused(status, &answer));
    };
    if text("token_type").is_some_and(|kind| !kind.eq_ignore_ascii_case("bearer")) {
        return Err(NotSignedIn::Refused(
            "its tokens are of a kind this app does not use".into(),
        ));
    }
    let now = i64::try_from(ide_core::clock::now_ms() / 1000).unwrap_or(i64::MAX);
    let lasts = answer.get("expires_in").and_then(Value::as_i64);
    Ok(Grant {
        token,
        refresh: text("refresh_token"),
        expires: lasts.map(|lasts| now.saturating_add(lasts)),
    })
}

fn post(net: &dyn Net, url: &str, client: &Registered, fields: &[(&str, &str)]) -> Result<(u16, Value), NotSignedIn> {
    let mut fields = fields.to_vec();
    fields.push(("client_id", &client.id));
    if let Some(secret) = &client.secret {
        fields.push(("client_secret", secret));
    }
    let body = form(&fields);
    send(net, "POST", url, "application/x-www-form-urlencoded", body.as_bytes())
}

/// The JSON document at `url`; none where there is none.
/// What `url` says, also from another place of the same origin it leads to; nobody else speaks for it.
fn document(net: &dyn Net, url: &str) -> Result<Option<Value>, NotSignedIn> {
    let mut place = url.to_owned();
    for _ in 0..=HOPS {
        let (reply, answer) = exchange(net, "GET", &place, "", &[])?;
        match reply {
            Answered { status: 200, .. } => return Ok(Some(answer).filter(Value::is_object)),
            Answered {
                status: 300..=399,
                leads_to: Some(to),
            } => match within(&place, &to) {
                Some(next) => place = next,
                None => return Ok(None),
            },
            Answered { .. } => return Ok(None),
        }
    }
    Ok(None)
}

/// The address `to` names, where it is of the same origin as `from`.
fn within(from: &str, to: &str) -> Option<String> {
    let (origin, _) = split(from)?;
    if to.starts_with('/') && !to.starts_with("//") {
        return Some(format!("{origin}{to}"));
    }
    (split(to)?.0 == origin).then(|| to.to_owned())
}

struct Answered {
    status: u16,
    leads_to: Option<String>,
}

fn send(net: &dyn Net, method: &str, url: &str, kind: &str, body: &[u8]) -> Result<(u16, Value), NotSignedIn> {
    exchange(net, method, url, kind, body).map(|(reply, answer)| (reply.status, answer))
}

fn exchange(net: &dyn Net, method: &str, url: &str, kind: &str, body: &[u8]) -> Result<(Answered, Value), NotSignedIn> {
    if !is_https(url) {
        return Err(NotSignedIn::Unknown(format!("{url} is not an HTTPS address")));
    }
    let mut headers = vec![("Accept".to_owned(), "application/json".to_owned())];
    if !kind.is_empty() {
        headers.push(("Content-Type".to_owned(), kind.to_owned()));
    }
    let request = Request {
        method,
        url,
        headers: &headers,
        body,
    };
    let network = |error: std::io::Error| NotSignedIn::Network(error.to_string());
    let reply = net.once(&request).map_err(network)?;
    let location = |(name, _): &&(String, String)| name.eq_ignore_ascii_case("location");
    let answered = Answered {
        status: reply.status,
        leads_to: reply.headers.iter().find(location).map(|(_, to)| to.clone()),
    };
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(reply.body, MOST), &mut bytes).map_err(network)?;
    let answer = serde_json::from_slice(&bytes)
        .inspect_err(|error| ide_core::diag::report("reading the answer of a sign-in service", error))
        .unwrap_or(Value::Null);
    Ok((answered, answer))
}

/// The service's own words; never what was sent, which holds secrets.
fn refused(status: u16, answer: &Value) -> NotSignedIn {
    let text = |name: &str| answer.get(name).and_then(Value::as_str);
    let why = text("error_description").or_else(|| text("error"));
    let why = why.map_or_else(|| format!("HTTP {status}"), |why| why.chars().take(300).collect());
    NotSignedIn::Refused(why)
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

fn texts(list: &Value) -> Vec<String> {
    let items = list.as_array().into_iter().flatten();
    items.filter_map(Value::as_str).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests;
