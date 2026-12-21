//! The server's side: a hub as the Mac's server app and the Linux server set it up, without the cloud, the network and
//! the keychain.

use std::os::unix::process::CommandExt as _;
use std::sync::Arc;

use ide_companion::Device;
use ide_server::bridge::Identity;
use ide_server::{Ending, Hub};
use ide_wire::{CloudInfo, Endpoint};

use crate::{Done, doing, orders};

/// How long the server waits without a client before it ends, so that none stays behind.
const IDLE: std::time::Duration = std::time::Duration::from_secs(60);

/// Serves at `endpoint` until a client ends the server; a restart starts this program anew in the same process.
pub(crate) fn serve(endpoint: &Endpoint) -> Done {
    let listening = ide_server::listen(endpoint).map_err(doing("listening"))?;
    let (ended, end) = std::sync::mpsc::channel();
    let hub = Hub::new(ide_product::VERSION, move |ending| {
        let _ = ended.send(ending);
    });
    hub.set_companion_identity(Identity {
        prefix: "compat".into(),
        name: "Compat".into(),
        device: Device::Linux,
    });
    hub.keep_tabs(ide_server::state_file());
    hub.set_factory(Arc::new(orders::StandIn));
    hub.report_cloud(|| CloudInfo {
        available: false,
        reason: Some("a stand-in".into()),
        push_registered: false,
        pushes: 0,
    });
    hub.end_when_idle(IDLE);
    ide_server::serve(listening, Arc::clone(&hub)).map_err(doing("serving"))?;
    println!("serves {}", ide_product::VERSION);
    match end.recv() {
        Ok(Ending::Restart) => {
            let program = std::env::current_exe().map_err(doing("this program"))?;
            let error = std::process::Command::new(program)
                .args(std::env::args_os().skip(1))
                .exec();
            Err(format!("starting again: {error}"))
        }
        Ok(Ending::Quit) | Err(_) => Ok(()),
    }
}
