//! The self-test's hooks of `asleep.rs`.

use super::*;

/// Has the tabs on the one session the app's server runs for them rest on it, as if the server had said it sleeps with
/// the conversation `thread`; whether no tab needed it. The server, which has it awake, then says that something woke
/// it.
pub(crate) fn rest_on_the_only_session(cx: &AppContext, thread: Arc<Thread>) -> Result<bool, String> {
    let sessions = cx.server_agents().mirrors.sessions(|_| true);
    let [session] = sessions[..] else {
        return Err(format!("{} sessions", sessions.len()));
    };
    let (way, there) = (cx.server_agents().link(cx, session)).map_err(|why| format!("{why:?}"))?;
    let entries = way.sessions(READ).ok_or("the server does not list its sessions")?;
    let resume = (entries.into_iter().find(|entry| entry.id == there))
        .and_then(|entry| entry.resume)
        .ok_or("the server does not know the agent's id of the session")?;
    let unneeded = super::super::may_rest(cx, session);
    fell_asleep(cx, session, there, resume.clone());
    let sleeper = Sleeper { server: None, resume };
    ide_ui_agent::session_rested(cx.agent(), &sleeper, &Rested::Sleeps(thread));
    Ok(unneeded)
}
