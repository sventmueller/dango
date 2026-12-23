//! One side of `cargo xtask compat` (docs/development.md): this build's server or client, talking to that of another
//! build over a socket in a scratch folder. A release takes part with this program as it was released with it, so what
//! `cargo xtask compat` calls it with and reads from it stays.
//!
//! `serve <dir>` serves a hub with everything optional; `connect <dir>` runs the script of [`script`] against one and
//! prints a line per step, with `--client-lacks <name>` or `--server-lacks <name>` as if that side did not have the
//! optional name, with `--server-refuses <method>` as if the server did not know the method and with `--newer
//! client|server` as if that side were of a later release; `--server-is-older` before those leaves out the steps that need what the server does not know; `handover <dir>` has a server of 1.0.48
//! restart; `agent` is the agent the script starts.

mod newer;
mod orders;
mod raw;
mod relay;
mod script;
mod serve;
mod session;
mod terminal;

use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use ide_server::{Client, ConnectError, handover};
use ide_wire::{ClientKind, Endpoint};

use relay::{Lacks, Way};

/// The server is of an older release than this client.
const OLDER: &str = "--server-is-older";

/// How long any one step may take.
const WAIT: Duration = Duration::from_secs(20);

type Done<T = ()> = Result<T, String>;

/// What went wrong while doing `what`.
fn doing<E: std::fmt::Display>(what: &str) -> impl FnOnce(E) -> String + use<'_, E> {
    move |error| format!("{what}: {error}")
}

/// Notes a step that went as it should.
fn passed(step: &str) {
    println!("ok {step}");
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let is_older = args.iter().any(|arg| arg == OLDER);
    let args: Vec<&str> = (args.iter().map(String::as_str)).filter(|arg| *arg != OLDER).collect();
    let connect = |dir: &str, lacks: &Lacks| script::run(&at_home(dir)?, Path::new(dir), lacks, is_older);
    let done = match args.as_slice() {
        ["agent"] => {
            ide_acp::test_agent::run(std::io::stdin().lock(), std::io::stdout().lock(), "basic");
            Ok(())
        }
        ["serve", dir] => at_home(dir).and_then(|endpoint| serve::serve(&endpoint)),
        ["connect", dir] => connect(dir, &Lacks::Nothing),
        ["connect", dir, "--client-lacks", name] => connect(dir, &Lacks::Client((*name).into())),
        ["connect", dir, "--server-lacks", name] => connect(dir, &Lacks::Server((*name).into())),
        ["connect", dir, "--server-refuses", method] => connect(dir, &Lacks::Method((*method).into())),
        ["connect", dir, "--newer", "client"] => connect(dir, &Lacks::Newer(Way::ToServer)),
        ["connect", dir, "--newer", "server"] => connect(dir, &Lacks::Newer(Way::ToClient)),
        ["handover", dir] => at_home(dir).and_then(|endpoint| hand_over(&endpoint)),
        _ => Err(
            "usage: compat serve|connect|handover <dir> [--server-is-older] [--client-lacks|--server-lacks|--server-refuses|--newer <what>]".into(),
        ),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            println!("failed {why}");
            ExitCode::FAILURE
        }
    }
}

/// The server's endpoint in `dir`, after moving everything this process keeps below it.
fn at_home(dir: &str) -> Done<Endpoint> {
    let dir = Path::new(dir);
    let home = dir.join("home");
    std::fs::create_dir_all(&home).map_err(doing("the home folder"))?;
    ide_core::paths::set_home(home);
    Ok(Endpoint::new(&dir.join("s"), &dir.join("f")))
}

/// Finds a server of 1.0.48 at `endpoint`, asks how it is doing and has it restart.
fn hand_over(endpoint: &Endpoint) -> Done {
    let version = ide_product::VERSION;
    let status = match Client::connect(endpoint, ClientKind::Mac, version) {
        Err(ConnectError::Older(status)) => status,
        Err(error) => return Err(format!("the server is not known as the older one: {error}")),
        Ok(_) => return Err("a server of 1.0.48 took the new handshake".into()),
    };
    passed(&format!("finds that the server is of {}", status.version));
    let stream = endpoint.connect().map_err(doing("connecting again"))?;
    match handover::ask(stream, ClientKind::Mac, version, &handover::Ask::RestartIfIdle) {
        Ok(None) => {
            passed("has it restart");
            Ok(())
        }
        Ok(Some(status)) => Err(format!("it does not restart for {:?}", status.running)),
        Err(error) => Err(format!("restart: {error}")),
    }
}
