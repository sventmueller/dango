//! The account a session of this machine runs with (E575): the active one where the server keeps accounts, and another
//! that takes over in the same session once its plan refuses a turn.

use std::sync::Weak;

use ide_session::accounts::{Harness, OWN};
use ide_session::{LaunchError, Outcome, PortableLaunch, PortablePath, Prompt, SessionId, Signal};
use ide_thread::RateLimit;
use splat_i18n::{t, tf};

use super::{Book, Host};

/// The account a session runs with.
pub(super) struct RunsWith {
    harness: Harness,
    id: String,
    /// The limits the thread already showed when the account took over, which are those of another.
    before: Vec<RateLimit>,
}

/// Readies `portable`, which has this machine's login environment, for the active account of its agent; none for an
/// agent without accounts.
pub(super) fn ready(portable: &mut PortableLaunch, host: &Weak<dyn Host>) -> Result<Option<RunsWith>, LaunchError> {
    let harness = match &portable.path {
        PortablePath::Claude { .. } => Harness::Claude,
        PortablePath::Codex { .. } => Harness::Codex,
        _ => return Ok(None),
    };
    let chosen = host.upgrade().and_then(|host| host.account(harness));
    if let Some(chosen) = &chosen {
        (chosen.prepare(&mut portable.env)).map_err(|error| LaunchError::Start(error.to_string()))?;
    }
    let before = (portable.thread.as_ref()).map_or_else(Vec::new, |thread| thread.rate_limits().to_vec());
    Ok(Some(RunsWith {
        harness,
        id: chosen.map_or_else(|| OWN.to_owned(), |chosen| chosen.account.id.clone()),
        before,
    }))
}

/// Goes on in `session` with another account where one of `signals` ends a turn the plan of its account refused and the
/// user wants that.
pub(super) fn heard(book: &mut Book, session: SessionId, signals: &[Signal]) {
    let failed =
        |signal: &Signal| matches!(signal, Signal::TurnEnded(end) if matches!(end.outcome, Outcome::Failed(_)));
    if signals.iter().any(failed)
        && let Err(why) = go_on(book, session)
    {
        ide_core::diag::report("switching the account of a session", why);
    }
}

fn go_on(book: &mut Book, session: SessionId) -> Result<(), LaunchError> {
    let (Some(driver), Some(record)) = (book.registry.get_mut(session), book.sessions.get_mut(session)) else {
        return Ok(());
    };
    let Some(runs) = &record.account else { return Ok(()) };
    let Some(limit) = ide_session::limit::refused_by(driver.thread(), &runs.before) else {
        return Ok(());
    };
    let taken_over = book
        .host
        .upgrade()
        .and_then(|host| host.limit_reached(runs.harness, &runs.id, limit.resets_at));
    let Some(name) = taken_over else { return Ok(()) };
    let mut portable = record.launch.clone();
    portable.settle(&book.git.environment());
    let Some(mut next) = ready(&mut portable, &book.host)? else {
        return Ok(());
    };
    let told = tf("Limit erreicht, weiter mit dem Konto „{}“", &[&name]);
    let prompt = Prompt::new(t("Mach dort weiter, wo du unterbrochen wurdest."));
    if driver.go_on_in(portable.env, &told, prompt).is_some() {
        next.before = driver.thread().rate_limits().to_vec();
        record.account = Some(next);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
