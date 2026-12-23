//! What goes across to the process that runs a session: each call on the session's lane, with what it found handed back
//! on the main thread (E430).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use ide_agent_host::reach::{Link, Unreached};
use ide_session::SessionId;

use super::hop::on_main;
use super::hosts::is_remote;
use super::lane::Step;
use super::{calls, numbers};
use crate::{Agents, Host, Way};

impl Agents {
    /// The way to the process that runs `session` and its number there.
    pub(super) fn link(&self, cx: &dyn Host, session: SessionId) -> Result<(Arc<dyn Way>, u64), Unreached> {
        if is_remote(session) {
            let (client, id) = self.hosts.link(session)?;
            return Ok((client, id));
        }
        if numbers::is_factory(session) {
            return cx.factory_way(session).ok_or(Unreached::Unreachable);
        }
        let client = cx.client().ok_or(Unreached::Unreachable)?;
        let id = self.moved.borrow().get(&session).copied().unwrap_or(session.get());
        Ok((client, id))
    }
}

type After<R> = Box<dyn FnOnce(&dyn Host, Result<R, Unreached>)>;

/// Runs `work` with the way to `session`'s other process on the session's lane, after the calls before it; `then` gets
/// what it found on the main thread, or at once why it did not run. A message one side could not read shows in the
/// tabs.
pub(super) fn run<R: Send + 'static>(
    cx: &dyn Host,
    session: SessionId,
    work: impl FnOnce(&dyn Way, u64) -> Result<R, Unreached> + Send + 'static,
    then: impl FnOnce(&dyn Host, Result<R, Unreached>) + 'static,
) {
    let job = move |way: Arc<dyn Way>, id, hop: Hop<R>| {
        hop(work(&*way, id));
        Step::Done
    };
    run_job(cx, session, job, then);
}

/// As [`run`] for `open`, which opens a feed and goes again while the server has no room for the thread now (E473).
pub(super) fn run_opening<R: Send + 'static>(
    cx: &dyn Host,
    session: SessionId,
    mut open: impl FnMut(&dyn Way, u64) -> Result<R, Unreached> + Send + 'static,
    then: impl FnOnce(&dyn Host, Result<R, Unreached>) + 'static,
) {
    let job = move |way: Arc<dyn Way>, id, hop: Hop<R>| {
        calls::opening(
            way,
            move |way| open(way, id),
            move |opened| {
                hop(opened);
                Step::Done
            },
        )
    };
    run_job(cx, session, job, then);
}

/// As [`run`] for `ask`, which is asked again a pause apart while it does not settle, at most [`calls::ASKS`] times,
/// the calls after it waiting (E424).
pub(super) fn run_asking<R: Send + 'static>(
    cx: &dyn Host,
    session: SessionId,
    mut ask: impl FnMut(&dyn Way, u64) -> Option<Result<R, Unreached>> + Send + 'static,
    then: impl FnOnce(&dyn Host, Result<R, Unreached>) + 'static,
) {
    let job = move |way: Arc<dyn Way>, id, hop: Hop<R>| calls::asking(move || ask(&*way, id), hop, calls::ASKS);
    run_job(cx, session, job, then);
}

/// What hands a worker's result back to the main thread.
type Hop<R> = Box<dyn FnOnce(Result<R, Unreached>) + Send>;

fn run_job<R: Send + 'static>(
    cx: &dyn Host,
    session: SessionId,
    job: impl FnOnce(Arc<dyn Way>, u64, Hop<R>) -> Step + Send + 'static,
    then: impl FnOnce(&dyn Host, Result<R, Unreached>) + 'static,
) {
    let agents = cx.server_agents();
    let then: Rc<RefCell<Option<After<R>>>> = Rc::new(RefCell::new(Some(Box::new(then))));
    let finish = {
        let then = Rc::clone(&then);
        move |cx: &dyn Host, result: Result<R, Unreached>| {
            if matches!(result, Err(Unreached::Mismatch)) {
                misunderstood(cx, session);
            }
            if let Some(then) = then.borrow_mut().take() {
                then(cx, result);
            }
        }
    };
    let (way, id) = match agents.link(cx, session) {
        Ok(link) => link,
        Err(why) => return finish(cx, Err(why)),
    };
    let hop: Hop<R> = {
        let (back, finish) = (cx.back(), finish.clone());
        on_main(move |result| {
            back.with(|cx| finish(cx, result));
        })
    };
    if agents.lanes.run(session, Box::new(move || job(way, id, hop))).is_err() {
        finish(cx, Err(Unreached::Unreachable));
    }
}

/// The server could not read the app's message about `session`, or the app the server's: the tabs show it (E434).
fn misunderstood(cx: &dyn Host, session: SessionId) {
    let why = ide_agent_host::reach::mismatch();
    let changed = (cx.server_agents().mirrors)
        .with(session, |mirror| mirror.link = Link::Mismatch(why))
        .is_some();
    if changed {
        cx.session_link_changed(session);
    }
}
