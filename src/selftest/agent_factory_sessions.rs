//! The step of the `agent` scenario for the factory's registry in the server as the AI tabs reach it.

use ide_session::{Command, SessionId};

use super::check;
use crate::window::WindowController;

/// A session the server's factory does not run has no state and no handle, and what a tab tells about it changes
/// nothing.
pub(super) fn run(controller: &WindowController) {
    let sessions = crate::leitstand::remote::factory_sessions(controller.context().back());
    let unknown = SessionId::new(crate::leitstand::remote::FACTORY_SESSIONS + u64::from(u32::MAX));
    let state = sessions.command(unknown, Command::State);
    let handle = sessions.handle(unknown);
    sessions.intervened(unknown);
    sessions.model_switched(unknown, "opus");
    sessions.answered(unknown, "q-1");
    sessions.end(unknown);
    check(
        "the server's factory has no state and no handle for a session it does not run, and outlives the app",
        state.is_none()
            && handle.is_none()
            && sessions.outlives_app(unknown)
            && !sessions.with_local_driver(unknown, &mut |_| {}),
        format!("{state:?} {}", handle.is_some()),
    );
}
