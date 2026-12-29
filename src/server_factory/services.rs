//! What the factory in the server calls from any thread (E289). The server never reads the keychain (R126): agent
//! accounts, the own agent's configuration and forge tokens come from a Mac client as answers to the factory's
//! questions, kept in memory for the time no client answers. The login shell's environment, git, trust and the
//! default branch the server finds itself.

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use ide_agent::{Config, Diagnostics, Endpoint, ModelChoice};
use ide_core::LockIgnoringPoison;
use ide_core::explain::Explained;
use ide_core::settings::Settings;
use ide_factory::ids::BranchName;
use ide_leitstand::model::detail::ForgeAccess;
use ide_leitstand::wire::{Account, Ask, Forge};
use ide_process::Supervisor;
use ide_server::Hub;
use ide_session::accounts::{Chosen, Harness};
use ide_thread::ThreadId;
use ide_wire::Content;
use serde::de::DeserializeOwned;

/// How long capturing the login shell's environment may take before the server's own environment is used.
const CAPTURE: Duration = Duration::from_secs(10);
/// How often a wait for the environment looks again.
const POLL: Duration = Duration::from_millis(50);

pub(super) struct ServerServices {
    hub: Weak<Hub>,
    login: Arc<OnceLock<&'static [(String, String)]>>,
    git: OnceLock<ide_git::Git>,
    network: Arc<ide_ci::Network>,
    /// The last answers of a Mac client, by question, for while none answers.
    kept: Arc<Mutex<Vec<(String, Content)>>>,
}

impl ServerServices {
    /// The services of `hub`'s factory; the login shell's environment is captured on a thread of its own.
    pub(super) fn new(hub: &Arc<Hub>) -> ServerServices {
        let login = Arc::new(OnceLock::new());
        let filled = Arc::clone(&login);
        let started = ide_ui_common::util::spawn("factory-environment", move || {
            let home = ide_core::paths::home();
            let shell = ide_core::shell_env::user_shell();
            let captured = ide_process::shell_env::capture(Supervisor::global(), &shell, &home, CAPTURE)
                .unwrap_or_else(|_| std::env::vars().collect());
            // Captured once for the server's life, as the app's own environment is.
            let _ = filled.set(&*Box::leak(captured.into_boxed_slice()));
        });
        if let Err(why) = started {
            ide_core::diag::report("factory", format!("cannot capture the login environment: {}", why.0));
        }
        ServerServices {
            hub: Arc::downgrade(hub),
            login,
            git: OnceLock::new(),
            network: Arc::new(ide_ci::Network::new()),
            kept: Arc::default(),
        }
    }

    /// The answer of a Mac client to `ask`; on the main thread, which must not wait for a client, the last answer
    /// while a fresh one is asked for behind it.
    fn ask<T: DeserializeOwned>(&self, ask: &Ask) -> Option<T> {
        let key = serde_json::to_string(ask)
            .inspect_err(|error| ide_core::diag::report("writing a question of the factory", error))
            .ok()?;
        let answer = if objc2::MainThreadMarker::new().is_some() {
            self.ask_behind(ask, &key);
            self.last(&key)
        } else {
            self.ask_now(ask, &key).or_else(|| self.last(&key))
        }?;
        answer
            .read()
            .inspect_err(|error| ide_core::diag::report("reading a Mac client's answer to the factory", error))
            .ok()
    }

    /// The account of `harness` where no Mac client answered: none where `settings`, those of this Mac, choose none,
    /// and an error for a chosen one, whose key only a client reads.
    fn account_unasked(settings: &Settings, harness: Harness) -> Result<Option<Chosen>, Explained> {
        if settings.get(&ide_accounts::ENABLED) && !ide_accounts::active(settings, harness).is_own() {
            return Err(no_account());
        }
        Ok(None)
    }

    fn last(&self, key: &str) -> Option<Content> {
        let kept = self.kept.lock_ignoring_poison();
        kept.iter()
            .find(|(asked, _)| asked == key)
            .map(|(_, answer)| answer.clone())
    }

    fn ask_now(&self, ask: &Ask, key: &str) -> Option<Content> {
        let answer = self.hub.upgrade()?.ask_factory(ask)?;
        keep(&self.kept, key, &answer);
        Some(answer)
    }

    fn ask_behind(&self, ask: &Ask, key: &str) {
        let (hub, kept) = (self.hub.clone(), Arc::clone(&self.kept));
        let (ask, key) = (ask.clone(), key.to_string());
        let started = ide_ui_common::util::spawn("factory-ask", move || {
            if let Some(answer) = hub.upgrade().and_then(|hub| hub.ask_factory(&ask)) {
                keep(&kept, &key, &answer);
            }
        });
        if let Err(why) = started {
            ide_core::diag::report("factory", format!("cannot ask a client: {}", why.0));
        }
    }
}

fn keep(kept: &Mutex<Vec<(String, Content)>>, key: &str, answer: &Content) {
    let mut kept = kept.lock_ignoring_poison();
    kept.retain(|(asked, _)| asked != key);
    kept.push((key.to_string(), answer.clone()));
}

fn no_account() -> Explained {
    Explained(splat_i18n::t("Kein Mac-Client hat das gewählte Konto des Agenten geschickt.").into())
}

impl ide_leitstand::LoginHost for ServerServices {
    fn login(&self) -> Option<&'static [(String, String)]> {
        self.login.get().copied()
    }

    fn wait_login(&self, timeout: Duration) -> Option<&'static [(String, String)]> {
        let deadline = Instant::now() + timeout;
        while self.login.get().is_none() && Instant::now() < deadline {
            std::thread::sleep(POLL);
        }
        self.login()
    }

    fn git(&self) -> Option<ide_git::Git> {
        if let Some(git) = self.git.get() {
            return Some(git.clone());
        }
        let login = self.login()?;
        Some(
            self.git
                .get_or_init(|| ide_git::Git::new(Supervisor::global(), login.to_vec()))
                .clone(),
        )
    }

    fn agent_account(&self, harness: Harness) -> Result<Option<Chosen>, Explained> {
        match self.ask::<Option<Account>>(&Ask::Account(harness.id().to_string())) {
            Some(Some(account)) => account.chosen(harness).map(Some).ok_or_else(no_account),
            Some(None) => Ok(None),
            None => ServerServices::account_unasked(&Settings::load_user(), harness),
        }
    }

    fn limit_reached(&self, limit: &ide_leitstand::wire::AccountLimit) -> Option<String> {
        // An answer of before says nothing of this limit.
        let answer = self.hub.upgrade()?.ask_factory(&Ask::Limit(limit.clone()))?;
        answer.read::<Option<String>>().ok().flatten()
    }
}

impl ide_leitstand::TrustHost for ServerServices {
    fn is_trusted(&self, root: &Path) -> bool {
        // The client writes the trust file, the server only reads it.
        ide_project::TrustStore::open().is_trusted(root)
    }
}

impl ide_leitstand::ForgeHost for ServerServices {
    fn on_lane(&self, job: Box<dyn FnOnce() + Send>) -> bool {
        match ide_ui_common::util::spawn("factory-forge", job) {
            Ok(()) => true,
            Err(why) => {
                ide_core::diag::report("factory", format!("cannot reach the forge: {}", why.0));
                false
            }
        }
    }

    fn client(&self, root: &Path) -> Result<ide_ci::Client, ide_ci::Error> {
        self.remote_client(root).map(|(_, client)| client)
    }

    fn remote_client(&self, root: &Path) -> Result<(String, ide_ci::Client), ide_ci::Error> {
        let forge = self
            .ask::<Option<Forge>>(&Ask::Forge(root.to_path_buf()))
            .flatten()
            .ok_or_else(|| ide_ci::Error::NotFound {
                what: "a Mac client that names the remote and its token".into(),
            })?;
        let network: Arc<dyn ide_ci::Transport> = self.network.clone();
        let client = ide_ci::Client::new(forge.forge(), forge.token.clone(), network);
        Ok((forge.remote, client))
    }

    fn access(&self, root: &Path) -> ForgeAccess {
        self.ask(&Ask::Access(root.to_path_buf())).unwrap_or_default()
    }

    fn default_branch(&self, root: &Path) -> Option<BranchName> {
        use ide_leitstand::LoginHost;
        ide_ui_ci::default_branch_with(&self.git()?, root).map(BranchName::new)
    }
}

impl ide_leitstand::LimitedHost for ServerServices {
    fn limited_turns(
        &self,
        order: ide_leitstand::LimitedOrder,
    ) -> Result<Arc<dyn ide_session::turns::Turns>, Explained> {
        let hub = self.hub.upgrade().ok_or_else(ide_leitstand::nowhere)?;
        ide_server::factory::Host::limited_turns(hub, order)
    }
}

impl ide_leitstand::OwnAgentHost for ServerServices {
    fn own_choice(&self) -> Option<(ModelChoice, Endpoint)> {
        self.ask::<Option<(ModelChoice, Endpoint)>>(&Ask::OwnChoice).flatten()
    }

    fn own_config(
        &self,
        thread: ThreadId,
        root: &Path,
        choice: &ModelChoice,
        diagnostics: Arc<dyn Diagnostics>,
    ) -> Result<Config, Explained> {
        let ask = Ask::OwnConfig {
            thread,
            root: root.to_path_buf(),
            choice: choice.clone(),
        };
        let portable = self
            .ask::<Option<ide_agent::portable::PortableConfig>>(&ask)
            .flatten()
            .ok_or_else(|| {
                Explained(splat_i18n::t("Kein Mac-Client hat die Einstellungen des eigenen Agenten geschickt.").into())
            })?;
        portable
            .into_config(
                Supervisor::global().clone(),
                Arc::new(ide_agent::words::Words),
                Some(diagnostics),
                None,
            )
            .map_err(|error| Explained::of(&error))
    }
}

#[cfg(test)]
mod tests {
    use ide_leitstand::{ForgeHost, LoginHost, OwnAgentHost};

    use super::*;

    /// Services whose hub is gone, so only the answers kept from a Mac client count.
    fn services() -> ServerServices {
        ServerServices {
            hub: Weak::new(),
            login: Arc::new(OnceLock::new()),
            git: OnceLock::new(),
            network: Arc::new(ide_ci::Network::new()),
            kept: Arc::default(),
        }
    }

    fn kept_answer(services: &ServerServices, ask: &Ask, answer: &impl serde::Serialize) {
        let key = serde_json::to_string(ask).unwrap();
        keep(&services.kept, &key, &Content::of(answer).unwrap());
    }

    #[test]
    fn a_new_answer_replaces_the_one_kept_for_the_same_question() {
        let services = services();
        let [one, two, three] = [1, 2, 3].map(|answer| Content::of(&answer).unwrap());
        keep(&services.kept, "a", &one);
        keep(&services.kept, "b", &two);
        keep(&services.kept, "a", &three);
        assert_eq!(services.last("a"), Some(three));
        assert_eq!(services.last("b"), Some(two));
        assert_eq!(services.last("c"), None);
        assert_eq!(services.kept.lock_ignoring_poison().len(), 2);
    }

    #[test]
    fn without_a_client_the_last_answer_stands() {
        let services = services();
        assert_eq!(
            services.access(Path::new("/w")),
            ForgeAccess::Unknown,
            "nothing asked yet"
        );
        kept_answer(&services, &Ask::Access("/w".into()), &ForgeAccess::Ready);
        assert_eq!(services.access(Path::new("/w")), ForgeAccess::Ready);
        assert_eq!(
            services.access(Path::new("/other")),
            ForgeAccess::Unknown,
            "an answer is kept for its own folder"
        );
    }

    #[test]
    fn the_agent_account_comes_from_the_mac_client() {
        let services = services();
        let account = Account {
            account: ide_session::accounts::Account::own("Mine", Harness::Claude).to_json(),
            accounts: "/accounts".into(),
            key: None,
        };
        kept_answer(
            &services,
            &Ask::Account(Harness::Claude.id().to_string()),
            &Some(account),
        );
        let chosen = services.agent_account(Harness::Claude).unwrap().unwrap();
        assert_eq!(chosen.account.name, "Mine");
        assert_eq!(chosen.accounts, Path::new("/accounts"));
        kept_answer(
            &services,
            &Ask::Account(Harness::Codex.id().to_string()),
            &None::<Account>,
        );
        assert!(
            matches!(services.agent_account(Harness::Codex), Ok(None)),
            "another agent's account is asked for itself"
        );
    }

    #[test]
    fn without_an_answer_only_an_order_on_a_chosen_account_waits_for_a_client() {
        let folder = ide_core::testing::Scratch::new("factory-accounts");
        let mut settings = Settings::load(folder.path().join("settings.json"));
        let unasked = |settings: &Settings| ServerServices::account_unasked(settings, Harness::Claude);
        assert!(matches!(unasked(&settings), Ok(None)), "the agent's own login");
        let kept = ide_secrets::Memory::default();
        let added = ide_accounts::add(
            &mut settings,
            &kept,
            Harness::Claude,
            "Work",
            ide_session::accounts::Kind::Login,
            None,
        )
        .unwrap();
        ide_accounts::activate(&mut settings, Harness::Claude, &added.id).unwrap();
        settings.set(&ide_accounts::ENABLED, &false).unwrap();
        assert!(matches!(unasked(&settings), Ok(None)), "accounts are switched off");
        settings.set(&ide_accounts::ENABLED, &true).unwrap();
        assert!(unasked(&settings).is_err());
    }

    #[test]
    fn the_forge_client_needs_a_mac_client_that_named_the_remote_and_its_token() {
        let services = services();
        assert!(matches!(
            services.client(Path::new("/w")),
            Err(ide_ci::Error::NotFound { .. })
        ));
        let forge = ide_ci::Forge {
            kind: ide_ci::Kind::GitLab,
            host: "gitlab.example.com".into(),
            web: "https://gitlab.example.com/team/app".into(),
            api: "https://gitlab.example.com/api/v4".into(),
            project: "team/app".into(),
        };
        let answer = Some(Forge::of("origin".into(), &forge, Some("t0k".into())));
        kept_answer(&services, &Ask::Forge("/w".into()), &answer);
        let (remote, client) = services.remote_client(Path::new("/w")).unwrap();
        assert_eq!(remote, "origin");
        assert_eq!(client.forge(), &forge);
        assert_eq!(client.token(), Some("t0k"));
        assert!(services.client(Path::new("/w")).is_ok());
    }

    #[test]
    fn the_own_agent_waits_for_a_mac_client() {
        let services = services();
        assert!(services.own_choice().is_none());
        let config = services.own_config(
            ThreadId::new(),
            Path::new("/w"),
            &ModelChoice {
                endpoint: "local".into(),
                model: "m".into(),
            },
            Arc::new(Nothing),
        );
        assert!(config.is_err());
    }

    #[test]
    fn git_runs_once_the_login_environment_is_there() {
        let services = services();
        assert!(services.login().is_none());
        assert!(services.wait_login(Duration::ZERO).is_none());
        assert!(services.git().is_none(), "git waits for the login shell's PATH");
        let env: &'static [(String, String)] =
            Box::leak(vec![("PATH".to_string(), "/usr/bin".to_string())].into_boxed_slice());
        let _ = services.login.set(env);
        assert_eq!(services.wait_login(Duration::from_secs(1)), Some(env));
        assert!(services.git().is_some());
        assert!(services.git().is_some(), "the second look takes the kept one");
    }

    #[test]
    fn the_default_branch_is_read_without_the_hosts_only_the_app_installs() {
        let scratch = ide_core::testing::scratch("server-default-branch");
        let services = services();
        let env = [("PATH", "/usr/bin:/bin"), ("GIT_CONFIG_GLOBAL", "/dev/null")]
            .map(|(name, value)| (name.to_string(), value.to_string()));
        let _ = services.login.set(Box::leak(Box::new(env)));
        let git = |args: &str| {
            let done = std::process::Command::new("/usr/bin/git")
                .args(args.split(' '))
                .current_dir(&*scratch)
                .status()
                .unwrap();
            assert!(done.success(), "{args}");
        };
        git("init --quiet");
        assert_eq!(services.default_branch(&scratch), None, "no remote");
        git("remote add origin https://github.com/acme/origin.git");
        git("symbolic-ref refs/remotes/origin/HEAD refs/remotes/origin/trunk");
        assert_eq!(
            services.default_branch(&scratch),
            Some(BranchName::new("trunk".to_string()))
        );
    }

    #[test]
    fn forge_work_runs_on_a_lane_of_its_own() {
        let services = services();
        let (tell, heard) = std::sync::mpsc::channel();
        assert!(services.on_lane(Box::new(move || {
            let _ = tell.send(());
        })));
        assert!(heard.recv_timeout(Duration::from_secs(5)).is_ok());
    }

    struct Nothing;

    impl Diagnostics for Nothing {
        fn diagnostics(&self, _path: Option<&Path>) -> Option<Vec<ide_agent::Diagnostic>> {
            None
        }
    }
}
