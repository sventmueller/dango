use ide_leitstand::{ForgeHost, LoginHost, OwnAgentHost};

use super::*;

fn services(env: Option<Vec<(String, String)>>) -> HostServices {
    let login = Arc::new(OnceLock::new());
    if let Some(env) = env {
        let _ = login.set(&*Box::leak(env.into_boxed_slice()));
    }
    HostServices {
        login,
        git: OnceLock::new(),
        network: Arc::new(Network::new()),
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

struct Nothing;

impl Diagnostics for Nothing {
    fn diagnostics(&self, _path: Option<&Path>) -> Option<Vec<ide_agent::Diagnostic>> {
        None
    }
}
