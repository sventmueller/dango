use std::io::{self, Cursor};
use std::sync::Mutex;

use ide_net::{Download, Reply};
use ide_oauth::{challenge, query};

use super::*;

const URL: &str = "https://mcp.example/mcp";
const REDIRECT: &str = "http://127.0.0.1:47823/callback";

/// Documents by their address, and what was posted.
struct Web {
    pages: Vec<(&'static str, Value)>,
    posted: Mutex<Vec<(String, String)>>,
}

impl Net for Web {
    fn get(&self, _: &str, _: &str) -> io::Result<Download> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn once(&self, request: &Request) -> io::Result<Reply> {
        if request.method == "POST" {
            let body = String::from_utf8_lossy(request.body).into_owned();
            self.posted.lock().unwrap().push((request.url.to_owned(), body));
        }
        let page = self.pages.iter().find(|(url, _)| *url == request.url);
        // A page that is no more than an address leads there.
        if let Some(to) = page.and_then(|(_, page)| page.as_str()) {
            return Ok(Reply {
                status: 307,
                headers: vec![("location".into(), to.into())],
                length: None,
                body: Box::new(Cursor::new(Vec::new())),
            });
        }
        let text = page.map_or_else(String::new, |(_, page)| page.to_string());
        Ok(Reply {
            status: if page.is_some() { 200 } else { 404 },
            headers: Vec::new(),
            length: None,
            body: Box::new(Cursor::new(text.into_bytes())),
        })
    }
}

fn web(pages: Vec<(&'static str, Value)>) -> Web {
    Web {
        pages,
        posted: Mutex::default(),
    }
}

fn described() -> (&'static str, Value) {
    let about =
        json!({"resource": URL, "authorization_servers": ["https://login.example/t1"], "scopes_supported": ["read"]});
    ("https://mcp.example/.well-known/oauth-protected-resource/mcp", about)
}

fn login() -> Value {
    json!({
        "issuer": "https://login.example/t1",
        "authorization_endpoint": "https://login.example/authorize",
        "token_endpoint": "https://login.example/token",
        "registration_endpoint": "https://login.example/register",
        "code_challenge_methods_supported": ["S256"],
        "authorization_response_iss_parameter_supported": true,
        "scopes_supported": ["offline_access"],
    })
}

const LOGIN: &str = "https://login.example/.well-known/oauth-authorization-server/t1";

#[test]
fn a_whole_sign_in_names_the_service_and_keeps_its_secrets() {
    let web = web(vec![
        described(),
        (LOGIN, login()),
        ("https://login.example/register", json!({"client_id": "c1"})),
        (
            "https://login.example/token",
            json!({"access_token": "t", "token_type": "bearer", "expires_in": 60}),
        ),
    ]);
    let target = find(&web, URL, &Challenge::default(), &[]).unwrap();
    assert_eq!(target.scopes, ["read"]);
    let app = client(
        &web,
        &target.issuer,
        None,
        Some("https://app.example/id.json"),
        REDIRECT,
    )
    .unwrap();
    assert_eq!(app.id, "c1", "the issuer takes no documents, so the app registers");
    let pending = Pending::new(target, app, REDIRECT).unwrap();
    let address = pending.address();
    let (_, sent) = address.split_once('?').unwrap();
    assert_eq!(query(sent, "resource").as_deref(), Some(URL));
    assert_eq!(query(sent, "scope").as_deref(), Some("read offline_access"));
    assert_eq!(query(sent, "state").as_deref(), Some(pending.state()));

    let back = |issuer: Option<&str>| Returned {
        code: "code".into(),
        issuer: issuer.map(str::to_owned),
    };
    for wrong in [None, Some("https://evil.example"), Some("https://login.example/t1/")] {
        assert_eq!(pending.finish(&web, &back(wrong)), Err(NotSignedIn::OtherIssuer));
    }
    assert_eq!(
        web.posted.lock().unwrap().len(),
        1,
        "no code left before the issuer was checked"
    );
    let grant = pending.finish(&web, &back(Some("https://login.example/t1"))).unwrap();
    assert!(grant.token == "t" && grant.expires.is_some());
    let posted = web.posted.lock().unwrap();
    let (_, body) = posted.last().unwrap();
    assert_eq!(query(body, "resource").as_deref(), Some(URL));
    let verifier = query(body, "code_verifier").unwrap();
    assert_eq!(query(sent, "code_challenge"), Some(challenge(&verifier)));
}

#[test]
fn a_service_that_contradicts_itself_gets_no_sign_in() {
    let find = |pages| find(&web(pages), URL, &Challenge::default(), &[]);
    let changed = |name: &str, value: Value| {
        let mut login = login();
        login[name] = value;
        find(vec![described(), (LOGIN, login)])
    };
    assert!(changed("issuer", json!("https://login.example")).is_err());
    assert!(changed("token_endpoint", json!("http://login.example/token")).is_err());
    for inward in [
        "https://192.168.1.1/authorize",
        "https://nas.local/authorize",
        "https://127.1/authorize",
    ] {
        let refused = changed("authorization_endpoint", json!(inward));
        assert!(matches!(refused, Err(NotSignedIn::Unknown(_))), "{inward}");
    }
    assert!(changed("code_challenge_methods_supported", json!(["plain"])).is_err());
    let mut other = described();
    other.1["resource"] = json!("https://other.example/mcp");
    assert!(find(vec![other, (LOGIN, login())]).is_err());
}

#[test]
fn the_app_is_known_by_what_the_issuer_takes() {
    let mut issuer = read_issuer(&login(), "https://login.example/t1").unwrap();
    let before = |issuer: &str| Registered {
        issuer: issuer.into(),
        id: "old".into(),
        secret: None,
    };
    let none = web(Vec::new());
    let known = client(
        &none,
        &issuer,
        Some(&before("https://login.example/t1")),
        None,
        REDIRECT,
    );
    assert_eq!(known.unwrap().id, "old");
    issuer.register = None;
    let elsewhere = before("https://else.example");
    let refused = client(
        &none,
        &issuer,
        Some(&elsewhere),
        Some("https://app.example/id"),
        REDIRECT,
    );
    assert_eq!(
        refused,
        Err(NotSignedIn::NeedsClient),
        "an id of another issuer is not used"
    );
    issuer.takes_documents = true;
    let document = client(&none, &issuer, None, Some("https://app.example/id"), REDIRECT);
    assert_eq!(document.unwrap().id, "https://app.example/id");
}

#[test]
fn renewing_keeps_the_old_refresh_token_where_none_comes_and_errors_hold_no_secret() {
    let target = Target {
        resource: URL.into(),
        issuer: read_issuer(&login(), "https://login.example/t1").unwrap(),
        scopes: Vec::new(),
    };
    let app = Registered {
        issuer: "https://login.example/t1".into(),
        id: "c".into(),
        secret: Some("hush".into()),
    };
    let good = web(vec![("https://login.example/token", json!({"access_token": "new"}))]);
    assert_eq!(
        renew(&good, &target, &app, "r1").unwrap().refresh.as_deref(),
        Some("r1")
    );
    let bad = web(vec![("https://login.example/token", json!({"error": "invalid_grant"}))]);
    let refused = renew(&bad, &target, &app, "r1").unwrap_err();
    assert_eq!(refused, NotSignedIn::Refused("invalid_grant".into()));
    assert!(!format!("{app:?}").contains("hush"));
}

/// Whether the services of the first recipes still describe who signs users in for them, asked without an account.
#[test]
#[ignore = "asks public services over the network"]
fn the_first_services_say_who_signs_users_in() {
    let net = ide_net::Outward::new("test", ide_net::Reaches::Public, std::time::Duration::from_secs(30));
    for url in [
        "https://mcp.linear.app/mcp",
        "https://mcp.sentry.dev/mcp",
        "https://gitlab.com/api/v4/mcp",
    ] {
        let failed = crate::mcp::Client::new(&net, url, Vec::new()).tools().unwrap_err();
        let crate::mcp::Failure::SignIn(challenge) = failed else {
            panic!("{url}: {failed:?}");
        };
        let target = find(&net, url, &challenge, &[]).unwrap();
        assert!(
            target.issuer.register.is_some() && target.issuer.revoke.is_some(),
            "{url}"
        );
    }
}

#[test]
fn a_description_may_lead_on_within_its_origin_alone() {
    const PLACE: &str = "https://mcp.example/.well-known/oauth-protected-resource/mcp";
    let found = |to: &'static str| {
        let (_, about) = described();
        let web = web(vec![
            (PLACE, json!(to)),
            ("https://mcp.example/about", about.clone()),
            ("https://evil.example/about", about),
            (LOGIN, login()),
        ]);
        find(&web, URL, &Challenge::default(), &[]).map(|target| target.issuer.issuer)
    };
    for to in ["/about", "https://mcp.example/about"] {
        assert_eq!(found(to).unwrap(), "https://login.example/t1", "{to}");
    }
    for to in [
        "https://evil.example/about",
        "//evil.example/about",
        "http://mcp.example/about",
        PLACE,
    ] {
        assert!(found(to).is_err(), "{to}");
    }
}
