//! The test services of a gate command (E492): one container each, started before the command, reached at a port of the
//! loopback address Docker chooses, and removed after it. They run beside the gate sandbox, so the workflow file names an
//! image and never a command or a folder of this host. Containers a crash left are known by their labels and removed
//! by the next run of the app. Everything here blocks.

use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ide_core::Cancel;
use ide_core::explain::Explained;
use ide_factory::workflow::{GateSandbox, TestService};
use ide_process::Supervisor;
use ide_process::gate::{Gate, Limits, Outcome};
use splat_i18n::{t, tf};

use super::gates::Job;

/// How long a started container has until its service takes work.
const READY: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_millis(250);
/// How long removing or listing containers may take.
const UPKEEP: Duration = Duration::from_secs(30);

/// The label with the process that started the container.
fn owner_label() -> String {
    format!("{}.test-service.owner", ide_product::BUNDLE_ID)
}

/// The label with the host of that process, as a Docker context may lead to a daemon several hosts share.
fn host_label() -> String {
    format!("{}.test-service.host", ide_product::BUNDLE_ID)
}

/// How far two reads of one process's start may differ, in microseconds, as Linux tells it from the time of the boot.
const DRIFT: u64 = 2_000_000;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// The environment of the docker command: an order's, with what says which daemon the user works with.
pub(super) fn docker_env(login: &[(String, String)]) -> Vec<(String, String)> {
    ide_process::order_env::for_orders(login, &["DOCKER_HOST", "DOCKER_CONTEXT", "DOCKER_CONFIG"])
}

struct Docker {
    program: PathBuf,
    env: Vec<(String, String)>,
    label: String,
}

impl Docker {
    fn find(env: &[(String, String)], label: &str) -> Option<Docker> {
        let program = ide_process::tool::which("docker", ide_process::tool::var(env, "PATH"))?;
        Some(Docker {
            program,
            env: env.to_vec(),
            label: label.to_string(),
        })
    }

    fn call(&self, args: &[&str], deadline: Duration, cancel: Option<&Cancel>) -> Result<Outcome, Explained> {
        let gate = Gate {
            supervisor: Supervisor::global(),
            env: &self.env,
            sandbox: None,
            limits: Limits {
                deadline,
                ..Limits::default()
            },
            cancel,
        };
        gate.run(&self.program, args, Path::new("/"), &self.label)
            .map_err(|error| Explained(error.to_string()))
    }

    /// What `args` printed, or what Docker says went wrong.
    fn ask(&self, args: &[&str], deadline: Duration, cancel: Option<&Cancel>) -> Result<String, Explained> {
        let outcome = self.call(args, deadline, cancel)?;
        if outcome.passed() {
            Ok(outcome.stdout.trim().to_string())
        } else {
            Err(Explained(super::gates::excerpt(outcome.stderr.trim())))
        }
    }
}

/// The running services of one command; dropping them removes their containers.
#[derive(Default)]
pub(super) struct Running {
    docker: Option<Docker>,
    containers: Vec<String>,
    ports: Vec<(String, u16)>,
}

impl Running {
    pub(super) fn ports(&self) -> Vec<u16> {
        self.ports.iter().map(|(_, port)| *port).collect()
    }

    /// The variables that give the command each service's port.
    pub(super) fn variables(&self) -> Vec<(String, String)> {
        let variables = self.ports.iter();
        variables.map(|(name, port)| (name.clone(), port.to_string())).collect()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(docker) = &self.docker {
            remove(docker, &self.containers);
        }
    }
}

fn remove(docker: &Docker, containers: &[String]) {
    if containers.is_empty() {
        return;
    }
    let mut args = vec!["rm", "--force", "--volumes"];
    args.extend(containers.iter().map(String::as_str));
    for attempt in 1..=2 {
        // Never put raw daemon output into the diagnostic log.
        if docker.ask(&args, UPKEEP, None).is_ok() {
            return;
        }
        ide_core::diag::report(
            "removing test services",
            format!("Docker removal attempt {attempt} failed for {containers:?}"),
        );
    }
}

/// Starts the services of `job` and waits until they take work, until `deadline` at most; or why not, in the user's
/// words.
pub(super) fn start(job: &Job, deadline: Instant) -> Result<Running, Explained> {
    let mut running = Running::default();
    if job.run.services.is_empty() {
        return Ok(running);
    }
    if cfg!(target_os = "linux") && job.run.sandbox != GateSandbox::Off && job.run.network.is_empty() {
        return Err(Explained(
            t("Unter Linux erreichen Prüfbefehle ihre Testdienste nur mit Netz (gates.network).").into(),
        ));
    }
    let Some(docker) = Docker::find(&job.docker, &job.label) else {
        return Err(Explained(t("Die Testdienste brauchen Docker, das hier fehlt.").into()));
    };
    let docker = running.docker.insert(docker);
    for service in &job.run.services {
        let failed = |why: Explained| {
            Explained(tf(
                "Der Testdienst „{}“ ist nicht gestartet: {}",
                &[&service.name, &super::gates::service_error(why.0, job)],
            ))
        };
        // Known before Docker answers, so a start that is stopped halfway is removed too.
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("test-service-{}-{number}", me());
        running.containers.push(name.clone());
        let args = run_args(service, &name);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        docker.ask(&args, left(deadline), Some(&job.cancel)).map_err(failed)?;
        let port = published(docker, service, &name, job).map_err(failed)?;
        wait_ready(docker, service, &name, port, deadline, &job.cancel).map_err(failed)?;
        running.ports.push((service.variable.clone(), port));
    }
    Ok(running)
}

fn left(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
}

fn run_args(service: &TestService, name: &str) -> Vec<String> {
    let mut args: Vec<String> = ["run", "--detach", "--name", name].map(String::from).to_vec();
    for (label, value) in [(owner_label(), me()), (host_label(), ide_core::system::host_name())] {
        args.extend(["--label".to_string(), format!("{label}={value}")]);
    }
    args.extend(["--publish".to_string(), format!("127.0.0.1::{}", service.port)]);
    for (name, value) in &service.env {
        args.extend(["--env".to_string(), format!("{name}={value}")]);
    }
    args.push(service.image.clone());
    args
}

/// The port of the loopback address Docker chose for `service`.
fn published(docker: &Docker, service: &TestService, name: &str, job: &Job) -> Result<u16, Explained> {
    let said = docker.ask(
        &["port", name, &format!("{}/tcp", service.port)],
        UPKEEP,
        Some(&job.cancel),
    )?;
    port_of(&said).ok_or(Explained(said))
}

fn port_of(said: &str) -> Option<u16> {
    said.lines().next()?.rsplit(':').next()?.trim().parse().ok()
}

fn wait_ready(
    docker: &Docker,
    service: &TestService,
    name: &str,
    port: u16,
    deadline: Instant,
    cancel: &Cancel,
) -> Result<(), Explained> {
    let until = deadline.min(Instant::now() + READY);
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    loop {
        let answers = |ready: &String| {
            docker
                .call(&["exec", name, "sh", "-c", ready], left(until), Some(cancel))
                .is_ok_and(|outcome| outcome.passed())
        };
        if service.ready.as_ref().is_none_or(answers) && TcpStream::connect_timeout(&address, LOOK).is_ok() {
            return Ok(());
        }
        let state = docker.ask(
            &["inspect", "--format", "{{.State.Running}}", name],
            UPKEEP,
            Some(cancel),
        )?;
        if state != "true" || Instant::now() >= until || cancel.is_cancelled() {
            let log = docker.call(&["logs", "--tail", "30", name], UPKEEP, Some(cancel))?;
            return Err(Explained(format!("{}{}", log.stdout, log.stderr).trim().to_string()));
        }
        std::thread::sleep(LOOK);
    }
}

/// This process, as its containers' label names it.
fn me() -> String {
    let pid = std::process::id();
    format!("{pid}-{}", ide_core::system::start_time(pid).unwrap_or_default())
}

/// Whether the process a label names is gone.
fn gone(owner: &str) -> bool {
    let Some((pid, started)) = owner.split_once('-') else {
        return false;
    };
    let (Ok(pid), Ok(started)) = (pid.parse::<u32>(), started.parse::<u64>()) else {
        return false;
    };
    ide_core::system::start_time(pid).is_none_or(|now| now.abs_diff(started) >= DRIFT)
}

/// Removes, on a thread of its own, the containers of apps on this host that are gone.
pub(super) fn sweep_soon(services: Arc<dyn crate::Services>) {
    let started = crate::spawn("test-services", move || {
        let env = docker_env(&super::effects::login(&*services));
        if let Some(docker) = Docker::find(&env, "docker") {
            sweep(&docker);
        }
    });
    if let Err(why) = started {
        ide_core::diag::report("removing left test services", why);
    }
}

fn sweep(docker: &Docker) {
    let filter = format!("label={}={}", host_label(), ide_core::system::host_name());
    let format = format!("{{{{.ID}}}} {{{{.Label \"{}\"}}}}", owner_label());
    // Docker that is not running has nothing to remove either.
    let Ok(listed) = docker.ask(&["ps", "--all", "--filter", &filter, "--format", &format], UPKEEP, None) else {
        return;
    };
    remove(docker, &left_over(&listed));
}

/// The containers of `listed`, lines of an id and its owner, whose owner is gone.
fn left_over(listed: &str) -> Vec<String> {
    let lines = listed.lines().filter_map(|line| line.split_once(' '));
    lines
        .filter(|(_, owner)| gone(owner))
        .map(|(id, _)| id.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn postgres() -> TestService {
        TestService {
            name: "postgres".into(),
            image: "postgres:17.12-alpine".into(),
            port: 5432,
            variable: "DB_PORT".into(),
            env: [("POSTGRES_PASSWORD".to_string(), "test".to_string())].into(),
            ready: Some("pg_isready -h 127.0.0.1".into()),
        }
    }

    #[test]
    fn a_service_is_published_on_the_loopback_address_only() {
        let args = run_args(&postgres(), "x").join(" ");
        assert!(args.contains("--publish 127.0.0.1::5432"), "{args}");
        assert!(
            args.ends_with("--env POSTGRES_PASSWORD=test postgres:17.12-alpine"),
            "{args}"
        );
        assert!(!args.contains("--volume") && !args.contains("--privileged"), "{args}");
        assert_eq!(port_of("127.0.0.1:55001\n"), Some(55001));
        assert_eq!(port_of(""), None);
    }

    #[test]
    fn a_failed_removal_is_retried_even_when_the_process_started() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = ide_core::testing::scratch("docker-retry");
        let program = scratch.join("docker");
        let attempts = scratch.join("attempts");
        std::fs::write(
            &program,
            r#"#!/bin/sh
echo "$*" >> "$ATTEMPTS"
exit 1
"#,
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let docker = Docker {
            program,
            env: vec![("ATTEMPTS".into(), attempts.to_string_lossy().into_owned())],
            label: "cleanup".into(),
        };
        remove(&docker, &["example".into()]);
        assert_eq!(
            std::fs::read_to_string(attempts).unwrap(),
            "rm --force --volumes example\n".repeat(2)
        );
    }

    /// A gate in `scratch`, which is no repository.
    fn job(scratch: &std::path::Path, run: ide_factory::effect::SandboxRun, login: &[(String, String)]) -> Job {
        Job {
            run,
            worktree: scratch.to_path_buf(),
            folder: scratch.join("run"),
            images: None,
            common_dir: None,
            dependencies: Vec::new(),
            links: Vec::new(),
            env: ide_process::order_env::for_orders(login, &[]),
            docker: docker_env(login),
            rules: ide_git::FrozenRules::default(),
            label: "gate".into(),
            cancel: Cancel::new(),
        }
    }

    #[test]
    fn a_service_error_cannot_show_credentials_without_a_scanner() {
        let scratch = ide_core::testing::scratch("docker-logs");
        let mut run = ide_factory::workflow::rules::Rules::default().gate_run("true");
        run.services = vec![postgres()];
        let mut job = job(&scratch, run, &[]);
        job.env = vec![("PATH".into(), scratch.to_string_lossy().into_owned())];
        let message = crate::gates::service_error("password=test, token=private-value".into(), &job);
        assert!(!message.contains("private-value") && !message.contains("password=test"));
    }

    #[test]
    fn only_containers_of_apps_that_are_gone_are_left_over() {
        let listed = format!("a1 {}\nb2 999999999-5\nc3 \nd4 nobody\n", me());
        assert_eq!(left_over(&listed), ["b2"]);
    }

    /// Needs Docker with the image: `cargo test -p ide-leitstand -- --ignored database`.
    #[test]
    #[ignore = "starts a Docker container"]
    fn a_strict_gate_reaches_its_database_which_goes_with_it() {
        let scratch = ide_core::testing::scratch("test-services");
        let login: Vec<(String, String)> = std::env::vars().collect();
        let rules = ide_factory::workflow::rules::Rules::default();
        let connect = "/usr/bin/perl -MIO::Socket::INET -e 'IO::Socket::INET->new(PeerAddr => \"127.0.0.1\", \
                       PeerPort => $ENV{DB_PORT}) or exit 4' && echo port=$DB_PORT";
        let mut run = rules.gate_run(connect);
        run.services = vec![postgres()];
        let job = job(&scratch, run, &login);
        let outcome = crate::gates::run(&job, None).unwrap();
        assert_eq!(outcome.exit, Some(0), "{}", outcome.excerpt);
        assert!(outcome.excerpt.contains("port="), "{}", outcome.excerpt);
        let docker = Docker::find(&job.docker, "test").unwrap();
        let filter = format!("label={}={}", owner_label(), me());
        let left = docker.ask(&["ps", "--all", "--quiet", "--filter", &filter], UPKEEP, None);
        assert_eq!(left, Ok(String::new()));
    }
}
