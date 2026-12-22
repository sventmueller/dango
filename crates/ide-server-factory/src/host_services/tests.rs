use std::sync::mpsc;

use ide_core::testing::Scratch;
use ide_leitstand::{ForgeHost, LoginHost, OwnAgentHost, TrustHost};

use super::*;
use crate::forge::tests::repository;

fn services(env: Option<Vec<(String, String)>>) -> HostServices {
    let login = Arc::new(OnceLock::new());
    if let Some(env) = env {
        let _ = login.set(&*Box::leak(env.into_boxed_slice()));
    }
    HostServices {
        login,
        git: OnceLock::new(),
        network: Arc::new(Network::new()),
        rules: Box::new(Vec::new),
    }
}

#[test]
fn git_waits_for_the_login_environment_and_agents_keep_their_own_sign_in() {
    let waiting = services(None);
    assert!(waiting.wait_login(Duration::ZERO).is_none());
    assert!(waiting.git().is_none(), "git waits for the login shell's PATH");
    let ready = services(Some(vec![("PATH".into(), "/usr/bin:/bin".into())]));
    assert!(ready.git().is_some());
    assert!(ready.agent_account(Harness::Claude).is_none());
}

#[test]
fn a_folder_without_a_repository_has_no_remote_to_publish_to() {
    let dir = ide_core::testing::Scratch::new("host-services");
    let services = services(Some(vec![("PATH".into(), "/usr/bin:/bin".into())]));
    assert_eq!(services.access(dir.path()), ForgeAccess::NoRemote);
    assert!(matches!(services.client(dir.path()), Err(Error::NotFound { .. })));
    assert_eq!(services.default_branch(dir.path()), None);
}

#[test]
fn the_own_agent_says_it_runs_on_the_mac() {
    let services = services(None);
    assert!(services.own_choice().is_none());
    let refused = services.own_config(
        ThreadId::new(),
        Path::new("/w"),
        &ModelChoice {
            endpoint: "local".into(),
            model: "m".into(),
        },
        Arc::new(Nothing),
    );
    assert!(refused.is_err());
    assert_eq!(
        problem(&Error::Unauthorized {
            host: "gitlab.example.com".into()
        }),
        "gitlab.example.com nimmt den Token nicht an."
    );
}

#[test]
fn the_login_environment_is_the_hubs_captured_on_a_thread_of_its_own() {
    let hub = Arc::new(crate::fake::Hub {
        env: vec![("PATH".to_owned(), "/usr/bin:/bin".to_owned())],
        ..crate::fake::Hub::default()
    });
    let services = HostServices::new(&hub);
    let env = services.wait_login(Duration::from_secs(30)).unwrap();
    assert_eq!(env, hub.login_environment().as_slice());
    assert_eq!(services.login(), Some(env));
    assert!(services.git().is_some());
}

#[test]
fn without_a_hub_the_processs_own_environment_stands_in() {
    let filled = OnceLock::new();
    capture(&Weak::<crate::fake::Hub>::new(), &filled);
    let own: Vec<(String, String)> = std::env::vars().collect();
    assert_eq!(filled.get().copied(), Some(own.as_slice()));
}

#[test]
fn a_wait_for_the_login_environment_ends_once_it_is_captured() {
    let services = services(None);
    let login = Arc::clone(&services.login);
    let filler = std::thread::spawn(move || {
        std::thread::sleep(POLL);
        let env = vec![("PATH".to_owned(), "/bin".to_owned())];
        let _ = login.set(&*Box::leak(env.into_boxed_slice()));
    });
    let env = services.wait_login(Duration::from_secs(10)).map(<[_]>::to_vec);
    filler.join().unwrap();
    assert_eq!(env, Some(vec![("PATH".to_owned(), "/bin".to_owned())]));
}

#[test]
fn forge_work_runs_on_a_thread_of_its_own() {
    let (done, ran) = mpsc::channel();
    let took = services(None).on_lane(Box::new(move || {
        let _ = done.send(std::thread::current().name().map(str::to_owned));
    }));
    assert!(took);
    assert_eq!(
        ran.recv_timeout(Duration::from_secs(10)).unwrap().as_deref(),
        Some("factory-forge")
    );
}

#[test]
fn a_folder_nobody_trusted_runs_no_orders() {
    let dir = Scratch::new("host-services-trust");
    assert!(!services(None).is_trusted(dir.path()));
}

#[test]
fn without_the_login_environment_there_is_no_repository_to_publish_from() {
    let dir = Scratch::new("host-services-no-login");
    repository(dir.path(), "https://example.com/acme/widget.git");
    let services = services(None);
    assert!(matches!(
        services.remote_client(dir.path()),
        Err(Error::NotFound { what }) if what == "git repository"
    ));
    assert_eq!(services.access(dir.path()), ForgeAccess::NoRemote);
    assert_eq!(services.default_branch(dir.path()), None);
}

#[test]
fn a_remote_at_a_host_of_no_known_service_has_no_forge_but_its_default_branch() {
    let dir = Scratch::new("host-services-unknown-host");
    repository(dir.path(), "https://example.com/acme/widget.git");
    let services = services(Some(std::env::vars().collect()));
    assert_eq!(services.access(dir.path()), ForgeAccess::NoRemote);
    assert!(matches!(
        services.remote_client(dir.path()),
        Err(Error::NotFound { what }) if what == "CI service"
    ));
    assert_eq!(services.default_branch(dir.path()), Some("trunk".into()));
}

#[test]
fn a_remote_behind_an_ssh_alias_publishes_to_the_host_the_users_rule_names() {
    let dir = Scratch::new("host-services-alias");
    repository(dir.path(), "forgejo:acme/widget.git");
    let mut env: Vec<(String, String)> = std::env::vars().collect();
    env.retain(|(name, _)| !name.starts_with("FORGEJO_"));
    env.push(("FORGEJO_HOST".into(), "code.example.com".into()));
    env.push(("FORGEJO_TOKEN".into(), "secret".into()));
    let hub = Arc::new(crate::fake::Hub {
        env,
        rules: HostRule::read(&["forgejo=forgejo@code.example.com".into()]),
        ..crate::fake::Hub::default()
    });
    let services = HostServices::new(&hub);
    assert!(services.wait_login(Duration::from_secs(30)).is_some());
    assert_eq!(services.access(dir.path()), ForgeAccess::Ready);
    let (_, client) = services.remote_client(dir.path()).unwrap();
    assert_eq!(client.forge().api, "https://code.example.com/api/v1");
    assert_eq!(client.token(), Some("secret"));
}

#[test]
fn every_refusal_of_a_service_is_said_in_the_ci_panels_words() {
    let said = |error: Error| ForgeHost::problem(&services(None), &error);
    let host = || "gitlab.example.com".to_owned();
    assert_eq!(
        said(Error::Forbidden {
            message: "read only".into()
        }),
        "Der Token darf das nicht: read only"
    );
    assert!(
        said(Error::MissingScope {
            host: host(),
            scope: String::new()
        })
        .starts_with("Dem Token von gitlab.example.com fehlen Schreibrechte")
    );
    assert_eq!(
        said(Error::MissingScope {
            host: host(),
            scope: "api".into()
        }),
        "Dem Token von gitlab.example.com fehlt das Recht „api“."
    );
    assert_eq!(
        said(Error::NotFound { what: "run".into() }),
        "Das Repository gibt es dort nicht, oder der Token sieht es nicht."
    );
    assert_eq!(
        said(Error::RateLimited { until: None }),
        "Zu viele Anfragen; versuch es gleich noch einmal."
    );
    assert_eq!(
        said(Error::Http {
            status: 502,
            message: "bad gateway".into()
        }),
        "Der Dienst meldet 502: bad gateway"
    );
    assert_eq!(
        said(Error::Network("timed out".into())),
        "Der Dienst ist nicht erreichbar: timed out"
    );
    assert_eq!(said(Error::Decode("not JSON".into())), "Unerwartete Antwort: not JSON");
}

struct Nothing;

impl Diagnostics for Nothing {
    fn diagnostics(&self, _path: Option<&Path>) -> Option<Vec<ide_agent::Diagnostic>> {
        None
    }
}
