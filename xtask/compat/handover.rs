//! One side of the handover with a server of 1.0.48, which `cargo xtask compat` copies into that release's checkout and
//! builds there: `serve <dir>` serves a hub until it ends, `status <dir>` asks one how it is doing.

use std::path::Path;
use std::time::Duration;

use ide_server::{Client, Hub};
use ide_wire::{Call, ClientKind, Endpoint, Reply};

const WAIT: Duration = Duration::from_secs(20);

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [command, dir] = args.as_slice() else {
        return Err("usage: handover serve|status <dir>".into());
    };
    let dir = Path::new(dir);
    ide_core::paths::set_home(dir.join("home"));
    let endpoint = Endpoint::new(&dir.join("s"), &dir.join("f"));
    let version = ide_product::VERSION;
    if command == "status" {
        let client = Client::connect(&endpoint, ClientKind::Mac, version).map_err(|error| error.to_string())?;
        let Reply::Status(status) = client.call(Call::Status, WAIT).map_err(|error| error.to_string())? else {
            return Err("no status".into());
        };
        println!("the server is of {}", status.version);
        return Ok(());
    }
    let (ended, end) = std::sync::mpsc::channel();
    let hub = Hub::new(version, move |ending| {
        let _ = ended.send(ending);
    });
    hub.end_when_idle(Duration::from_secs(60));
    let listening = endpoint.listen().map_err(|error| error.to_string())?;
    ide_server::serve(listening, hub).map_err(|error| error.to_string())?;
    println!("serves {version}");
    let _ = end.recv();
    Ok(())
}
