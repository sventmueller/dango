//! Which of both runs a project's language servers, the app or the server on this Mac: the app says so before its first
//! one starts and once its last one ended (E643).

use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::Duration;

use ide_mcp::wire::Call;
use ide_server::AskError;
use ide_wire::capability;

use crate::window::AppContext;

/// How long the first look for the server at launch is waited for.
const LAUNCHING: Duration = Duration::from_secs(10);
/// How long the server may take to end its own: five seconds for a running call, then the end of the servers.
const ENDING: Duration = Duration::from_secs(12);

/// What tells the server off the main thread that the app's servers for `folder` are about to run, as `runs` says, or
/// that they ended.
pub(super) fn tell(cx: &AppContext, folder: PathBuf, runs: bool) -> Box<dyn FnOnce() + Send> {
    let (found, server) = channel();
    crate::server_link::when_settled(cx, move |cx| {
        // Nobody listens any more where the look took longer than the language server waits.
        let _ = found.send(cx.server().client());
    });
    Box::new(move || {
        let Some(client) = server.recv_timeout(LAUNCHING).ok().flatten() else {
            return;
        };
        match client.addon(capability::TOOLS, &Call::LanguageServers { folder, runs }, ENDING) {
            // An older server runs none and does not know the call.
            Ok(_) | Err(AskError::Refused(_) | AskError::Unsupported(_)) => {}
            Err(error) => ide_core::diag::report("telling the server who runs the language servers", error),
        }
    })
}
