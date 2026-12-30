//! What the app does so that coding agents can use it (docs/phase-40.md). The server listens for them and carries out
//! what it can (`tools` in `ide-server`); the app
//!
//! 1. leaves the program `ide-mcp` where agents start it, and gives it to the agents of its own threads;
//! 2. carries out what the server hands it (`errands`): the browser (`browsing`), the language servers (`code`), tests and
//!    the debugger (`running`), showing something, and questions to the user (`asking`);
//! 3. registers the program with agents it does not start (`outside`).

mod asking;
pub(crate) mod browsing;
mod code;
mod editing;
pub(crate) mod errands;
pub(crate) mod outside;
mod running;
mod uploading;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_core::atomic_write;
use ide_core::settings::Settings;
use ide_mcp::catalog::{self, Group, Offered};
use ide_mcp::place::Place;
use ide_mcp::policy::Permits;
use ide_mcp::settings::{PERMITS, permits};
use ide_mcp::wire::Call;
use ide_wire::capability;
use objc2_foundation::NSBundle;

use crate::window::AppContext;

/// How long a server may take to forget what agents may do.
const FORGETTING: std::time::Duration = std::time::Duration::from_secs(5);

/// The folder with the program, its place and the socket.
pub(crate) fn folder() -> PathBuf {
    ide_core::data_dir().join(ide_mcp::FOLDER)
}

/// Which tools the user left on.
fn offered(settings: &Settings) -> Offered {
    Offered {
        code: settings.get(&ide_mcp::settings::CODE),
        browser: settings.get(&ide_mcp::settings::BROWSER),
        running: settings.get(&ide_mcp::settings::RUNNING),
        // The server alone knows whether it can.
        mac: false,
    }
}

/// Puts the program in its place as the app launched, and registers it outside once it lies there.
pub(crate) fn launched(cx: &Rc<AppContext>) {
    let (back, place) = (cx.back(), place());
    let queued = ide_core::lane::UPKEEP.try_run(move || {
        if let Err(error) = install(bundled().as_deref(), &place) {
            return ide_core::diag::report("putting the tool server in its place", error);
        }
        crate::util::main_soon(move || {
            back.with(outside::launched);
        });
    });
    if queued.is_err() {
        ide_core::diag::report("putting the tool server in its place", "the lane is full");
    }
}

/// The settings of the tool server changed: agents outside hear of it through the program's place.
pub(crate) fn settings_changed() {
    let place = place();
    let queued = ide_core::lane::UPKEEP.try_run(move || {
        if let Err(error) = place.write(&folder()) {
            ide_core::diag::report("writing the tool server's place", error);
        }
    });
    if queued.is_err() {
        ide_core::diag::report("writing the tool server's place", "the lane is full");
    }
}

/// The program in the bundle, or beside the executable of a build without one.
fn bundled() -> Option<PathBuf> {
    ide_core::main_guard::blocking("looking for the tool server");
    let exe = std::env::current_exe().ok()?;
    let beside = exe.parent()?;
    [beside.parent()?.join("Helpers"), beside.to_path_buf()]
        .into_iter()
        .map(|folder| folder.join(ide_mcp::PROGRAM))
        .find(|program| program.is_file())
}

fn place() -> Place {
    let (bundle, settings) = (NSBundle::mainBundle(), Settings::load_user());
    Place {
        app: PathBuf::from(bundle.bundlePath().to_string()),
        bundle_id: bundle.bundleIdentifier().map(|id| id.to_string()).unwrap_or_default(),
        off: outside::off_ids(&settings),
        offered: offered(&settings),
    }
}

/// Copies the program to its place unless it lies there already. A new file takes the old one's place, since agents may
/// still run it.
fn install(bundled: Option<&Path>, place: &Place) -> std::io::Result<()> {
    ide_core::main_guard::blocking("putting the tool server in its place");
    let folder = folder();
    std::fs::create_dir_all(&folder)?;
    if let Some(bundled) = bundled {
        let (new, target) = (std::fs::read(bundled)?, folder.join(ide_mcp::PROGRAM));
        if atomic_write::read(&target)?.as_deref() != Some(&new[..]) {
            atomic_write::write_installed(&target, &new)?;
        }
        make_runnable(&target)?;
    }
    place.write(&folder)
}

/// Lets agents start `program`, also where something took that right from it since.
fn make_runnable(program: &Path) -> std::io::Result<()> {
    ide_core::main_guard::blocking("letting agents start the tool server");
    let mode = std::fs::metadata(program)?.permissions().mode() & 0o777;
    if mode == 0o755 {
        return Ok(());
    }
    std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755))
}

/// Whether agents in the app get the tools and the program lies there for them.
fn serves() -> bool {
    Settings::load_user().get(&ide_mcp::settings::TOOLS)
        && !ide_ui_common::disk::file_gone(&folder().join(ide_mcp::PROGRAM))
}

/// The server for the agent of `thread`; one on another machine puts its own program in this one's place.
pub(crate) fn for_thread(thread: &str) -> Option<ide_session::ToolServer> {
    serves().then(|| {
        let names = |changes: bool| {
            catalog::offered(offered(&Settings::load_user()))
                .filter(move |tool| (tool.group == Group::CodeChanges) == changes)
                .map(|tool| tool.name.to_owned())
                .collect()
        };
        ide_session::ToolServer {
            name: ide_mcp::SERVER.to_owned(),
            program: folder().join(ide_mcp::PROGRAM),
            args: vec![ide_mcp::THREAD_ARG.to_owned(), thread.to_owned()],
            unasked: names(false),
            asked: names(true),
            proof: None,
            known: None,
        }
    })
}

/// The same tools for the app's own agent, which needs no program between.
pub(crate) fn for_own_agent(cwd: &Path, thread: &str) -> Option<ide_agent::AppTools> {
    // The own agent runs on this Mac, whose server does not know a remote workspace's copy.
    let here = ide_remote::registry::bin_for(cwd).is_none();
    (here && serves()).then(|| ide_agent::AppTools {
        folder: folder(),
        thread: thread.to_owned(),
    })
}

/// Has agents ask again for everything the user allowed them for good, here and on every connected server.
pub(crate) fn forget(cx: &AppContext) {
    let written = permits().set(&PERMITS, &Permits::default());
    ide_ui_common::unsaved::kept("taking back what agents may do", written);
    let servers = (cx.server().client().into_iter()).chain(crate::server_agents::host_clients(cx));
    for client in servers.filter(|client| client.welcome().capabilities.can(capability::TOOLS)) {
        crate::server_agents::off_main(move || {
            if let Err(why) = client.addon(capability::TOOLS, &Call::Forget {}, FORGETTING) {
                ide_core::diag::report("taking back what agents may do", why);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_lost_the_right_to_run_gets_it_back() {
        let folder = ide_core::testing::scratch("mcp-runnable");
        let program = folder.join("program");
        std::fs::write(&program, "x").unwrap();
        for lost in [0o644, 0o700, 0o755] {
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(lost)).unwrap();
            make_runnable(&program).unwrap();
            assert_eq!(std::fs::metadata(&program).unwrap().permissions().mode() & 0o777, 0o755);
        }
    }
}
