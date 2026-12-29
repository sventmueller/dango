//! What `cargo xtask connectors-check` runs (docs/phase-42.md, E605): whether the services of the recipes are still
//! where and what they were. It has no account, so it sees who signs users in and, only where a service shows them to
//! everybody, its actions; it compares both with `recipes/seen.json`. It also reads what the app itself has published:
//! the document that names it to services, and the list of blocked connectors.

use std::collections::BTreeMap;
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

use ide_connectors::blocks::{self, SIGNATURE_ENDING};
use ide_connectors::desk::CALLBACK_PORT;
use ide_connectors::mcp::{Challenge, Client, Failure, Listed};
use ide_connectors::recipe::{self, Action, Recipe, SignIn};
use ide_connectors::signin::{self, NotSignedIn, Target};
use ide_net::{Download, Net, Outward, Reaches, Reply, Request};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// How long a service may stay silent, and how long looking at it may take in all.
const SILENCE: Duration = Duration::from_secs(20);
const PATIENCE: Duration = Duration::from_secs(90);
/// What the services are told of who asks.
const NAME: &str = "connector-check";

/// What a service showed of itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    /// Who signs users in there, field by field; empty for a service without a sign-in in the browser.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    sign_in: BTreeMap<String, String>,
    /// The mark of each action; none where only those signed in see them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    actions: Option<BTreeMap<String, String>>,
}

/// What is not as the recipe or the record says.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Difference {
    NotRead(String),
    WantsSignIn,
    NoSignIn(String),
    Unrecorded,
    Moved {
        what: String,
        was: String,
        is: String,
    },
    /// The actions were shown to everybody and no longer are.
    Hidden,
    Missing(String),
    Changed(String),
    New(String),
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Difference::NotRead(why) => write!(f, "could not be looked at: {why}"),
            Difference::WantsSignIn => f.write_str("wants a sign-in, though its recipe names none"),
            Difference::NoSignIn(why) => write!(f, "its sign-in cannot be found: {why}"),
            Difference::Unrecorded => f.write_str("was never recorded"),
            Difference::Moved { what, was, is } => write!(f, "its sign-in changed: {what} was {was:?} and is {is:?}"),
            Difference::Hidden => f.write_str("no longer shows its actions without a sign-in"),
            Difference::Missing(name) => write!(f, "the action {name} is gone"),
            Difference::Changed(name) => write!(f, "the action {name} is described anew"),
            Difference::New(name) => write!(f, "the action {name} is new"),
        }
    }
}

/// Asks under a name of its own instead of the app's.
struct Nameless(Outward);

impl Net for Nameless {
    fn get(&self, url: &str, accept: &str) -> std::io::Result<Download> {
        self.0.get(url, accept)
    }

    fn once(&self, request: &Request) -> std::io::Result<Reply> {
        let mut headers = request.headers.to_vec();
        headers.push(("User-Agent".to_owned(), NAME.to_owned()));
        let body = renamed(request.body);
        self.0.once(&Request {
            headers: &headers,
            body: &body,
            ..*request
        })
    }
}

/// `body` with [`NAME`] in place of the client a message of the protocol names.
fn renamed(body: &[u8]) -> Vec<u8> {
    let Ok(mut message) = serde_json::from_slice::<Value>(body) else {
        return body.to_vec();
    };
    let name = json!({"name": NAME, "version": "1"});
    let places = [
        "/params/clientInfo",
        "/params/_meta/io.modelcontextprotocol~1clientInfo",
    ];
    for place in places {
        if let Some(client) = message.pointer_mut(place) {
            *client = name.clone();
        }
    }
    message.to_string().into_bytes()
}

/// What the service of `recipe` shows to somebody without an account.
fn look(net: &dyn Net, recipe: &Recipe) -> Result<Seen, Difference> {
    let (actions, challenge) = match Client::new(net, &recipe.address, Vec::new()).tools() {
        Ok(tools) => (Some(tools), Challenge::default()),
        Err(Failure::SignIn(_)) if recipe.sign_in == SignIn::None => return Err(Difference::WantsSignIn),
        Err(Failure::SignIn(challenge)) => (None, challenge),
        Err(failure) => return Err(Difference::NotRead(format!("{failure:?}"))),
    };
    let sign_in = if recipe.sign_in == SignIn::Oauth {
        let found = signin::find(net, &recipe.address, &challenge, &recipe.scopes);
        fields(&found.map_err(|why| match why {
            NotSignedIn::Network(why) => Difference::NotRead(why),
            other => Difference::NoSignIn(format!("{other:?}")),
        })?)
    } else {
        BTreeMap::new()
    };
    let mark = |tool: Listed| (tool.name.clone(), Action::judged(tool, None).print());
    Ok(Seen {
        sign_in,
        actions: actions.map(|tools| tools.into_iter().map(mark).collect()),
    })
}

fn fields(target: &Target) -> BTreeMap<String, String> {
    let issuer = &target.issuer;
    let all = [
        ("resource", Some(target.resource.clone())),
        ("issuer", Some(issuer.issuer.clone())),
        ("authorize", Some(issuer.authorize.clone())),
        ("token", Some(issuer.token.clone())),
        ("register", issuer.register.clone()),
        ("revoke", issuer.revoke.clone()),
        ("takes_documents", Some(issuer.takes_documents.to_string())),
    ];
    let given = all.into_iter();
    given
        .filter_map(|(name, value)| Some((name.to_owned(), value?)))
        .collect()
}

/// How `now` differs from what was seen `before` and from the actions its recipe `judges`.
fn compare(judges: &[&str], before: Option<&Seen>, now: &Seen) -> Vec<Difference> {
    let mut found = Vec::new();
    let nothing = BTreeMap::new();
    if let Some(actions) = &now.actions {
        let gone = judges.iter().filter(|name| !actions.contains_key(**name));
        found.extend(gone.map(|name| Difference::Missing((*name).to_owned())));
    }
    let Some(before) = before else {
        found.push(Difference::Unrecorded);
        return found;
    };
    for (what, was, is) in both(&before.sign_in, &now.sign_in) {
        found.push(Difference::Moved {
            what,
            was: was.unwrap_or_default(),
            is: is.unwrap_or_default(),
        });
    }
    if before.actions.is_some() && now.actions.is_none() {
        found.push(Difference::Hidden);
        return found;
    }
    let (was, is) = (&before.actions, &now.actions);
    for (name, was, is) in both(was.as_ref().unwrap_or(&nothing), is.as_ref().unwrap_or(&nothing)) {
        let difference = match (was, is) {
            (None, _) => Difference::New(name),
            (Some(_), None) => Difference::Missing(name),
            (Some(_), Some(_)) => Difference::Changed(name),
        };
        if !found.contains(&difference) {
            found.push(difference);
        }
    }
    found
}

/// The names whose values differ, each with both.
fn both(
    before: &BTreeMap<String, String>,
    now: &BTreeMap<String, String>,
) -> Vec<(String, Option<String>, Option<String>)> {
    let new = now.keys().filter(|name| !before.contains_key(*name));
    let names = before.keys().chain(new);
    let pairs = names.map(|name| (name.clone(), before.get(name).cloned(), now.get(name).cloned()));
    pairs.filter(|(_, was, is)| was != is).collect()
}

/// Looks at every service at once, each for as long as [`PATIENCE`] allows.
fn look_at_all(recipes: &'static [Recipe]) -> Vec<(&'static Recipe, Result<Seen, Difference>)> {
    let begun: Vec<_> = recipes
        .iter()
        .map(|recipe| {
            let (tell, told) = mpsc::channel();
            std::thread::spawn(move || {
                let net = Nameless(Outward::new(NAME, Reaches::Public, SILENCE));
                // Whoever waited may have given up by now.
                tell.send(look(&net, recipe)).ok();
            });
            (recipe, told)
        })
        .collect();
    let until = std::time::Instant::now() + PATIENCE;
    let ended = begun.into_iter().map(|(recipe, told)| {
        let left = until.saturating_duration_since(std::time::Instant::now());
        let late = |_| Err(Difference::NotRead("it took too long".into()));
        (recipe, told.recv_timeout(left).unwrap_or_else(late))
    });
    ended.collect()
}

/// What is wrong with the app's own document: whoever took over its address could name others to come back to.
fn misnamed(document: &Value) -> Option<String> {
    let expected = json!({
        "client_id": ide_product::CLIENT_DOCUMENT,
        "client_name": ide_product::NAME,
        "redirect_uris": [ide_oauth::redirect_uri(CALLBACK_PORT)],
        "token_endpoint_auth_method": "none",
    });
    let expected = expected.as_object()?;
    let wrong = expected
        .iter()
        .find(|(name, value)| document.get(name.as_str()) != Some(*value));
    wrong.map(|(name, value)| format!("{name} is not {value}"))
}

fn published(net: &dyn Net) -> [(&'static str, Option<String>); 2] {
    let bytes = |url: &str| {
        let request = Request {
            method: "GET",
            url,
            headers: &[],
            body: &[],
        };
        let mut reply = net.once(&request).map_err(|error| error.to_string())?;
        if reply.status != 200 {
            return Err(format!("it answers {}", reply.status));
        }
        let mut read = Vec::new();
        (reply.body.read_to_end(&mut read)).map_err(|error| error.to_string())?;
        Ok(read)
    };
    let document = bytes(ide_product::CLIENT_DOCUMENT)
        .and_then(|text| serde_json::from_slice(&text).map_err(|error| error.to_string()))
        .map_or_else(Some, |document| misnamed(&document));
    let address = ide_product::BLOCKED_CONNECTORS;
    let list = bytes(address).and_then(|list| {
        let signature = bytes(&format!("{address}{SIGNATURE_ENDING}"))?;
        let signature = String::from_utf8_lossy(&signature);
        blocks::read(&list, &signature, ide_product::UPDATE_PUBLIC_KEY).map_err(|why| format!("{why:?}"))
    });
    [("own document", document), ("block list", list.err())]
}

fn check(record: &Path, accepts: bool) -> Result<bool, Box<dyn std::error::Error>> {
    let mut seen: BTreeMap<String, Seen> = match std::fs::read(record) {
        Ok(text) => serde_json::from_slice(&text)?,
        Err(error) if accepts && error.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(error) => return Err(error.into()),
    };
    let mut is_same = true;
    let net = Nameless(Outward::new(NAME, Reaches::Public, SILENCE));
    for (what, wrong) in published(&net) {
        match &wrong {
            None => println!("ok    {what}"),
            Some(wrong) => println!("!     {what}: {wrong}"),
        }
        is_same &= wrong.is_none();
    }
    for (recipe, now) in look_at_all(recipe::all()) {
        // Without the key such a service may show only some of its actions.
        let shows_all = recipe.sign_in != SignIn::Key;
        let judges: Vec<&str> = recipe.judges().filter(|_| shows_all).collect();
        let differences = match &now {
            Ok(now) => compare(&judges, seen.get(&recipe.id), now),
            Err(difference) => vec![difference.clone()],
        };
        if differences.is_empty() {
            println!("ok    {}", recipe.id);
        }
        for difference in &differences {
            println!("!     {}: {difference}", recipe.id);
        }
        is_same &= differences.is_empty();
        if let (true, Ok(now)) = (accepts, now) {
            seen.insert(recipe.id.clone(), now);
        }
    }
    if accepts {
        seen.retain(|id, _| recipe::find(id).is_some());
        let text = serde_json::to_string_pretty(&seen)? + "\n";
        std::fs::write(record, text)?;
        println!("recorded in {}", record.display());
    }
    Ok(is_same || accepts)
}

fn main() -> ExitCode {
    let record: PathBuf = [env!("CARGO_MANIFEST_DIR"), "recipes", "seen.json"].iter().collect();
    let accepts = std::env::args().any(|argument| argument == "--accept");
    match check(&record, accepts) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{}: {error}", record.display());
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(all: &[(&str, &str)]) -> BTreeMap<String, String> {
        all.iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect()
    }

    #[test]
    fn a_service_differs_by_its_sign_in_and_each_action() {
        let seen = |sign_in: &[(&str, &str)], actions: Option<&[(&str, &str)]>| Seen {
            sign_in: map(sign_in),
            actions: actions.map(map),
        };
        let before = seen(&[("token", "a")], Some(&[("read", "1"), ("write", "2")]));
        assert_eq!(compare(&["read"], Some(&before), &before), []);
        let now = seen(
            &[("token", "b"), ("revoke", "c")],
            Some(&[("write", "3"), ("more", "4")]),
        );
        let moved = |what: &str, was: &str, is: &str| Difference::Moved {
            what: what.into(),
            was: was.into(),
            is: is.into(),
        };
        assert_eq!(
            compare(&["read"], Some(&before), &now),
            [
                Difference::Missing("read".into()),
                moved("token", "a", "b"),
                moved("revoke", "", "c"),
                Difference::Changed("write".into()),
                Difference::New("more".into()),
            ]
        );
        let hidden = seen(&[("token", "a")], None);
        assert_eq!(compare(&["read"], Some(&before), &hidden), [Difference::Hidden]);
        assert_eq!(compare(&[], None, &hidden), [Difference::Unrecorded]);
    }

    #[test]
    fn the_own_document_names_no_other_way_back() {
        let back = ide_oauth::redirect_uri(CALLBACK_PORT);
        let document = |ways: &[&str]| {
            json!({
                "client_id": ide_product::CLIENT_DOCUMENT,
                "client_name": ide_product::NAME,
                "redirect_uris": ways,
                "token_endpoint_auth_method": "none",
                "client_uri": "https://app.example",
            })
        };
        assert_eq!(misnamed(&document(&[&back])), None);
        assert!(misnamed(&document(&[&back, "https://evil.example"])).is_some());
        assert!(misnamed(&json!({})).is_some());
    }

    #[test]
    fn no_message_names_the_app() {
        let key = "io.modelcontextprotocol/clientInfo";
        let sent = json!({"params": {"clientInfo": {"name": "App"}, "_meta": {key: {"name": "App"}}}});
        let told = String::from_utf8(renamed(sent.to_string().as_bytes())).unwrap();
        assert!(!told.contains("App") && told.matches(NAME).count() == 2, "{told}");
    }
}
