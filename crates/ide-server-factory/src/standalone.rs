//! The factory of a server without the Mac's server app, as the Linux server (E301, E303): it starts only where the
//! sandbox its agents and gates run in works on this machine; otherwise the iPhone hears why when it starts an order.

use std::ffi::OsStr;
use std::process::Stdio;
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::Duration;

use ide_agent_host::notify::{Notice, Notifier};
use ide_core::LockIgnoringPoison;
use ide_leitstand::{MainBound, MainThread};
use ide_process::{Ending, Kind, Supervisor};
use splat_i18n::t;

use super::host_services::HostServices;
use super::runtime::{self, ServerFactory};
use crate::Host;

/// How long the sandbox's trial run may take.
const PROBE: Duration = Duration::from_secs(10);
/// How long the orders may take to stop as the server ends.
const QUIT: Duration = Duration::from_secs(30);

/// The started factory, which only the main thread reaches.
type Running = Arc<MainBound<Rc<ServerFactory>>>;

/// The factory once it started, kept for as long as the server serves.
#[derive(Default)]
pub struct Kept(Arc<Mutex<Option<Running>>>);

/// Starts the factory of `hub` once the login shell's environment is known and the sandbox ran a trial command.
pub fn start<H: Host>(hub: &Arc<H>) -> Kept {
    let kept = Kept::default();
    hub.factory_starts();
    let (slot, hub) = (Arc::clone(&kept.0), Arc::clone(hub) as Arc<dyn Host>);
    let started = std::thread::Builder::new().name("factory-start".into()).spawn(move || {
        let env = hub.login_environment();
        match sandbox(&env) {
            Ok(()) => ide_core::main_thread::main_soon(move || run(&hub, &slot)),
            Err(why) => {
                ide_core::diag::report("factory", format!("stays off: {why}"));
                hub.factory_off(why);
            }
        }
    });
    if let Err(why) = started {
        ide_core::diag::report("factory", format!("cannot start: {why}"));
    }
    kept
}

fn run(hub: &Arc<dyn Host>, slot: &Mutex<Option<Running>>) {
    let Some(mtm) = MainThread::new() else { return };
    let services = Arc::new(HostServices::new(hub));
    let notifier = Arc::new(ViaHub(Arc::downgrade(hub)));
    let factory = runtime::start_with(Arc::clone(hub), notifier, services, None, mtm);
    *slot.lock_ignoring_poison() = Some(Arc::new(MainBound::new(factory, mtm)));
}

impl Kept {
    /// Stops the orders' work and writes their logs, as the server ends.
    pub fn quit(&self) {
        let Some(factory) = self.0.lock_ignoring_poison().take() else {
            return;
        };
        let (done, stopped) = mpsc::channel();
        ide_core::main_thread::main_soon(move || {
            if let Some(mtm) = MainThread::new() {
                factory.get(mtm).quit();
            }
            // Nobody listens any more once the wait below ran out.
            let _ = done.send(());
        });
        if stopped.recv_timeout(QUIT).is_err() {
            ide_core::diag::report("stopping the orders as the server ends", "they did not stop in time");
        }
    }
}

/// Whether the sandbox runs a trial command with the login shell's environment `env`; why not, in the user's words.
fn sandbox(env: &[(String, String)]) -> Result<(), &'static str> {
    let path = ide_process::tool::var(env, "PATH").map(OsStr::new);
    let Some(launcher) = ide_process::sandbox::launcher(path) else {
        return Err(t(
            "Die Software Factory braucht auf dem Server bubblewrap (bwrap); installiere es und starte den Server neu.",
        ));
    };
    let refused = t("Die Sandbox (bwrap) läuft auf diesem Server nicht, daher bleibt die Software Factory aus.");
    let failed = |why: String| {
        ide_core::diag::report("trying the sandbox", why);
        refused
    };
    let mut probe = ide_process::sandbox::probe(&launcher).map_err(|error| failed(error.to_string()))?;
    probe
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let supervisor = Supervisor::global();
    let spawned = supervisor
        .spawn_awaited(probe, Kind::Tool, "bwrap")
        .map_err(|error| failed(error.to_string()))?;
    match supervisor.wait(spawned.id, PROBE) {
        Some(Ending::Code(0)) => Ok(()),
        ending => Err(failed(format!("the trial command ended with {ending:?}"))),
    }
}

/// Posts the factory's notices as the server's sessions post theirs.
struct ViaHub(Weak<dyn Host>);

impl Notifier for ViaHub {
    fn post(&self, notice: &Notice) {
        if let Some(hub) = self.0.upgrade() {
            hub.post_notice(notice);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn without_a_sandbox_on_the_path_the_factory_says_what_it_needs() {
        if std::path::Path::new(ide_process::sandbox::BWRAP).exists() {
            return;
        }
        let env = vec![("PATH".to_owned(), "/nowhere".to_owned())];
        assert!(sandbox(&env).unwrap_err().contains("bwrap"));
    }

    #[test]
    fn a_factory_that_never_started_has_nothing_to_stop() {
        Kept::default().quit();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_sandbox_runs_its_trial_command_on_a_mac_whatever_the_path() {
        assert_eq!(sandbox(&[]), Ok(()));
        let env = vec![("PATH".to_owned(), "/nowhere".to_owned())];
        assert_eq!(sandbox(&env), Ok(()), "sandbox-exec has a fixed place");
    }

    #[test]
    fn the_factory_starts_only_on_the_main_thread_and_otherwise_the_hub_hears_why() {
        let hub = crate::fake::Hub::with_mac(false);
        let kept = start(&hub);
        // Unit tests never run the main queue, so the factory is not started here and quitting returns at once.
        kept.quit();
        assert!(kept.0.lock_ignoring_poison().is_none());
        if let Err(why) = sandbox(&hub.login_environment()) {
            let heard = ide_core::testing::eventually_ok(Duration::from_secs(10), || {
                (*hub.off.lock_ignoring_poison()).ok_or("the factory is not said to be off yet")
            });
            assert_eq!(heard, why);
        }
    }

    #[test]
    fn the_factorys_notices_go_out_as_the_servers_sessions_do_while_the_hub_lives() {
        let hub = crate::fake::Hub::with_mac(false);
        let posted = Arc::clone(&hub.notices);
        let host: Arc<dyn Host> = hub;
        let via = ViaHub(Arc::downgrade(&host));
        let notice = Notice::finished("order-1", "CSV export", "Claude");
        via.post(&notice);
        assert_eq!(*posted.lock_ignoring_poison(), std::slice::from_ref(&notice));
        drop(host);
        via.post(&notice);
        assert_eq!(posted.lock_ignoring_poison().len(), 1, "a gone hub posts nothing");
    }
}
