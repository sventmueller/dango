//! Installing an agent on the user's word (E5): where the app keeps its agents, the ACP registry as
//! the user last fetched it, what the question before an installation says and what a refused or failed one says.
//! Nothing here reaches the network unless the user asked for it (E16).

use std::path::Path;
use std::sync::Arc;

use ide_acp::install::{InstallError, Progress as Step, Refusal, Source};
use ide_acp::register::FetchError;
use ide_acp::{Installer, Installs, Register};
use ide_net::Net;
use ide_process::Supervisor;
use splat_i18n::{t, tf};

use crate::agents::AcpAgent;
pub use crate::installs::{cached_register, installs};

/// The network installations and the registry go through; in the self-test its stand-in, which never leaves the Mac.
fn net() -> Arc<dyn Net> {
    #[cfg(feature = "selftest")]
    {
        crate::stand_in::test_net()
    }
    #[cfg(not(feature = "selftest"))]
    {
        Arc::new(ide_net::Http::new("agent register"))
    }
}

/// Fetches the registry and keeps it, on the user's request; the number of its entries or what went wrong. This
/// reaches the network, so it runs off the main thread.
pub fn fetch_register() -> Result<usize, FetchError> {
    Register::fetch(&*net()).map(|r| r.entries.len())
}

/// What installing an agent would do, shown to the user before it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan(Box<ide_acp::Plan>);

impl From<ide_acp::Plan> for Plan {
    fn from(plan: ide_acp::Plan) -> Plan {
        Plan(Box::new(plan))
    }
}

impl Plan {
    /// The version it installs.
    pub fn version(&self) -> &str {
        &self.0.version
    }

    /// What installing it would download, for the question before it.
    pub fn describe(&self) -> String {
        let plan = &self.0;
        let source = match &plan.source {
            Source::Archive { url, .. } => tf("Archiv von {}", &[url]),
            Source::Npm { package, version, .. } => tf("npm-Paket {}", &[&format!("{package}@{version}")]),
            Source::Uv { package, version, .. } => tf("Python-Paket {} über uv", &[&format!("{package}=={version}")]),
        };
        let mut lines = vec![
            tf("Version {}", &[&plan.version]),
            source,
            tf(
                "Ziel: {}",
                &[&Installs::default_root().join(&plan.id).display().to_string()],
            ),
        ];
        if !plan.verified {
            lines.push(t("Diese Version wurde mit dieser App nicht erprobt.").to_string());
        }
        if !plan.checksum {
            lines.push(t("Das Register nennt keine Prüfsumme; der Download wird nicht geprüft.").to_string());
        }
        lines.join("\n")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Checking,
    /// Downloading; the bytes so far.
    Downloading(u64),
    Unpacking,
    /// npm or uv installs the package.
    Installing,
}

impl From<Step> for Progress {
    fn from(step: Step) -> Progress {
        match step {
            Step::Checking => Progress::Checking,
            Step::Downloading(count) => Progress::Downloading(count),
            Step::Unpacking => Progress::Unpacking,
            Step::Installing => Progress::Installing,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub version: String,
}

/// How long an installation waits for the login shell's environment.
#[cfg(not(feature = "selftest"))]
const ENVIRONMENT: std::time::Duration = std::time::Duration::from_secs(15);

/// The environment an installation's helpers run with: the login shell's from `environment`, whose PATH finds npm,
/// node and uv; in the self-test only the system's folders, where none of them is, so that no package manager reaches
/// the network.
fn helper_env(environment: crate::Environment) -> Vec<(String, String)> {
    #[cfg(feature = "selftest")]
    {
        let _ = environment;
        vec![("PATH".to_string(), "/usr/bin:/bin".to_string())]
    }
    #[cfg(not(feature = "selftest"))]
    {
        environment(ENVIRONMENT)
    }
}

/// Installs `plan`, the user having agreed, with the login shell's environment from `environment`; `step` hears each
/// stage. This downloads and runs the helpers, so it runs off the main thread.
pub fn install(
    plan: Plan,
    environment: crate::Environment,
    step: &dyn Fn(Progress),
) -> Result<Installed, InstallError> {
    let installer = Installer::new(Supervisor::global(), helper_env(environment), installs(), net());
    installer
        .install(&plan.0, true, &|at: Step| step(at.into()))
        .map(|installed| Installed {
            version: installed.version,
        })
}

/// How `agent` starts with the login shell's environment `env` in the workspace `cwd`: its own command on the PATH
/// outside `cwd` (E22), else the version the app installed, or in the self-test the stand-in it set.
pub fn launch_of(agent: &AcpAgent, env: &[(String, String)], cwd: &Path, trusted: bool) -> Option<ide_acp::Launch> {
    let preset = ide_acp::register::preset(agent.id());
    #[cfg(feature = "selftest")]
    if let Some(test) = crate::stand_in::test_launch() {
        // The self-test's installs live in its own folder, so an entry it installed there may start.
        if test.is_none() && preset.is_none() && crate::stand_in::test_installs().is_some() {
            return ide_acp::Launch::installed(agent.id(), agent.name(), &installs(), env, cwd, trusted);
        }
        return test.map(|mut launch| {
            launch.agent = agent.id().to_string();
            launch.name = agent.name().to_string();
            launch.cwd = cwd.to_path_buf();
            launch.trusted = trusted;
            launch.untrusted = preset.map_or(ide_acp::Untrusted::Refused, |p| p.untrusted);
            launch
        });
    }
    let installs = installs();
    match preset {
        Some(preset) => ide_acp::Launch::of_preset(preset, &installs, env, cwd, trusted),
        None => ide_acp::Launch::installed(agent.id(), agent.name(), &installs, env, cwd, trusted),
    }
}

/// Whether an agent can run now, or what it takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// It starts from where it is.
    Ready,
    /// It can be installed as the plan says.
    Installable(Plan),
    /// It cannot be had, for this reason.
    Unavailable(String),
}

/// Whether `agent` runs with the login shell's environment `env` in `cwd`, or how it could.
pub fn availability(agent: &AcpAgent, env: &[(String, String)], cwd: &Path) -> Availability {
    if launch_of(agent, env, cwd, true).is_some() {
        return Availability::Ready;
    }
    if let Some(preset) = ide_acp::register::preset(agent.id()) {
        return Availability::Installable(ide_acp::Plan::of_preset(preset).into());
    }
    of_register(cached_register().map(|(register, _)| register).as_ref(), agent.id())
}

/// How the agent `id` that only the registry knows could be had, by the registry last fetched.
fn of_register(register: Option<&Register>, id: &str) -> Availability {
    match register.and_then(|r| r.entry(id)).map(ide_acp::Plan::of_entry) {
        Some(Ok(plan)) => Availability::Installable(plan.into()),
        Some(Err(refusal)) => Availability::Unavailable(refusal_text(&refusal)),
        None => Availability::Unavailable(t("Nicht im geladenen Register").to_string()),
    }
}

/// Why the register's entry is not installed.
pub fn refusal_text(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Unversioned(package) => tf(
            "{} nennt keine feste Version und wird deshalb nicht installiert",
            &[package],
        ),
        Refusal::Nothing { unknown } if unknown.is_empty() => t("Für diesen Mac gibt es keine Ausgabe").to_string(),
        Refusal::Nothing { unknown } => tf(
            "Nur als {} erhältlich, was hier nicht unterstützt wird",
            &[&unknown.join(", ")],
        ),
    }
}

#[cfg(test)]
mod tests {
    use ide_acp::install::Runtime;
    use ide_core::explain::Explain;

    use super::*;

    fn plan(source: Source, verified: bool, checksum: bool) -> Plan {
        Plan::from(ide_acp::Plan {
            id: "test-agent".into(),
            name: "Test".into(),
            version: "1.2.3".into(),
            source,
            verified,
            checksum,
            runtime: Runtime::None,
        })
    }

    #[test]
    fn the_question_before_installing_says_what_is_downloaded_and_what_is_not_checked() {
        let npm = Source::Npm {
            package: "@acme/agent".into(),
            version: "1.2.3".into(),
            integrity: None,
            bin: None,
            args: Vec::new(),
            env: Vec::new(),
        };
        let text = plan(npm, false, false).describe();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Version 1.2.3");
        assert_eq!(lines[1], "npm-Paket @acme/agent@1.2.3");
        assert!(
            lines[2].starts_with("Ziel: ") && lines[2].ends_with("test-agent"),
            "{}",
            lines[2]
        );
        assert_eq!(lines[3], "Diese Version wurde mit dieser App nicht erprobt.");
        assert_eq!(
            lines[4],
            "Das Register nennt keine Prüfsumme; der Download wird nicht geprüft."
        );
        let uv = Source::Uv {
            package: "acme".into(),
            version: "0.9".into(),
            args: Vec::new(),
            env: Vec::new(),
        };
        let text = plan(uv, true, true).describe();
        assert_eq!(
            text.lines().count(),
            3,
            "a verified, checked plan has no warnings: {text}"
        );
        assert!(text.contains("Python-Paket acme==0.9 über uv"));
    }

    #[test]
    fn an_agent_of_the_registry_is_named_as_there_and_offered_as_it_can_be_had() {
        let register = Register::parse(include_str!("../../ide-acp/tests/fixtures/registry.json")).unwrap();
        let name = |id: &str| register.entry(id).map(|e| AcpAgent::of_entry(e).name().to_string());
        assert_eq!(name("fast-agent").as_deref(), Some("fast-agent"));
        assert_eq!(name("unpinned-agent").as_deref(), Some("Unpinned"));
        let Availability::Installable(plan) = of_register(Some(&register), "fast-agent") else {
            panic!("the registry pins fast-agent's version");
        };
        assert!(plan.describe().contains("Python-Paket fast-agent-acp==0.10.1 über uv"));
        let unavailable = |register: Option<&Register>, id: &str| match of_register(register, id) {
            Availability::Unavailable(why) => why,
            other => panic!("{id}: {other:?}"),
        };
        assert!(
            unavailable(Some(&register), "unpinned-agent")
                .ends_with("nennt keine feste Version und wird deshalb nicht installiert")
        );
        assert_eq!(
            unavailable(Some(&register), "container-agent"),
            "Nur als docker erhältlich, was hier nicht unterstützt wird"
        );
        assert_eq!(unavailable(Some(&register), "nobody"), "Nicht im geladenen Register");
        assert_eq!(unavailable(None, "fast-agent"), "Nicht im geladenen Register");
    }

    #[test]
    fn refusals_and_failures_of_an_installation_are_worded() {
        assert_eq!(
            refusal_text(&Refusal::Unversioned("acme".into())),
            "acme nennt keine feste Version und wird deshalb nicht installiert"
        );
        assert_eq!(
            refusal_text(&Refusal::Nothing { unknown: Vec::new() }),
            "Für diesen Mac gibt es keine Ausgabe"
        );
        assert_eq!(
            refusal_text(&Refusal::Nothing {
                unknown: vec!["docker".into(), "brew".into()]
            }),
            "Nur als docker, brew erhältlich, was hier nicht unterstützt wird"
        );
        assert_eq!(
            InstallError::Runtime("Node", Some(20)).explain(),
            "Node 20 oder neuer wird gebraucht"
        );
        assert_eq!(
            InstallError::Checksum {
                expected: "a".into(),
                actual: "b".into()
            }
            .explain(),
            "Der Download stimmt nicht mit seiner Prüfsumme überein und wurde verworfen"
        );
    }

    #[test]
    fn each_stage_of_the_installer_keeps_its_bytes() {
        assert_eq!(Progress::from(Step::Downloading(7)), Progress::Downloading(7));
        assert_eq!(Progress::from(Step::Installing), Progress::Installing);
    }
}
